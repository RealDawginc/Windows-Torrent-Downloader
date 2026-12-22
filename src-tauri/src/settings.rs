//! Settings, in one JSON file.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub animations: bool,
    pub smooth_scrolling: bool,
    pub notifications: bool,
    /// Keep sharing torrents after they finish.
    pub seed: bool,
    /// Delete a torrent with its files once its game is installed.
    pub clean_up: bool,
    /// Empty means the Windows Downloads folder; filled in when loaded.
    pub download_folder: PathBuf,
    pub download_limit_kbps: Option<u32>,
    pub upload_limit_kbps: Option<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            animations: true,
            smooth_scrolling: true,
            notifications: true,
            seed: false,
            clean_up: false,
            download_folder: PathBuf::new(),
            download_limit_kbps: None,
            upload_limit_kbps: None,
        }
    }
}

/// Saved settings, or the defaults when there are none or they can't be read.
pub fn load(file: &Path, downloads: &Path) -> Settings {
    let mut s: Settings = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if s.download_folder.as_os_str().is_empty() {
        s.download_folder = downloads.to_path_buf();
    }
    s
}

/// Written beside the old file first, so a crash can't leave half a file.
pub fn save(file: &Path, s: &Settings) -> anyhow::Result<()> {
    let new = file.with_extension("new");
    std::fs::write(&new, serde_json::to_vec_pretty(s)?)?;
    Ok(std::fs::rename(new, file)?)
}

/// Torrent data moves in 16 KB blocks; the engine can't go slower than one a second.
pub fn bytes_per_sec(kbps: Option<u32>) -> Option<NonZeroU32> {
    NonZeroU32::new(kbps.filter(|k| *k > 0)?.max(16).saturating_mul(1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mut s = load(&file, Path::new(r"C:\Downloads"));
        assert_eq!(s.download_folder, Path::new(r"C:\Downloads"));
        s.seed = true;
        s.download_limit_kbps = Some(500);
        save(&file, &s).unwrap();
        save(&file, &s).unwrap(); // over an existing file
        assert_eq!(load(&file, Path::new(r"D:\")), s);
        std::fs::write(&file, "{ broken").unwrap();
        assert!(!load(&file, Path::new(r"D:\")).seed);
    }

    #[test]
    fn limits() {
        assert_eq!(bytes_per_sec(None), None);
        assert_eq!(bytes_per_sec(Some(0)), None);
        assert_eq!(bytes_per_sec(Some(1)).unwrap().get(), 16 * 1024);
        assert_eq!(bytes_per_sec(Some(100)).unwrap().get(), 100 * 1024);
        assert_eq!(bytes_per_sec(Some(u32::MAX)).unwrap().get(), u32::MAX);
    }
}
