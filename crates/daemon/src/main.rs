//! manwiseOS assistant: the main program.
//!
//! For now it only loads the config. Later it will run the voice loop.

use std::path::PathBuf;
use std::process::ExitCode;

/// Where the config lives on an installed manwiseOS system.
const DEFAULT_CONFIG_PATH: &str = "/etc/manwise/assistant.toml";

fn main() -> ExitCode {
    // Usage: manwise-assistant [CONFIG_PATH]
    let config_path = match std::env::args().nth(1) {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(DEFAULT_CONFIG_PATH),
    };

    let config = match manwise_config::load(&config_path) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("manwise-assistant: {err}");
            return ExitCode::FAILURE;
        }
    };

    println!("manwiseOS assistant started");
    println!("Config: {}", config_path.display());
    println!("Default LLM provider: {}", config.llm.default.name());

    ExitCode::SUCCESS
}
