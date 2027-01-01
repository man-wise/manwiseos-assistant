//! The setup wizard, run once on the first start: the user chooses how the
//! assistant thinks, a local model or a cloud AI with an API key.
//!
//! It asks simple questions on the screen and writes the answers to:
//! - the config file (`[llm] default` and the model),
//! - `secrets.toml` (the API key, see `main::save_key`),
//! - `model.conf` next to the config (which local model to download, and
//!   whether to download it now). The download itself is done by the
//!   `manwise-get-model` service of manwiseOS.

use manwise_config::{Config, Provider};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::Command;

/// The local model offered by default: small enough for most PCs.
pub const DEFAULT_MODEL: &str = "unsloth/Qwen3.5-4B-GGUF/Qwen3.5-4B-UD-Q4_K_XL.gguf";

/// The file with the local model choice, next to the config file.
pub const MODEL_CONF_NAME: &str = "model.conf";

/// Runs the wizard. `save_key` asks for an API key and stores it.
pub fn run(
    config: &mut Config,
    config_path: &Path,
    save_key: &dyn Fn(Provider) -> Result<(), String>,
) -> Result<(), String> {
    println!();
    println!("Welcome to manwiseOS.");
    println!("First, choose how the assistant thinks.");
    println!();

    let choice = ask_choice(&[
        "A local model on this computer (private, works offline, about 3 GB download)",
        "A cloud AI with your API key (Claude, OpenAI or Gemini)",
    ])?;

    let config_dir = config_path.parent().unwrap_or(Path::new("."));
    if choice == 1 {
        setup_local(config, config_dir)?;
    } else {
        setup_cloud(config, save_key)?;
        // A local model chosen before must not keep downloading.
        let _ = fs::remove_file(config_dir.join(MODEL_CONF_NAME));
    }

    manwise_config::save(config, config_path)?;
    println!();
    println!("Setup done. To change it later, run: manwise-assistant setup");
    Ok(())
}

/// Local model: which model, and whether to download it now.
fn setup_local(config: &mut Config, config_dir: &Path) -> Result<(), String> {
    println!();
    println!("Which model? Type a Hugging Face link, or owner/repository/file.gguf.");
    // Ask again until the name is usable.
    let url = loop {
        let model = ask_text(&format!("Model [{DEFAULT_MODEL}]: "))?;
        let model = if model.is_empty() {
            DEFAULT_MODEL.to_string()
        } else {
            model
        };
        match model_url(&model) {
            Ok(url) => break url,
            Err(err) => println!("Sorry, {err}."),
        }
    };

    let download_now = ask_yes_no("Download it now? [Y/n]: ", true)?;
    write_model_conf(&config_dir.join(MODEL_CONF_NAME), &url, download_now)?;
    config.llm.default = Provider::Local;

    if download_now {
        println!("The download runs in the background; the screen says when it is ready.");
        // Ignore errors: outside manwiseOS the service does not exist.
        let _ = Command::new("systemctl")
            .args(["restart", "--no-block", "manwise-get-model.service"])
            .status();
    } else {
        println!("Not downloading now. To download it later, run: manwise-assistant setup");
    }
    Ok(())
}

/// Cloud AI: which provider, which model, and the API key.
fn setup_cloud(
    config: &mut Config,
    save_key: &dyn Fn(Provider) -> Result<(), String>,
) -> Result<(), String> {
    println!();
    println!("Which provider?");
    let providers = [Provider::Claude, Provider::OpenAi, Provider::Gemini];
    let choice = ask_choice(&["Claude (Anthropic)", "OpenAI", "Gemini (Google)"])?;
    let provider = providers[choice - 1];

    let default_model = provider.default_model();
    let model = ask_text(&format!("Model [{default_model}]: "))?;
    if model.is_empty() {
        config.llm.models.remove(&provider);
    } else {
        config.llm.models.insert(provider, model);
    }

    save_key(provider)?;
    config.llm.default = provider;
    Ok(())
}

