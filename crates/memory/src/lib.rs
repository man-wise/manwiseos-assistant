//! The assistant's long-term memory: facts and preferences it should keep
//! between conversations (the user's name, how they like answers, what was
//! installed, ...).
//!
//! Memories are plain Markdown files in one folder, so a person can read and
//! edit them too:
//! - `MEMORY.md` holds one memory per line, like `- (2026-12-30) The user's name is Ali.`
//!   It is given to the model at the start of every turn.
//! - Any other `.md` file in the folder is searched by `search`, but not loaded
//!   every turn (good for longer notes).

mod date;

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The file loaded at the start of every turn.
pub const MAIN_FILE: &str = "MEMORY.md";

/// Shortest text `forget` accepts, so a tiny search like "e" cannot wipe everything.
const MIN_FORGET_CHARS: usize = 3;

/// The memory folder and the operations on it.
pub struct Memory {
    dir: PathBuf,
}

impl Memory {
    pub fn new(dir: &Path) -> Memory {
        Memory {
            dir: dir.to_path_buf(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn main_file(&self) -> PathBuf {
        self.dir.join(MAIN_FILE)
    }

    /// Adds one memory to `MEMORY.md`, with today's date.
    /// The text is kept on one line. Text that looks like a secret is refused,
    /// because memories are sent to the language model.
    pub fn save(&self, text: &str) -> Result<String, MemoryError> {
        let text = one_line(text);
        if text.is_empty() {
            return Err(MemoryError::Empty);
        }
        if looks_like_secret(&text) {
            return Err(MemoryError::LooksLikeSecret);
        }

        self.create_dir().map_err(MemoryError::Io)?;
        let line = format!("- ({}) {text}", date::today());

        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.main_file())
            .map_err(MemoryError::Io)?;
        // `mode` only applies to new files; keep an older file private too.
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(MemoryError::Io)?;
        writeln!(file, "{line}").map_err(MemoryError::Io)?;
        Ok(line)
    }

    /// The content of `MEMORY.md` for the model, at most `max_chars` long.
    /// When it is too long, the newest lines (at the end) are kept.
    pub fn summary(&self, max_chars: usize) -> String {
        let text = fs::read_to_string(self.main_file()).unwrap_or_default();
        let mut kept: Vec<&str> = Vec::new();
        let mut size = 0;

        for line in text.lines().rev() {
            if line.trim().is_empty() {
                continue;
            }
            size += line.chars().count() + 1;
            if size > max_chars {
                break;
            }
            kept.push(line);
        }

        kept.reverse();
        kept.join("\n")
    }

    /// Finds memory lines that contain words of `query`, best matches first.
    /// Searches every `.md` file in the folder. Returns at most `max_results`
    /// lines, each starting with its file name.
    pub fn search(&self, query: &str, max_results: usize) -> Vec<String> {
        let words = search_words(query);
        if words.is_empty() {
            return Vec::new();
        }

        let mut matches: Vec<(usize, String)> = Vec::new();
        for path in self.markdown_files() {
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            for line in text.lines() {
                let lower = line.to_lowercase();
                let score = words
                    .iter()
                    .filter(|word| lower.contains(word.as_str()))
                    .count();
                if score > 0 {
                    matches.push((score, format!("{name}: {}", line.trim())));
                }
            }
        }

        // Highest score first; the sort is stable, so equal scores keep file order.
        matches.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        matches.truncate(max_results);
        matches.into_iter().map(|(_, line)| line).collect()
    }

    /// The lines of `MEMORY.md` that `forget(text)` would remove.
    /// Used to show the user exactly what will be deleted before asking.
    pub fn find(&self, text: &str) -> Result<Vec<String>, MemoryError> {
        let needle = forget_needle(text)?;
        let content = self.read_main_file()?;
        let found = content
            .lines()
            .filter(|line| line.to_lowercase().contains(&needle))
            .map(|line| line.to_string())
            .collect();
        Ok(found)
    }

    /// Removes every line of `MEMORY.md` that contains `text` (ignoring case).
    /// Returns the removed lines.
    pub fn forget(&self, text: &str) -> Result<Vec<String>, MemoryError> {
        let needle = forget_needle(text)?;
        let content = self.read_main_file()?;

        let mut kept = String::new();
        let mut removed = Vec::new();
        for line in content.lines() {
            if line.to_lowercase().contains(&needle) {
                removed.push(line.to_string());
            } else {
                kept.push_str(line);
                kept.push('\n');
            }
        }

        if !removed.is_empty() {
            self.replace_main_file(&kept).map_err(MemoryError::Io)?;
        }
        Ok(removed)
    }

    /// The content of `MEMORY.md`, or empty text if it does not exist yet.
    fn read_main_file(&self) -> Result<String, MemoryError> {
        match fs::read_to_string(self.main_file()) {
            Ok(content) => Ok(content),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(err) => Err(MemoryError::Io(err)),
        }
    }

    /// Replaces `MEMORY.md` safely: write a temporary file, then rename it.
    /// A crash halfway never leaves a half-written memory file.
    fn replace_main_file(&self, content: &str) -> io::Result<()> {
        let temp = self.dir.join("MEMORY.md.tmp");
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, self.main_file())
    }

    /// Creates the memory folder, readable only by its owner.
    fn create_dir(&self) -> io::Result<()> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        // `mode` only applies to a new folder; keep an older one private too.
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
    }

