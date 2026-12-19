//! The Windows tempfile implementation calls SetFileAttributesW and
//! MoveFileExW with the exact paths supplied by its caller. Rust's std::fs
//! accepts long paths without an application manifest, but that final rename
//! can fail after copying a complete transcript. Keep the original no-clobber
//! and replacement policies and give both Win32 calls extended paths.
use std::{fs::File, path::Path};
use tempfile::{NamedTempFile, PersistError};

pub(crate) fn persist(file: NamedTempFile, path: impl AsRef<Path>) -> Result<File, PersistError> {
    #[cfg(windows)]
    let (file, path) = windows_paths(file, path.as_ref())?;
    file.persist(path)
}

pub(crate) fn persist_noclobber(
    file: NamedTempFile,
    path: impl AsRef<Path>,
) -> Result<File, PersistError> {
    #[cfg(windows)]
    let (file, path) = windows_paths(file, path.as_ref())?;
    file.persist_noclobber(path)
}

#[cfg(windows)]
fn windows_paths(
    file: NamedTempFile,
    path: &Path,
) -> Result<(NamedTempFile, std::borrow::Cow<'_, Path>), PersistError> {
    use std::{borrow::Cow, io, path::PathBuf};
    use tempfile::TempPath;
    fn target(path: &Path) -> io::Result<Option<PathBuf>> {
        // The byte length conservatively bounds UTF-16 code unit count. The
        // terminating NUL must fit too. No IO for ordinary absolute paths.
        if path.is_absolute() && path.as_os_str().as_encoded_bytes().len() < 260 {
            return Ok(None);
        }
        let full = std::path::absolute(path)?;
        let directory = full.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = full.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        // Resolve only the already existing directory. The destination may
        // not exist, or it could itself be a link that must never be followed.
        Ok(Some(directory.canonicalize()?.join(name)))
    }
    let prepare = || -> io::Result<_> {
        let destination = target(path)?.map(Cow::Owned).unwrap_or(Cow::Borrowed(path));
        let source = target(file.path())?
            .map(TempPath::try_from_path)
            .transpose()?;
        Ok((source, destination))
    };
    let (source, destination) = match prepare() {
        Ok(paths) => paths,
        Err(error) => return Err(PersistError { error, file }),
    };
    let file = if let Some(source) = source {
        // Keep the very same file handle and deletion guard on failure.
        let (handle, mut old) = file.into_parts();
        old.disable_cleanup(true);
        NamedTempFile::from_parts(handle, source)
    } else {
        file
    };
    Ok((file, destination))
}

#[cfg(all(test, windows))]
#[test]
fn long_names_preserve_create_only_publication_and_temporary_cleanup() {
    use std::{fs, io::Write};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("path".repeat(35)).join("long".repeat(34));
    fs::create_dir_all(&root).unwrap();
    let dest = root.join("complete.json");
    let put = |value: &[u8]| {
        let mut file = NamedTempFile::new_in(&root).unwrap();
        file.write_all(value).unwrap();
        file.as_file().sync_all().unwrap();
        file
    };
    persist_noclobber(put(b"first"), &dest).unwrap();
    let temp = put(b"second");
    let temp_path = temp.path().to_path_buf();
    assert!(persist_noclobber(temp, &dest).is_err());
    assert!(!temp_path.try_exists().unwrap());
    assert_eq!(fs::read(&dest).unwrap(), b"first");
    persist(put(b"third"), &dest).unwrap();
    assert_eq!(fs::read(&dest).unwrap(), b"third");
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[cfg(all(test, windows))]
pub(crate) fn check_staging(
    transfer: impl Fn(&std::path::Path, &std::path::Path, &str) -> Result<(), String>,
) {
    use std::{fs, os::windows::ffi::OsStrExt};
    let sandbox = tempfile::tempdir().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let source = sandbox.path().join("source");
    let relative = format!("sessions/rollout-2026-12-18-{id}.jsonl");
    let file = source.join(&relative);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let valid = format!(
        "{}\n",
        serde_json::json!({"type":"session_meta","payload":{"id":id}})
    );
    fs::write(&file, &valid).unwrap();
    for total in [269usize, 353] {
        let account = uuid::Uuid::new_v4().to_string();
        let base = sandbox
            .path()
            .join(format!("profile-é-{total}"))
            .join("profiles/codex");
        let length = base
            .join(&account)
            .join(&relative)
            .as_os_str()
            .encode_wide()
            .count();
        let mut profile = base;
        let mut pad = total.saturating_sub(length);
        while pad > 1 {
            let part = pad.min(80);
            profile.push("x".repeat(part - 1));
            pad -= part;
        }
        let target = profile.join(&account);
        let destination = target.join(&relative);
        assert!(destination.as_os_str().encode_wide().count() >= 265);
        transfer(&source, &target, &id).unwrap();
        assert_eq!(fs::read_to_string(&destination).unwrap(), valid);
        transfer(&source, &target, &id).unwrap();
        fs::write(&destination, "Other history\n").unwrap();
        assert!(transfer(&source, &target, &id).is_err());
        assert_eq!(fs::read_to_string(&destination).unwrap(), "Other history\n");
        assert_eq!(fs::read_to_string(&file).unwrap(), valid);
    }
}
