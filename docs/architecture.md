# Architecture

## Main ideas

- Hybrid AI: a small local LLM (llama.cpp) for simple and private tasks, a cloud LLM for hard tasks.
- The assistant owns the machine: it runs as root (a system service) and has full OS access through tools. Risky actions (delete, format, reboot, network changes) need a spoken "yes".
- The assistant installs what it needs itself. The OS ships almost empty; when a job needs
  a package or tool, the assistant installs it with `apt` (after asking the user).
- Every tool call is written to an audit log, before the tool runs. If the log cannot be
  written, the tool does not run.
- A person can take control at any time through the screen UI (the manwiseos-ui repository).
  While a person has control, the assistant does not run any tools.
- Long-term memory: lasting facts and preferences in `MEMORY.md` (plain Markdown, one dated
  line each), given to the model every turn as data, not instructions. Secrets are never saved.
  With a cloud provider, the memories are sent to it on every turn.
- Spoken language: English only for now.

## Pipeline

```
Mic -> Wake word -> VAD -> ASR -> LLM (local or cloud) + tools -> TTS -> Speaker
                                         |
                                         v
                       OS tools: shell, files, packages, services, network, power
```

## LLM providers

These providers are built in. Their API addresses are part of the code, so users only enter a key:

| Where | Providers | API kind |
|-------|-----------|----------|
| Cloud (API key) | `claude` | Anthropic |
| Cloud (API key) | `openai`, `gemini`, `openrouter`, `xai`, `deepseek`, `mistral`, `groq`, `together`, `fireworks`, `moonshot` | OpenAI-compatible |
| This computer | `local` (built-in llama.cpp), `ollama`, `lmstudio` | OpenAI-compatible |

`custom` is for any other OpenAI-compatible server (vLLM, LiteLLM, a company gateway): the user
types its address once (`[llm] custom_url`), and an API key only if the server needs one.

The config file chooses the default provider and, optionally, a model per provider.

## API keys

- The user enters their own API key. No key is ever built into the code or the OS image.
- Today: `manwise-assistant set-key <provider>` asks for the key (hidden while typing).
- Keys can also be entered on the setup screen (manwiseos-ui), which passes them to
  `manwise-assistant setup-apply` on stdin.
  Not by voice: keys are awkward to spell and can be overheard.
- Keys are stored in `secrets.toml` next to the config (`/etc/manwise/secrets.toml`),
  readable only by its owner (permissions `600`).
- Keys are never sent to the LLM and never written to logs.

## GPU or CPU

Local models run on the GPU when there is one, otherwise on the CPU.
llama.cpp is built with the Vulkan backend, which works on NVIDIA, AMD and Intel GPUs
and falls back to the CPU automatically when no GPU is found.
