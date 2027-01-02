# Changelog

All notable changes to this project are listed here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Cargo workspace with `config` and `daemon` crates.
- Config file: default provider and optional model per provider.
- Built-in providers with fixed API addresses: local (llama.cpp), Claude, OpenAI, Gemini.
- `set-key` command: the user enters their own API key, stored in `secrets.toml` (permissions 600).
- `llm` crate: chat with OpenAI-compatible APIs (llama.cpp, OpenAI, Gemini) and Claude.
- Text chat in the terminal with conversation history and `/use`, `/reset`, `/quit` commands.
- `tools` crate: `system_info`, `read_file`, `list_dir` and `run_shell`. Private files are never readable.
- Tool calling for all providers, and an agent loop: shell commands need the user's "y".
- Audit log: one JSON line per tool call, written before the tool runs (`[tools] audit_log`).
- Long-term memory (`memory` crate, `[memory] dir`): `memory_save`, `memory_search` and
  `memory_forget` tools; saved memories are given to the model every turn.
- Spoken answers with Piper (`tts` crate, `[tts]` config) and a `/mute` command.
- 15 providers: Claude, OpenAI, Gemini, OpenRouter, xAI, DeepSeek, Mistral, Groq, Together,
  Fireworks, Moonshot, the built-in llama.cpp, Ollama, LM Studio, and a custom
  OpenAI-compatible endpoint (`[llm] custom_url`).
- `manwise-assistant list-models <provider>`: the models a provider offers, for the model picker.
- API keys are hidden in provider error messages (some providers repeat a wrong key in full).
- `manwise-assistant setup-apply`: saves the setup answers (local model and download choice,
  or a cloud AI with an API key) sent as JSON on stdin by the setup screen (manwiseos-ui).
- Push-to-talk listening with arecord and whisper.cpp (`asr` crate, `[asr]` config).
- Hands-free mode (`manwise-assistant listen`): wake word, automatic end of speech,
  spoken approval for risky actions.
