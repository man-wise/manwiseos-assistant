//! Voice activity detection: finds where speech starts and ends in a stream
//! of audio frames, using loudness only.
//!
//! The first frames measure the room's noise level. Speech starts when a few
//! frames in a row are clearly louder than that, and ends after a pause.
//! A short piece of audio from just before the start is kept, so the first
//! word is not cut off.

use std::collections::VecDeque;

/// Samples per frame: 30 ms at 16 kHz.
pub const FRAME_SAMPLES: usize = 480;

/// Frames used to measure the noise level (300 ms).
const CALIBRATION_FRAMES: usize = 10;
/// Loud frames in a row that start speech (90 ms).
const START_FRAMES: usize = 3;
/// Quiet frames in a row that end speech (750 ms).
const END_FRAMES: usize = 25;
/// Frames kept from before the start (300 ms).
const PRE_ROLL_FRAMES: usize = 10;
/// Longest utterance (15 s); longer speech is cut here.
const MAX_SPEECH_FRAMES: usize = 500;
/// Speech must be this many times louder than the noise.
const NOISE_FACTOR: f64 = 3.0;
/// Lowest loudness that can count as speech, for very quiet rooms
/// (an RMS of 300 is about -40 dBFS; tune it if quiet speakers are missed).
const MIN_THRESHOLD: f64 = 300.0;

/// What happened after a frame was added.
#[derive(Debug, PartialEq)]
pub enum VadEvent {
    /// Nothing new.
    Nothing,
    /// Speech just started.
    Started,
    /// Speech ended; here are all its samples.
    Finished(Vec<i16>),
}

pub struct Vad {
    /// Loudness of each calibration frame so far.
    noise_levels: Vec<f64>,
    /// Loudness above which a frame counts as speech (set after calibration).
    threshold: f64,
    /// Recent frames from before speech started.
    pre_roll: VecDeque<Vec<i16>>,
    /// Samples of the current utterance (empty while waiting for speech).
    speech: Vec<i16>,
    in_speech: bool,
    speech_frames: usize,
    loud_run: usize,
    quiet_run: usize,
}

impl Vad {
    pub fn new() -> Vad {
        Vad {
            noise_levels: Vec::new(),
            threshold: MIN_THRESHOLD,
            pre_roll: VecDeque::new(),
            speech: Vec::new(),
            in_speech: false,
            speech_frames: 0,
            loud_run: 0,
            quiet_run: 0,
        }
    }

    /// Adds one frame of `FRAME_SAMPLES` samples.
    pub fn push(&mut self, frame: &[i16]) -> VadEvent {
        let level = loudness(frame);

        if self.noise_levels.len() < CALIBRATION_FRAMES {
            self.noise_levels.push(level);
            if self.noise_levels.len() == CALIBRATION_FRAMES {
                self.threshold = threshold_for(&self.noise_levels);
            }
            self.remember(frame);
            return VadEvent::Nothing;
        }

        let loud = level > self.threshold;
        if self.in_speech {
            self.continue_speech(frame, loud)
        } else {
            self.wait_for_speech(frame, loud)
        }
    }

    fn wait_for_speech(&mut self, frame: &[i16], loud: bool) -> VadEvent {
        self.remember(frame);
        self.loud_run = if loud { self.loud_run + 1 } else { 0 };
        if self.loud_run < START_FRAMES {
            return VadEvent::Nothing;
        }

        // Speech starts: take the remembered frames (they include the loud ones).
        self.in_speech = true;
        self.quiet_run = 0;
        for old in self.pre_roll.drain(..) {
            self.speech.extend_from_slice(&old);
            self.speech_frames += 1;
        }
        VadEvent::Started
    }

    fn continue_speech(&mut self, frame: &[i16], loud: bool) -> VadEvent {
        self.speech.extend_from_slice(frame);
        self.speech_frames += 1;
        self.quiet_run = if loud { 0 } else { self.quiet_run + 1 };

        if self.quiet_run >= END_FRAMES || self.speech_frames >= MAX_SPEECH_FRAMES {
            return VadEvent::Finished(self.finish());
        }
        VadEvent::Nothing
    }

