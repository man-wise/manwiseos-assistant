//! The LLM providers built into the assistant.
//!
//! Their API addresses are fixed here, so users never type a URL.
//! Users only enter their own API key; it is never stored in the config.

use serde::{Deserialize, Serialize};

/// A built-in LLM provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Local model through the llama.cpp server on this machine.
    Local,
    Claude,
    OpenAi,
    Gemini,
}

/// The kind of API a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKind {
    /// OpenAI-compatible chat API (also used by llama.cpp and Gemini).
    OpenAi,
    /// Anthropic's Claude API.
    Anthropic,
}

impl Provider {
    /// Every built-in provider.
    pub const ALL: [Provider; 4] = [
        Provider::Local,
        Provider::Claude,
        Provider::OpenAi,
        Provider::Gemini,
    ];

    /// The name used in the config file and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Local => "local",
            Provider::Claude => "claude",
            Provider::OpenAi => "openai",
            Provider::Gemini => "gemini",
        }
    }

    /// Finds a provider by its name, e.g. "claude".
    pub fn from_name(name: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Base address of the provider's API.
    pub fn base_url(self) -> &'static str {
        match self {
            Provider::Local => "http://127.0.0.1:8080/v1",
            Provider::Claude => "https://api.anthropic.com",
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
        }
    }

    /// Which API the provider speaks.
    pub fn api_kind(self) -> ApiKind {
        match self {
            Provider::Claude => ApiKind::Anthropic,
            Provider::Local | Provider::OpenAi | Provider::Gemini => ApiKind::OpenAi,
        }
    }

    /// Model used when the config does not choose one.
    pub fn default_model(self) -> &'static str {
        match self {
            // The llama.cpp server runs one model and ignores this name.
            Provider::Local => "local",
            Provider::Claude => "claude-sonnet-5-5",
            Provider::OpenAi => "gpt-5",
            Provider::Gemini => "gemini-2.5-flash",
        }
    }

    /// Cloud providers need an API key; the local model does not.
    pub fn needs_api_key(self) -> bool {
        self != Provider::Local
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for provider in Provider::ALL {
            assert_eq!(Provider::from_name(provider.name()), Some(provider));
        }
    }

    #[test]
    fn unknown_name_is_none() {
        assert_eq!(Provider::from_name("nope"), None);
    }

    #[test]
    fn only_local_works_without_key() {
        assert!(!Provider::Local.needs_api_key());
        assert!(Provider::Claude.needs_api_key());
    }
}
