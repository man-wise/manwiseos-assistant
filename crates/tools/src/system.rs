//! The `system_info` tool: basic facts about this computer.

use std::fs;
use std::process::Command;

/// Collects OS, hostname, uptime, memory, load and disk space as plain text.
/// Missing pieces are skipped, so this never fails.
pub fn info() -> String {
    let mut lines = Vec::new();

    if let Some(os) = os_name() {
        lines.push(format!("OS: {os}"));
    }
    if let Ok(hostname) = fs::read_to_string("/proc/sys/kernel/hostname") {
        lines.push(format!("Hostname: {}", hostname.trim()));
    }
    if let Some(uptime) = uptime() {
        lines.push(format!("Uptime: {uptime}"));
    }
    if let Some(memory) = memory() {
        lines.push(format!("Memory: {memory}"));
    }
    if let Ok(load) = fs::read_to_string("/proc/loadavg") {
        let load: Vec<&str> = load.split_whitespace().take(3).collect();
        lines.push(format!("Load (1, 5, 15 min): {}", load.join(" ")));
    }
    if let Some(disk) = disk() {
        lines.push(format!("Disk:\n{disk}"));
    }

    lines.join("\n")
}

/// PRETTY_NAME from /etc/os-release, e.g. "Debian GNU/Linux 13 (trixie)".
fn os_name() -> Option<String> {
    let text = fs::read_to_string("/etc/os-release").ok()?;
    let line = text.lines().find(|line| line.starts_with("PRETTY_NAME="))?;
    Some(line["PRETTY_NAME=".len()..].trim_matches('"').to_string())
}

/// Uptime from /proc/uptime as "2 h 5 min".
fn uptime() -> Option<String> {
    let text = fs::read_to_string("/proc/uptime").ok()?;
    let seconds: f64 = text.split_whitespace().next()?.parse().ok()?;
    let minutes = (seconds / 60.0) as u64;
    Some(format!("{} h {} min", minutes / 60, minutes % 60))
}

/// Total and available memory from /proc/meminfo, in GB.
fn memory() -> Option<String> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let total = meminfo_kb(&text, "MemTotal:")?;
    let available = meminfo_kb(&text, "MemAvailable:")?;
    Some(format!(
        "{:.1} GB available of {:.1} GB",
        kb_to_gb(available),
        kb_to_gb(total)
    ))
}

/// One value (in kB) from /proc/meminfo, e.g. the "MemTotal:" line.
fn meminfo_kb(text: &str, key: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with(key))?;
    line[key.len()..].split_whitespace().next()?.parse().ok()
}

fn kb_to_gb(kb: u64) -> f64 {
    kb as f64 / 1024.0 / 1024.0
}

/// Disk space of the root filesystem, as shown by `df -h /`.
fn disk() -> Option<String> {
    let output = Command::new("df").args(["-h", "/"]).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_meminfo_values() {
        let text = "MemTotal:       32000000 kB\nMemAvailable:   16000000 kB\n";

        assert_eq!(meminfo_kb(text, "MemTotal:"), Some(32000000));
        assert_eq!(meminfo_kb(text, "MemAvailable:"), Some(16000000));
        assert_eq!(meminfo_kb(text, "SwapTotal:"), None);
    }

    #[test]
    fn info_has_basic_facts() {
        let text = info();

        assert!(text.contains("Hostname:"));
        assert!(text.contains("Memory:"));
    }
}
