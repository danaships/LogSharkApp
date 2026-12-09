//! Recently opened files, persisted as JSON in the platform config directory.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const MAX_RECENT: usize = 10;

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecentFiles {
    pub paths: Vec<PathBuf>,
}

/// LogShark's per-user config directory.
pub fn config_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "LogShark", "LogShark")
        .map(|d| d.config_dir().to_path_buf())
}

impl RecentFiles {
    fn file() -> Option<PathBuf> {
        config_dir().map(|d| d.join("recent.json"))
    }

    /// Load from disk. A missing file is not an error; a corrupt one is.
    pub fn load() -> Result<Self, String> {
        let Some(path) = Self::file() else {
            return Ok(Self::default());
        };
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("Recent files list is corrupt ({e}); starting fresh")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("Couldn't read recent files: {e}")),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::file() else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't save recent files: {e}"))?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("Couldn't save recent files: {e}"))
    }

    /// Move `path` to the front, de-duplicated and capped.
    pub fn push(&mut self, path: &Path) {
        self.paths.retain(|p| p != path);
        self.paths.insert(0, path.to_path_buf());
        self.paths.truncate(MAX_RECENT);
    }

    pub fn remove(&mut self, path: &Path) {
        self.paths.retain(|p| p != path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_dedupes_and_caps() {
        let mut r = RecentFiles::default();
        for i in 0..15 {
            r.push(Path::new(&format!("/tmp/{i}.csv")));
        }
        r.push(Path::new("/tmp/7.csv"));
        assert_eq!(r.paths.len(), MAX_RECENT);
        assert_eq!(r.paths[0], PathBuf::from("/tmp/7.csv"));
        assert_eq!(r.paths.iter().filter(|p| p.ends_with("7.csv")).count(), 1);
    }
}
