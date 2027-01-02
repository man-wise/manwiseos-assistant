//! API keys entered by the user.
//!
//! Keys live in their own file (`secrets.toml`), separate from the config,
//! readable only by the assistant (permissions 600). They are never logged:
//! `Debug` prints the provider names only, not the keys.

use crate::Provider;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::io::Write;
// Unix-only (file permissions), which is fine: manwiseOS is Linux.
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// File name of the secrets file, stored next to the config file.
pub const SECRETS_FILE_NAME: &str = "secrets.toml";

/// The API keys the user has entered, one per provider.
#[derive(Default)]
pub struct Secrets {
    keys: HashMap<Provider, String>,
}

impl Secrets {
    /// Reads the secrets file. A missing file means no keys yet.
    pub fn load(path: &Path) -> Result<Secrets, SecretsError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Secrets::default()),
            Err(err) => return Err(SecretsError::Read(err)),
        };

        // The toml error keeps the whole file text, keys included, so drop it.
        let keys = toml::from_str(&text).map_err(|_| SecretsError::Parse)?;
        Ok(Secrets { keys })
    }

    /// Writes the secrets file, readable and writable only by its owner.
    ///
    /// The keys go to a temporary file first, which then replaces the old one.
    /// A crash halfway through never leaves a broken or empty secrets file.
    pub fn save(&self, path: &Path) -> Result<(), SecretsError> {
        let text = toml::to_string(&self.keys).map_err(SecretsError::Serialize)?;
        let temp_path = path.with_extension("toml.tmp");

        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp_path)
            .map_err(SecretsError::Write)?;
        // `mode` only applies to new files; make sure a leftover temp file is private
        // before any key is written to it.
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(SecretsError::Write)?;
        file.write_all(text.as_bytes())
            .map_err(SecretsError::Write)?;
        file.sync_all().map_err(SecretsError::Write)?;

        fs::rename(&temp_path, path).map_err(SecretsError::Write)?;
        Ok(())
    }

    /// The key for `provider`, if the user has entered one.
    pub fn key(&self, provider: Provider) -> Option<&str> {
        self.keys.get(&provider).map(|key| key.as_str())
    }

    /// Stores or replaces the key for `provider`.
    /// An empty key removes the stored one.
    pub fn set_key(&mut self, provider: Provider, key: &str) {
        let key = key.trim();
        if key.is_empty() {
            self.keys.remove(&provider);
        } else {
            self.keys.insert(provider, key.to_string());
        }
    }
}

/// Shows which providers have a key, never the keys themselves.
impl fmt::Debug for Secrets {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut names: Vec<&str> = self.keys.keys().map(|p| p.name()).collect();
        names.sort();
        write!(f, "Secrets {{ keys for: {names:?} }}")
    }
}

/// Things that can go wrong with the secrets file.
#[derive(Debug)]
pub enum SecretsError {
    Read(io::Error),
    /// Holds no details on purpose: the toml error would contain the keys.
    Parse,
    Serialize(toml::ser::Error),
    Write(io::Error),
}

impl fmt::Display for SecretsError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SecretsError::Read(err) => write!(f, "cannot read secrets file: {err}"),
            SecretsError::Parse => write!(f, "secrets file is not valid"),
            SecretsError::Serialize(err) => write!(f, "cannot write secrets: {err}"),
            SecretsError::Write(err) => write!(f, "cannot write secrets file: {err}"),
        }
    }
}

impl std::error::Error for SecretsError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh, empty temp folder for one test.
    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("manwise-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_means_no_keys() {
        let secrets = Secrets::load(Path::new("/no/such/secrets.toml")).unwrap();

        assert_eq!(secrets.key(Provider::Claude), None);
    }

    #[test]
    fn save_and_load_round_trip() {
        let path = temp_dir("round-trip").join(SECRETS_FILE_NAME);
        let mut secrets = Secrets::default();
        secrets.set_key(Provider::Claude, "  sk-test\n");

        secrets.save(&path).unwrap();
        let loaded = Secrets::load(&path).unwrap();

        assert_eq!(loaded.key(Provider::Claude), Some("sk-test"));
        assert_eq!(loaded.key(Provider::OpenAi), None);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn parse_error_hides_keys() {
        let path = temp_dir("bad-file").join(SECRETS_FILE_NAME);
        fs::write(&path, "claude = \"sk-secret").unwrap();

        let err = Secrets::load(&path).unwrap_err();

        assert!(!format!("{err:?}").contains("sk-secret"));
        assert!(!format!("{err}").contains("sk-secret"));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn saved_file_is_private() {
        let path = temp_dir("private").join(SECRETS_FILE_NAME);
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        Secrets::default().save(&path).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn empty_key_removes_the_stored_key() {
        let mut secrets = Secrets::default();
        secrets.set_key(Provider::Custom, "k1");

        secrets.set_key(Provider::Custom, "  ");

        assert_eq!(secrets.key(Provider::Custom), None);
    }

    #[test]
    fn debug_hides_keys() {
        let mut secrets = Secrets::default();
        secrets.set_key(Provider::Claude, "sk-secret");

        let text = format!("{secrets:?}");

        assert!(text.contains("claude"));
        assert!(!text.contains("sk-secret"));
    }
}
