//! Text-to-speech: speaks the assistant's answers with Piper.
//!
//! Piper turns text into a WAV stream on its stdout (`-f -`), which goes straight
//! into a player (`aplay`, from ALSA). No temporary files are written.
//!
//! ```text
//! text -> piper -m <voice> -f - -> aplay
//! ```

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Speaks text out loud with Piper and an audio player.
pub struct Speaker {
    /// The Piper program, e.g. "piper" or a full path.
    piper: PathBuf,
    /// The voice model (`.onnx`; its `.onnx.json` must be next to it).
    voice: PathBuf,
    /// The program that plays a WAV stream from stdin, e.g. "aplay".
    /// It is called with `-q` (quiet), like aplay expects.
    player: PathBuf,
}

impl Speaker {
    pub fn new(piper: &Path, voice: &Path, player: &Path) -> Speaker {
        Speaker {
            piper: piper.to_path_buf(),
            voice: voice.to_path_buf(),
            player: player.to_path_buf(),
        }
    }

    /// Speaks `text` and waits until it has been played.
    ///
    /// Every started program is always waited for, also on errors,
    /// so no finished processes are left behind ("zombies").
    pub fn speak(&self, text: &str) -> Result<(), TtsError> {
        let text = speakable(text);
        if text.is_empty() {
            return Ok(());
        }

        let mut piper = Command::new(&self.piper)
            .arg("-m")
            .arg(&self.voice)
            .args(["-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| TtsError::Start(self.piper.display().to_string(), err))?;

        // Connect Piper's output to the player's input.
        let Some(wav) = piper.stdout.take() else {
            stop(&mut piper);
            return Err(TtsError::Failed("no output from piper".to_string()));
        };
        let mut player = match Command::new(&self.player)
            .arg("-q")
            .stdin(Stdio::from(wav))
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(player) => player,
            Err(err) => {
                stop(&mut piper);
                return Err(TtsError::Start(self.player.display().to_string(), err));
            }
        };

        // Send the text, then close stdin (by dropping it) so Piper knows the
        // text is complete. A write error is kept until both programs are done.
        let write_result = match piper.stdin.take() {
            Some(mut input) => input.write_all(text.as_bytes()),
            None => Ok(()),
        };

        let piper_status = piper.wait();
        let player_status = player.wait();

        match piper_status {
            Ok(status) if status.success() => {}
            Ok(status) => {
                return Err(TtsError::Failed(format!(
                    "piper stopped with {status} (voice: {})",
                    self.voice.display()
                )));
            }
            Err(err) => return Err(TtsError::Failed(err.to_string())),
        }
        match player_status {
            Ok(status) if status.success() => {}
            Ok(status) => return Err(TtsError::Failed(format!("player stopped with {status}"))),
            Err(err) => return Err(TtsError::Failed(err.to_string())),
        }
        if let Err(err) = write_result {
            return Err(TtsError::Failed(format!(
                "cannot send text to piper: {err}"
            )));
        }
        Ok(())
    }
}

/// Stops a program and waits for it, ignoring errors (used when giving up).
fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Prepares text for speaking: removes Markdown symbols the model may still
/// use (`*`, `#`, backticks, ...) and joins everything into one line.
pub fn speakable(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| match c {
            '*' | '#' | '`' | '_' | '~' | '|' | '>' | '[' | ']' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Things that can go wrong while speaking.
#[derive(Debug)]
pub enum TtsError {
    /// A program could not be started (not installed, wrong path).
    Start(String, std::io::Error),
    Failed(String),
}

impl fmt::Display for TtsError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            TtsError::Start(program, err) => write!(f, "cannot start {program}: {err}"),
            TtsError::Failed(message) => write!(f, "speech failed: {message}"),
        }
    }
}

impl std::error::Error for TtsError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_markdown_and_new_lines() {
        let text = speakable("**Done!**\n# Next\n`ls` is   a command.");

        assert_eq!(text, "Done! Next ls is a command.");
    }

    #[test]
    fn keeps_normal_punctuation() {
        assert_eq!(
            speakable("It's 3.5 GB, isn't it?"),
            "It's 3.5 GB, isn't it?"
        );
    }

    #[test]
    fn empty_text_is_not_spoken() {
        let speaker = Speaker::new(
            Path::new("/nonexistent/piper"),
            Path::new("voice.onnx"),
            Path::new("aplay"),
        );

        assert!(speaker.speak("  ** \n").is_ok());
    }

    #[test]
    fn missing_player_is_a_clear_error() {
        // "cat" stands in for piper; the player does not exist.
        let speaker = Speaker::new(
            Path::new("cat"),
            Path::new("voice.onnx"),
            Path::new("/nonexistent/player"),
        );

        let err = speaker.speak("Hello").unwrap_err();

        assert!(err.to_string().contains("cannot start /nonexistent/player"));
    }

    #[test]
    fn missing_piper_is_a_clear_error() {
        let speaker = Speaker::new(
            Path::new("/nonexistent/piper"),
            Path::new("voice.onnx"),
            Path::new("aplay"),
        );

        let err = speaker.speak("Hello").unwrap_err();

        assert!(err.to_string().contains("cannot start /nonexistent/piper"));
    }

    /// Writes the WAV to a file instead of playing it ("tee" as the player),
    /// so the whole pipeline can be checked without speakers.
    /// Needs Piper and a voice: MANWISE_PIPER and MANWISE_VOICE.
    /// Run with: cargo test -- --ignored
    #[test]
    #[ignore]
    fn live_piper_makes_a_wav() {
        let piper = std::env::var("MANWISE_PIPER").unwrap();
        let voice = std::env::var("MANWISE_VOICE").unwrap();
        let out = std::env::temp_dir().join(format!("manwise-test-tts-{}", std::process::id()));
        let script = format!("cat > {}", out.display());
        let player =
            std::env::temp_dir().join(format!("manwise-test-player-{}", std::process::id()));
        std::fs::write(&player, format!("#!/bin/sh\n{script}\n")).unwrap();
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&player, executable).unwrap();

        let speaker = Speaker::new(Path::new(&piper), Path::new(&voice), &player);
        speaker.speak("Hello from manwise O S.").unwrap();

        let wav = std::fs::read(&out).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert!(wav.len() > 10_000);
        std::fs::remove_file(&out).unwrap();
        std::fs::remove_file(&player).unwrap();
    }
}
