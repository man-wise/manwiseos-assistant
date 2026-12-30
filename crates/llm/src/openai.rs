//! The OpenAI-compatible chat API, used by llama.cpp, OpenAI and Gemini.

use crate::{LlmError, Message};
use serde_json::{Value, json};

/// Builds the JSON body for `POST /chat/completions`.
pub fn request_body(model: &str, messages: &[Message]) -> Value {
    json!({
        "model": model,
        "messages": messages,
    })
}

/// Takes the reply text out of a chat completion.
pub fn reply_text(reply: &Value) -> Result<String, LlmError> {
    match reply["choices"][0]["message"]["content"].as_str() {
        Some(text) => Ok(text.trim().to_string()),
        None => Err(LlmError::BadReply("no message in choices".to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_request_with_all_messages() {
        let messages = [Message::system("Be brief."), Message::user("Hi")];

        let body = request_body("gpt-5", &messages);

        assert_eq!(body["model"], "gpt-5");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "Hi");
    }

    #[test]
    fn reads_reply_text() {
        let reply = json!({
            "choices": [{"message": {"role": "assistant", "content": " Hello! "}}]
        });

        assert_eq!(reply_text(&reply).unwrap(), "Hello!");
    }

    #[test]
    fn rejects_reply_without_choices() {
        assert!(matches!(reply_text(&json!({})), Err(LlmError::BadReply(_))));
    }
}
