//! Loads the assistant settings from a TOML file.
//!
//! The config only chooses providers and models. API addresses are built in
//! (see `provider`), and API keys are never stored here.

mod provider;
mod secrets;

pub use provider::{ApiKind, Place, Provider};
pub use secrets::{SECRETS_FILE_NAME, Secrets, SecretsError};

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// All assistant settings.
///
/// Unknown keys are rejected, so typos (or an API key pasted by mistake)
/// are reported instead of silently ignored.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub llm: LlmConfig,
    #[serde(default)]
    pub tools: ToolsConfig,
    #[serde(default)]
    pub memory: MemoryConfig,
    #[serde(default)]
    pub tts: TtsConfig,
    #[serde(default)]
    pub asr: AsrConfig,
}

/// Settings for listening (speech-to-text with whisper.cpp).
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AsrConfig {
    /// Listen to the user's voice. Off unless the config turns it on.
    #[serde(default)]
    pub enabled: bool,
    /// The whisper.cpp program: a name found in PATH, or a full path.
    /// Default: "whisper-cli".
    pub whisper: Option<PathBuf>,
    /// The Whisper model. A relative path is relative to the config file's
    /// folder. Default: /usr/share/manwise/models/ggml-base.en.bin
    pub model: Option<PathBuf>,
    /// The recording program (arecord options are used): a name found in
    /// PATH, or a full path. Default: "arecord".
    pub recorder: Option<PathBuf>,
    /// The word that wakes the assistant in hands-free mode. Default: "manwise".
    pub wake_word: Option<String>,
}

/// The Whisper model used when the config does not say.
pub const DEFAULT_WHISPER_MODEL: &str = "/usr/share/manwise/models/ggml-base.en.bin";

/// Settings for speaking the answers (text-to-speech with Piper).
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TtsConfig {
    /// Speak the answers out loud. Off unless the config turns it on.
    #[serde(default)]
    pub enabled: bool,
    /// The Piper program: a name found in PATH, or a full path. Default: "piper".
    pub piper: Option<PathBuf>,
    /// The voice model (.onnx). A relative path is relative to the config
    /// file's folder. Default: /usr/share/manwise/voices/en_US-lessac-medium.onnx
    pub voice: Option<PathBuf>,
    /// The program that plays a WAV stream (called with -q): a name found in
    /// PATH, or a full path. Default: "aplay".
    pub player: Option<PathBuf>,
}

/// The voice used when the config does not say.
pub const DEFAULT_VOICE: &str = "/usr/share/manwise/voices/en_US-lessac-medium.onnx";

/// Settings for the long-term memory.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryConfig {
    /// Folder holding MEMORY.md and notes. A relative path is relative to the
    /// config file's folder. Default: /var/lib/manwise/memory
    pub dir: Option<PathBuf>,
}

/// Where memories are kept when the config does not say.
pub const DEFAULT_MEMORY_DIR: &str = "/var/lib/manwise/memory";

/// Settings for the OS tools.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsConfig {
    /// Where every tool call is logged. A relative path is relative to the
    /// config file's folder. Default: /var/log/manwise/audit.log
    pub audit_log: Option<PathBuf>,
}

/// Where the audit log goes when the config does not say.
pub const DEFAULT_AUDIT_LOG: &str = "/var/log/manwise/audit.log";

impl Config {
    /// The audit log path, with a relative path resolved against `config_dir`.
    pub fn audit_log_path(&self, config_dir: &Path) -> PathBuf {
        resolve(&self.tools.audit_log, config_dir, DEFAULT_AUDIT_LOG)
    }

    /// The memory folder, with a relative path resolved against `config_dir`.
    pub fn memory_dir(&self, config_dir: &Path) -> PathBuf {
        resolve(&self.memory.dir, config_dir, DEFAULT_MEMORY_DIR)
    }

