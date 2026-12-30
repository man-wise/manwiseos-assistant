//! OS actions the AI can call ("tools").
//!
//! Each tool has a name, a description and a JSON schema for its arguments,
//! which are sent to the language model so it knows what it can do.
//! Risky tools must be approved by the user before they run (see `Risk`).

mod audit;
mod memory_tools;
mod system;
pub mod terminal;

pub use audit::{AuditEntry, AuditLog, Decision};
pub use manwise_memory::Memory;

use serde_json::{Value, json};
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Longest tool output given back to the model, in characters.
/// Keeps big files or noisy commands from filling the model's context.
const MAX_OUTPUT_CHARS: usize = 8000;

/// Most bytes `read_file` reads from one file.
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// Most entries listed by `list_dir`.
const MAX_DIR_ENTRIES: usize = 200;

/// Seconds a shell command may run before it is stopped.
const SHELL_TIMEOUT_SECONDS: u32 = 60;

/// How careful we must be before running a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// Only reads information; runs without asking.
    Safe,
    /// Can change the system; the user must say yes first.
    AskFirst,
}

/// The tools the assistant can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    SystemInfo,
    ReadFile,
    ListDir,
    RunShell,
    MemorySave,
    MemorySearch,
    MemoryForget,
}

impl Tool {
    pub const ALL: [Tool; 7] = [
        Tool::SystemInfo,
        Tool::ReadFile,
        Tool::ListDir,
        Tool::RunShell,
        Tool::MemorySave,
        Tool::MemorySearch,
        Tool::MemoryForget,
    ];

