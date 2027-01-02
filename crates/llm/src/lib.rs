//! Talks to language models: the local llama.cpp server or a cloud provider.
//!
//! The HTTP calls are blocking on purpose: it keeps the code simple, and the
//! assistant only waits for one reply at a time.

mod anthropic;
mod conversation;
mod message;
mod openai;

pub use conversation::Conversation;
pub use message::{Message, Reply, Role, ToolCall, ToolSpec};

use manwise_config::{ApiKind, Provider};
use serde_json::Value;
use std::fmt;
use std::time::Duration;

/// How long to wait for a reply before giving up.
/// Local models on a CPU can be slow, so this is generous.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// A connection to one provider and model.
pub struct LlmClient {
    http: ureq::Agent,
    provider: Provider,
    /// The provider's built-in address, or the custom endpoint's address.
    base_url: String,
    model: String,
    api_key: Option<String>,
}

impl LlmClient {
    /// Creates a client. Cloud providers need an API key.
    /// `base_url` is the provider's API address (see `LlmConfig::base_url`).
    pub fn new(
        provider: Provider,
        base_url: &str,
        model: &str,
        api_key: Option<&str>,
    ) -> Result<LlmClient, LlmError> {
        if provider.needs_api_key() && api_key.is_none() {
            return Err(LlmError::MissingApiKey(provider));
        }

        let http = ureq::Agent::config_builder()
            // Read error replies ourselves, so we can show the provider's message.
            .http_status_as_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build()
            .into();

        Ok(LlmClient {
            http,
            provider,
            base_url: base_url.to_string(),
            model: model.to_string(),
            api_key: api_key.map(|key| key.to_string()),
        })
    }

    pub fn provider(&self) -> Provider {
        self.provider
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// Sends the conversation and returns the model's reply.
    /// `tools` lists the tools the model may ask to run (can be empty).
    pub fn chat(&self, messages: &[Message], tools: &[ToolSpec]) -> Result<Reply, LlmError> {
        match self.provider.api_kind() {
            ApiKind::OpenAi => {
                let url = format!("{}/chat/completions", self.base_url);
                let body = openai::request_body(&self.model, messages, tools);
                let mut request = self.http.post(&url);
                if let Some(key) = &self.api_key {
                    request = request.header("Authorization", format!("Bearer {key}"));
                }
                let reply = send(request, &body)?;
                openai::parse_reply(&reply)
            }
            ApiKind::Anthropic => {
                let url = format!("{}/v1/messages", self.base_url);
                let body = anthropic::request_body(&self.model, messages, tools);
                let mut request = self
                    .http
                    .post(&url)
                    .header("anthropic-version", anthropic::API_VERSION);
                if let Some(key) = &self.api_key {
                    request = request.header("x-api-key", key);
                }
                let reply = send(request, &body)?;
                anthropic::parse_reply(&reply)
            }
        }
    }
}

/// Sends a JSON body and returns the JSON reply.
/// HTTP errors become `LlmError::Api` with the provider's message.
fn send(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &Value,
) -> Result<Value, LlmError> {
    let mut response = request
        .send_json(body)
        .map_err(|err| LlmError::Connection(err.to_string()))?;

    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|err| LlmError::Connection(err.to_string()))?;

    if !(200..300).contains(&status) {
        return Err(LlmError::Api {
            status,
            message: error_message(&text),
        });
    }

    serde_json::from_str(&text).map_err(|_| LlmError::BadReply("reply is not JSON".to_string()))
}

/// Picks the readable error message out of an error reply.
/// Most providers use `{"error": {"message": ...}}`; Gemini may wrap it in a list.
fn error_message(text: &str) -> String {
    let parsed: Value = serde_json::from_str(text).unwrap_or(Value::Null);

    if let Some(message) = parsed["error"]["message"].as_str() {
        return message.to_string();
    }
    if let Some(message) = parsed[0]["error"]["message"].as_str() {
        return message.to_string();
    }
    text.chars().take(200).collect()
}

/// Things that can go wrong while talking to a model.
#[derive(Debug)]
pub enum LlmError {
    /// A cloud provider was chosen, but the user has not entered a key for it.
    MissingApiKey(Provider),
    /// The provider could not be reached (no network, server not running, timeout).
    Connection(String),
    /// The provider answered with an error, e.g. a wrong key or an unknown model.
    Api { status: u16, message: String },
    /// The provider answered, but not in the expected shape.
    BadReply(String),
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            LlmError::MissingApiKey(provider) => write!(
                f,
                "no API key for {0}; enter one with: manwise-assistant set-key {0}",
                provider.name()
            ),
            LlmError::Connection(err) => write!(f, "cannot reach the model: {err}"),
            LlmError::Api { status, message } => write!(f, "model error ({status}): {message}"),
            LlmError::BadReply(what) => write!(f, "unexpected reply from the model: {what}"),
        }
    }
}

impl std::error::Error for LlmError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_provider_needs_key() {
        let result = LlmClient::new(Provider::Claude, "https://api.anthropic.com", "model", None);

        assert!(matches!(
            result,
            Err(LlmError::MissingApiKey(Provider::Claude))
        ));
    }

    #[test]
    fn local_provider_works_without_key() {
        assert!(LlmClient::new(Provider::Local, "http://127.0.0.1:8080/v1", "local", None).is_ok());
    }

    #[test]
    fn reads_error_message_from_json() {
        let text = r#"{"error": {"type": "auth", "message": "invalid x-api-key"}}"#;

        assert_eq!(error_message(text), "invalid x-api-key");
    }

    #[test]
    fn reads_error_message_from_list() {
        let text = r#"[{"error": {"code": 400, "message": "API key not valid"}}]"#;

        assert_eq!(error_message(text), "API key not valid");
    }

    #[test]
    fn keeps_short_plain_text_error() {
        assert_eq!(error_message("Bad Gateway"), "Bad Gateway");
    }

    /// Needs a llama.cpp server on 127.0.0.1:8080. Run with: cargo test -- --ignored
    #[test]
    #[ignore]
    fn live_local_chat() {
        let client =
            LlmClient::new(Provider::Local, "http://127.0.0.1:8080/v1", "local", None).unwrap();
        let messages = [
            Message::system("Answer with one word."),
            Message::user("What color is the sky on a clear day?"),
        ];

        let reply = client.chat(&messages, &[]).unwrap();

        println!("reply: {}", reply.text);
        assert!(!reply.text.is_empty());
    }

    /// Needs a llama.cpp server on 127.0.0.1:8080 with a tool-capable model.
    #[test]
    #[ignore]
    fn live_local_tool_call() {
        let client =
            LlmClient::new(Provider::Local, "http://127.0.0.1:8080/v1", "local", None).unwrap();
        let tools = [ToolSpec {
            name: "system_info".to_string(),
            description: "Get facts about this computer, like memory and uptime.".to_string(),
            parameters: serde_json::json!({"type": "object", "properties": {}}),
        }];
        let mut conversation = Conversation::new("Use tools when they help.");
        conversation.add_user("How much memory does this computer have?");

        let reply = conversation.send(&client, &tools).unwrap();
        println!("first reply: {reply:?}");
        assert_eq!(reply.tool_calls[0].name, "system_info");

        let output = "Memory: 18.0 GB available of 31.0 GB";
        conversation.add_tool_result(&reply.tool_calls[0].id, output);
        let reply = conversation.send(&client, &tools).unwrap();
        println!("final reply: {}", reply.text);
        assert!(reply.text.contains("31"));
    }
}
