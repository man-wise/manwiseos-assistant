# tts

Text-to-speech with [Piper](https://github.com/OHF-Voice/piper1-gpl).

```text
answer text -> piper -m <voice.onnx> -f - -> aplay
```

Piper writes a WAV stream to its stdout, which goes straight into `aplay`. No temporary files.
The player is called with `-q`, like `aplay -q`.
Markdown symbols are removed before speaking. The voice and programs are set in the config (`[tts]`).
