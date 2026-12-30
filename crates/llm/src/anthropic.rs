//! Anthropic's Messages API (Claude).

use crate::message::tool_call_id_or_default;
use crate::{LlmError, Message, Reply, Role, ToolCall, ToolSpec};
use serde_json::{Value, json};

/// Version header required by the Anthropic API.
pub const API_VERSION: &str = "2023-06-01";

/// Longest reply we ask for. Spoken answers should be short anyway.
const MAX_TOKENS: u32 = 1024;

/// Builds the JSON body for `POST /v1/messages`.
///
/// Differences from OpenAI's format:
/// - the system instructions are a separate field, not a message;
/// - tool calls are `tool_use` blocks inside the assistant message;
/// - tool results are `tool_result` blocks inside a *user* message, and the
///   results of one round of tool calls must share a single user message.
pub fn request_body(model: &str, messages: &[Message], tools: &[ToolSpec]) -> Value {
    let system: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == Role::System)
        .map(|m| m.content.as_str())
        .collect();

    let mut chat: Vec<Value> = Vec::new();
    for message in messages {
        match message.role {
            Role::System => {}
            Role::User => chat.push(json!({"role": "user", "content": message.content})),
            Role::Assistant => chat.push(assistant_json(message)),
            Role::Tool => add_tool_result(&mut chat, message),
        }
    }

    let mut body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "messages": chat,
    });
    if !system.is_empty() {
        body["system"] = json!(system.join("\n\n"));
    }
    if !tools.is_empty() {
        let tools: Vec<Value> = tools.iter().map(tool_json).collect();
        body["tools"] = json!(tools);
    }
    body
}

/// An assistant message: its text (if any) followed by its tool calls.
fn assistant_json(message: &Message) -> Value {
    let mut blocks = Vec::new();
    if !message.content.is_empty() {
        blocks.push(json!({"type": "text", "text": message.content}));
    }
    for call in &message.tool_calls {
        blocks.push(json!({
            "type": "tool_use",
            "id": call.id,
            "name": call.name,
            "input": call.arguments,
        }));
    }
    json!({"role": "assistant", "content": blocks})
}

/// Adds a tool result to the last user message if that message already holds
/// tool results, otherwise starts a new user message.
fn add_tool_result(chat: &mut Vec<Value>, message: &Message) {
    let block = json!({
        "type": "tool_result",
        "tool_use_id": message.tool_call_id,
        "content": message.content,
    });

    let last_holds_results = match chat.last() {
        Some(last) => last["role"] == "user" && last["content"][0]["type"] == "tool_result",
        None => false,
    };

    if last_holds_results {
        let last = chat.len() - 1;
        // `content` is an array here: we checked its first block above.
        if let Some(blocks) = chat[last]["content"].as_array_mut() {
            blocks.push(block);
        }
    } else {
        chat.push(json!({"role": "user", "content": [block]}));
    }
}

fn tool_json(tool: &ToolSpec) -> Value {
    json!({
        "name": tool.name,
        "description": tool.description,
        "input_schema": tool.parameters,
    })
}

/// Reads the text and tool calls out of a reply.
pub fn parse_reply(reply: &Value) -> Result<Reply, LlmError> {
    let Some(blocks) = reply["content"].as_array() else {
        return Err(LlmError::BadReply("no content in reply".to_string()));
    };

    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for block in blocks {
        if block["type"] == "text" {
            text.push_str(block["text"].as_str().unwrap_or(""));
        } else if block["type"] == "tool_use" {
            let Some(name) = block["name"].as_str() else {
                return Err(LlmError::BadReply("tool call without a name".to_string()));
            };
            tool_calls.push(ToolCall {
                id: tool_call_id_or_default(block["id"].as_str(), tool_calls.len()),
                name: name.to_string(),
                arguments: block["input"].clone(),
            });
        }
    }

    let text = text.trim().to_string();
    if text.is_empty() && tool_calls.is_empty() {
        return Err(LlmError::BadReply("empty reply".to_string()));
    }
    Ok(Reply { text, tool_calls })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str) -> ToolCall {
        ToolCall {
            id: id.to_string(),
            name: "list_dir".to_string(),
            arguments: json!({"path": "/"}),
        }
    }

    #[test]
    fn moves_system_message_out_of_the_list() {
        let messages = [Message::system("Be brief."), Message::user("Hi")];

        let body = request_body("claude-sonnet-5-5", &messages, &[]);

        assert_eq!(body["system"], "Be brief.");
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["max_tokens"], MAX_TOKENS);
        assert!(body.get("tools").is_none());
    }

    #[test]
    fn leaves_out_system_when_there_is_none() {
        let body = request_body("claude-sonnet-5-5", &[Message::user("Hi")], &[]);

        assert!(body.get("system").is_none());
    }

    #[test]
    fn sends_tool_calls_and_groups_their_results() {
        let reply = Reply {
            text: "Let me look.".to_string(),
            tool_calls: vec![call("a"), call("b")],
        };
        let messages = [
            Message::user("What is in /?"),
            Message::from_reply(&reply),
            Message::tool_result("a", "etc/"),
            Message::tool_result("b", "usr/"),
        ];
        let tools = [ToolSpec {
            name: "list_dir".to_string(),
            description: "List a folder".to_string(),
            parameters: json!({"type": "object"}),
        }];

        let body = request_body("claude-sonnet-5-5", &messages, &tools);

        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
        let assistant = &body["messages"][1]["content"];
        assert_eq!(assistant[0]["type"], "text");
        assert_eq!(assistant[1]["type"], "tool_use");
        assert_eq!(assistant[2]["id"], "b");
        // Both results in one user message.
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        let results = &body["messages"][2];
        assert_eq!(results["role"], "user");
        assert_eq!(results["content"][0]["tool_use_id"], "a");
        assert_eq!(results["content"][1]["tool_use_id"], "b");
    }

    #[test]
    fn reads_text_and_tool_calls() {
        let reply = json!({
            "content": [
                {"type": "text", "text": "Checking."},
                {"type": "tool_use", "id": "t1", "name": "system_info", "input": {}}
            ]
        });

        let reply = parse_reply(&reply).unwrap();

        assert_eq!(reply.text, "Checking.");
        assert_eq!(reply.tool_calls[0].id, "t1");
        assert_eq!(reply.tool_calls[0].name, "system_info");
    }

    #[test]
    fn joins_text_blocks() {
        let reply = json!({
            "content": [
                {"type": "text", "text": "Hello"},
                {"type": "text", "text": " there"}
            ]
        });

        assert_eq!(parse_reply(&reply).unwrap().text, "Hello there");
    }

    #[test]
    fn rejects_empty_reply() {
        assert!(matches!(
            parse_reply(&json!({"content": []})),
            Err(LlmError::BadReply(_))
        ));
        assert!(matches!(
            parse_reply(&json!({})),
            Err(LlmError::BadReply(_))
        ));
    }
}
