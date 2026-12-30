//! A conversation: the system instructions plus the messages so far.

use crate::{LlmClient, LlmError, Message};

/// Most messages kept (besides the system instructions).
/// Older ones are dropped so the conversation fits in the model's context.
const MAX_MESSAGES: usize = 40;

pub struct Conversation {
    system_prompt: String,
    messages: Vec<Message>,
}

impl Conversation {
    pub fn new(system_prompt: &str) -> Conversation {
        Conversation {
            system_prompt: system_prompt.to_string(),
            messages: Vec::new(),
        }
    }

    /// Sends the user's text and returns the reply.
    /// On error the conversation stays as it was, so the user can try again.
    pub fn ask(&mut self, client: &LlmClient, text: &str) -> Result<String, LlmError> {
        self.messages.push(Message::user(text));

        match client.chat(&self.request_messages()) {
            Ok(reply) => {
                self.messages.push(Message::assistant(&reply));
                self.drop_old_messages();
                Ok(reply)
            }
            Err(err) => {
                self.messages.pop();
                Err(err)
            }
        }
    }

    /// Forgets all messages but keeps the system instructions.
    pub fn reset(&mut self) {
        self.messages.clear();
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

    /// Keeps only the newest messages, starting with a user message
    /// (some APIs reject a conversation that starts with the assistant).
    fn drop_old_messages(&mut self) {
        if self.messages.len() <= MAX_MESSAGES {
            return;
        }
        let mut start = self.messages.len() - MAX_MESSAGES;
        while start < self.messages.len() && self.messages[start].role != crate::Role::User {
            start += 1;
        }
        self.messages.drain(..start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;

    #[test]
    fn request_starts_with_system_prompt() {
        let mut conversation = Conversation::new("Be brief.");
        conversation.messages.push(Message::user("Hi"));

        let messages = conversation.request_messages();

        assert_eq!(messages[0], Message::system("Be brief."));
        assert_eq!(messages[1], Message::user("Hi"));
    }

    #[test]
    fn failed_ask_leaves_conversation_unchanged() {
        // Nothing listens on this port, so the request fails.
        let client = crate::LlmClient::new(manwise_config::Provider::Local, "local", None)
            .unwrap()
            .with_base_url("http://127.0.0.1:9");
        let mut conversation = Conversation::new("Be brief.");

        let result = conversation.ask(&client, "Hi");

        assert!(result.is_err());
        assert!(conversation.is_empty());
    }

    #[test]
    fn drops_old_messages_and_starts_with_user() {
        let mut conversation = Conversation::new("Be brief.");
        for i in 0..30 {
            conversation.messages.push(Message::user(&format!("q{i}")));
            conversation
                .messages
                .push(Message::assistant(&format!("a{i}")));
        }

        conversation.drop_old_messages();

        assert_eq!(conversation.len(), MAX_MESSAGES);
        assert_eq!(conversation.messages[0].role, Role::User);
        assert_eq!(conversation.messages.last().unwrap().content, "a29");
    }

    #[test]
    fn reset_forgets_messages() {
        let mut conversation = Conversation::new("Be brief.");
        conversation.messages.push(Message::user("Hi"));

        conversation.reset();

        assert!(conversation.is_empty());
    }
}
