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
