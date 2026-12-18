//! Safe project saving, recent files and crash-recovery journal.
//!
//! Project files are written atomically through a temporary file in the same
//! directory, flushed to disk and renamed over the target. The recent-files
//! list and recovery snapshot live in the per-user RackCraft data directory
//! (`RACKCRAFT_DATA_DIR` overrides it) and are written with the same helper so
//! a crash can never leave a half-written JSON file behind.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rackcraft_engine::Document;
use serde::{Deserialize, Serialize};

use crate::error::{IoError, Result};

/// File name of the recent-projects list inside the data directory.
pub const RECENT_FILE_NAME: &str = "recent.json";
/// File name of the crash-recovery journal inside the data directory.
pub const RECOVERY_FILE_NAME: &str = "recovery.json";
/// Maximum number of recent project paths retained.
pub const MAX_RECENT_FILES: usize = 10;
/// Current recovery journal format version.
const RECOVERY_VERSION: u32 = 1;

/// Seconds since the Unix epoch, or `0` when the system clock is unavailable.
#[must_use]
pub fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Write `bytes` to `path` atomically, creating parent directories if needed.
///
/// The data is written to a temporary file in the destination directory,
/// flushed with `sync_all`, then renamed over the destination. On Unix the
/// parent directory is also synced so the rename survives a crash.
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file_mut().sync_all()?;
    temporary
        .persist(path)
        .map_err(|error| IoError::Io(error.error))?;
    #[cfg(unix)]
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

/// Serialize and atomically save a RackCraft document.
pub fn save_project(path: &Path, document: &Document) -> Result<()> {
    let json = document.to_json_pretty()?;
    write_bytes_atomic(path, json.as_bytes())
}

/// Read and migrate a RackCraft project from disk.
pub fn load_project(path: &Path) -> Result<Document> {
    let json = std::fs::read_to_string(path)?;
    Ok(Document::from_json(&json)?)
}

/// Ordered list of recently opened or saved project paths (most recent first).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentFiles {
    /// Project paths, most recent first.
    #[serde(default)]
    pub paths: Vec<PathBuf>,
}

impl RecentFiles {
    /// Load the recent list from `data_dir`.
    ///
    /// A missing or corrupt file yields an empty list rather than blocking
    /// startup; duplicates and oversized lists are trimmed defensively.
    #[must_use]
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(RECENT_FILE_NAME);
        let mut recent: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        recent.normalize();
        recent
    }

    /// Atomically persist the list into `data_dir`.
    pub fn save(&self, data_dir: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        write_bytes_atomic(&data_dir.join(RECENT_FILE_NAME), json.as_bytes())
    }

    /// Record `path` as the most recent project.
    ///
    /// Existing entries for the same path are removed first, then the path is
    /// inserted at the front and the list is capped at [`MAX_RECENT_FILES`].
    /// Returns `true` when the stored list changed.
    pub fn record(&mut self, path: &Path) -> bool {
        let path = absolute_path(path);
        let before = self.paths.clone();
        self.paths.retain(|existing| !same_path(existing, &path));
        self.paths.insert(0, path);
        self.paths.truncate(MAX_RECENT_FILES);
        self.paths != before
    }

    /// Remove a path from the list. Returns `true` when it was present.
    pub fn remove(&mut self, path: &Path) -> bool {
        let path = absolute_path(path);
        let before = self.paths.len();
        self.paths.retain(|existing| !same_path(existing, &path));
        self.paths.len() != before
    }

    /// Number of remembered paths.
    #[must_use]
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// Whether no project has been remembered yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    fn normalize(&mut self) {
        let mut cleaned: Vec<PathBuf> = Vec::with_capacity(self.paths.len());
        for path in self.paths.drain(..) {
            if path.as_os_str().is_empty()
                || cleaned.iter().any(|existing| same_path(existing, &path))
            {
                continue;
            }
            cleaned.push(path);
            if cleaned.len() >= MAX_RECENT_FILES {
                break;
            }
        }
        self.paths = cleaned;
    }
}

/// Crash-recovery journal for the current unsaved document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoverySnapshot {
    /// Journal format version.
    #[serde(default = "default_recovery_version")]
    pub version: u32,
    /// Original project path, when the document was saved before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<PathBuf>,
    /// Pretty-printed document JSON (parsed through [`Document::from_json`]).
    pub document_json: String,
    /// Unix timestamp of the autosave.
    #[serde(default)]
    pub saved_at_unix: u64,
}

const fn default_recovery_version() -> u32 {
    RECOVERY_VERSION
}

impl RecoverySnapshot {
    /// Capture a document for crash recovery.
    ///
    /// # Errors
    ///
    /// Returns an I/O error when the document cannot be serialized to JSON.
    pub fn capture(
        document: &Document,
        project_path: Option<&Path>,
        saved_at_unix: u64,
    ) -> Result<Self> {
        Ok(Self {
            version: RECOVERY_VERSION,
            project_path: project_path.map(Path::to_path_buf),
            document_json: document.to_json_pretty()?,
            saved_at_unix,
        })
    }

