//! Persistent user stencil library.
//!
//! Libraries imported through the UI are copied into a per-user directory
//! (`RackCraft/stencils` under the platform data folder, or the directory named
//! by `RACKCRAFT_LIBRARY_DIR`) and reloaded automatically on the next launch.

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::error::{IoError, Result};
use crate::load_stencil_file;
use crate::model::StencilLibrary;

/// Environment variable overriding the persistent stencil directory.
///
/// The value is used as-is (it is the library directory itself, not the parent
/// application data directory). Mainly useful for tests and portable setups.
pub const LIBRARY_DIR_ENV: &str = "RACKCRAFT_LIBRARY_DIR";

/// Environment variable overriding the per-user RackCraft data directory.
///
/// The directory stores the persistent stencil folder, recent files list and
/// crash-recovery journal. Mainly useful for tests, portable installs and
/// managed desktop deployments.
pub const DATA_DIR_ENV: &str = "RACKCRAFT_DATA_DIR";

/// File extensions accepted by the import dialog and library scanner.
const STENCIL_EXTENSIONS: &[&str] = &["vssx", "vss", "zip"];

/// Result of copying an imported stencil into the user library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedStencil {
    /// Final path inside the library directory.
    pub path: PathBuf,
    /// True when an identical file was already stored there.
    pub duplicate: bool,
}

/// Libraries loaded from the user library plus non-fatal per-file errors.
#[derive(Debug, Default)]
pub struct UserStencils {
    /// Successfully parsed libraries.
    pub libraries: Vec<StencilLibrary>,
    /// Files that could not be parsed, formatted as `"filename: error"`.
    pub errors: Vec<String>,
}

/// Directory where imported stencils are persisted for future sessions.
///
/// Returns `None` only when no home/data directory can be determined and
/// `RACKCRAFT_LIBRARY_DIR` is not set.
#[must_use]
pub fn user_library_dir() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os(LIBRARY_DIR_ENV).filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(override_dir));
    }
    user_data_dir().map(|dir| dir.join("stencils"))
}

/// Root per-user data directory for RackCraft.
///
/// Recent projects and the recovery journal live directly in this directory;
/// imported stencils live in its `stencils` subdirectory. Override with
/// `RACKCRAFT_DATA_DIR` for portable installs.
#[must_use]
pub fn user_data_dir() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os(DATA_DIR_ENV).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(override_dir));
    }
    app_data_dir()
}

fn app_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA")
            .filter(|value| !value.is_empty())
            .or_else(|| std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty()))?;
        return Some(PathBuf::from(base).join("RackCraft"));
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
        return Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("RackCraft"),
        );
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
            return Some(PathBuf::from(xdg).join("rackcraft"));
        }
        let home = std::env::var_os("HOME").filter(|value| !value.is_empty())?;
        Some(
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("rackcraft"),
        )
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        None
    }
}

/// Whether a path has a supported stencil extension.
#[must_use]
pub fn is_supported_stencil(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            STENCIL_EXTENSIONS
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

/// Copy an imported stencil into the persistent library directory.
///
/// The original filename is kept when possible. Re-importing an identical file
/// reuses the existing copy (`duplicate = true`); a different file with the
/// same name receives a `-2`, `-3`, … suffix.
pub fn persist_stencil(source: &Path, library_dir: &Path) -> Result<PersistedStencil> {
    if !is_supported_stencil(source) {
        return Err(IoError::UnknownFormat(source.display().to_string()));
    }
    let bytes = std::fs::read(source)?;
    std::fs::create_dir_all(library_dir)?;

    let file_name = source
        .file_name()
        .and_then(OsStr::to_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| IoError::ExportTarget(source.to_path_buf()))?;
    let (stem, extension) = file_name
        .rsplit_once('.')
        .map_or((file_name, "vssx"), |(stem, extension)| (stem, extension));

    for suffix in 0..10_000 {
        let candidate_name = if suffix == 0 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem}-{}.{extension}", suffix + 1)
        };
        let candidate = library_dir.join(candidate_name);
        if candidate.exists() {
            if std::fs::read(&candidate).is_ok_and(|existing| existing == bytes) {
                return Ok(PersistedStencil {
                    path: candidate,
                    duplicate: true,
                });
            }
            continue;
        }
        let mut temporary = tempfile::NamedTempFile::new_in(library_dir)?;
        temporary.write_all(&bytes)?;
        temporary.flush()?;
        temporary
            .persist(&candidate)
            .map_err(|error| IoError::Io(error.error))?;
        return Ok(PersistedStencil {
            path: candidate,
            duplicate: false,
        });
    }

    Err(IoError::Conversion(format!(
        "could not allocate a stencil filename for {}",
        source.display()
    )))
}

