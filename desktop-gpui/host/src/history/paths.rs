use super::*;
use serde::Serialize;
use std::{env, fs::File, io, time::SystemTime};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Roots {
    pub claude: PathBuf,
    pub codex: PathBuf,
    home: PathBuf,
    roaming: Option<PathBuf>,
    local: Option<PathBuf>,
}

pub(crate) fn roots(mode: Mode, profile: &Path) -> Result<Value> {
    let roots = match mode {
        Mode::Fixtures => Roots::fixture(profile),
        Mode::Private => Roots::desktop_user()?,
        Mode::Installed => return Err(INVALID.into()),
    };
    serde_json::to_value(roots).map_err(|_| UNAVAILABLE.into())
}

impl Roots {
    fn desktop_user() -> Result<Self> {
        let variable = |key| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home =
            variable(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok_or(UNAVAILABLE)?;
        Ok(Self {
            claude: variable("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude")),
            codex: variable("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            home,
            roaming: variable("APPDATA"),
            local: variable("LOCALAPPDATA"),
        })
    }

    pub fn fixture(profile: &Path) -> Self {
        let home = profile.join("fixture-history");
        Self {
            claude: home.join(".claude"),
            codex: home.join(".codex"),
            roaming: Some(home.join("roaming")),
            local: Some(home.join("local")),
            home,
        }
    }

    /// Neither an empty override, the filesystem root nor a network mount
    /// can be treated as a user store. Check this before any directory probe.
    pub fn root(path: &Path) -> Result<()> {
        if path.file_name().is_none() || !local(path) {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub fn desktop(&self) -> Vec<PathBuf> {
        #[cfg(windows)]
        {
            // Only these directory names are part of Claude Desktop's history.
            // Follow neither Store package junctions nor an override to a network share.
            let roaming = self
                .roaming
                .clone()
                .filter(|path| Self::root(path).is_ok() && directory(path));
            let local = self
                .local
                .clone()
                .filter(|path| Self::root(path).is_ok() && directory(path));
            imports::claude::windows_roots(roaming, local)
                .into_iter()
                .filter(|root| directory(&root.join("claude-code-sessions")))
                .collect()
        }
        #[cfg(not(windows))]
        {
            let folder = if cfg!(target_os = "macos") {
                "Library/Application Support/Claude"
            } else {
                ".config/Claude"
            };
            Self::root(&self.home)
                .ok()
                .map(|_| self.home.join(folder))
                .into_iter()
                .collect()
        }
    }
}

pub(super) fn local(path: &Path) -> bool {
    use std::path::Component;
    #[cfg(windows)]
    {
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let (std::path::Prefix::Disk(drive) | std::path::Prefix::VerbatimDisk(drive)) =
            prefix.kind()
        else {
            return false;
        };
        let name = [drive as u16, b':' as u16, b'\\' as u16, 0];
        // SAFETY: name is a NUL-terminated absolute drive root. Accept
        // removable, fixed, optical or RAM volumes, never a network drive.
        let kind = unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(name.as_ptr()) };
        if !matches!(kind, 2 | 3 | 5 | 6) {
            return false;
        }
    }
    path.is_absolute()
        && !path.components().any(|part| match part {
            Component::CurDir | Component::ParentDir => true,
            Component::Normal(name) => !name
                .to_str()
                .is_some_and(|s| !cfg!(windows) || (!s.contains(':') && !s.ends_with([' ', '.']))),
            _ => false,
        })
}

/// Reject symlinks and directory junctions before enumerating their contents.
pub(crate) fn directory(path: &Path) -> bool {
    local(path)
        && path
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(|p| crate::profile::plain(p, true))
}

pub(super) fn available(path: &Path) -> Result<bool> {
    if !local(path) {
        return Err(INVALID.into());
    }
    for dir in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        match dir.symlink_metadata() {
            Ok(_) if crate::profile::plain(dir, true) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            _ => return Err(UNAVAILABLE.into()),
        }
    }
    Ok(true)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Entry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    identity: (u64, u64),
}

impl Entry {
    pub(super) fn read(path: &Path) -> Result<Self> {
        Self::capture(path).map(|(entry, _)| entry)
    }

    // Parse the handle just validated, never a subsequent path lookup.
    fn capture(path: &Path) -> Result<(Self, File)> {
        if !local(path) || !path.parent().is_some_and(directory) {
            return Err(INVALID.into());
        }
        Self::inspect_plain(path)
    }

    /// For a path whose ancestors the caller has checked. The cross-profile
    /// transfer is the only caller admitting the selected distribution share.
    pub(crate) fn inspect_plain(path: &Path) -> Result<(Self, File)> {
        if !crate::profile::plain(path, false) {
            return Err(INVALID.into());
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let input = options.open(path).map_err(|_| STALE)?;
        let meta = input.metadata().map_err(|_| STALE)?;
        if !meta.is_file() {
            return Err(INVALID.into());
        }
        #[cfg(windows)]
        let identity = {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{
                GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
                FILE_ATTRIBUTE_REPARSE_POINT,
            };
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            // SAFETY: input retains a valid file handle and info is writable until return.
            if unsafe { GetFileInformationByHandle(input.as_raw_handle(), &mut info) } == 0
                || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || info.nNumberOfLinks != 1
            {
                return Err(INVALID.into());
            }
            (
                info.dwVolumeSerialNumber as u64,
                (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
            )
        };
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() != 1 {
                return Err(INVALID.into());
            }
            (meta.dev(), meta.ino())
        };
        Ok((
            Self {
                path: path.to_owned(),
                size: meta.len(),
                modified: meta.modified().map_err(|_| STALE)?,
                identity,
            },
            input,
        ))
    }

    pub fn open(&self) -> Result<File> {
        let (current, file) = Self::capture(&self.path)?;
        if current != *self {
            return Err(STALE.into());
        }
        Ok(file)
    }

    pub fn confirm(&self) -> Result<()> {
        if &Self::read(&self.path)? != self {
            return Err(STALE.into());
        }
        Ok(())
    }
}

pub(crate) fn open(path: &Path) -> Result<File> {
    Entry::capture(path).map(|(_, file)| file)
}

pub(crate) fn read_index(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut output = Vec::new();
    open(path)?
        .read_to_end(&mut output)
        .map_err(|_| UNAVAILABLE)?;
    Ok(output)
}