    /// Parse the stored document, applying the same schema compatibility rules
    /// as a normal project open.
    pub fn document(&self) -> Result<Document> {
        Ok(Document::from_json(&self.document_json)?)
    }
}

/// Atomically write the recovery journal into `data_dir`.
pub fn write_recovery(data_dir: &Path, snapshot: &RecoverySnapshot) -> Result<()> {
    let json = serde_json::to_string_pretty(snapshot)?;
    write_bytes_atomic(&data_dir.join(RECOVERY_FILE_NAME), json.as_bytes())
}

/// Load the recovery journal from `data_dir`.
///
/// Returns `Ok(None)` when no recovery file exists. A corrupt or newer file is
/// reported as an error so the UI can warn instead of silently deleting work.
pub fn load_recovery(data_dir: &Path) -> Result<Option<RecoverySnapshot>> {
    let path = data_dir.join(RECOVERY_FILE_NAME);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(IoError::Io(error)),
    };
    let snapshot: RecoverySnapshot = serde_json::from_str(&text)?;
    if snapshot.version > RECOVERY_VERSION {
        return Err(IoError::UnsupportedRecovery(snapshot.version));
    }
    Ok(Some(snapshot))
}

/// Remove the recovery journal, ignoring a missing file.
pub fn clear_recovery(data_dir: &Path) -> Result<()> {
    match std::fs::remove_file(data_dir.join(RECOVERY_FILE_NAME)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(IoError::Io(error)),
    }
}

fn absolute_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a == b
            || a.to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rackcraft_engine::{Item, Point, Size, StencilRef};

    fn sample_document(name: &str) -> Document {
        let mut document = Document::new(name);
        document.add_item(Item::new(
            StencilRef::default(),
            "Patch panel",
            Point::new(12.0, 34.0),
            Size::new(482.6, 44.45),
        ));
        document
    }

    #[test]
    fn atomic_save_and_load_round_trip_overwrites_existing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("rack.json");
        let first = sample_document("First");
        save_project(&path, &first).unwrap();
        assert!(path.is_file());
        assert_eq!(load_project(&path).unwrap(), first);

        let second = sample_document("Second");
        save_project(&path, &second).unwrap();
        assert_eq!(load_project(&path).unwrap(), second);

        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.file_name() != "rack.json")
            .collect();
        assert!(leftovers.is_empty(), "temporary files left behind");
    }

    #[test]
    fn recent_files_record_dedupe_cap_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let mut recent = RecentFiles::load(dir.path());
        assert!(recent.is_empty());

        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        assert!(recent.record(&a));
        assert!(recent.record(&b));
        assert_eq!(recent.paths, vec![b.clone(), a.clone()]);
        assert!(recent.record(&a));
        assert_eq!(recent.paths, vec![a.clone(), b.clone()]);
        assert!(!recent.record(&a), "already first");

        assert!(recent.remove(&b));
        assert!(!recent.remove(&b));
        assert_eq!(recent.paths, vec![a.clone()]);

        for index in 0..(MAX_RECENT_FILES + 3) {
            recent.record(&dir.path().join(format!("project-{index}.json")));
        }
        assert_eq!(recent.len(), MAX_RECENT_FILES);
        assert!(!recent.paths.contains(&a));

        recent.save(dir.path()).unwrap();
        let loaded = RecentFiles::load(dir.path());
        assert_eq!(loaded, recent);
        assert!(!loaded.paths.contains(&b));
    }

    #[test]
    fn corrupt_recent_file_falls_back_to_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(RECENT_FILE_NAME), b"{not json").unwrap();
        assert!(RecentFiles::load(dir.path()).is_empty());
    }

    #[test]
    fn recovery_round_trip_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_recovery(dir.path()).unwrap().is_none());

        let document = sample_document("Recovered");
        let project_path = dir.path().join("rack.json");
        let snapshot =
            RecoverySnapshot::capture(&document, Some(&project_path), 1_700_000_000).unwrap();
        write_recovery(dir.path(), &snapshot).unwrap();

        let loaded = load_recovery(dir.path()).unwrap().unwrap();
        assert_eq!(loaded.saved_at_unix, 1_700_000_000);
        assert_eq!(loaded.project_path.as_deref(), Some(project_path.as_path()));
        assert_eq!(loaded.document().unwrap(), document);

        clear_recovery(dir.path()).unwrap();
        assert!(load_recovery(dir.path()).unwrap().is_none());
        clear_recovery(dir.path()).unwrap();
    }

    #[test]
    fn corrupt_or_future_recovery_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(RECOVERY_FILE_NAME), b"broken").unwrap();
        assert!(matches!(load_recovery(dir.path()), Err(IoError::Json(_))));

        let future = RecoverySnapshot {
            version: RECOVERY_VERSION + 1,
            project_path: None,
            document_json: "{}".to_owned(),
            saved_at_unix: 0,
        };
        write_recovery(dir.path(), &future).unwrap();
        assert!(matches!(
            load_recovery(dir.path()),
            Err(IoError::UnsupportedRecovery(_))
        ));
    }
}
