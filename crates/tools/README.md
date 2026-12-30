# tools

OS actions the AI can call.

| Tool          | Risk      | What it does |
|---------------|-----------|--------------|
| `system_info` | safe      | OS, hostname, uptime, memory, load, disk space |
| `read_file`   | safe      | Read a text file |
| `list_dir`    | safe      | List a folder |
| `run_shell`   | ask first | Run a shell command (60 s limit). Used for apt installs, settings, and everything else |

Safe tools run without asking. Every `run_shell` command needs the user's "yes".

Every call is written to the audit log (`audit.rs`): one JSON line with time, tool,
arguments, decision (auto, approved, denied) and result. Tool output is not logged.
