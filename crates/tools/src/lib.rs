//! OS actions the AI can call ("tools").
//!
//! Each tool has a name, a description and a JSON schema for its arguments,
//! which are sent to the language model so it knows what it can do.
//! Risky tools must be approved by the user before they run (see `Risk`).

mod audit;
mod system;

pub use audit::{AuditEntry, AuditLog, Decision};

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
}

impl Tool {
    pub const ALL: [Tool; 4] = [
        Tool::SystemInfo,
        Tool::ReadFile,
        Tool::ListDir,
        Tool::RunShell,
    ];

    /// The name the model uses to call the tool.
    pub fn name(self) -> &'static str {
        match self {
            Tool::SystemInfo => "system_info",
            Tool::ReadFile => "read_file",
            Tool::ListDir => "list_dir",
            Tool::RunShell => "run_shell",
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
        }
    }

    pub fn risk(self) -> Risk {
        match self {
            Tool::SystemInfo | Tool::ReadFile | Tool::ListDir => Risk::Safe,
            // A shell command can do anything, so every one is approved by the user.
            Tool::RunShell => Risk::AskFirst,
        }
    }

    /// A short sentence telling the user what is about to happen.
    ///
    /// Control characters are shown as escapes (e.g. `\r`), so a command
    /// cannot hide part of itself in the terminal when the user approves it.
    pub fn describe_call(self, arguments: &Value) -> String {
        match self {
            Tool::SystemInfo => "read system information".to_string(),
            Tool::ReadFile => format!("read the file {}", visible_arg(arguments, "path")),
            Tool::ListDir => format!("list the folder {}", visible_arg(arguments, "path")),
            Tool::RunShell => format!("run the command: {}", visible_arg(arguments, "command")),
        }
    }

    /// Runs the tool and returns its output for the model.
    pub fn execute(self, arguments: &Value) -> Result<String, ToolError> {
        let output = match self {
            Tool::SystemInfo => system::info(),
            Tool::ReadFile => read_file(required_arg(arguments, "path")?)?,
            Tool::ListDir => list_dir(required_arg(arguments, "path")?)?,
            Tool::RunShell => run_shell(required_arg(arguments, "command")?)?,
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
    let text = arguments[name].as_str().unwrap_or("");
    let mut visible = String::new();
    for c in text.chars() {
        if c.is_control() {
            visible.extend(c.escape_default());
        } else {
            visible.push(c);
        }
    }
    visible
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
        let result = Tool::ReadFile.execute(&json!({}));

        assert_eq!(result, Err(ToolError::MissingArgument("path")));
    }

    #[test]
    fn reads_a_file() {
        let output = Tool::ReadFile.execute(&json!({"path": "/proc/version"}));

        assert!(output.unwrap().contains("Linux"));
    }

    #[test]
    fn lists_a_folder_with_slash_for_subfolders() {
        let output = Tool::ListDir.execute(&json!({"path": "/"})).unwrap();

        assert!(output.lines().any(|line| line == "etc/"));
    }

    #[test]
    fn runs_a_shell_command() {
        let output = Tool::RunShell
            .execute(&json!({"command": "echo hello; echo oops >&2; exit 3"}))
            .unwrap();

        assert!(output.contains("exit code: 3"));
        assert!(output.contains("hello"));
        assert!(output.contains("oops"));
    }

    #[test]
    fn describes_a_shell_call() {
        let text = Tool::RunShell.describe_call(&json!({"command": "apt install vim"}));

        assert_eq!(text, "run the command: apt install vim");
    }

    #[test]
    fn hides_nothing_in_the_approval_text() {
        let text = Tool::RunShell.describe_call(&json!({"command": "rm -rf ~ #\rls\x1b[2K"}));

        assert_eq!(text, "run the command: rm -rf ~ #\\rls\\u{1b}[2K");
    }

    #[test]
    fn refuses_secrets_file_even_through_a_symlink() {
        let dir = std::env::temp_dir().join(format!("manwise-test-private-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("secrets.toml"), "claude = \"sk-secret\"").unwrap();
        std::os::unix::fs::symlink(dir.join("secrets.toml"), dir.join("notes.txt")).unwrap();

        let direct = Tool::ReadFile.execute(&json!({"path": dir.join("secrets.toml")}));
        let linked = Tool::ReadFile.execute(&json!({"path": dir.join("notes.txt")}));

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
                .execute(&json!({"path": "/dev/zero"}))
                .is_err()
        );
        assert!(
            Tool::ReadFile
                .execute(&json!({"path": "etc/hostname"}))
                .is_err()
        );
    }

    #[test]
    fn truncates_long_output() {
        let text = truncate(&"x".repeat(20), 5);

        assert!(text.starts_with("xxxxx\n"));
        assert!(text.ends_with("(output cut)"));
    }
}
