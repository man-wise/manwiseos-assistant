# Architecture

## Main ideas

- Hybrid AI: a small local LLM (llama.cpp) for simple and private tasks, a cloud LLM for hard tasks.
- Full OS access through tools. Risky actions (delete, format, reboot, network changes) need a spoken "yes".
- The assistant installs what it needs itself. The OS ships almost empty; when a job needs
  a package or tool, the assistant installs it with `apt` (after asking the user).
- Every tool call is written to an audit log.
- A person can take control at any time through the small UI (`crates/ui`).
  While a person has control, the assistant does not run any tools.
- Spoken language: English only for now.

## Pipeline

```
Mic -> Wake word -> VAD -> ASR -> LLM (local or cloud) + tools -> TTS -> Speaker
                                         |
                                         v
                       OS tools: shell, files, packages, services, network, power
```

## LLM providers

The assistant supports many providers through two kinds of API:

| Kind        | Covers |
|-------------|--------|
| `openai`    | Any OpenAI-compatible API: local llama.cpp server, Ollama, OpenAI, OpenRouter, Groq, Gemini (OpenAI-compatible endpoint), and more |
| `anthropic` | Claude (Anthropic API) |

Providers are listed in the config file. One of them is the default; others can be chosen per task.
API keys are never stored in the config, only the name of the environment variable that holds them.

## GPU or CPU

Local models run on the GPU when there is one, otherwise on the CPU.
llama.cpp is built with the Vulkan backend, which works on NVIDIA, AMD and Intel GPUs
and falls back to the CPU automatically when no GPU is found.
