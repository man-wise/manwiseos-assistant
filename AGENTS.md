# AI agent guidelines: manwiseos-assistant

Every AI agent working on this repo must read this file first.

## What this repo is

The voice AI assistant of manwiseOS, written in Rust. It listens (ASR), thinks (LLM),
acts on the OS (tools), and speaks (TTS). See `README.md` and `docs/architecture.md`.

## Code style

- Write simple, readable code. No clever tricks, no macro magic, no deep generics.
- Small functions with clear names. Comment the "why", not the "what".
- Prefer the standard library and a few well-known crates. Ask before adding a new dependency.
- Run `cargo fmt` and `cargo clippy` before every commit. Fix all warnings.
- Add a test for every bug fix and for any logic that can be tested without hardware.

## Layout rules

- One job per crate (see the table in `README.md`). Do not mix audio code into `llm`, etc.
- `daemon` only wires crates together; real logic lives in the other crates.

## Safety rules (important)

This assistant has full access to a real machine. When you add or change a tool:

- Risky actions (delete, format, install, reboot, network or user changes) must ask the user first.
- Every tool call must be written to the audit log.
- Tools must stop when a person has taken control through the UI.
- Never hard-code secrets or API keys. The user enters their own key; it is never stored in the config file, sent to the LLM, or logged.

## Commits

- Small commits: one logical change each.
- Short message in the imperative, e.g. `Add audit log for tool calls`.
- The project builds and tests pass after every commit.

## Language

English only for now (code, comments, docs, and the spoken interface).
