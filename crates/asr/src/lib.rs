//! Speech-to-text: records the user's voice and turns it into text.
//!
//! ```text
//! microphone -> arecord -> recording.wav -> whisper-cli -> text
//! ```
//!
//! Recordings are written to a fresh private folder (permissions 700) that is
//! removed afterwards. The assistant runs as root, so a fixed path in /tmp
//! would let other users swap the file for a link.

mod workdir;

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use workdir::WorkDir;

/// Whisper expects 16 kHz, 16-bit, mono audio.
const SAMPLE_RATE: &str = "16000";

/// Size of a WAV file header; a file this small holds no audio.
const WAV_HEADER_BYTES: u64 = 44;

/// Records from the microphone with `arecord`.
pub struct Recorder {
    /// The recording program, e.g. "arecord".
    program: PathBuf,
}

/// A recording in progress. Call `stop` to finish it.
pub struct Recording {
    child: Child,
    dir: WorkDir,
}

impl Recorder {
    pub fn new(program: &Path) -> Recorder {
        Recorder {
            program: program.to_path_buf(),
        }
    }

    /// Starts recording. It runs until `Recording::stop` is called.
    pub fn start(&self) -> Result<Recording, AsrError> {
        let dir = WorkDir::create().map_err(|err| {
            AsrError::Failed(format!("cannot create a folder for the recording: {err}"))
        })?;

        let child = Command::new(&self.program)
            .args([
                "-q",
                "-f",
                "S16_LE",
                "-c",
                "1",
                "-r",
                SAMPLE_RATE,
                "-t",
                "wav",
            ])
            .arg(dir.audio_file())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| AsrError::Start(self.program.display().to_string(), err))?;

        Ok(Recording { child, dir })
    }
}

impl Recording {
    /// Stops recording and returns the finished recording.
    ///
    /// arecord is stopped with SIGINT (like Ctrl+C), so it finishes the
    /// WAV file properly before it exits.
    pub fn stop(mut self) -> Result<FinishedRecording, AsrError> {
        let pid = self.child.id().to_string();
        let signal = Command::new("kill").args(["-INT", &pid]).status();
        let signal_sent = matches!(signal, Ok(status) if status.success());
        if !signal_sent {
            let _ = self.child.kill();
        }
        // Always wait, so no finished process is left behind.
        let _ = self.child.wait();

        // A WAV header alone is 44 bytes: then nothing was recorded.
        let size = fs::metadata(self.dir.audio_file())
            .map(|meta| meta.len())
            .unwrap_or(0);
        if size <= WAV_HEADER_BYTES {
            return Err(AsrError::Failed(
                "nothing was recorded (too short, or no microphone)".to_string(),
            ));
        }
        Ok(FinishedRecording { dir: self.dir })
    }
}

/// A finished recording. Its folder is removed when this is dropped.
pub struct FinishedRecording {
    dir: WorkDir,
}

impl FinishedRecording {
    pub fn path(&self) -> PathBuf {
        self.dir.audio_file()
    }
}

/// Turns a recording into text with whisper.cpp's `whisper-cli`.
pub struct Transcriber {
    /// The whisper.cpp program, e.g. "whisper-cli".
    program: PathBuf,
    /// The Whisper model file, e.g. ggml-base.en.bin.
    model: PathBuf,
}

impl Transcriber {
    pub fn new(program: &Path, model: &Path) -> Transcriber {
        Transcriber {
            program: program.to_path_buf(),
            model: model.to_path_buf(),
        }
    }

    /// Returns what was said in the WAV file at `audio`. Empty if nothing was said.
    pub fn transcribe(&self, audio: &Path) -> Result<String, AsrError> {
        let output = Command::new(&self.program)
            .arg("-m")
            .arg(&self.model)
            .arg("-f")
            .arg(audio)
            // English, no timestamps, no progress or debug output.
            .args(["-l", "en", "-nt", "-np"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|err| AsrError::Start(self.program.display().to_string(), err))?;

        if !output.status.success() {
            return Err(AsrError::Failed(format!(
                "whisper stopped with {} (model: {})",
                output.status,
                self.model.display()
            )));
        }
        Ok(clean_transcript(&String::from_utf8_lossy(&output.stdout)))
    }
}

/// Joins the transcript into one line and removes Whisper's markers for
/// non-speech, like "[BLANK_AUDIO]" or "(wind blowing)".
/// Known limit: real brackets in speech are removed too (Whisper rarely writes them).
pub fn clean_transcript(text: &str) -> String {
    let mut words = Vec::new();
    let mut inside_marker = false;

    for c in text.chars() {
        match c {
            '[' | '(' => inside_marker = true,
            ']' | ')' => inside_marker = false,
            _ if inside_marker => {}
            c => words.push(c),
        }
    }

    let text: String = words.into_iter().collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Things that can go wrong while listening.
#[derive(Debug)]
pub enum AsrError {
    /// A program could not be started (not installed, wrong path).
    Start(String, std::io::Error),
    Failed(String),
}

impl fmt::Display for AsrError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            AsrError::Start(program, err) => write!(f, "cannot start {program}: {err}"),
            AsrError::Failed(message) => write!(f, "listening failed: {message}"),
        }
    }
}

impl std::error::Error for AsrError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_whisper_markers_and_new_lines() {
        let text =
            clean_transcript(" [BLANK_AUDIO]\n Hello there.\n (wind blowing) How are you?\n");

        assert_eq!(text, "Hello there. How are you?");
    }

    #[test]
    fn silence_becomes_empty_text() {
        assert_eq!(clean_transcript("[BLANK_AUDIO]\n"), "");
    }

    #[test]
    fn missing_recorder_is_a_clear_error() {
        let recorder = Recorder::new(Path::new("/nonexistent/arecord"));

        let err = recorder.start().err().unwrap();

        assert!(
            err.to_string()
                .contains("cannot start /nonexistent/arecord")
        );
    }

    #[test]
    fn missing_whisper_is_a_clear_error() {
        let transcriber =
            Transcriber::new(Path::new("/nonexistent/whisper-cli"), Path::new("m.bin"));

        let err = transcriber.transcribe(Path::new("a.wav")).unwrap_err();

        assert!(
            err.to_string()
                .contains("cannot start /nonexistent/whisper-cli")
        );
    }

    /// Records one second from the default microphone. Needs arecord and a sound card.
    /// Run with: cargo test -- --ignored
    #[test]
    #[ignore]
    fn live_recording_makes_a_wav() {
        let recording = Recorder::new(Path::new("arecord")).start().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));

        let finished = recording.stop().unwrap();

        let wav = std::fs::read(finished.path()).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert!(
            wav.len() > 16_000,
            "about 32 KB per second expected, got {}",
            wav.len()
        );
        let dir = finished.path().parent().unwrap().to_path_buf();
        drop(finished);
        assert!(!dir.exists(), "the recording folder must be removed");
    }

    /// Transcribes a WAV file. Needs MANWISE_WHISPER, MANWISE_WHISPER_MODEL
    /// and MANWISE_TEST_WAV (16 kHz speech saying "hello").
    #[test]
    #[ignore]
    fn live_transcribe() {
        let transcriber = Transcriber::new(
            Path::new(&std::env::var("MANWISE_WHISPER").unwrap()),
            Path::new(&std::env::var("MANWISE_WHISPER_MODEL").unwrap()),
        );

        let text = transcriber
            .transcribe(Path::new(&std::env::var("MANWISE_TEST_WAV").unwrap()))
            .unwrap();

        println!("transcript: {text}");
        assert!(text.to_lowercase().contains("hello"));
    }
}
