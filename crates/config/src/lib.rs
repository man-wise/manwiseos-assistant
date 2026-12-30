//! Loads the assistant settings from a TOML file.

use serde::Deserialize;
use std::fmt;
use std::fs;
use std::path::Path;

/// All assistant settings.
///
/// Unknown keys are rejected, so typos (or an API key pasted by mistake)
/// are reported instead of silently ignored.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub llm: LlmConfig,
}

/// The language models the assistant can use.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlmConfig {
    /// Name of the provider used when a task does not ask for another one.
    pub default: String,
    pub providers: Vec<Provider>,
}

/// One language model provider, local or cloud.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    /// Name of the environment variable that holds the API key.
    /// The key itself is never written in the config file.
    pub api_key_env: Option<String>,
}

/// The kind of API a provider speaks.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    /// Any OpenAI-compatible API: llama.cpp server, Ollama, OpenAI, OpenRouter, ...
    OpenAi,
    /// Anthropic's Claude API.
    Anthropic,
}

impl LlmConfig {
    /// Finds a provider by its name.
    pub fn provider(&self, name: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| p.name == name)
    }
}

/// Things that can go wrong while loading the config.
#[derive(Debug)]
pub enum ConfigError {
    Read(String, std::io::Error),
    Parse(toml::de::Error),
    UnknownDefault(String),
    DuplicateProvider(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ConfigError::Read(path, err) => write!(f, "cannot read {path}: {err}"),
            ConfigError::Parse(err) => write!(f, "invalid config: {err}"),
            ConfigError::UnknownDefault(name) => {
                write!(f, "default provider '{name}' is not in the providers list")
            }
            ConfigError::DuplicateProvider(name) => {
                write!(f, "provider name '{name}' is used more than once")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Reads and checks the config file at `path`.
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = fs::read_to_string(path)
        .map_err(|err| ConfigError::Read(path.display().to_string(), err))?;
    parse(&text)
}

/// Parses and checks config text.
pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let config: Config = toml::from_str(text).map_err(ConfigError::Parse)?;

    // Every provider name must be unique, so `provider(name)` is never ambiguous.
    let mut seen: Vec<&str> = Vec::new();
    for provider in &config.llm.providers {
        let name = provider.name.as_str();
        if seen.contains(&name) {
            return Err(ConfigError::DuplicateProvider(name.to_string()));
        }
        seen.push(name);
    }

    if config.llm.provider(&config.llm.default).is_none() {
        return Err(ConfigError::UnknownDefault(config.llm.default));
    }

    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
        [llm]
        default = "local"

        [[llm.providers]]
        name = "local"
        kind = "openai"
        base_url = "http://127.0.0.1:8080/v1"
        model = "qwen"

        [[llm.providers]]
        name = "claude"
        kind = "anthropic"
        base_url = "https://api.anthropic.com"
        model = "claude-sonnet-5-5"
        api_key_env = "ANTHROPIC_API_KEY"
    "#;

    #[test]
    fn parses_valid_config() {
        let config = parse(VALID).unwrap();

        assert_eq!(config.llm.default, "local");
        assert_eq!(config.llm.providers.len(), 2);

        let claude = config.llm.provider("claude").unwrap();
        assert_eq!(claude.kind, ProviderKind::Anthropic);
        assert_eq!(claude.api_key_env.as_deref(), Some("ANTHROPIC_API_KEY"));
    }

    #[test]
    fn rejects_unknown_default_provider() {
        let text = VALID.replace(r#"default = "local""#, r#"default = "missing""#);

        let result = parse(&text);

        assert!(matches!(result, Err(ConfigError::UnknownDefault(name)) if name == "missing"));
    }

    #[test]
    fn rejects_unknown_provider_kind() {
        let text = VALID.replace(r#"kind = "openai""#, r#"kind = "something""#);

        assert!(matches!(parse(&text), Err(ConfigError::Parse(_))));
    }

    #[test]
    fn rejects_duplicate_provider_names() {
        let text = VALID.replace(r#"name = "claude""#, r#"name = "local""#);

        let result = parse(&text);

        assert!(matches!(result, Err(ConfigError::DuplicateProvider(name)) if name == "local"));
    }

    #[test]
    fn rejects_unknown_keys() {
        // An API key pasted into the file by mistake must not be accepted.
        let text = VALID.replace(
            r#"model = "qwen""#,
            "model = \"qwen\"\napi_key = \"secret\"",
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
