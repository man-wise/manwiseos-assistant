//! The pieces of a conversation, the same for every provider.
//! `openai.rs` and `anthropic.rs` turn them into each API's JSON format.

use serde_json::Value;

/// Who wrote a chat message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Instructions for the model (how to behave).
    System,
    /// The person talking to the assistant.
    User,
    /// The model's own earlier replies (text and/or tool calls).
    Assistant,
    /// The output of a tool the model asked to run.
    Tool,
}

/// One message in a conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: Role,
    pub content: String,
    /// Tools the model asked to run (assistant messages only).
    pub tool_calls: Vec<ToolCall>,
    /// Which tool call this message answers (tool messages only).
    pub tool_call_id: Option<String>,
}

impl Message {
    fn new(role: Role, content: &str) -> Message {
        Message {
            role,
            content: content.to_string(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    pub fn system(content: &str) -> Message {
        Message::new(Role::System, content)
    }

    pub fn user(content: &str) -> Message {
        Message::new(Role::User, content)
    }

    pub fn assistant(content: &str) -> Message {
        Message::new(Role::Assistant, content)
    }

    /// The model's reply, which may ask for tools to run.
    pub fn from_reply(reply: &Reply) -> Message {
        Message {
            tool_calls: reply.tool_calls.clone(),
            ..Message::new(Role::Assistant, &reply.text)
        }
    }

    /// The output of the tool call with id `call_id`.
    pub fn tool_result(call_id: &str, output: &str) -> Message {
        Message {
            tool_call_id: Some(call_id.to_string()),
            ..Message::new(Role::Tool, output)
        }
    }
}

/// A tool the model may call, described for the model.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON schema of the arguments.
    pub parameters: Value,
}

/// The model asking to run a tool.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    /// Id chosen by the provider; the tool result must refer to it.
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// The id to use for the tool call at `index` when the provider sent none.
/// Ids must not be empty: the tool result refers to the call by its id.
pub fn tool_call_id_or_default(id: Option<&str>, index: usize) -> String {
    match id {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => format!("call_{index}"),
    }
}

/// What the model answered: some text, tool calls, or both.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
}
