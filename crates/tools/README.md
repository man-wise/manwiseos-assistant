# tools

OS actions the AI can call.

| Tool          | Risk      | What it does |
|---------------|-----------|--------------|
| `system_info` | safe      | OS, hostname, uptime, memory, load, disk space |
| `read_file`   | safe      | Read a text file |
| `list_dir`    | safe      | List a folder |
| `run_shell`   | ask first | Run a shell command (60 s limit). Used for apt installs, settings, and everything else |
| `memory_save` | safe      | Save a lasting fact or preference to long-term memory |
| `memory_search` | safe    | Search saved memories and notes |
| `memory_forget` | ask first | Delete memories; the user sees the exact lines first |

Safe tools run without asking. Every `run_shell` and `memory_forget` call needs the user's "yes".

Every call is written to the audit log (`audit.rs`): one JSON line with time, tool,
arguments, decision (auto, approved, denied) and result. Tool output is not logged.