    /// The voice model, with a relative path resolved against `config_dir`.
    pub fn tts_voice(&self, config_dir: &Path) -> PathBuf {
        resolve(&self.tts.voice, config_dir, DEFAULT_VOICE)
    }

    /// The Piper program (a name found in PATH, or a full path).
    pub fn tts_piper(&self) -> PathBuf {
        self.tts
            .piper
            .clone()
            .unwrap_or_else(|| PathBuf::from("piper"))
    }

    /// The Whisper model, with a relative path resolved against `config_dir`.
    pub fn asr_model(&self, config_dir: &Path) -> PathBuf {
        resolve(&self.asr.model, config_dir, DEFAULT_WHISPER_MODEL)
    }

    /// The whisper.cpp program (a name found in PATH, or a full path).
    pub fn asr_whisper(&self) -> PathBuf {
        self.asr
            .whisper
            .clone()
            .unwrap_or_else(|| PathBuf::from("whisper-cli"))
    }

    /// The wake word for hands-free mode.
    pub fn asr_wake_word(&self) -> String {
        self.asr
            .wake_word
            .clone()
            .unwrap_or_else(|| "manwise".to_string())
    }

    /// The recording program (a name found in PATH, or a full path).
    pub fn asr_recorder(&self) -> PathBuf {
        self.asr
            .recorder
            .clone()
            .unwrap_or_else(|| PathBuf::from("arecord"))
    }

    /// The audio player program (a name found in PATH, or a full path).
    pub fn tts_player(&self) -> PathBuf {
        self.tts
            .player
            .clone()
            .unwrap_or_else(|| PathBuf::from("aplay"))
    }
}

/// A configured path (relative ones are relative to `config_dir`), or the default.
fn resolve(path: &Option<PathBuf>, config_dir: &Path, default: &str) -> PathBuf {
    match path {
        Some(path) if path.is_relative() => config_dir.join(path),
        Some(path) => path.clone(),
        None => PathBuf::from(default),
    }
}

/// Language model settings.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LlmConfig {
    /// Provider used when a task does not ask for another one.
    pub default: Provider,
    /// Optional model choice per provider. Built-in defaults are used otherwise.
    #[serde(default)]
    pub models: HashMap<Provider, String>,
    /// Address of the `custom` provider, e.g. "http://192.168.1.5:8000/v1".
    pub custom_url: Option<String>,
}

impl LlmConfig {
    /// The API address for `provider`: built in, or `custom_url` for `custom`.
    pub fn base_url(&self, provider: Provider) -> Result<String, String> {
        if let Some(url) = provider.base_url() {
            return Ok(url.to_string());
        }
        let url = self.custom_url.as_deref().unwrap_or("").trim();
        check_custom_url(url)?;
        Ok(url.trim_end_matches('/').to_string())
    }

    /// The model to use for `provider`.
    pub fn model(&self, provider: Provider) -> &str {
        match self.models.get(&provider) {
            Some(model) => model,
            None => provider.default_model(),
        }
    }
}

/// Checks the address of a custom endpoint: http or https, with a host.
pub fn check_custom_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err("the custom endpoint has no address ([llm] custom_url)".to_string());
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    // Only plain address characters: no spaces, and no "?" or "#", which
    // would break the paths added after it (e.g. "/chat/completions").
    let plain = url
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._~/:[]%".contains(c));
    match rest {
        Some(rest) if plain && !rest.is_empty() && !rest.starts_with('/') => Ok(()),
        _ => Err("the custom endpoint must be an http:// or https:// address".to_string()),
    }
}

