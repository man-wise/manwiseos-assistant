# Contributing to manwiseos-assistant

Thanks for helping! This guide is short on purpose.

## Before you start

- Read [AGENTS.md](AGENTS.md). It holds the code style and safety rules for everyone,
  people and AI agents alike.
- For a big change, open an issue first so we can agree on the approach.

## Development setup

You need Rust (the version is pinned in `rust-toolchain.toml`; `rustup` picks it up).

```bash
cargo build
cargo test
cargo run -- assistant.example.toml
```

## Before you open a pull request

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

CI runs the same checks and must pass.

## Pull requests

- Keep each pull request small and about one thing.
- Keep commits small, with short messages in the imperative: `Add audit log for tool calls`.
- Add tests for new logic and bug fixes.
- Update `CHANGELOG.md` (under "Unreleased") and the docs when behavior changes.
- Changes that touch OS access, tools, or API keys get an extra careful review (see [SECURITY.md](SECURITY.md)).

## License

By contributing, you agree that your contributions are licensed under the Apache-2.0 license.
