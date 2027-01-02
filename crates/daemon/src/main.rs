//! manwiseOS assistant: the main program.
//!
//! Usage:
//!   manwise-assistant [CONFIG_PATH]                    chat (typing or push-to-talk)
//!   manwise-assistant listen [CONFIG_PATH]             hands-free (wake word)
//!   manwise-assistant set-key <PROVIDER> [CONFIG_PATH] enter an API key
//!   manwise-assistant list-models <PROVIDER> [CONFIG_PATH] models the provider offers
//!   manwise-assistant setup-apply [CONFIG_PATH]        save the setup screen's answers (JSON on stdin)

mod agent;
mod chat;
mod handsfree;
mod setup;
mod voice;

use manwise_asr::{Recorder, Transcriber};
use manwise_config::{Place, Provider, SECRETS_FILE_NAME, Secrets};
use manwise_tools::{AuditLog, Memory};
use manwise_tts::Speaker;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use voice::{Listener, Voice};

/// Where the config lives on an installed manwiseOS system.
const DEFAULT_CONFIG_PATH: &str = "/etc/manwise/assistant.toml";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let result = match args.first().map(|arg| arg.as_str()) {
        Some("set-key") => set_key(&args[1..]),
        Some("listen") => start(&args[1..], Mode::HandsFree),
        Some("setup-apply") => run_setup_apply(&args[1..]),
        Some("list-models") => list_models(&args[1..]),
        Some("--help") | Some("-h") => {
            print_usage();
            Ok(())
        }
        _ => start(&args, Mode::Chat),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("manwise-assistant: {message}");
            ExitCode::FAILURE
        }
    }
}

fn print_usage() {
    println!("Usage:");
    println!("  manwise-assistant [CONFIG_PATH]           chat (typing or push-to-talk)");
    println!("  manwise-assistant listen [CONFIG_PATH]    hands-free (wake word)");
    println!("  manwise-assistant set-key <PROVIDER> [CONFIG_PATH]");
    println!("  manwise-assistant list-models <PROVIDER> [CONFIG_PATH]");
    println!("  manwise-assistant setup-apply [CONFIG_PATH]  save setup answers (JSON on stdin)");
    println!();
    println!("Providers: {}", provider_names());
    println!("Default CONFIG_PATH: {DEFAULT_CONFIG_PATH}");
}

/// The config path from the command line, or the default one.
fn config_path(arg: Option<&String>) -> PathBuf {
    match arg {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(DEFAULT_CONFIG_PATH),
    }
}

/// The secrets file lives in the same folder as the config file.
fn secrets_path(config_path: &Path) -> PathBuf {
    match config_path.parent() {
        Some(dir) => dir.join(SECRETS_FILE_NAME),
        None => PathBuf::from(SECRETS_FILE_NAME),
    }
}

/// How the user talks to the assistant.
enum Mode {
    /// Typing, or push-to-talk with Enter.
    Chat,
    /// Voice only: wake word, spoken answers, spoken approval.
    HandsFree,
}

/// Loads the config and the keys, then starts the chosen mode.
fn start(args: &[String], mode: Mode) -> Result<(), String> {
    if args.len() > 1 {
        return Err("too many arguments (see --help)".to_string());
    }
    let config_path = config_path(args.first());
    let config = manwise_config::load(&config_path).map_err(|err| err.to_string())?;
    let secrets = Secrets::load(&secrets_path(&config_path)).map_err(|err| err.to_string())?;

    println!("manwiseOS assistant started");
    println!("Config: {}", config_path.display());
    println!("Default LLM provider: {}", config.llm.default.name());

    let config_dir = config_path.parent().unwrap_or(Path::new("."));
    let audit = AuditLog::new(&config.audit_log_path(config_dir));
    println!("Audit log: {}", audit.path().display());
    let memory = Memory::new(&config.memory_dir(config_dir));
    println!("Memory: {}", memory.dir().display());

    let speaker = if config.tts.enabled {
        let voice = config.tts_voice(config_dir);
        println!("Speech: on (voice {})", voice.display());
        Some(Speaker::new(
            &config.tts_piper(),
            &voice,
            &config.tts_player(),
        ))
    } else {
        println!("Speech: off");
        None
    };

    let listener = if config.asr.enabled {
        let model = config.asr_model(config_dir);
        println!("Listening: on (model {})", model.display());
        Some(Listener {
            recorder: Recorder::new(&config.asr_recorder()),
            transcriber: Transcriber::new(&config.asr_whisper(), &model),
        })
    } else {
        println!("Listening: off");
        None
    };

    let voice = Voice { speaker, listener };
    match mode {
        Mode::Chat => chat::run(&config, &secrets, &audit, &memory, &voice),
        Mode::HandsFree => handsfree::run(&config, &secrets, &audit, &memory, &voice),
    }
}