    /// Returns the utterance and gets ready for the next one.
    fn finish(&mut self) -> Vec<i16> {
        self.in_speech = false;
        self.speech_frames = 0;
        self.loud_run = 0;
        self.quiet_run = 0;
        std::mem::take(&mut self.speech)
    }

    /// Keeps the last few frames for the pre-roll.
    fn remember(&mut self, frame: &[i16]) {
        self.pre_roll.push_back(frame.to_vec());
        if self.pre_roll.len() > PRE_ROLL_FRAMES {
            self.pre_roll.pop_front();
        }
    }
}

impl Default for Vad {
    fn default() -> Vad {
        Vad::new()
    }
}

/// Root mean square of the samples: how loud the frame is.
fn loudness(frame: &[i16]) -> f64 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f64 = frame.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum / frame.len() as f64).sqrt()
}

/// The speech threshold from the calibration frames. The quietest frame is
/// used as the noise level, so speaking during calibration does not raise it.
fn threshold_for(noise_levels: &[f64]) -> f64 {
    let quietest = noise_levels.iter().cloned().fold(f64::MAX, f64::min);
    (quietest * NOISE_FACTOR).max(MIN_THRESHOLD)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(amplitude: i16) -> Vec<i16> {
        // A square wave: loudness equals the amplitude.
        (0..FRAME_SAMPLES)
            .map(|i| if i % 2 == 0 { amplitude } else { -amplitude })
            .collect()
    }

    /// Feeds frames and returns every event that is not `Nothing`.
    fn feed(vad: &mut Vad, frames: &[Vec<i16>]) -> Vec<VadEvent> {
        frames
            .iter()
            .map(|f| vad.push(f))
            .filter(|e| *e != VadEvent::Nothing)
            .collect()
    }

    fn frames(amplitude: i16, count: usize) -> Vec<Vec<i16>> {
        vec![frame(amplitude); count]
    }

    #[test]
    fn finds_one_utterance_with_pre_roll() {
        let mut vad = Vad::new();
        let mut audio = frames(50, 20); // room noise
        audio.extend(frames(5000, 20)); // speech
        audio.extend(frames(50, 30)); // pause

        let events = feed(&mut vad, &audio);

        assert_eq!(events[0], VadEvent::Started);
        let VadEvent::Finished(samples) = &events[1] else {
            panic!("expected a finished utterance");
        };
        // pre-roll + speech + the pause that ended it
        let frame_count = samples.len() / FRAME_SAMPLES;
        assert!((20 + END_FRAMES..=PRE_ROLL_FRAMES + 20 + END_FRAMES).contains(&frame_count));
    }

    #[test]
    fn noise_alone_is_not_speech() {
        let mut vad = Vad::new();

        let events = feed(&mut vad, &frames(200, 200));

        assert!(events.is_empty());
    }

    #[test]
    fn a_short_click_is_not_speech() {
        let mut vad = Vad::new();
        let mut audio = frames(50, 20);
        audio.extend(frames(8000, START_FRAMES - 1));
        audio.extend(frames(50, 50));

        assert!(feed(&mut vad, &audio).is_empty());
    }

    #[test]
    fn long_speech_is_cut_at_the_maximum() {
        let mut vad = Vad::new();
        let mut audio = frames(50, CALIBRATION_FRAMES);
        audio.extend(frames(5000, MAX_SPEECH_FRAMES + 50));

        let events = feed(&mut vad, &audio);

        assert!(matches!(events[1], VadEvent::Finished(_)));
    }

    #[test]
    fn speaking_during_calibration_does_not_raise_the_threshold() {
        let mut levels = vec![4000.0; CALIBRATION_FRAMES];
        levels[3] = 60.0;

        assert_eq!(threshold_for(&levels), MIN_THRESHOLD);
    }
}