/// Scan the persistent library directory and parse every stencil found.
///
/// A missing directory is an empty library, not an error. Files are processed
/// in deterministic case-insensitive filename order; broken files are skipped
/// and reported through [`UserStencils::errors`].
#[must_use]
pub fn load_user_stencils(library_dir: &Path) -> UserStencils {
    let mut result = UserStencils::default();
    let entries = match std::fs::read_dir(library_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return result,
        Err(error) => {
            result
                .errors
                .push(format!("{}: {error}", library_dir.display()));
            return result;
        }
    };

    let mut files = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                let hidden = path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| name.starts_with('.'));
                if !hidden && path.is_file() && is_supported_stencil(&path) {
                    files.push(path);
                }
            }
            Err(error) => result.errors.push(error.to_string()),
        }
    }
    files.sort_by_key(|path| {
        path.file_name()
            .and_then(OsStr::to_str)
            .map(str::to_lowercase)
            .unwrap_or_default()
    });

    for path in files {
        match load_stencil_file(&path) {
            Ok(mut library) => {
                if let Some(stem) = path
                    .file_stem()
                    .and_then(OsStr::to_str)
                    .filter(|stem| !stem.is_empty())
                {
                    library.name = stem.to_owned();
                }
                result.libraries.push(library);
            }
            Err(error) => {
                let name = path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .map_or_else(|| path.display().to_string(), str::to_owned);
                result.errors.push(format!("{name}: {error}"));
            }
        }
    }
    result
}

/// Delete a persisted stencil only when it lives directly in `library_dir`.
///
/// Returns `Ok(false)` when the path is outside the managed library directory.
pub fn remove_persisted_stencil(path: &Path, library_dir: &Path) -> Result<bool> {
    if path.parent() != Some(library_dir) {
        return Ok(false);
    }
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(IoError::Io(error)),
    }
}