/// Saves the answers of the setup screen (read as JSON from stdin).
fn run_setup_apply(args: &[String]) -> Result<(), String> {
    if args.len() > 1 {
        return Err("too many arguments (see --help)".to_string());
    }
    let config_path = config_path(args.first());
    let mut config = manwise_config::load(&config_path).map_err(|err| err.to_string())?;
    let secrets = secrets_path(&config_path);
    setup::apply_from_stdin(&mut config, &config_path, &|provider, key| {
        store_key(provider, key, &secrets)
    })
}

/// `list-models`: prints the models a provider offers, one per line.
/// The key comes from stdin if one is piped in (the setup screen does this
/// before the key is saved), otherwise from the saved keys.
fn list_models(args: &[String]) -> Result<(), String> {
    let Some(name) = args.first() else {
        return Err(format!(
            "list-models needs a provider: {}",
            provider_names()
        ));
    };
    if args.len() > 2 {
        return Err("too many arguments (see --help)".to_string());
    }
    let Some(provider) = Provider::from_name(name) else {
        return Err(format!("unknown provider '{name}'"));
    };
    let config_path = config_path(args.get(1));
    let config = manwise_config::load(&config_path).map_err(|err| err.to_string())?;

    // A piped key is used as it is; the saved keys are read only without one.
    let key = match read_piped_key()? {
        Some(key) => Some(key),
        None => {
            let saved =
                Secrets::load(&secrets_path(&config_path)).map_err(|err| err.to_string())?;
            saved.key(provider).map(|key| key.to_string())
        }
    };

    let base_url = config.llm.base_url(provider)?;
    let client = manwise_llm::LlmClient::new(provider, &base_url, "", key.as_deref())
        .map_err(|err| err.to_string())?;
    for model in client.list_models().map_err(|err| err.to_string())? {
        println!("{model}");
    }
    Ok(())
}

/// A key piped into stdin (e.g. `... | manwise-assistant list-models x`),
/// or `None` when stdin is a terminal or empty.
fn read_piped_key() -> Result<Option<String>, String> {
    use std::io::{IsTerminal, Read};
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(None);
    }
    let mut text = String::new();
    stdin
        .take(16 * 1024)
        .read_to_string(&mut text)
        .map_err(|err| format!("cannot read the key: {err}"))?;
    let key = text.trim();
    if key.is_empty() {
        Ok(None)
    } else {
        Ok(Some(key.to_string()))
    }
}

/// `set-key`: asks the user for an API key and saves it.
fn set_key(args: &[String]) -> Result<(), String> {
    let Some(name) = args.first() else {
        return Err(format!("set-key needs a provider: {}", provider_names()));
    };
    if args.len() > 2 {
        return Err("too many arguments (see --help)".to_string());
    }
    let Some(provider) = Provider::from_name(name) else {
        return Err(format!("unknown provider '{name}'"));
    };
    // Local servers need no key; cloud providers and custom endpoints may.
    if provider.place() == Place::Local {
        return Err(format!("{name} does not need an API key"));
    }
    save_key(provider, &secrets_path(&config_path(args.get(1))))
}

/// The names of all providers, for messages: "claude, openai, ...".
fn provider_names() -> String {
    let names: Vec<&str> = Provider::ALL.iter().map(|p| p.name()).collect();
    names.join(", ")
}

/// Asks for the API key of `provider` (hidden while typing) and saves it.
fn save_key(provider: Provider, path: &Path) -> Result<(), String> {
    let name = provider.name();

    // Ask again until a key is typed (pressing Enter alone is easy by mistake).
    let key = loop {
        let key = rpassword::prompt_password(format!("API key for {name}: "))
            .map_err(|err| format!("cannot read the key: {err}"))?;
        if !key.trim().is_empty() {
            break key;
        }
        println!("The key is empty. Please paste or type it.");
    };

    store_key(provider, &key, path)?;
    println!("Saved API key for {name} in {}", path.display());
    Ok(())
}

/// Saves the API key of `provider` in the secrets file.
fn store_key(provider: Provider, key: &str, path: &Path) -> Result<(), String> {
    let mut secrets = Secrets::load(path).map_err(|err| err.to_string())?;
    secrets.set_key(provider, key);
    secrets.save(path).map_err(|err| err.to_string())
}
