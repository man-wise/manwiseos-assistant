# asr

Speech-to-text with [whisper.cpp](https://github.com/ggml-org/whisper.cpp).

```text
microphone -> arecord -> recording.wav -> whisper-cli -m <model> -> text
```

- `arecord` records 16 kHz mono WAV until it is stopped (with SIGINT, so the file is finished properly).
- Each recording goes into a fresh private folder (permissions 700), removed afterwards.
- Whisper's non-speech markers like `[BLANK_AUDIO]` are removed from the text.

The programs and the model are set in the config (`[asr]`).