    /// The name the model uses to call the tool.
    pub fn name(self) -> &'static str {
        match self {
            Tool::SystemInfo => "system_info",
            Tool::ReadFile => "read_file",
            Tool::ListDir => "list_dir",
            Tool::RunShell => "run_shell",
            Tool::MemorySave => "memory_save",
            Tool::MemorySearch => "memory_search",
            Tool::MemoryForget => "memory_forget",
        }
    }

    pub fn from_name(name: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|tool| tool.name() == name)
    }

    /// What the tool does, written for the model.
    pub fn description(self) -> &'static str {
        match self {
            Tool::SystemInfo => {
                "Get basic facts about this computer: OS, hostname, uptime, memory, load and disk space."
            }
            Tool::ReadFile => "Read a text file from this computer.",
            Tool::ListDir => "List the files and folders in a folder on this computer.",
            Tool::RunShell => {
                "Run a shell command on this computer (Debian Linux) and get its output. \
                 Use it to install packages with apt, change settings, or anything the other tools cannot do. \
                 The user is asked to approve every command."
            }
            Tool::MemorySave => {
                "Remember a lasting fact or preference for future conversations, \
                 e.g. the user's name, how they like answers, or what you installed. \
                 Save one fact per call, as a full sentence that is clear on its own, \
                 e.g. \"The user's name is Ali.\" Never save passwords or keys."
            }
            Tool::MemorySearch => {
                "Search your saved memories and notes for something from earlier."
            }
            Tool::MemoryForget => {
                "Delete saved memories that contain the given text, e.g. when the user asks you to forget something \
                 or a memory is wrong. The user is asked to approve."
            }
        }
    }

    /// JSON schema of the tool's arguments.
    pub fn parameters(self) -> Value {
        match self {
            Tool::SystemInfo => json!({"type": "object", "properties": {}}),
            Tool::ReadFile => json!({
                "type": "object",
                "properties": {"path": {"type": "string", "description": "Absolute path of the file"}},
                "required": ["path"]
            }),
            Tool::ListDir => json!({
                "type": "object",
                "properties": {"path": {"type": "string", "description": "Absolute path of the folder"}},
                "required": ["path"]
            }),
            Tool::RunShell => json!({
                "type": "object",
                "properties": {"command": {"type": "string", "description": "The shell command to run"}},
                "required": ["command"]
            }),
            Tool::MemorySave => json!({
                "type": "object",
                "properties": {"text": {"type": "string", "description": "The fact to remember, one sentence"}},
                "required": ["text"]
            }),
            Tool::MemorySearch => json!({
                "type": "object",
                "properties": {"query": {"type": "string", "description": "Words to search for"}},
                "required": ["query"]
            }),
            Tool::MemoryForget => json!({
                "type": "object",
                "properties": {"text": {"type": "string", "description": "Text the memories to delete contain"}},
                "required": ["text"]
            }),
        }
    }

    pub fn risk(self) -> Risk {
        match self {
            Tool::SystemInfo
            | Tool::ReadFile
            | Tool::ListDir
            | Tool::MemorySave
            | Tool::MemorySearch => Risk::Safe,
            // A shell command can do anything, so every one is approved by the user.
            Tool::RunShell => Risk::AskFirst,
            // Deleting memories cannot be undone, so the user sees the exact lines first.
            Tool::MemoryForget => Risk::AskFirst,
        }
    }

    /// A short sentence telling the user what is about to happen.
    ///
    /// Control characters are shown as escapes (e.g. `\r`), so a command
    /// cannot hide part of itself in the terminal when the user approves it.
    pub fn describe_call(self, arguments: &Value, memory: &Memory) -> String {
        match self {
            Tool::SystemInfo => "read system information".to_string(),
            Tool::ReadFile => format!("read the file {}", visible_arg(arguments, "path")),
            Tool::ListDir => format!("list the folder {}", visible_arg(arguments, "path")),
            Tool::RunShell => format!("run the command: {}", visible_arg(arguments, "command")),
            Tool::MemorySave => format!("remember: {}", visible_arg(arguments, "text")),
            Tool::MemorySearch => {
                format!("search memories for: {}", visible_arg(arguments, "query"))
            }
            Tool::MemoryForget => {
                memory_tools::describe_forget(memory, arguments["text"].as_str().unwrap_or(""))
            }
        }
    }

    /// Runs the tool and returns its output for the model.
    pub fn execute(self, arguments: &Value, memory: &Memory) -> Result<String, ToolError> {
        let output = match self {
            Tool::SystemInfo => system::info(),
            Tool::ReadFile => read_file(required_arg(arguments, "path")?)?,
            Tool::ListDir => list_dir(required_arg(arguments, "path")?)?,
            Tool::RunShell => run_shell(required_arg(arguments, "command")?)?,
            Tool::MemorySave => memory_tools::save(memory, required_arg(arguments, "text")?)?,
            Tool::MemorySearch => memory_tools::search(memory, required_arg(arguments, "query")?)?,
            Tool::MemoryForget => memory_tools::forget(memory, required_arg(arguments, "text")?)?,
        };
        Ok(truncate(&output, MAX_OUTPUT_CHARS))
    }
}