    /// All `.md` files in the memory folder, `MEMORY.md` first.
    fn markdown_files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return files;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "md") && path.is_file() {
                files.push(path);
            }
        }
        files.sort();
        files.sort_by_key(|path| path.file_name() != Some(MAIN_FILE.as_ref()));
        files
    }
}

/// Things that can go wrong with memory.
#[derive(Debug)]
pub enum MemoryError {
    Empty,
    TooShort,
    LooksLikeSecret,
    Io(io::Error),
}

impl std::fmt::Display for MemoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            MemoryError::Empty => write!(f, "nothing to remember"),
            MemoryError::TooShort => write!(
                f,
                "the text to forget must be at least {MIN_FORGET_CHARS} characters"
            ),
            MemoryError::LooksLikeSecret => {
                write!(f, "this looks like a password or key, so it was not saved")
            }
            MemoryError::Io(err) => write!(f, "memory file error: {err}"),
        }
    }
}

impl std::error::Error for MemoryError {}

/// The lower-case text `find` and `forget` look for; refuses very short text.
fn forget_needle(text: &str) -> Result<String, MemoryError> {
    let needle = one_line(text).to_lowercase();
    if needle.is_empty() {
        return Err(MemoryError::Empty);
    }
    if needle.chars().count() < MIN_FORGET_CHARS {
        return Err(MemoryError::TooShort);
    }
    Ok(needle)
}

/// Joins all lines into one and trims it.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Common words that would match almost every memory.
const STOP_WORDS: [&str; 20] = [
    "the", "and", "for", "are", "was", "with", "this", "that", "what", "does", "did", "how", "who",
    "where", "when", "you", "your", "have", "has", "about",
];

/// Lower-case words of a search query, without very short or common words.
fn search_words(query: &str) -> Vec<String> {
    let mut words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .map(|word| word.to_lowercase())
        .filter(|word| word.chars().count() >= 3 && !STOP_WORDS.contains(&word.as_str()))
        .collect();
    // A repeated word must not count twice.
    words.sort();
    words.dedup();
    words
}

