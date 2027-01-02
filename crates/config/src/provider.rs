//! The LLM providers the assistant knows.
//!
//! The API addresses of the built-in providers are fixed here, so users only
//! enter their own API key. `Custom` is for any other OpenAI-compatible server:
//! its address comes from the config (`[llm] custom_url`).
//! API keys are never stored in the config.

use serde::{Deserialize, Serialize};

/// An LLM provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// The llama.cpp server built into manwiseOS.
    Local,
    Claude,
    OpenAi,
    Gemini,
    OpenRouter,
    Xai,
    DeepSeek,
    Mistral,
    Groq,
    Together,
    Fireworks,
    Moonshot,
    /// Ollama running on this machine.
    Ollama,
    /// LM Studio running on this machine.
    LmStudio,
    /// Any other OpenAI-compatible server (vLLM, LiteLLM, a company gateway, ...).
    Custom,
}

/// Where a provider runs; the setup groups them this way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Cloud,
    /// On this computer.
    Local,
    /// An address the user types.
    Custom,
}

/// The kind of API a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKind {
    /// OpenAI-compatible chat API (most providers, llama.cpp, Ollama, ...).
    OpenAi,
    /// Anthropic's Claude API.
    Anthropic,
}

impl Provider {
    /// Every provider, in the order the setup shows them.
    pub const ALL: [Provider; 15] = [
        Provider::Claude,
        Provider::OpenAi,
        Provider::Gemini,
        Provider::OpenRouter,
        Provider::Xai,
        Provider::DeepSeek,
        Provider::Mistral,
        Provider::Groq,
        Provider::Together,
        Provider::Fireworks,
        Provider::Moonshot,
        Provider::Local,
        Provider::Ollama,
        Provider::LmStudio,
        Provider::Custom,
    ];

    /// The name used in the config file and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Local => "local",
            Provider::Claude => "claude",
            Provider::OpenAi => "openai",
            Provider::Gemini => "gemini",
            Provider::OpenRouter => "openrouter",
            Provider::Xai => "xai",
            Provider::DeepSeek => "deepseek",
            Provider::Mistral => "mistral",
            Provider::Groq => "groq",
            Provider::Together => "together",
            Provider::Fireworks => "fireworks",
            Provider::Moonshot => "moonshot",
            Provider::Ollama => "ollama",
            Provider::LmStudio => "lmstudio",
            Provider::Custom => "custom",
        }
    }

    /// The name shown to people, e.g. on the setup screen.
    pub fn label(self) -> &'static str {
        match self {
            Provider::Local => "Built-in local model (llama.cpp)",
            Provider::Claude => "Anthropic (Claude)",
            Provider::OpenAi => "OpenAI",
            Provider::Gemini => "Google Gemini",
            Provider::OpenRouter => "OpenRouter (many models, one key)",
            Provider::Xai => "xAI (Grok)",
            Provider::DeepSeek => "DeepSeek",
            Provider::Mistral => "Mistral",
            Provider::Groq => "Groq",
            Provider::Together => "Together AI",
            Provider::Fireworks => "Fireworks AI",
            Provider::Moonshot => "Moonshot (Kimi)",
            Provider::Ollama => "Ollama (on this computer)",
            Provider::LmStudio => "LM Studio (on this computer)",
            Provider::Custom => "Custom endpoint (any OpenAI-compatible server)",
        }
    }

    /// Finds a provider by its name, e.g. "claude".
    pub fn from_name(name: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Where the provider runs.
    pub fn place(self) -> Place {
        match self {
            Provider::Local | Provider::Ollama | Provider::LmStudio => Place::Local,
            Provider::Custom => Place::Custom,
            _ => Place::Cloud,
        }
    }

    /// Base address of the provider's API. `None` for `Custom`: its address
    /// is in the config (`LlmConfig::base_url` handles both).
    pub fn base_url(self) -> Option<&'static str> {
        let url = match self {
            Provider::Local => "http://127.0.0.1:8080/v1",
            Provider::Claude => "https://api.anthropic.com",
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Provider::OpenRouter => "https://openrouter.ai/api/v1",
            Provider::Xai => "https://api.x.ai/v1",
            Provider::DeepSeek => "https://api.deepseek.com/v1",
            Provider::Mistral => "https://api.mistral.ai/v1",
            Provider::Groq => "https://api.groq.com/openai/v1",
            Provider::Together => "https://api.together.xyz/v1",
            Provider::Fireworks => "https://api.fireworks.ai/inference/v1",
            Provider::Moonshot => "https://api.moonshot.ai/v1",
            Provider::Ollama => "http://127.0.0.1:11434/v1",
            Provider::LmStudio => "http://127.0.0.1:1234/v1",
            Provider::Custom => return None,
        };
        Some(url)
    }

    /// Which API the provider speaks.
    pub fn api_kind(self) -> ApiKind {
        match self {
            Provider::Claude => ApiKind::Anthropic,
            _ => ApiKind::OpenAi,
        }
    }

    /// Model used when the config does not choose one. Model names change
    /// often; the setup lets the user pick another one.
    pub fn default_model(self) -> &'static str {
        match self {
            // Servers that run one model ignore this name.
            Provider::Local | Provider::LmStudio | Provider::Custom => "default",
            Provider::Claude => "claude-sonnet-5-5",
            Provider::OpenAi => "gpt-5",
            Provider::Gemini => "gemini-2.5-flash",
            Provider::OpenRouter => "openrouter/auto",
            Provider::Xai => "grok-4",
            Provider::DeepSeek => "deepseek-chat",
            Provider::Mistral => "mistral-large-latest",
            Provider::Groq => "llama-3.3-70b-versatile",
            Provider::Together => "meta-llama/Llama-3.3-70B-Instruct-Turbo",
            Provider::Fireworks => "accounts/fireworks/models/llama-v3p3-70b-instruct",
            Provider::Moonshot => "kimi-k2-0711-preview",
            Provider::Ollama => "llama3.2",
        }
    }

    /// Cloud providers need an API key. Local servers do not; a custom
    /// server may, so its key is optional.
    pub fn needs_api_key(self) -> bool {
        self.place() == Place::Cloud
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
    fn only_cloud_providers_need_a_key() {
        assert!(Provider::Claude.needs_api_key());
        assert!(Provider::OpenRouter.needs_api_key());
        assert!(!Provider::Local.needs_api_key());
        assert!(!Provider::Ollama.needs_api_key());
        assert!(!Provider::Custom.needs_api_key());
    }

    #[test]
    fn every_provider_but_custom_has_an_address() {
        for provider in Provider::ALL {
            assert_eq!(provider.base_url().is_none(), provider == Provider::Custom);
        }
    }

    #[test]
    fn built_in_cloud_addresses_use_https() {
        for provider in Provider::ALL {
            if provider.place() == Place::Cloud {
                assert!(provider.base_url().unwrap().starts_with("https://"));
            }
        }
    }
}
