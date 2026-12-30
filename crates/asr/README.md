# asr

Speech-to-text with [whisper.cpp](https://github.com/ggml-org/whisper.cpp).

```text
microphone -> arecord -> recording.wav -> whisper-cli -m <model> -> text
```

- `arecord` records 16 kHz mono WAV until it is stopped (with SIGINT, so the file is finished properly).
- Each recording goes into a fresh private folder (permissions 700), removed afterwards.
- Whisper's non-speech markers like `[BLANK_AUDIO]` are removed from the text.

Hands-free (`next_utterance`): raw audio from `arecord` goes through a simple loudness-based
voice activity detector (`vad.rs`) that finds the start and the end of a sentence; the sentence
is saved as a WAV and transcribed. `wake.rs` finds the wake word at the start of a sentence
(one wrong letter allowed, e.g. "men wise") and recognizes a clear spoken "yes".

The programs, the model and the wake word are set in the config (`[asr]`).
