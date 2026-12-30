# manwiseOS Assistant

The voice AI assistant that runs on manwiseOS. Written in Rust.

Users talk to it (ASR) and it talks back (TTS). It has full access to the OS through tools.

## Pipeline

```
Mic -> Wake word -> VAD -> ASR -> LLM (local or cloud) + tools -> TTS -> Speaker
```

## Crates

| Crate     | Job |
|-----------|-----|
| `daemon`  | Main binary. Runs the voice loop and starts at boot |
| `audio`   | Mic input, speaker output, wake word, voice activity detection |
| `asr`     | Speech-to-text (whisper.cpp) |
| `llm`     | Talks to the local model (llama.cpp) or a cloud model (hybrid) |
| `tts`     | Text-to-speech (Piper) |
| `tools`   | OS actions the AI can call: shell, files, services, network, power |
| `config`  | Settings file loading |
| `ui`      | Small text UI so a person can take control of the machine |

## Language

English only for now (ASR and TTS models are English).

## Status

Structure only. No code yet.

## Contributing with AI

AI agents must read [AGENTS.md](AGENTS.md) before making changes.

## License

Apache-2.0. See [LICENSE](LICENSE).