/// Make a stencil library display name unique among already loaded libraries.
#[must_use]
pub fn unique_library_name(existing: &[StencilLibrary], base: &str) -> String {
    let base = base.trim();
    let base = if base.is_empty() {
        "Imported stencil"
    } else {
        base
    };
    if !existing
        .iter()
        .any(|library| library.name.eq_ignore_ascii_case(base))
    {
        return base.to_owned();
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{base} ({suffix})");
        if !existing
            .iter()
            .any(|library| library.name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        suffix += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_vssx_bytes;

    fn write_sample(dir: &Path, file_name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(file_name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn persist_copies_and_reloads_stencil() {
        let source_dir = tempfile::tempdir().unwrap();
        let library_dir = tempfile::tempdir().unwrap();
        let source = write_sample(
            source_dir.path(),
            "datacenter.vssx",
            crate::BUNDLED_STENCILS[0].1,
        );

        let persisted = persist_stencil(&source, library_dir.path()).unwrap();
        assert!(!persisted.duplicate);
        assert_eq!(persisted.path.file_name().unwrap(), "datacenter.vssx");
        assert!(persisted.path.is_file());

        let again = persist_stencil(&source, library_dir.path()).unwrap();
        assert!(again.duplicate);
        assert_eq!(again.path, persisted.path);

        let loaded = load_user_stencils(library_dir.path());
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        assert_eq!(loaded.libraries.len(), 1);
        assert_eq!(loaded.libraries[0].name, "datacenter");
        assert_eq!(loaded.libraries[0].masters.len(), 4);
        assert_eq!(
            loaded.libraries[0].source.as_deref(),
            Some(persisted.path.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn persist_suffixes_different_files_with_same_name() {
        let source_dir = tempfile::tempdir().unwrap();
        let library_dir = tempfile::tempdir().unwrap();
        let first = write_sample(
            source_dir.path(),
            "stencil.vssx",
            crate::BUNDLED_STENCILS[0].1,
        );
        let second_dir = tempfile::tempdir().unwrap();
        let second = write_sample(
            second_dir.path(),
            "stencil.vssx",
            crate::BUNDLED_STENCILS[1].1,
        );

        let a = persist_stencil(&first, library_dir.path()).unwrap();
        let b = persist_stencil(&second, library_dir.path()).unwrap();
        assert_eq!(a.path.file_name().unwrap(), "stencil.vssx");
        assert_eq!(b.path.file_name().unwrap(), "stencil-2.vssx");
        assert!(!b.duplicate);

        let loaded = load_user_stencils(library_dir.path());
        assert_eq!(loaded.libraries.len(), 2);
    }

    #[test]
    fn load_reports_broken_files_without_panicking() {
        let library_dir = tempfile::tempdir().unwrap();
        write_sample(library_dir.path(), "broken.vssx", b"not a visio file");
        write_sample(
            library_dir.path(),
            "good.vssx",
            crate::BUNDLED_STENCILS[2].1,
        );
        write_sample(library_dir.path(), "notes.txt", b"ignored");

        let loaded = load_user_stencils(library_dir.path());
        assert_eq!(loaded.libraries.len(), 1);
        assert_eq!(loaded.libraries[0].name, "good");
        assert_eq!(loaded.errors.len(), 1);
        assert!(loaded.errors[0].contains("broken.vssx"));
    }

    #[test]
    fn missing_library_dir_is_empty() {
        let parent = tempfile::tempdir().unwrap();
        let loaded = load_user_stencils(&parent.path().join("missing"));
        assert!(loaded.libraries.is_empty());
        assert!(loaded.errors.is_empty());
    }

    #[test]
    fn remove_only_touches_managed_files() {
        let library_dir = tempfile::tempdir().unwrap();
        let source_dir = tempfile::tempdir().unwrap();
        let source = write_sample(
            source_dir.path(),
            "stencil.vssx",
            crate::BUNDLED_STENCILS[0].1,
        );
        let persisted = persist_stencil(&source, library_dir.path()).unwrap();

        assert!(!remove_persisted_stencil(&source, library_dir.path()).unwrap());
        assert!(source.exists());
        assert!(remove_persisted_stencil(&persisted.path, library_dir.path()).unwrap());
        assert!(!persisted.path.exists());
    }

    #[test]
    fn unique_names_resolve_case_insensitive_collisions() {
        let mut libraries = Vec::new();
        let mut library = load_vssx_bytes(crate::BUNDLED_STENCILS[0].1, "Network", None).unwrap();
        libraries.push(library.clone());
        assert_eq!(unique_library_name(&libraries, "Other"), "Other");
        assert_eq!(unique_library_name(&libraries, "network"), "network (2)");
        library.name = "network (2)".to_owned();
        libraries.push(library);
        assert_eq!(unique_library_name(&libraries, "Network"), "Network (3)");
    }

    #[test]
    fn supported_extensions_are_case_insensitive() {
        assert!(is_supported_stencil(Path::new("a.VSSX")));
        assert!(is_supported_stencil(Path::new("a.zip")));
        assert!(is_supported_stencil(Path::new("a.vss")));
        assert!(!is_supported_stencil(Path::new("a.txt")));
    }
}
