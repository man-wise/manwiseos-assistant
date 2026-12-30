//! The agent loop: the model answers, or asks for tools to run;
//! we run them (asking the user first for risky ones) and send back the
//! results, until the model gives its final answer.
//!
//! Safety rules (see AGENTS.md):
//! - risky tools run only after the user says yes;
//! - every tool call is written to the audit log *before* it runs;
//! - if the audit log cannot be written, the tool does not run.

use manwise_llm::{Conversation, LlmClient, ToolCall, ToolSpec};
use manwise_tools::terminal::printable;
use manwise_tools::{AuditEntry, AuditLog, Decision, Memory, Risk, Tool};

/// Most rounds of tool calls in one turn. Stops a model that loops forever.
const MAX_TOOL_ROUNDS: usize = 10;

/// What the model is told when the user refuses a tool call.
const DENIED_MESSAGE: &str = "The user said no. The tool did not run.";

/// The tools, described for the model.
pub fn tool_specs() -> Vec<ToolSpec> {
    Tool::ALL
        .iter()
        .map(|tool| ToolSpec {
            name: tool.name().to_string(),
            description: tool.description().to_string(),
            parameters: tool.parameters(),
        })
        .collect()
}

/// Runs one turn: the user's text in, the model's final answer out.
///
/// `confirm` is asked before every risky tool call, with a sentence like
/// "run the command: apt install vim". It returns `Decision::Denied`, or how
/// the user agreed (`Approved` on the keyboard, `ApprovedByVoice`).
/// On error the turn is removed from the conversation.
pub fn run_turn(
    conversation: &mut Conversation,
    client: &LlmClient,
    audit: &AuditLog,
    memory: &Memory,
    text: &str,
    confirm: &mut dyn FnMut(&str) -> Decision,
) -> Result<String, String> {
    let tools = tool_specs();
    conversation.add_user(text);
    // Whether a tool was handled in this turn. The turn is dropped on error,
    // so the error must then say that some actions may already have happened.
    let mut tools_ran = false;

    for _ in 0..MAX_TOOL_ROUNDS {
        let reply = match conversation.send(client, &tools) {
            Ok(reply) => reply,
            Err(err) => {
                conversation.cancel_turn();
                return Err(with_tools_note(err.to_string(), tools_ran));
            }
        };

        if reply.tool_calls.is_empty() {
            return Ok(reply.text);
        }
        if !reply.text.is_empty() {
            println!("{}", printable(&reply.text));
        }

        // Every tool call needs a result, even a refused one:
        // the APIs reject a conversation with unanswered calls.
        for call in &reply.tool_calls {
            let output = match handle_call(call, audit, memory, confirm) {
                Ok(output) => output,
                Err(err) => {
                    conversation.cancel_turn();
                    return Err(with_tools_note(err, tools_ran));
                }
            };
            conversation.add_tool_result(&call.id, &output);
            tools_ran = true;
        }
    }

    conversation.cancel_turn();
    let error = format!("stopped after {MAX_TOOL_ROUNDS} rounds of tool calls");
    Err(with_tools_note(error, tools_ran))
}

/// Adds a hint to an error when tools already ran in this turn.
fn with_tools_note(error: String, tools_ran: bool) -> String {
    if tools_ran {
        format!("{error} (some tools already ran; see the audit log)")
    } else {
        error
    }
}

/// Runs one tool call and returns the output for the model.
/// Only an audit log failure is an `Err`: then nothing more may run.
fn handle_call(
    call: &ToolCall,
    audit: &AuditLog,
    memory: &Memory,
    confirm: &mut dyn FnMut(&str) -> Decision,
) -> Result<String, String> {
    let Some(tool) = Tool::from_name(&call.name) else {
        let output = format!("error: unknown tool '{}'", call.name);
        record(audit, call, Decision::Auto, &output, false)?;
        return Ok(output);
    };

    let description = tool.describe_call(&call.arguments, memory);
    let decision = match tool.risk() {
        Risk::Safe => Decision::Auto,
        // `confirm` should never answer `Auto`; if it does, treat it as no,
        // so a risky tool can never run without an approval in the log.
        Risk::AskFirst => match confirm(&description) {
            Decision::Auto => Decision::Denied,
            other => other,
        },
    };

    if decision == Decision::Denied {
        record(audit, call, decision, "not run", false)?;
        return Ok(DENIED_MESSAGE.to_string());
    }

    // Log first, so there is a record even if the tool crashes or hangs.
    record(audit, call, decision, "started", false)?;
    println!("[tool] {description}");

    let output = match tool.execute(&call.arguments, memory) {
        Ok(output) => {
            record(audit, call, decision, "ok", true)?;
            output
        }
        Err(err) => {
            let output = format!("error: {err}");
            record(audit, call, decision, &output, true)?;
            output
        }
    };
    Ok(output)
}

