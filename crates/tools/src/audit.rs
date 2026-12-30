//! The audit log: one line per tool call, so the user can always see
//! what the assistant did on the machine.
//!
//! Each line is a JSON object, which is easy to read and to search:
//! {"time":1767100000,"tool":"run_shell","arguments":{...},"decision":"approved","result":"ok"}
//!
//! Tool output is not logged: it can be large or contain private data.

use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Who allowed a tool call to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    /// A safe tool; it ran without asking.
    Auto,
    /// The user said yes on the keyboard.
    Approved,
    /// The user said yes by voice (anyone in the room could have said it).
    #[serde(rename = "approved_by_voice")]
    ApprovedByVoice,
    /// The user said no; the tool did not run.
    Denied,
}

/// One line of the audit log.
#[derive(Debug, Serialize)]
pub struct AuditEntry<'a> {
    /// Seconds since 1970-01-01 (UTC).
    pub time: u64,
    pub tool: &'a str,
    pub arguments: &'a Value,
    pub decision: Decision,
    /// "ok", "error: ...", or "not run".
    pub result: String,
}

impl<'a> AuditEntry<'a> {
    /// An entry stamped with the current time.
    pub fn now(tool: &'a str, arguments: &'a Value, decision: Decision, result: String) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        AuditEntry {
            time,
            tool,
            arguments,
            decision,
            result,
        }
    }
}

/// Appends entries to the audit log file.
pub struct AuditLog {
    path: PathBuf,
}

impl AuditLog {
    pub fn new(path: &Path) -> AuditLog {
        AuditLog {
            path: path.to_path_buf(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds one line to the log. The file is created readable only by its owner.
    pub fn record(&self, entry: &AuditEntry) -> io::Result<()> {
        let line = serde_json::to_string(entry)?;

        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.path)?;
        // `mode` only applies to new files; keep older logs private too.
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        writeln!(file, "{line}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn appends_one_json_line_per_entry() {
        let dir = std::env::temp_dir().join(format!("manwise-test-audit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = AuditLog::new(&dir.join("audit.log"));
        let arguments = json!({"command": "ls"});

        log.record(&AuditEntry::now(
            "run_shell",
            &arguments,
            Decision::Approved,
            "ok".to_string(),
        ))
        .unwrap();
        log.record(&AuditEntry::now(
            "run_shell",
            &arguments,
            Decision::Denied,
            "not run".to_string(),
        ))
        .unwrap();

        let text = fs::read_to_string(log.path()).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["tool"], "run_shell");
        assert_eq!(lines[0]["decision"], "approved");
        assert_eq!(lines[1]["decision"], "denied");
        assert_eq!(lines[1]["arguments"]["command"], "ls");
        fs::remove_dir_all(&dir).unwrap();
    }
}
