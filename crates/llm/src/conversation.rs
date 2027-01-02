//! A conversation: the system instructions plus the messages so far.
//!
//! One "turn" starts with the user's message and may contain several
//! rounds of tool calls before the model gives its final answer:
//!
//! ```text
//! add_user("What is in /etc?")
//! send()               -> reply with a tool call (list_dir)
//! add_tool_result(..)  -> output of list_dir
//! send()               -> final text answer
//! ```

use crate::{LlmClient, LlmError, Message, Reply, Role, ToolSpec};

/// Most messages kept (besides the system instructions).
/// Older ones are dropped so the conversation fits in the model's context.
const MAX_MESSAGES: usize = 40;

pub struct Conversation {
    system_prompt: String,
    messages: Vec<Message>,
    /// Where the current turn began, so a failed turn can be undone.
    turn_start: usize,
}

impl Conversation {
    pub fn new(system_prompt: &str) -> Conversation {
        Conversation {
            system_prompt: system_prompt.to_string(),
            messages: Vec::new(),
            turn_start: 0,
        }
    }

    /// Changes the system instructions, e.g. to include fresh memories.
    pub fn set_system_prompt(&mut self, system_prompt: &str) {
        self.system_prompt = system_prompt.to_string();
    }

    /// Starts a new turn with the user's text.
    pub fn add_user(&mut self, text: &str) {
        self.drop_old_messages();
        self.turn_start = self.messages.len();
        self.messages.push(Message::user(text));
    }

    /// Adds the output of a tool the model asked to run.
    pub fn add_tool_result(&mut self, call_id: &str, output: &str) {
        self.messages.push(Message::tool_result(call_id, output));
    }

    /// Sends the conversation to the model and stores its reply.
    pub fn send(&mut self, client: &LlmClient, tools: &[ToolSpec]) -> Result<Reply, LlmError> {
        let reply = client.chat(&self.request_messages(), tools)?;
        self.messages.push(Message::from_reply(&reply));
        Ok(reply)
    }

    /// Removes everything of the current turn, e.g. after an error,
    /// so the conversation is as it was before the user spoke.
    pub fn cancel_turn(&mut self) {
        self.messages.truncate(self.turn_start);
    }

    /// Forgets all messages but keeps the system instructions.
    pub fn reset(&mut self) {
        self.messages.clear();
        self.turn_start = 0;
    }

    /// Number of messages so far (without the system instructions).
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// The system instructions followed by the messages so far.
    fn request_messages(&self) -> Vec<Message> {
        let mut all = vec![Message::system(&self.system_prompt)];
        all.extend(self.messages.iter().cloned());
        all
    }

    /// Keeps only the newest messages, starting with a user message.
    /// A user message always begins a turn, so tool calls and their
    /// results are never split apart.
    fn drop_old_messages(&mut self) {
        if self.messages.len() <= MAX_MESSAGES {
            return;
        }
        let mut start = self.messages.len() - MAX_MESSAGES;
        while start < self.messages.len() && self.messages[start].role != Role::User {
            start += 1;
        }
        self.messages.drain(..start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolCall;
    use serde_json::json;

    fn tool_reply() -> Reply {
        Reply {
            text: String::new(),
            tool_calls: vec![ToolCall {
                id: "1".to_string(),
                name: "system_info".to_string(),
                arguments: json!({}),
            }],
        }
    }

    #[test]
    fn request_starts_with_system_prompt() {
        let mut conversation = Conversation::new("Be brief.");
        conversation.add_user("Hi");

        let messages = conversation.request_messages();

        assert_eq!(messages[0], Message::system("Be brief."));
        assert_eq!(messages[1], Message::user("Hi"));
    }

    #[test]
    fn failed_send_keeps_messages_until_cancelled() {
        // Nothing listens on this port, so the request fails.
        let client = LlmClient::new(
            manwise_config::Provider::Local,
            "http://127.0.0.1:9",
            "local",
            None,
        )
        .unwrap();
        let mut conversation = Conversation::new("Be brief.");
        conversation.add_user("Hi");

        assert!(conversation.send(&client, &[]).is_err());
        assert_eq!(conversation.len(), 1);

        conversation.cancel_turn();
        assert!(conversation.is_empty());
    }

    #[test]
    fn cancel_turn_removes_tool_rounds_too() {
        let mut conversation = Conversation::new("Be brief.");
        conversation.add_user("first");
        conversation.messages.push(Message::assistant("answer"));
        conversation.add_user("second");
        conversation
            .messages
            .push(Message::from_reply(&tool_reply()));
        conversation.add_tool_result("1", "output");

        conversation.cancel_turn();

        assert_eq!(conversation.len(), 2);
        assert_eq!(conversation.messages[1].content, "answer");
    }

    #[test]
    fn drops_old_messages_and_starts_with_user() {
        let mut conversation = Conversation::new("Be brief.");
        for i in 0..30 {
            conversation.add_user(&format!("q{i}"));
            conversation
                .messages
                .push(Message::from_reply(&tool_reply()));
            conversation.add_tool_result("1", "output");
            conversation
                .messages
                .push(Message::assistant(&format!("a{i}")));
        }

        conversation.drop_old_messages();

        assert!(conversation.len() <= MAX_MESSAGES);
        assert_eq!(conversation.messages[0].role, Role::User);
        assert_eq!(conversation.messages.last().unwrap().content, "a29");
    }

    #[test]
    fn reset_forgets_messages() {
        let mut conversation = Conversation::new("Be brief.");
        conversation.add_user("Hi");

        conversation.reset();

        assert!(conversation.is_empty());
    }
}