/// Things that can go wrong while loading the config.
#[derive(Debug)]
pub enum ConfigError {
    Read(String, std::io::Error),
    Parse(toml::de::Error),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ConfigError::Read(path, err) => write!(f, "cannot read {path}: {err}"),
            ConfigError::Parse(err) => write!(f, "invalid config: {err}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Reads the config file at `path`.
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = fs::read_to_string(path)
        .map_err(|err| ConfigError::Read(path.display().to_string(), err))?;
    parse(&text)
}

/// Writes the config to `path`, replacing the old file safely (a temporary
/// file is written first, then renamed). Comments in the old file are lost.
pub fn save(config: &Config, path: &Path) -> Result<(), String> {
    let text = toml::to_string(config).map_err(|err| format!("cannot write the config: {err}"))?;
    let text = format!(
        "# manwiseOS assistant settings (written by the setup).\n\
         # API keys are not stored here.\n\n{text}"
    );
    let temp = path.with_extension("toml.tmp");
    fs::write(&temp, text).map_err(|err| format!("cannot write {}: {err}", temp.display()))?;
    fs::rename(&temp, path).map_err(|err| format!("cannot replace {}: {err}", path.display()))
}

/// Parses config text.
pub fn parse(text: &str) -> Result<Config, ConfigError> {
    toml::from_str(text).map_err(ConfigError::Parse)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
        [llm]
        default = "claude"

        [llm.models]
        claude = "claude-opus-5-5"
    "#;

    #[test]
    fn parses_valid_config() {
        let config = parse(VALID).unwrap();

        assert_eq!(config.llm.default, Provider::Claude);
        assert_eq!(config.llm.model(Provider::Claude), "claude-opus-5-5");
    }

    #[test]
    fn uses_default_model_when_not_set() {
        let config = parse(VALID).unwrap();

        assert_eq!(config.llm.model(Provider::Gemini), "gemini-2.5-flash");
    }

    #[test]
    fn models_section_is_optional() {
        let config = parse("[llm]\ndefault = \"local\"").unwrap();

        assert_eq!(config.llm.default, Provider::Local);
    }

    #[test]
    fn rejects_unknown_provider() {
        let text = VALID.replace(r#"default = "claude""#, r#"default = "missing""#);

        assert!(matches!(parse(&text), Err(ConfigError::Parse(_))));
    }

    #[test]
    fn config_names_match_provider_names() {
        // The names serde accepts must be the same as Provider::name().
        for provider in Provider::ALL {
            let text = format!("[llm]\ndefault = \"{}\"", provider.name());

            assert_eq!(parse(&text).unwrap().llm.default, provider);
        }
    }

    #[test]
    fn rejects_unknown_provider_in_models() {
        let text = VALID.replace(r#"claude = "claude-opus-5-5""#, r#"claud = "x""#);

        assert!(matches!(parse(&text), Err(ConfigError::Parse(_))));
    }

    #[test]
    fn audit_log_path_defaults_and_resolves() {
        let config = parse(VALID).unwrap();
        assert_eq!(
            config.audit_log_path(Path::new("/etc/manwise")),
            PathBuf::from(DEFAULT_AUDIT_LOG)
        );

        let text = format!("{VALID}\n[tools]\naudit_log = \"audit.log\"");
        let config = parse(&text).unwrap();
        assert_eq!(
            config.audit_log_path(Path::new("/etc/manwise")),
            PathBuf::from("/etc/manwise/audit.log")
        );
    }

    #[test]
    fn memory_dir_defaults_and_resolves() {
        let config = parse(VALID).unwrap();
        assert_eq!(
            config.memory_dir(Path::new("/etc/manwise")),
            PathBuf::from(DEFAULT_MEMORY_DIR)
        );

        let text = format!("{VALID}\n[memory]\ndir = \"memory\"");
        let config = parse(&text).unwrap();
        assert_eq!(
            config.memory_dir(Path::new("/etc/manwise")),
            PathBuf::from("/etc/manwise/memory")
        );
    }

    #[test]
    fn tts_is_off_by_default_with_sensible_defaults() {
        let config = parse(VALID).unwrap();

        assert!(!config.tts.enabled);
        assert_eq!(config.tts_piper(), PathBuf::from("piper"));
        assert_eq!(config.tts_player(), PathBuf::from("aplay"));
        assert_eq!(
            config.tts_voice(Path::new("/etc/manwise")),
            PathBuf::from(DEFAULT_VOICE)
        );
    }

    #[test]
    fn tts_settings_are_read() {
        let text = format!("{VALID}\n[tts]\nenabled = true\nvoice = \"voices/a.onnx\"");
        let config = parse(&text).unwrap();

        assert!(config.tts.enabled);
        assert_eq!(
            config.tts_voice(Path::new("/etc/manwise")),
            PathBuf::from("/etc/manwise/voices/a.onnx")
        );
    }

    #[test]
    fn asr_is_off_by_default_with_sensible_defaults() {
        let config = parse(VALID).unwrap();

        assert!(!config.asr.enabled);
        assert_eq!(config.asr_whisper(), PathBuf::from("whisper-cli"));
        assert_eq!(config.asr_recorder(), PathBuf::from("arecord"));
        assert_eq!(config.asr_wake_word(), "manwise");
        assert_eq!(
            config.asr_model(Path::new("/etc/manwise")),
            PathBuf::from(DEFAULT_WHISPER_MODEL)
        );
    }

    #[test]
    fn save_and_load_keep_the_settings() {
        let text = format!("{VALID}\n[tts]\nenabled = true\nvoice = \"v.onnx\"");
        let config = parse(&text).unwrap();
        let path =
            std::env::temp_dir().join(format!("manwise-test-save-{}.toml", std::process::id()));

        save(&config, &path).unwrap();
        let loaded = load(&path).unwrap();

        assert_eq!(loaded.llm.default, config.llm.default);
        assert_eq!(loaded.llm.model(Provider::Claude), "claude-opus-5-5");
        assert!(loaded.tts.enabled);
        assert_eq!(loaded.tts.voice, Some(PathBuf::from("v.onnx")));
        assert_eq!(loaded.asr.wake_word, None);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn config_names_match_for_every_provider() {
        for provider in Provider::ALL {
            let text = format!("[llm]\ndefault = \"{}\"", provider.name());

            assert_eq!(parse(&text).unwrap().llm.default, provider);
        }
    }

    #[test]
    fn custom_provider_uses_custom_url() {
        let text = "[llm]\ndefault = \"custom\"\ncustom_url = \"http://10.0.0.5:8000/v1/\"";
        let config = parse(text).unwrap();

        assert_eq!(
            config.llm.base_url(Provider::Custom).unwrap(),
            "http://10.0.0.5:8000/v1"
        );
        assert_eq!(
            config.llm.base_url(Provider::Groq).unwrap(),
            "https://api.groq.com/openai/v1"
        );
    }

    #[test]
    fn custom_url_must_be_http_with_a_host() {
        assert!(check_custom_url("https://gw.example.com/v1").is_ok());
        assert!(check_custom_url("").is_err());
        assert!(check_custom_url("ftp://x").is_err());
        assert!(check_custom_url("http://").is_err());
        assert!(check_custom_url("http://a b").is_err());
        assert!(check_custom_url("http://h/v1#x").is_err());
        assert!(check_custom_url("http://h/v1?x=1").is_err());
        assert!(check_custom_url("http://[::1]:8000/v1").is_ok());
    }

    #[test]
    fn rejects_unknown_keys() {
        // An API key pasted into the file by mistake must not be accepted.
        let text = VALID.replace(
            r#"default = "claude""#,
            "default = \"claude\"\napi_key = \"secret\"",
        );

        assert!(matches!(parse(&text), Err(ConfigError::Parse(_))));
    }

    #[test]
    fn example_config_is_valid() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assistant.example.toml");

        assert!(load(Path::new(path)).is_ok());
    }

    #[test]
    fn reports_missing_file() {
        let result = load(Path::new("/no/such/file.toml"));

        assert!(matches!(result, Err(ConfigError::Read(_, _))));
    }
}
