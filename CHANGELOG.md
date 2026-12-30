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
