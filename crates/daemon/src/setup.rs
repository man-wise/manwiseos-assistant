//! Saves the answers of the setup screen: how the assistant thinks, a local
//! model or a cloud AI with an API key.
//!
//! The screen itself is a separate program (the manwiseos-ui repository).
//! It runs `manwise-assistant setup-apply` and writes the answers as one JSON
//! object to its stdin (so the API key never appears on a command line):
//!
//! ```text
//! {"kind": "local", "model": "owner/repo/file.gguf", "download_now": true}
//! {"kind": "cloud", "provider": "claude", "model": "", "key": "sk-..."}
//! ```
//!
//! This file saves them to:
//! - the config file (`[llm] default` and the model),
//! - `secrets.toml` (the API key),
//! - `model.conf` next to the config (which local model to download, and
//!   whether to download it now). The download itself is done by the
//!   `manwise-get-model` service of manwiseOS.

use manwise_config::{Config, Provider};
use serde::Deserialize;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::Command;

/// Largest answer read from stdin; a setup answer is always small.
const MAX_INPUT_BYTES: u64 = 64 * 1024;

/// What the user chose on the setup screen.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum SetupChoice {
    /// A local model (a Hugging Face link or owner/repo/file.gguf).
    Local { model: String, download_now: bool },
    /// A cloud AI: provider, model (empty = built-in default) and API key.
    Cloud {
        provider: Provider,
        model: String,
        key: String,
    },
}

/// The file with the local model choice, next to the config file.
pub const MODEL_CONF_NAME: &str = "model.conf";

/// Reads the answers from stdin and saves them. `store_key` saves an API key.
/// On a problem (e.g. a bad model name) it returns a message for the screen.
pub fn apply_from_stdin(
    config: &mut Config,
    config_path: &Path,
    store_key: &dyn Fn(Provider, &str) -> Result<(), String>,
) -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin()
        .take(MAX_INPUT_BYTES)
        .read_to_string(&mut input)
        .map_err(|err| format!("cannot read the answers: {err}"))?;
    let choice = parse_choice(&input)?;
    apply(choice, config, config_path, store_key)
}

/// Reads the JSON answer. The error never repeats the input (it may hold a key).
fn parse_choice(input: &str) -> Result<SetupChoice, String> {
    serde_json::from_str(input).map_err(|_| "the setup answers are not valid".to_string())
}

/// Saves the wizard's answers.
fn apply(
    choice: SetupChoice,
    config: &mut Config,
    config_path: &Path,
    store_key: &dyn Fn(Provider, &str) -> Result<(), String>,
) -> Result<(), String> {
    let model_conf = config_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(MODEL_CONF_NAME);

    match choice {
        SetupChoice::Local {
            model,
            download_now,
        } => {
            let url = model_url(&model)?;
            write_model_conf(&model_conf, &url, download_now)?;
            config.llm.default = Provider::Local;
            manwise_config::save(config, config_path)?;
            if download_now {
                // Ignore errors: outside manwiseOS the service does not exist.
                let _ = Command::new("systemctl")
                    .args(["restart", "--no-block", "manwise-get-model.service"])
                    .status();
            }
        }
        SetupChoice::Cloud {
            provider,
            model,
            key,
        } => {
            if provider == Provider::Local {
                return Err("choose claude, openai or gemini for a cloud AI".to_string());
            }
            if key.trim().is_empty() {
                return Err("please enter your API key".to_string());
            }
            store_key(provider, key.trim())?;
            if model.is_empty() {
                config.llm.models.remove(&provider);
            } else {
                config.llm.models.insert(provider, model);
            }
            config.llm.default = provider;
            manwise_config::save(config, config_path)?;
            // A local model chosen before must not keep downloading.
            let _ = fs::remove_file(&model_conf);
        }
    }
    println!("Setup saved.");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_model_names_become_hugging_face_links() {
        assert_eq!(
            model_url("unsloth/Qwen3.5-4B-GGUF/Qwen3.5-4B-UD-Q4_K_XL.gguf").unwrap(),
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

    /// A config file in a fresh temp folder.
    fn temp_config(name: &str) -> (std::path::PathBuf, Config) {
        let dir =
            std::env::temp_dir().join(format!("manwise-test-apply-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let config = manwise_config::parse("[llm]\ndefault = \"local\"").unwrap();
        (dir, config)
    }

    #[test]
    fn local_choice_writes_model_conf() {
        let (dir, mut config) = temp_config("local");
        let choice = SetupChoice::Local {
            model: "https://x/y.gguf".to_string(),
            download_now: false,
        };

        apply(choice, &mut config, &dir.join("assistant.toml"), &|_, _| {
            panic!("no key for a local model")
        })
        .unwrap();

        let conf = fs::read_to_string(dir.join(MODEL_CONF_NAME)).unwrap();
        assert!(conf.contains("url=https://x/y.gguf"));
        assert_eq!(
            manwise_config::load(&dir.join("assistant.toml"))
                .unwrap()
                .llm
                .default,
            Provider::Local
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cloud_choice_saves_key_and_removes_model_conf() {
        let (dir, mut config) = temp_config("cloud");
        fs::write(
            dir.join(MODEL_CONF_NAME),
            "url=https://x/y.gguf\ndownload=now\n",
        )
        .unwrap();
        let saved = std::cell::RefCell::new(String::new());
        let choice = SetupChoice::Cloud {
            provider: Provider::Claude,
            model: "claude-opus-5-5".to_string(),
            key: "sk-1".to_string(),
        };

        apply(
            choice,
            &mut config,
            &dir.join("assistant.toml"),
            &|provider, key| {
                *saved.borrow_mut() = format!("{}:{key}", provider.name());
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(saved.borrow().as_str(), "claude:sk-1");
        assert!(!dir.join(MODEL_CONF_NAME).exists());
        let loaded = manwise_config::load(&dir.join("assistant.toml")).unwrap();
        assert_eq!(loaded.llm.default, Provider::Claude);
        assert_eq!(loaded.llm.model(Provider::Claude), "claude-opus-5-5");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_both_kinds_of_answers() {
        let local = parse_choice(r#"{"kind":"local","model":"a/b/c.gguf","download_now":true}"#);
        let cloud = parse_choice(r#"{"kind":"cloud","provider":"openai","model":"","key":"sk-1"}"#);

        assert_eq!(
            local.unwrap(),
            SetupChoice::Local {
                model: "a/b/c.gguf".to_string(),
                download_now: true
            }
        );
        assert!(matches!(
            cloud.unwrap(),
            SetupChoice::Cloud {
                provider: Provider::OpenAi,
                ..
            }
        ));
    }

    #[test]
    fn bad_answers_never_repeat_the_key() {
        let err =
            parse_choice(r#"{"kind":"cloud","provider":"nope","model":"","key":"sk-secret"}"#)
                .unwrap_err();

        assert!(!err.contains("sk-secret"));
    }

    #[test]
    fn empty_key_and_bad_model_are_refused() {
        let (dir, mut config) = temp_config("refuse");
        let path = dir.join("assistant.toml");
        let no_key = SetupChoice::Cloud {
            provider: Provider::Claude,
            model: String::new(),
            key: " ".to_string(),
        };
        let bad_model = SetupChoice::Local {
            model: "a/b/c.bin".to_string(),
            download_now: true,
        };

        assert!(apply(no_key, &mut config, &path, &|_, _| Ok(())).is_err());
        assert!(apply(bad_model, &mut config, &path, &|_, _| Ok(())).is_err());
        assert!(!dir.join(MODEL_CONF_NAME).exists());
        fs::remove_dir_all(&dir).unwrap();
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
