//! Desktop settings live beside the installation, outside the synced workspace.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const FILE: &str = "tray.json";
const INVALID: &str = "Choose an initialized Agent Studio 2.0 profile.";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBehavior {
    pub close_to_tray: bool,
    pub area: &'static str,
    pub click_opens: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    close_to_tray: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
        }
    }
}

impl WindowBehavior {
    pub fn hides_on_close(&self, icon_present: bool, quitting: bool) -> bool {
        self.close_to_tray && self.unavailable.is_none() && icon_present && !quitting
    }
}

fn ordinary(path: &Path, directory: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    }
}

/// The host verifies its own physical root before starting. Both test modes
/// disable OS integrations even when the caller used default options.
pub(crate) fn profile(root: &Path) -> Result<(PathBuf, bool), String> {
    if root.as_os_str().is_empty() || !ordinary(root, true) {
        return Err(INVALID.into());
    }
    let marker = root.join(".studio-gpui");
    if !ordinary(&marker, false)
        || fs::read_to_string(marker).map_err(|_| INVALID)?.trim() != "agent-studio/2"
    {
        return Err(INVALID.into());
    }
    let mut isolated = None;
    for (name, test) in [
        (".studio-native", false),
        (".studio-qa", true),
        (".studio-installed-clis", true),
    ] {
        let path = root.join(name);
        if matches!(fs::symlink_metadata(&path),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            continue;
        }
        if !ordinary(&path, false) || isolated.replace(test).is_some() {
            return Err(INVALID.into());
        }
    }
    Ok((
        fs::canonicalize(root).map_err(|_| INVALID)?,
        isolated.ok_or(INVALID)?,
    ))
}

pub(crate) fn diagnostics(root: &Path) -> Result<PathBuf, String> {
    let folder = root.join(crate::watchdog::FOLDER);
    if let Err(error) = fs::create_dir(&folder) {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err("Cannot create the diagnostics folder.".into());
        }
    }
    if !ordinary(&folder, true) {
        return Err("Invalid diagnostics folder.".into());
    }
    Ok(folder)
}

pub(crate) fn load(root: &Path) -> WindowBehavior {
    let path = root.join(FILE);
    let settings = ordinary(&path, false)
        .then(|| fs::read(path).ok())
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
        .unwrap_or_default();
    WindowBehavior {
        close_to_tray: settings.close_to_tray,
        area: if cfg!(target_os = "macos") {
            "menuBar"
        } else {
            "tray"
        },
        click_opens: cfg!(windows),
        unavailable: None,
    }
}

pub(crate) fn store(root: &Path, close_to_tray: bool) -> Result<(), String> {
    const FAILED: &str = "Cannot save the tray setting.";
    let path = root.join(FILE);
    if path.try_exists().map_err(|_| FAILED)? && !ordinary(&path, false) {
        return Err(FAILED.into());
    }
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| FAILED)?;
    file.write_all(&serde_json::to_vec(&Settings { close_to_tray }).map_err(|_| FAILED)?)
        .map_err(|_| FAILED)?;
    file.as_file().sync_all().map_err(|_| FAILED)?;
    file.persist(path).map_err(|_| FAILED)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_profile_has_one_mode_and_cannot_be_an_installed_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(profile(root).is_err());
        fs::write(root.join(".studio-gpui"), "agent-studio/2").unwrap();
        assert!(profile(root).is_err());
        fs::write(root.join(".studio-qa"), "").unwrap();
        assert!(profile(root).unwrap().1);
        fs::write(root.join(".studio-native"), "").unwrap();
        assert!(profile(root).is_err());
    }
    #[test]
    fn terminal_logins_use_the_same_os_guards_as_synthetic_clis() {
        for mask in 0u8..8 {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            fs::write(root.join(".studio-gpui"), "agent-studio/2").unwrap();
            for (bit, marker) in [
                (1, ".studio-native"),
                (2, ".studio-qa"),
                (4, ".studio-installed-clis"),
            ] {
                if mask & bit != 0 {
                    fs::write(root.join(marker), "").unwrap();
                }
            }
            if mask.count_ones() == 1 {
                assert_eq!(profile(root).unwrap().1, mask != 1);
            } else {
                assert!(profile(root).is_err());
            }
        }
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".studio-gpui"), "agent-studio/2").unwrap();
        fs::write(dir.path().join(".studio-native"), "").unwrap();
        fs::create_dir(dir.path().join(".studio-installed-clis")).unwrap();
        assert!(profile(dir.path()).is_err());
    }
    #[test]
    fn keeps_running_only_while_an_icon_can_restore_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let behavior = load(root);
        assert!(behavior.close_to_tray);
        assert!(behavior.hides_on_close(true, false));
        assert!(!behavior.hides_on_close(true, true));
        assert!(!behavior.hides_on_close(false, false));
        store(root, false).unwrap();
        let behavior = load(root);
        assert!(!behavior.hides_on_close(true, false));
        assert_eq!(
            serde_json::to_value(behavior).unwrap()["closeToTray"],
            false
        );
        assert_eq!(
            fs::read_to_string(root.join(FILE)).unwrap(),
            r#"{"closeToTray":false}"#
        );
        fs::write(root.join(FILE), b"bad").unwrap();
        assert!(load(root).close_to_tray);
    }
}
