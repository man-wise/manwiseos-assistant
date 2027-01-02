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
| `memory`  | Long-term memory: facts and preferences kept between conversations |
| `config`  | Settings file loading |

### Speech

With `[tts] enabled = true`, every answer is also spoken with [Piper](https://github.com/OHF-Voice/piper1-gpl)
and played with `aplay`. `/mute` turns speech off and on. You need Piper and a voice, e.g.:

```bash
python3 -m venv ~/piper && ~/piper/bin/pip install piper-tts
# voice: en_US-lessac-medium.onnx and .onnx.json from huggingface.co/rhasspy/piper-voices
```

Then set `piper` and `voice` in the `[tts]` section of the config.

### Listening (push-to-talk)

With `[asr] enabled = true`, press Enter on an empty line, speak, and press Enter again.
The recording is turned into text with [whisper.cpp](https://github.com/ggml-org/whisper.cpp)
(`whisper-cli`) and sent to the assistant. You need `whisper-cli` and a model, e.g.
`ggml-base.en.bin` from huggingface.co/ggerganov/whisper.cpp; set `whisper` and `model`
in the `[asr]` section of the config.

### Hands-free

`manwise-assistant listen` needs no keyboard. Say the wake word first:
"Hey Manwise, what time is it?" (or "Hey Manwise", wait for "Yes?", then speak).
The end of your sentence is found automatically by a pause. Only speech that starts with the
wake word is used; everything else is ignored. Risky actions are read out loud and need a clear
spoken "yes". The microphone is closed while the assistant speaks, so it never hears itself.
Needs `[asr]` (and `[tts]` for spoken answers); the wake word is `[asr] wake_word`.

### Setup

The setup screen is a separate program, in the
[manwiseos-ui](https://github.com/man-wise/manwiseos-ui) repository. It asks how the assistant
should think: a local model (a model name or Hugging Face link, and whether to download it now)
or a cloud AI with your API key. It passes the answers to `manwise-assistant setup-apply`, as one
JSON object on stdin (the key never appears on a command line):

```json
{"kind": "cloud", "provider": "claude", "model": "", "key": "<your key>"}
{"kind": "local", "model": "owner/repo/file.gguf", "download_now": true}
```

To enter a key by hand, use `manwise-assistant set-key <provider>` (it hides the key), so the
key never ends up in your shell history.

To fill its model list, the setup screen runs `manwise-assistant list-models <provider>`, which
asks the provider which models it offers (`GET /models`) and prints one per line. A key that is
not saved yet can be piped in on stdin. Keys are hidden in any error message.

`setup-apply` checks the answers and writes the config, `secrets.toml` and `model.conf`
(the local model choice). On a problem it prints a message and exits with an error. The default local model is downloaded from a
fixed version and checked; a model you type yourself is downloaded without a checksum.

### Memory

The assistant has a long-term memory (`[memory] dir` in the config, default
`/var/lib/manwise/memory`). It saves lasting facts and preferences to `MEMORY.md`, one dated
line each; you can read and edit this file. Its content is given to the model at the start of
every turn, marked as facts, not instructions. Other `.md` files in that folder are searchable
notes. Deleting memories asks you first and shows the exact lines. Text that looks like a
password or key is never saved. Every save is shown on screen (`[tool] remember: ...`).
With a cloud provider (claude, openai, gemini), the saved memories are sent to that provider
on every turn.

## Language

English only for now (ASR and TTS models are English).

## Build and run

```bash
cargo build
cargo run -- assistant.example.toml
```

Without an argument, the config is read from `/etc/manwise/assistant.toml`.

For now the assistant is a text chat in the terminal (voice comes later).
Chat commands: `/use <provider>`, `/mute`, `/reset`, `/help`, `/quit`.

The assistant can use OS tools (see `crates/tools`). Reading information runs on its own;
every shell command is shown first and runs only if you answer `y`.
All tool calls are written to the audit log (`audit_log` in the config).
If the log cannot be written, no tool runs. The default `/var/log/manwise/` folder must exist
and be writable by the assistant (the manwiseOS image will create it).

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

Milestone 7: hands-free voice control with a wake word, or typing and push-to-talk. The assistant answers out loud, uses OS tools (with approval and an audit log) and remembers things. The bootable OS image comes next.

## Contributing with AI

AI agents must read [AGENTS.md](AGENTS.md) before making changes.

## License

Apache-2.0. See [LICENSE](LICENSE).
