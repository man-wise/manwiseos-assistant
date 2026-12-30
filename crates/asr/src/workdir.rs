//! A private folder for one recording, removed when it is dropped.

use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Counts folders made by this process, so every name is new.
static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct WorkDir {
    path: PathBuf,
}

impl WorkDir {
    /// Creates a new folder in the system temp folder, readable only by us.
    ///
    /// `create` (not `create_all`) fails if the name already exists, so an
    /// existing folder or link made by someone else is never used.
    pub fn create() -> io::Result<WorkDir> {
        for _ in 0..10 {
            let path = std::env::temp_dir().join(unique_name());
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(WorkDir { path }),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        Err(io::Error::other("could not find a free folder name"))
    }

    /// Where the recording is written.
    pub fn audio_file(&self) -> PathBuf {
        self.path.join("recording.wav")
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// "manwise-asr-<process id>-<counter>-<nanoseconds>"
fn unique_name() -> String {
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.subsec_nanos())
        .unwrap_or(0);
    format!("manwise-asr-{}-{count}-{nanos}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn folder_is_private_and_removed_on_drop() {
        let dir = WorkDir::create().unwrap();
        let path = dir.path.clone();

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);

        drop(dir);
        assert!(!path.exists());
    }

    #[test]
    fn every_folder_is_new() {
        let first = WorkDir::create().unwrap();
        let second = WorkDir::create().unwrap();

        assert_ne!(first.path, second.path);
    }
}
