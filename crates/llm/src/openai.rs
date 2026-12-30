//! The OpenAI-compatible chat API, used by llama.cpp, OpenAI and Gemini.

use crate::message::tool_call_id_or_default;
use crate::{LlmError, Message, Reply, Role, ToolCall, ToolSpec};
use serde_json::{Value, json};

/// Builds the JSON body for `POST /chat/completions`.
pub fn request_body(model: &str, messages: &[Message], tools: &[ToolSpec]) -> Value {
    let messages: Vec<Value> = messages.iter().map(message_json).collect();

    let mut body = json!({
        "model": model,
        "messages": messages,
    });
    if !tools.is_empty() {
        let tools: Vec<Value> = tools.iter().map(tool_json).collect();
        body["tools"] = json!(tools);
    }
    body
}

/// One message in OpenAI's format.
fn message_json(message: &Message) -> Value {
    match message.role {
        Role::System => json!({"role": "system", "content": message.content}),
        Role::User => json!({"role": "user", "content": message.content}),
        Role::Assistant => {
            let mut value = json!({"role": "assistant", "content": message.content});
            if !message.tool_calls.is_empty() {
                let calls: Vec<Value> = message.tool_calls.iter().map(tool_call_json).collect();
                value["tool_calls"] = json!(calls);
            }
            value
        }
        Role::Tool => json!({
            "role": "tool",
            "tool_call_id": message.tool_call_id,
            "content": message.content,
        }),
    }
}

/// A tool call in OpenAI's format. The arguments are sent as a JSON string.
fn tool_call_json(call: &ToolCall) -> Value {
    json!({
        "id": call.id,
        "type": "function",
        "function": {"name": call.name, "arguments": call.arguments.to_string()},
    })
}

fn tool_json(tool: &ToolSpec) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name,
            "description": tool.description,
            "parameters": tool.parameters,
        },
    })
}

/// Reads the text and tool calls out of a chat completion.
pub fn parse_reply(reply: &Value) -> Result<Reply, LlmError> {
    let message = &reply["choices"][0]["message"];
    if !message.is_object() {
        return Err(LlmError::BadReply("no message in choices".to_string()));
    }

    // `content` is null when the model only calls tools.
    let text = message["content"].as_str().unwrap_or("").trim().to_string();

    let mut tool_calls = Vec::new();
    if let Some(calls) = message["tool_calls"].as_array() {
        for (index, call) in calls.iter().enumerate() {
            tool_calls.push(parse_tool_call(call, index)?);
        }
    }

    if text.is_empty() && tool_calls.is_empty() {
        return Err(LlmError::BadReply("empty reply".to_string()));
    }
    Ok(Reply { text, tool_calls })
}

fn parse_tool_call(call: &Value, index: usize) -> Result<ToolCall, LlmError> {
    let Some(name) = call["function"]["name"].as_str() else {
        return Err(LlmError::BadReply("tool call without a name".to_string()));
    };
    // The arguments arrive as a JSON string. If the model wrote broken JSON
    // or no object, pass an empty object; the tool then reports what is missing.
    let arguments_text = call["function"]["arguments"].as_str().unwrap_or("{}");
    let mut arguments = serde_json::from_str(arguments_text).unwrap_or(json!({}));
    if !arguments.is_object() {
        arguments = json!({});
    }

    Ok(ToolCall {
        id: tool_call_id_or_default(call["id"].as_str(), index),
        name: name.to_string(),
        arguments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_request_with_all_messages() {
        let messages = [Message::system("Be brief."), Message::user("Hi")];

        let body = request_body("gpt-5", &messages, &[]);

        assert_eq!(body["model"], "gpt-5");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "Hi");
        assert!(body.get("tools").is_none());
    }

    #[test]
    fn sends_tools_tool_calls_and_results() {
        let call = ToolCall {
            id: "call_1".to_string(),
            name: "list_dir".to_string(),
            arguments: json!({"path": "/"}),
        };
        let reply = Reply {
            text: String::new(),
            tool_calls: vec![call],
        };
        let messages = [
            Message::user("What is in /?"),
            Message::from_reply(&reply),
            Message::tool_result("call_1", "etc/"),
        ];
        let tools = [ToolSpec {
            name: "list_dir".to_string(),
            description: "List a folder".to_string(),
            parameters: json!({"type": "object"}),
        }];

        let body = request_body("local", &messages, &tools);

        assert_eq!(body["tools"][0]["function"]["name"], "list_dir");
        let call = &body["messages"][1]["tool_calls"][0];
        assert_eq!(call["id"], "call_1");
        assert_eq!(call["function"]["arguments"], r#"{"path":"/"}"#);
        assert_eq!(body["messages"][2]["role"], "tool");
        assert_eq!(body["messages"][2]["tool_call_id"], "call_1");
    }

    #[test]
    fn reads_reply_text() {
        let reply = json!({
            "choices": [{"message": {"role": "assistant", "content": " Hello! "}}]
        });

        let reply = parse_reply(&reply).unwrap();

        assert_eq!(reply.text, "Hello!");
        assert!(reply.tool_calls.is_empty());
    }

    #[test]
    fn reads_tool_calls() {
        let reply = json!({"choices": [{"message": {
            "role": "assistant",
            "content": null,
            "tool_calls": [{
                "id": "call_1",
                "type": "function",
                "function": {"name": "read_file", "arguments": "{\"path\": \"/etc/hostname\"}"}
            }]
        }}]});

        let reply = parse_reply(&reply).unwrap();

        assert_eq!(reply.text, "");
        assert_eq!(reply.tool_calls[0].name, "read_file");
        assert_eq!(reply.tool_calls[0].arguments["path"], "/etc/hostname");
    }

    #[test]
    fn broken_arguments_become_empty_object() {
        let broken = json!({"id": "1", "function": {"name": "read_file", "arguments": "{oops"}});
        let not_object = json!({"id": "1", "function": {"name": "read_file", "arguments": "[]"}});

        assert_eq!(parse_tool_call(&broken, 0).unwrap().arguments, json!({}));
        assert_eq!(
            parse_tool_call(&not_object, 0).unwrap().arguments,
            json!({})
        );
    }

    #[test]
    fn missing_id_gets_a_default() {
        let call = json!({"function": {"name": "system_info", "arguments": "{}"}});

        assert_eq!(parse_tool_call(&call, 2).unwrap().id, "call_2");
    }

    #[test]
    fn rejects_empty_reply() {
        let reply = json!({"choices": [{"message": {"content": ""}}]});

        assert!(matches!(parse_reply(&reply), Err(LlmError::BadReply(_))));
        assert!(matches!(
            parse_reply(&json!({})),
            Err(LlmError::BadReply(_))
        ));
    }
}