/// The download link for a model: a full https link as typed, or
/// "owner/repository/file.gguf" on Hugging Face.
pub fn model_url(model: &str) -> Result<String, String> {
    let model = model.trim();
    // The link is stored in model.conf and used by a shell script: allow only
    // plain link characters, so it can never be read as a command.
    let safe = model
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._~/:?=&%+".contains(c));
    if !safe || model.is_empty() {
        return Err("the model name has characters that are not allowed".to_string());
    }
    if !model.ends_with(".gguf") {
        return Err("the model must be a .gguf file".to_string());
    }

    if model.starts_with("https://") {
        return Ok(model.to_string());
    }
    let parts: Vec<&str> = model.split('/').collect();
    if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
        return Err("write the model as owner/repository/file.gguf, or a https link".to_string());
    }
    Ok(format!(
        "https://huggingface.co/{}/{}/resolve/main/{}",
        parts[0], parts[1], parts[2]
    ))
}

/// Writes model.conf: one "name=value" per line, read by manwise-get-model.
/// It is data, not shell code: the script reads the values, never runs the file.
fn write_model_conf(path: &Path, url: &str, download_now: bool) -> Result<(), String> {
    let download = if download_now { "now" } else { "later" };
    let text = format!(
        "# The local model, chosen in the setup. Read by manwise-get-model.\n\
         url={url}\n\
         download={download}\n"
    );
    fs::write(path, text).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

/// Shows numbered options and returns the chosen number (starting at 1).
fn ask_choice(options: &[&str]) -> Result<usize, String> {
    for (number, option) in options.iter().enumerate() {
        println!("  {}) {option}", number + 1);
    }
    loop {
        let answer = ask_text("Your choice: ")?;
        match answer.parse::<usize>() {
            Ok(number) if number >= 1 && number <= options.len() => return Ok(number),
            _ => println!("Please type a number from 1 to {}.", options.len()),
        }
    }
}

/// Asks a yes/no question; an empty answer gives `default`.
fn ask_yes_no(question: &str, default: bool) -> Result<bool, String> {
    loop {
        let answer = ask_text(question)?.to_lowercase();
        match answer.as_str() {
            "" => return Ok(default),
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => println!("Please answer y or n."),
        }
    }
}

/// Asks a question and returns the trimmed answer. Fails if input ends.
fn ask_text(question: &str) -> Result<String, String> {
    print!("{question}");
    io::stdout().flush().map_err(|err| err.to_string())?;
    let mut answer = String::new();
    let read = io::stdin()
        .lock()
        .read_line(&mut answer)
        .map_err(|err| err.to_string())?;
    if read == 0 {
        return Err("setup stopped (no input)".to_string());
    }
    Ok(answer.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_model_names_become_hugging_face_links() {
        assert_eq!(
            model_url(DEFAULT_MODEL).unwrap(),
            "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-UD-Q4_K_XL.gguf"
        );
    }

    #[test]
    fn full_links_are_kept() {
        let url = "https://example.com/models/small.gguf";

        assert_eq!(model_url(url).unwrap(), url);
    }

    #[test]
    fn bad_model_names_are_refused() {
        assert!(model_url("a/b").is_err());
        assert!(model_url("a/b/c.bin").is_err());
        assert!(model_url("a/b/c.gguf; rm -rf /").is_err());
        assert!(model_url("a/b/$(reboot).gguf").is_err());
        assert!(model_url("").is_err());
    }

    #[test]
    fn model_conf_has_url_and_download_choice() {
        let path =
            std::env::temp_dir().join(format!("manwise-test-modelconf-{}", std::process::id()));

        write_model_conf(&path, "https://x/y.gguf", false).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("url=https://x/y.gguf\n"));
        assert!(text.contains("download=later\n"));
        fs::remove_file(&path).unwrap();
    }
}
