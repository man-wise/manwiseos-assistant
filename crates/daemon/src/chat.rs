//! Text chat in the terminal. This is the "brain" without voice:
//! the user types, the assistant answers. Voice will replace the typing later.

use manwise_config::{Config, Provider, Secrets};
use manwise_llm::{Conversation, LlmClient};
use std::io::{self, BufRead, Write};

/// How the assistant should behave. Answers will be spoken later,
/// so they must be short and plain (no Markdown, no lists).
const SYSTEM_PROMPT: &str = "You are the manwiseOS assistant, the voice interface of this computer. \
Your answers will be read aloud, so keep them short and in plain spoken English: \
no Markdown, no lists, no code blocks. If you do not know something, say so.";

const HELP: &str =
    "Commands: /use <provider> (local, claude, openai, gemini), /reset, /help, /quit";

/// Runs the chat until the user types /quit or closes the input.
pub fn run(config: &Config, secrets: &Secrets) -> Result<(), String> {
    // If the default provider cannot be used (e.g. no API key yet), fall back to
    // the local model so the user can still chat and fix it.
    let mut client = match make_client(config, secrets, config.llm.default) {
        Ok(client) => client,
        Err(err) => {
            println!("[error] {err}");
            println!("Falling back to the local model.");
            make_client(config, secrets, Provider::Local)?
        }
    };
    let mut conversation = Conversation::new(SYSTEM_PROMPT);

    println!(
        "Chatting with {} ({}). {HELP}",
        client.provider().name(),
        client.model()
    );

    let stdin = io::stdin();
    loop {
        print!("> ");
        io::stdout().flush().map_err(|err| err.to_string())?;

        let mut line = String::new();
        let read = stdin
            .lock()
            .read_line(&mut line)
            .map_err(|err| err.to_string())?;
        if read == 0 {
            // End of input (Ctrl+D).
            println!();
            return Ok(());
        }

        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(command) = line.strip_prefix('/') {
            match run_command(command, config, secrets, &mut client, &mut conversation) {
                CommandResult::Continue => continue,
                CommandResult::Quit => return Ok(()),
            }
        }

        conversation.add_user(line);
        match conversation.send(&client, &[]) {
            Ok(reply) => println!("{}", reply.text),
            Err(err) => {
                conversation.cancel_turn();
                println!("[error] {err}");
            }
        }
    }
}

enum CommandResult {
    Continue,
    Quit,
}

/// Handles a chat command like "use claude" (the leading '/' is already removed).
fn run_command(
    command: &str,
    config: &Config,
    secrets: &Secrets,
    client: &mut LlmClient,
    conversation: &mut Conversation,
) -> CommandResult {
    let mut words = command.split_whitespace();
    let name = words.next().unwrap_or("");
    let argument = words.next();

    match (name, argument) {
        ("quit", _) | ("exit", _) => return CommandResult::Quit,
        ("reset", _) => {
            conversation.reset();
            println!("Conversation cleared.");
        }
        ("use", Some(provider_name)) => match Provider::from_name(provider_name) {
            Some(provider) => match make_client(config, secrets, provider) {
                Ok(new_client) => {
                    *client = new_client;
                    println!("Now using {} ({}).", provider.name(), client.model());
                }
                Err(err) => println!("[error] {err}"),
            },
            None => println!("[error] unknown provider '{provider_name}'"),
        },
        _ => println!("{HELP}"),
    }
    CommandResult::Continue
}

/// Creates a client for `provider` with its model and the user's key.
fn make_client(
    config: &Config,
    secrets: &Secrets,
    provider: Provider,
) -> Result<LlmClient, String> {
    LlmClient::new(provider, config.llm.model(provider), secrets.key(provider))
        .map_err(|err| err.to_string())
}
