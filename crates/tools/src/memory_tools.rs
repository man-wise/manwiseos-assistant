//! The memory tools: let the model save, search and forget long-term memories.

use crate::{ToolError, terminal};
use manwise_memory::Memory;

/// Most search results given to the model.
const MAX_SEARCH_RESULTS: usize = 10;

pub fn save(memory: &Memory, text: &str) -> Result<String, ToolError> {
    match memory.save(text) {
        Ok(line) => Ok(format!("Saved: {line}")),
        Err(err) => Err(ToolError::Failed(err.to_string())),
    }
}

pub fn search(memory: &Memory, query: &str) -> Result<String, ToolError> {
    let results = memory.search(query, MAX_SEARCH_RESULTS);
    if results.is_empty() {
        return Ok("No matching memories.".to_string());
    }
    Ok(results.join("\n"))
}

pub fn forget(memory: &Memory, text: &str) -> Result<String, ToolError> {
    match memory.forget(text) {
        Ok(removed) if removed.is_empty() => Ok("No matching memories.".to_string()),
        Ok(removed) => Ok(format!("Forgot:\n{}", removed.join("\n"))),
        Err(err) => Err(ToolError::Failed(err.to_string())),
    }
}

/// The approval text for `memory_forget`: the exact lines that would be removed.
pub fn describe_forget(memory: &Memory, text: &str) -> String {
    match memory.find(text) {
        Ok(lines) if lines.is_empty() => {
            format!(
                "forget memories matching \"{}\" (none found)",
                terminal::one_line(text)
            )
        }
        Ok(lines) => {
            let shown: Vec<String> = lines.iter().map(|line| terminal::one_line(line)).collect();
            format!("forget these memories:\n  {}\n", shown.join("\n  "))
        }
        Err(err) => format!(
            "forget memories matching \"{}\" ({err})",
            terminal::one_line(text)
        ),
    }
}
