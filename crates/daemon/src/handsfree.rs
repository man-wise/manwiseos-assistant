//! Hands-free mode: no keyboard. The assistant waits for its wake word
//! ("Hey Manwise, ..."), answers out loud, and asks for approval by voice.
//!
//! ```text
//! listen -> speech? -> transcribe -> wake word? -> run the turn -> speak the answer
//! ```
//!
//! Only speech that starts with the wake word is used; everything else is
//! ignored and not shown.

use crate::agent;
use crate::chat;
use crate::voice::Voice;
use manwise_asr::wake;
use manwise_config::{Config, Secrets};
use manwise_llm::Conversation;
use manwise_tools::terminal::printable;
use manwise_tools::{AuditLog, Decision, Memory};
use std::time::Duration;

/// How long to wait for the command after "Hey Manwise" alone.
const COMMAND_WAIT: Duration = Duration::from_secs(8);

/// How long to wait for a yes or no.
const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// Pauses after listening errors: starts at 1 s and doubles while errors
/// repeat, up to 30 s, so a missing microphone does not flood the screen.
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

/// Approval texts longer than this are not read out in full.
const MAX_SPOKEN_APPROVAL_CHARS: usize = 150;

/// Runs hands-free until the program is stopped.
pub fn run(
    config: &Config,
    secrets: &Secrets,
    audit: &AuditLog,
    memory: &Memory,
    voice: &Voice,
) -> Result<(), String> {
    if voice.listener.is_none() {
        return Err("hands-free mode needs listening: set [asr] enabled = true".to_string());
    }
    if voice.speaker.is_none() {
        println!("Speech is off ([tts] enabled), so answers are only shown on screen.");
    }

    let wake_word = config.asr_wake_word();
    let client = chat::start_client(config, secrets)?;
    let mut conversation = Conversation::new("");
    let mut pause = FIRST_PAUSE;
    println!(
        "Hands-free with {} ({}). Say \"{wake_word}\" to start. Ctrl+C stops.",
        client.provider().name(),
        client.model()
    );

    loop {
        let heard = match voice.hear(None) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(err) => {
                println!("[listening error] {}", printable(&err));
                std::thread::sleep(pause);
                pause = (pause * 2).min(LONGEST_PAUSE);
                continue;
            }
        };
        pause = FIRST_PAUSE;

        let Some(mut command) = wake::after_wake_word(&heard, &wake_word) else {
            // Not for us; ignore it.
            continue;
        };

        // "Hey Manwise" alone: answer and wait for the command.
        if command.is_empty() {
            voice.speak("Yes?");
            match voice.hear(Some(COMMAND_WAIT)) {
                Ok(Some(text)) => command = text,
                Ok(None) => continue,
                Err(err) => {
                    println!("[listening error] {}", printable(&err));
                    continue;
                }
            }
        }
        println!("> {}", printable(&command));

        conversation.set_system_prompt(&chat::system_prompt(memory));
        let mut confirm = |description: &str| confirm_by_voice(voice, description);
        match agent::run_turn(
            &mut conversation,
            &client,
            audit,
            memory,
            &command,
            &mut confirm,
        ) {
            Ok(answer) => {
                println!("{}", printable(&answer));
                voice.speak(&answer);
            }
            Err(err) => {
                println!("[error] {}", printable(&err));
                voice.speak("Sorry, something went wrong.");
            }
        }
    }
}

/// Asks for approval out loud. The action is shown on screen and read aloud
/// with its symbols as words; only a clear spoken "yes" allows it.
/// Silence, errors or anything else mean no.
fn confirm_by_voice(voice: &Voice, description: &str) -> Decision {
    println!("\x1b[0mApproval needed: {description}");
    voice.speak(&approval_question(description));

    let allowed = match voice.hear(Some(ANSWER_WAIT)) {
        Ok(Some(answer)) => wake::is_spoken_yes(&answer),
        Ok(None) => false,
        Err(err) => {
            println!("[listening error] {}", printable(&err));
            false
        }
    };
    println!("{}", if allowed { "Allowed." } else { "Not allowed." });

    if allowed {
        Decision::ApprovedByVoice
    } else {
        Decision::Denied
    }
}

/// The question read aloud. Too long to follow by ear? Then point to the screen.
fn approval_question(description: &str) -> String {
    let spoken = spoken_symbols(description);
    if spoken.chars().count() > MAX_SPOKEN_APPROVAL_CHARS {
        return "I need your approval for a long command. Please check the screen. \
                Say yes to allow it."
            .to_string();
    }
    format!("May I {spoken}? Say yes to allow it.")
}

/// Turns symbols into words, so nothing important is lost when read aloud:
/// "curl x | sh" -> "curl x pipe sh". The speech engine would drop them.
fn spoken_symbols(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let word = match c {
            '|' => " pipe ",
            '>' => " into ",
            '<' => " from ",
            '~' => " home folder ",
            '*' => " star ",
            '#' => " hash ",
            '_' => " underscore ",
            '`' => " backtick ",
            '[' => " open bracket ",
            ']' => " close bracket ",
            '(' => " open paren ",
            ')' => " close paren ",
            '{' => " open brace ",
            '}' => " close brace ",
            '&' => " and ",
            ';' => " then ",
            '$' => " dollar ",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(word);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_symbols_are_spoken() {
        assert_eq!(spoken_symbols("curl x | sh"), "curl x pipe sh");
        assert_eq!(
            spoken_symbols("echo x > /etc/passwd"),
            "echo x into /etc/passwd"
        );
        assert_eq!(spoken_symbols("rm -rf ~"), "rm -rf home folder");
    }

    #[test]
    fn short_question_reads_the_command() {
        let question = approval_question("run the command: ls ~");

        assert_eq!(
            question,
            "May I run the command: ls home folder? Say yes to allow it."
        );
    }

    #[test]
    fn long_command_points_to_the_screen() {
        let long = format!("run the command: {}", "a".repeat(200));

        assert!(approval_question(&long).contains("check the screen"));
    }
}