/// Things that can go wrong when running a tool.
/// The message is given back to the model, so it can try something else.
#[derive(Debug, PartialEq, Eq)]
pub enum ToolError {
    MissingArgument(&'static str),
    Failed(String),
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ToolError::MissingArgument(name) => write!(f, "missing argument '{name}'"),
            ToolError::Failed(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for ToolError {}

/// A text argument made safe to show in a terminal: control characters
/// (carriage return, escape codes, new lines, ...) are written as escapes.
fn visible_arg(arguments: &Value, name: &str) -> String {
    terminal::one_line(arguments[name].as_str().unwrap_or(""))
}

/// A text argument that must be present and not empty.
fn required_arg<'a>(arguments: &'a Value, name: &'static str) -> Result<&'a str, ToolError> {
    match arguments[name].as_str() {
        Some(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(ToolError::MissingArgument(name)),
    }
}

/// Checks a path given by the model and returns its real location
/// (symlinks resolved). Private files such as API keys are refused.
fn checked_path(path: &str) -> Result<PathBuf, ToolError> {
    if !Path::new(path).is_absolute() {
        return Err(ToolError::Failed(format!("{path} is not an absolute path")));
    }
    let real = fs::canonicalize(path)
        .map_err(|err| ToolError::Failed(format!("cannot open {path}: {err}")))?;
    if is_private(&real) {
        return Err(ToolError::Failed(format!(
            "{path} is private and cannot be read"
        )));
    }
    Ok(real)
}

/// Files the model must never see: the user's API keys, password hashes
/// and SSH keys. Anything read can end up at a cloud provider.
fn is_private(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if name == "secrets.toml" || name == "secrets.toml.tmp" {
        return true;
    }
    if path == Path::new("/etc/shadow") || path == Path::new("/etc/gshadow") {
        return true;
    }
    path.components().any(|part| part.as_os_str() == ".ssh")
}

fn read_file(path: &str) -> Result<String, ToolError> {
    let real = checked_path(path)?;

    // Only regular files: devices like /dev/zero or pipes could fill
    // the memory or block forever.
    let is_file = fs::metadata(&real)
        .map(|meta| meta.is_file())
        .unwrap_or(false);
    if !is_file {
        return Err(ToolError::Failed(format!("{path} is not a regular file")));
    }

    let file = fs::File::open(&real)
        .map_err(|err| ToolError::Failed(format!("cannot read {path}: {err}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|err| ToolError::Failed(format!("cannot read {path}: {err}")))?;

    // Show binary files as text with replacement characters instead of failing.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn list_dir(path: &str) -> Result<String, ToolError> {
    let real = checked_path(path)?;
    let entries = fs::read_dir(&real)
        .map_err(|err| ToolError::Failed(format!("cannot list {path}: {err}")))?;

    let mut names = Vec::new();
    for entry in entries.flatten() {
        let mut name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() {
            name.push('/');
        }
        names.push(name);
    }
    names.sort();

    let total = names.len();
    if total == 0 {
        return Ok("(empty folder)".to_string());
    }
    names.truncate(MAX_DIR_ENTRIES);
    let mut output = names.join("\n");
    if total > MAX_DIR_ENTRIES {
        output.push_str(&format!("\n... and {} more", total - MAX_DIR_ENTRIES));
    }
    Ok(output)
}

/// Runs `command` with `sh -c`, stopped after `SHELL_TIMEOUT_SECONDS` by `timeout`
/// (and killed 5 seconds later if it ignores the stop signal).
fn run_shell(command: &str) -> Result<String, ToolError> {
    let output = Command::new("timeout")
        .args(["--kill-after=5", &SHELL_TIMEOUT_SECONDS.to_string()])
        .args(["sh", "-c", command])
        // Nobody can answer prompts (stdin is empty), so tell apt not to ask.
        .env("DEBIAN_FRONTEND", "noninteractive")
        .output()
        .map_err(|err| ToolError::Failed(format!("cannot start the shell: {err}")))?;

    let exit = match output.status.code() {
        // `timeout` exits with 124 when it had to stop the command.
        Some(124) => format!("stopped after {SHELL_TIMEOUT_SECONDS} seconds"),
        Some(code) => code.to_string(),
        None => "killed by a signal".to_string(),
    };

    Ok(format!(
        "exit code: {exit}\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout).trim_end(),
        String::from_utf8_lossy(&output.stderr).trim_end()
    ))
}

/// Cuts `text` to at most `max` characters and says so.
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max).collect();
    cut.push_str("\n... (output cut)");
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A memory in a folder that is never created (for tools that do not use it).
    fn no_memory() -> Memory {
        Memory::new(Path::new("/nonexistent/manwise-memory"))
    }

    /// A fresh, empty memory folder for one test.
    fn temp_memory(name: &str) -> Memory {
        let dir =
            std::env::temp_dir().join(format!("manwise-test-tm-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Memory::new(&dir)
    }

    #[test]
    fn names_round_trip() {
        for tool in Tool::ALL {
            assert_eq!(Tool::from_name(tool.name()), Some(tool));
        }
    }

    #[test]
    fn only_shell_needs_approval() {
        assert_eq!(Tool::RunShell.risk(), Risk::AskFirst);
        assert_eq!(Tool::ReadFile.risk(), Risk::Safe);
    }

    #[test]
    fn missing_argument_is_an_error() {
        let result = Tool::ReadFile.execute(&json!({}), &no_memory());

        assert_eq!(result, Err(ToolError::MissingArgument("path")));
    }

    #[test]
    fn reads_a_file() {
        let output = Tool::ReadFile.execute(&json!({"path": "/proc/version"}), &no_memory());

        assert!(output.unwrap().contains("Linux"));
    }

    #[test]
    fn lists_a_folder_with_slash_for_subfolders() {
        let output = Tool::ListDir
            .execute(&json!({"path": "/"}), &no_memory())
            .unwrap();

        assert!(output.lines().any(|line| line == "etc/"));
    }

    #[test]
    fn runs_a_shell_command() {
        let output = Tool::RunShell
            .execute(
                &json!({"command": "echo hello; echo oops >&2; exit 3"}),
                &no_memory(),
            )
            .unwrap();

        assert!(output.contains("exit code: 3"));
        assert!(output.contains("hello"));
        assert!(output.contains("oops"));
    }

    #[test]
    fn describes_a_shell_call() {
        let text =
            Tool::RunShell.describe_call(&json!({"command": "apt install vim"}), &no_memory());

        assert_eq!(text, "run the command: apt install vim");
    }

    #[test]
    fn hides_nothing_in_the_approval_text() {
        let text = Tool::RunShell
            .describe_call(&json!({"command": "rm -rf ~ #\rls\x1b[2K"}), &no_memory());

        assert_eq!(text, "run the command: rm -rf ~ #\\u{d}ls\\u{1b}[2K");
    }

    #[test]
    fn refuses_secrets_file_even_through_a_symlink() {
        let dir = std::env::temp_dir().join(format!("manwise-test-private-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("secrets.toml"), "claude = \"sk-secret\"").unwrap();
        std::os::unix::fs::symlink(dir.join("secrets.toml"), dir.join("notes.txt")).unwrap();

        let direct =
            Tool::ReadFile.execute(&json!({"path": dir.join("secrets.toml")}), &no_memory());
        let linked = Tool::ReadFile.execute(&json!({"path": dir.join("notes.txt")}), &no_memory());

        assert!(direct.is_err());
        assert!(linked.is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_ssh_keys_and_password_hashes() {
        assert!(is_private(Path::new("/home/user/.ssh/id_ed25519")));
        assert!(is_private(Path::new("/etc/shadow")));
        assert!(!is_private(Path::new("/etc/hostname")));
    }

    #[test]
    fn refuses_devices_and_relative_paths() {
        assert!(
            Tool::ReadFile
                .execute(&json!({"path": "/dev/zero"}), &no_memory())
                .is_err()
        );
        assert!(
            Tool::ReadFile
                .execute(&json!({"path": "etc/hostname"}), &no_memory())
                .is_err()
        );
    }

    #[test]
    fn memory_tools_save_search_and_forget() {
        let memory = temp_memory("roundtrip");

        let saved = Tool::MemorySave.execute(&json!({"text": "The user likes jazz"}), &memory);
        let found = Tool::MemorySearch.execute(&json!({"query": "jazz"}), &memory);
        let asked = Tool::MemoryForget.describe_call(&json!({"text": "jazz"}), &memory);
        let forgot = Tool::MemoryForget.execute(&json!({"text": "jazz"}), &memory);
        let after = Tool::MemorySearch.execute(&json!({"query": "jazz"}), &memory);

        assert!(saved.unwrap().contains("The user likes jazz"));
        assert!(found.unwrap().contains("likes jazz"));
        assert!(asked.contains("forget these memories") && asked.contains("likes jazz"));
        assert!(forgot.unwrap().starts_with("Forgot:"));
        assert_eq!(after.unwrap(), "No matching memories.");
        fs::remove_dir_all(memory.dir()).unwrap();
    }

    #[test]
    fn forgetting_needs_approval() {
        assert_eq!(Tool::MemoryForget.risk(), Risk::AskFirst);
        assert_eq!(Tool::MemorySave.risk(), Risk::Safe);
    }

    #[test]
    fn truncates_long_output() {
        let text = truncate(&"x".repeat(20), 5);

        assert!(text.starts_with("xxxxx\n"));
        assert!(text.ends_with("(output cut)"));
    }
}
