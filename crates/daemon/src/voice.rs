//! The voice side of the chat: speaking answers and push-to-talk listening.
//! Both are optional; they are set up from the `[tts]` and `[asr]` config.

use manwise_asr::{Recorder, Transcriber};
use manwise_tools::terminal::printable;
use manwise_tts::Speaker;
use std::io::{self, BufRead, Write};
use std::time::Duration;

/// Speech output and input, each only if turned on in the config.
pub struct Voice {
    pub speaker: Option<Speaker>,
    pub listener: Option<Listener>,
}

/// Records the user's voice and turns it into text.
pub struct Listener {
    pub recorder: Recorder,
    pub transcriber: Transcriber,
}

impl Voice {
    /// Speaks the answer if speech output is set up. Errors are shown, not fatal.
    pub fn speak(&self, answer: &str) {
        let Some(speaker) = &self.speaker else {
            return;
        };
        if let Err(err) = speaker.speak(answer) {
            println!("[speech error] {}", printable(&err.to_string()));
        }
    }

    /// Hands-free: waits for speech (at most `max_wait`, or forever if `None`),
    /// and returns what was said when the speaker pauses.
    /// `Ok(None)`: nothing was said or the time ran out. `Err`: listening failed.
    pub fn hear(&self, max_wait: Option<Duration>) -> Result<Option<String>, String> {
        let Some(listener) = &self.listener else {
            return Err("listening is off ([asr] enabled)".to_string());
        };

        let recording = match listener.recorder.next_utterance(max_wait) {
            Ok(Some(recording)) => recording,
            Ok(None) => return Ok(None),
            Err(err) => return Err(err.to_string()),
        };
        let text = listener
            .transcriber
            .transcribe(&recording.path())
            .map_err(|err| err.to_string())?;
        if text.is_empty() {
            return Ok(None);
        }
        Ok(Some(text))
    }

    /// Push-to-talk: records until the user presses Enter, then returns the
    /// text. Returns `None` if listening is off, failed, or nothing was said.
    pub fn listen(&self) -> Option<String> {
        let Some(listener) = &self.listener else {
            println!("Listening is off in the config ([asr] enabled).");
            return None;
        };

        let recording = match listener.recorder.start() {
            Ok(recording) => recording,
            Err(err) => {
                println!("[listening error] {}", printable(&err.to_string()));
                return None;
            }
        };
        print!("Listening... press Enter to stop. ");
        let _ = io::stdout().flush();
        let mut ignored = String::new();
        let _ = io::stdin().lock().read_line(&mut ignored);

        let finished = match recording.stop() {
            Ok(finished) => finished,
            Err(err) => {
                println!("[listening error] {}", printable(&err.to_string()));
                return None;
            }
        };
        let text = match listener.transcriber.transcribe(&finished.path()) {
            Ok(text) => text,
            Err(err) => {
                println!("[listening error] {}", printable(&err.to_string()));
                return None;
            }
        };

        if text.is_empty() {
            println!("I did not hear anything.");
            return None;
        }
        println!("You said: {}", printable(&text));
        Some(text)
    }
}
