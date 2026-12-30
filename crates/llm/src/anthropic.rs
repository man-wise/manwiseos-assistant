//! Anthropic's Messages API (Claude).

use crate::{LlmError, Message, Role};
use serde_json::{Value, json};

/// Version header required by the Anthropic API.
pub const API_VERSION: &str = "2023-06-01";

/// Longest reply we ask for. Spoken answers should be short anyway.
const MAX_TOKENS: u32 = 1024;

/// Builds the JSON body for `POST /v1/messages`.
///
/// Anthropic takes the system instructions as a separate field,
/// not as a message in the list.
pub fn request_body(model: &str, messages: &[Message]) -> Value {
    let system: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == Role::System)
        .map(|m| m.content.as_str())
        .collect();
    let chat: Vec<&Message> = messages.iter().filter(|m| m.role != Role::System).collect();

    let mut body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "messages": chat,
    });
    if !system.is_empty() {
        body["system"] = json!(system.join("\n\n"));
    }
    body
}

/// Joins the text blocks of a reply.
pub fn reply_text(reply: &Value) -> Result<String, LlmError> {
    let Some(blocks) = reply["content"].as_array() else {
        return Err(LlmError::BadReply("no content in reply".to_string()));
    };

    let text: Vec<&str> = blocks
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect();

    let text = text.join("").trim().to_string();
    if text.is_empty() {
        return Err(LlmError::BadReply("no text in reply".to_string()));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_system_message_out_of_the_list() {
        let messages = [Message::system("Be brief."), Message::user("Hi")];

        let body = request_body("claude-sonnet-5-5", &messages);

        assert_eq!(body["system"], "Be brief.");
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["max_tokens"], MAX_TOKENS);
    }

    #[test]
    fn leaves_out_system_when_there_is_none() {
        let body = request_body("claude-sonnet-5-5", &[Message::user("Hi")]);

        assert!(body.get("system").is_none());
    }

    #[test]
    fn joins_text_blocks() {
        let reply = json!({
            "content": [
                {"type": "text", "text": "Hello"},
                {"type": "text", "text": " there"}
            ]
        });

        assert_eq!(reply_text(&reply).unwrap(), "Hello there");
    }

    #[test]
    fn rejects_reply_without_text() {
        let reply = json!({"content": [{"type": "tool_use", "id": "x"}]});

        assert!(matches!(reply_text(&reply), Err(LlmError::BadReply(_))));
    }

    #[test]
    fn rejects_reply_without_content() {
        assert!(matches!(reply_text(&json!({})), Err(LlmError::BadReply(_))));
    }
}
