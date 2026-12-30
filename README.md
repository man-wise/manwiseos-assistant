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

## Build and run

```bash
cargo build
cargo run -- assistant.example.toml
```

Without an argument, the config is read from `/etc/manwise/assistant.toml`.

For now the assistant is a text chat in the terminal (voice comes later).
Chat commands: `/use <provider>`, `/reset`, `/help`, `/quit`.

### Local model

The `local` provider talks to a llama.cpp server on `127.0.0.1:8080`:

```bash
llama-server -m <model.gguf> --host 127.0.0.1 --port 8080 --jinja
```

### API keys

Cloud providers (claude, openai, gemini) need your own API key:

```bash
cargo run -- set-key claude assistant.example.toml
```

The key is saved in `secrets.toml` next to the config file (permissions `600`, ignored by git).

## Status

Milestone 2: text chat with a local or cloud LLM. No voice or OS tools yet.

## Contributing with AI

AI agents must read [AGENTS.md](AGENTS.md) before making changes.

## License

Apache-2.0. See [LICENSE](LICENSE).
