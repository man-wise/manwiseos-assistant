//! Speech-to-text: records the user's voice and turns it into text.
//!
//! ```text
//! microphone -> arecord -> recording.wav -> whisper-cli -> text
//! ```
//!
//! Two ways to record: push-to-talk (`start` / `stop`), or hands-free
//! (`next_utterance`), which listens until someone speaks and stops at the
//! next pause (see `vad`). `wake` checks for the wake word and spoken "yes".
//!
//! Recordings are written to a fresh private folder (permissions 700) that is
//! removed afterwards. The assistant runs as root, so a fixed path in /tmp
//! would let other users swap the file for a link.

mod vad;
pub mod wake;
mod wav;
mod workdir;

use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};
use vad::{FRAME_SAMPLES, Vad, VadEvent};
use workdir::WorkDir;

/// Whisper expects 16 kHz, 16-bit, mono audio.
const SAMPLE_RATE: &str = "16000";
const SAMPLE_RATE_HZ: u32 = 16000;

/// The arecord options for 16 kHz, 16-bit, mono audio.
const RECORD_FORMAT: [&str; 7] = ["-q", "-f", "S16_LE", "-c", "1", "-r", SAMPLE_RATE];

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
            .args(RECORD_FORMAT)
            .args(["-t", "wav"])
            .arg(dir.audio_file())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| AsrError::Start(self.program.display().to_string(), err))?;

        Ok(Recording { child, dir })
    }

    /// Hands-free: listens until someone speaks, and returns the recording
    /// when they pause. Returns `None` if nobody started speaking within
    /// `max_wait` (no limit if `None`).
    ///
    /// The microphone is only open during this call, so the assistant does
    /// not hear its own voice while it speaks.
    ///
    /// Known limit: `max_wait` is checked between audio frames, so a recorder
    /// that starts but never sends audio blocks this call.
    pub fn next_utterance(
        &self,
        max_wait: Option<Duration>,
    ) -> Result<Option<FinishedRecording>, AsrError> {
        let mut child = Command::new(&self.program)
            .args(RECORD_FORMAT)
            .args(["-t", "raw"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| AsrError::Start(self.program.display().to_string(), err))?;

        let result = match child.stdout.take() {
            Some(audio) => wait_for_utterance(audio, max_wait),
            None => Err(AsrError::Failed("no audio from the recorder".to_string())),
        };

        // Always stop and wait for the recorder, also on errors.
        let _ = child.kill();
        let _ = child.wait();

        let Some(samples) = result? else {
            return Ok(None);
        };
        let dir = WorkDir::create().map_err(|err| {
            AsrError::Failed(format!("cannot create a folder for the recording: {err}"))
        })?;
        wav::write_wav(&dir.audio_file(), &samples, SAMPLE_RATE_HZ)
            .map_err(|err| AsrError::Failed(format!("cannot save the recording: {err}")))?;
        Ok(Some(FinishedRecording { dir }))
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

/// Reads raw audio frames until the voice activity detector finds one
/// complete utterance. `None` if `max_wait` passes before speech starts.
fn wait_for_utterance(
    mut audio: ChildStdout,
    max_wait: Option<Duration>,
) -> Result<Option<Vec<i16>>, AsrError> {
    let started_at = Instant::now();
    let mut vad = Vad::new();
    let mut speaking = false;
    let mut bytes = vec![0u8; FRAME_SAMPLES * 2];

    loop {
        if audio.read_exact(&mut bytes).is_err() {
            return Err(AsrError::Failed(
                "the recorder stopped (no microphone?)".to_string(),
            ));
        }
        // Two bytes per sample, little-endian.
        let mut frame = Vec::with_capacity(FRAME_SAMPLES);
        for i in 0..FRAME_SAMPLES {
            frame.push(i16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]));
        }

        match vad.push(&frame) {
            VadEvent::Started => speaking = true,
            VadEvent::Finished(samples) => return Ok(Some(samples)),
            VadEvent::Nothing => {}
        }

        let waited_too_long = max_wait.is_some_and(|limit| started_at.elapsed() > limit);
        if !speaking && waited_too_long {
            return Ok(None);
        }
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

    /// Listens to a quiet room with the real microphone: nobody speaks,
    /// so it must give up after the wait time.
    #[test]
    #[ignore]
    fn live_next_utterance_times_out() {
        let recorder = Recorder::new(Path::new("arecord"));
        let started = Instant::now();

        let result = recorder
            .next_utterance(Some(Duration::from_secs(2)))
            .unwrap();

        assert!(result.is_none());
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    /// Hands-free path end to end. MANWISE_TEST_RECORDER is a script that
    /// prints raw 16 kHz speech saying "Hey Manwise, what time is it?".
    #[test]
    #[ignore]
    fn live_next_utterance_and_wake_word() {
        let recorder = Recorder::new(Path::new(&std::env::var("MANWISE_TEST_RECORDER").unwrap()));
        let transcriber = Transcriber::new(
            Path::new(&std::env::var("MANWISE_WHISPER").unwrap()),
            Path::new(&std::env::var("MANWISE_WHISPER_MODEL").unwrap()),
        );

        let recording = recorder.next_utterance(None).unwrap().unwrap();
        let text = transcriber.transcribe(&recording.path()).unwrap();

        println!("transcript: {text}");
        let command = wake::after_wake_word(&text, "manwise").unwrap();
        assert!(command.to_lowercase().contains("time"));
    }
}