/// A rough check for API keys and tokens: a known key prefix, or one long
/// run of letters and digits (with both) without spaces.
fn looks_like_secret(text: &str) -> bool {
    text.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let token_chars = word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        let has_digit = word.chars().any(|c| c.is_ascii_digit());
        let has_letter = word.chars().any(|c| c.is_ascii_alphabetic());
        let long_token = word.len() >= 32 && token_chars && has_digit && has_letter;
        word.starts_with("sk-") || word.starts_with("AIza") || long_token
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh memory folder for one test (not created yet).
    fn temp_memory(name: &str) -> Memory {
        let dir =
            std::env::temp_dir().join(format!("manwise-test-mem-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Memory::new(&dir)
    }

    fn cleanup(memory: &Memory) {
        fs::remove_dir_all(memory.dir()).unwrap();
    }

    #[test]
    fn save_adds_a_dated_line() {
        let memory = temp_memory("save");

        let line = memory.save("The user's name\nis Ali.").unwrap();

        assert!(line.starts_with("- (20"));
        assert!(line.ends_with(") The user's name is Ali."));
        assert_eq!(memory.summary(1000), line);
        cleanup(&memory);
    }

    #[test]
    fn files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let memory = temp_memory("private");

        memory.save("likes short answers").unwrap();

        let dir_mode = fs::metadata(memory.dir()).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(memory.main_file())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
        cleanup(&memory);
    }

    #[test]
    fn refuses_secrets_and_empty_text() {
        let memory = temp_memory("secret");

        assert!(matches!(
            memory.save("my key is sk-abc123"),
            Err(MemoryError::LooksLikeSecret)
        ));
        assert!(matches!(
            memory.save("token 9f8e7d6c5b4a39281706f5e4d3c2b1a0ffeeddcc"),
            Err(MemoryError::LooksLikeSecret)
        ));
        assert!(matches!(memory.save("  \n "), Err(MemoryError::Empty)));
        assert!(!memory.dir().exists());
    }

    #[test]
    fn summary_keeps_newest_lines() {
        let memory = temp_memory("summary");
        memory.save("first memory").unwrap();
        memory.save("second memory").unwrap();
        memory.save("third memory").unwrap();

        let summary = memory.summary(60);

        assert!(!summary.contains("first"));
        assert!(summary.contains("third"));
        cleanup(&memory);
    }

    #[test]
    fn summary_of_missing_file_is_empty() {
        assert_eq!(temp_memory("missing").summary(100), "");
    }

    #[test]
    fn search_ranks_by_matching_words_and_reads_all_files() {
        let memory = temp_memory("search");
        memory.save("The user likes jazz music").unwrap();
        memory.save("The printer is in the office").unwrap();
        fs::write(memory.dir().join("notes.md"), "Jazz concert on Friday\n").unwrap();

        let results = memory.search("What music does the user like? jazz", 10);

        assert_eq!(results.len(), 2);
        assert!(results[0].starts_with("MEMORY.md:") && results[0].contains("jazz music"));
        assert!(results[1].starts_with("notes.md:"));
        cleanup(&memory);
    }

    #[test]
    fn long_package_names_are_not_secrets() {
        assert!(!looks_like_secret(
            "Installed gnome-shell-extension-appindicator-support"
        ));
    }

    #[test]
    fn repeated_query_words_count_once() {
        assert_eq!(search_words("jazz JAZZ jazz"), vec!["jazz".to_string()]);
    }

    #[test]
    fn find_shows_lines_and_refuses_short_text() {
        let memory = temp_memory("find");
        memory.save("Lives in Berlin").unwrap();

        assert_eq!(memory.find("berlin").unwrap().len(), 1);
        assert!(matches!(memory.find("e"), Err(MemoryError::TooShort)));
        assert!(matches!(memory.forget("-"), Err(MemoryError::TooShort)));
        assert_eq!(memory.summary(1000).lines().count(), 1);
        cleanup(&memory);
    }

    #[test]
    fn forget_removes_matching_lines_only() {
        let memory = temp_memory("forget");
        memory.save("Lives in Berlin").unwrap();
        memory.save("Likes tea").unwrap();

        let removed = memory.forget("berlin").unwrap();

        assert_eq!(removed.len(), 1);
        let summary = memory.summary(1000);
        assert!(!summary.contains("Berlin"));
        assert!(summary.contains("tea"));
        cleanup(&memory);
    }
}