/// Writes one audit line, or explains why it could not.
/// `tool_ran` says whether the tool already ran, for the error message.
fn record(
    audit: &AuditLog,
    call: &ToolCall,
    decision: Decision,
    result: &str,
    tool_ran: bool,
) -> Result<(), String> {
    let entry = AuditEntry::now(&call.name, &call.arguments, decision, result.to_string());
    audit.record(&entry).map_err(|err| {
        let what = if tool_ran {
            "the tool ran, but its result was not logged"
        } else {
            "the tool was not run"
        };
        format!(
            "cannot write the audit log {}: {err}; {what}",
            audit.path().display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::fs;
    use std::path::PathBuf;

    /// A fresh temp folder and an audit log inside it.
    fn temp_audit(name: &str) -> (PathBuf, AuditLog) {
        let dir = std::env::temp_dir().join(format!("manwise-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = AuditLog::new(&dir.join("audit.log"));
        (dir, log)
    }

    /// A memory in a folder that is never created (these tests do not use it).
    fn no_memory() -> Memory {
        Memory::new(std::path::Path::new("/nonexistent/manwise-memory"))
    }

    fn audit_lines(log: &AuditLog) -> Vec<Value> {
        fs::read_to_string(log.path())
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: "1".to_string(),
            name: name.to_string(),
            arguments,
        }
    }

    #[test]
    fn denied_command_does_not_run() {
        let (dir, log) = temp_audit("denied");
        let marker = dir.join("ran");
        let command = format!("touch {}", marker.display());

        let output = handle_call(
            &call("run_shell", json!({"command": command})),
            &log,
            &no_memory(),
            &mut |_| Decision::Denied,
        );

        assert_eq!(output.unwrap(), DENIED_MESSAGE);
        assert!(!marker.exists());
        let lines = audit_lines(&log);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["decision"], "denied");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn approved_command_runs_and_is_logged_before_and_after() {
        let (dir, log) = temp_audit("approved");
        let mut asked = String::new();

        let output = handle_call(
            &call("run_shell", json!({"command": "echo hi"})),
            &log,
            &no_memory(),
            &mut |text| {
                asked = text.to_string();
                Decision::Approved
            },
        );

        assert!(output.unwrap().contains("hi"));
        assert_eq!(asked, "run the command: echo hi");
        let lines = audit_lines(&log);
        assert_eq!(lines[0]["result"], "started");
        assert_eq!(lines[1]["result"], "ok");
        assert_eq!(lines[1]["decision"], "approved");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn safe_tool_runs_without_asking() {
        let (dir, log) = temp_audit("safe");

        let output = handle_call(
            &call("system_info", json!({})),
            &log,
            &no_memory(),
            &mut |_| panic!("must not ask for a safe tool"),
        );

        assert!(output.unwrap().contains("Memory"));
        assert_eq!(audit_lines(&log)[0]["decision"], "auto");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unknown_tool_is_reported_to_the_model() {
        let (dir, log) = temp_audit("unknown");

        let output = handle_call(
            &call("format_disk", json!({})),
            &log,
            &no_memory(),
            &mut |_| Decision::Approved,
        );

        assert!(output.unwrap().contains("unknown tool"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_runs_when_audit_log_cannot_be_written() {
        let (dir, _) = temp_audit("no-log");
        let marker = dir.join("ran");
        let log = AuditLog::new(&dir.join("missing-folder/audit.log"));
        let command = format!("touch {}", marker.display());

        let output = handle_call(
            &call("run_shell", json!({"command": command})),
            &log,
            &no_memory(),
            &mut |_| Decision::Approved,
        );

        assert!(output.is_err());
        assert!(!marker.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
