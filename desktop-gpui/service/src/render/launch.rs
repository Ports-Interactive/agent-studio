//! Chromium receives exactly two private pipe endpoints. Never expose a
//! debugging port or inherit the host's home, credentials or CLI settings.
use super::{FAILED, IO, ResultOf};
use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    io::{self, PipeReader, PipeWriter},
    path::Path,
};

#[cfg(unix)]
pub(super) use super::unix::Process;
#[cfg(windows)]
pub(super) use super::windows::Process;

pub(super) fn temporary(root: &Path) -> ResultOf<tempfile::TempDir> {
    fn directory(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|info| {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if info.file_attributes() & 0x400 != 0 {
                    return false;
                }
            }
            info.is_dir() && !info.is_symlink()
        })
    }
    let tmp = root.join("tmp");
    if !root.is_absolute() || !directory(root) || !directory(&tmp) {
        return Err(IO.into());
    }
    tempfile::Builder::new()
        .prefix("model-")
        .tempdir_in(tmp)
        .map_err(|_| IO.into())
}

pub(super) fn open(exe: &Path, home: &Path) -> ResultOf<(Process, PipeReader, PipeWriter)> {
    let (read, tx) = io::pipe().map_err(|_| FAILED)?;
    let (rx, write) = io::pipe().map_err(|_| FAILED)?;
    let mut args: Vec<OsString> = [
        "--headless",
        "--remote-debugging-pipe",
        "--no-first-run",
        "--no-default-browser-check",
        "--no-startup-window",
        "--disable-background-networking",
        "--disable-breakpad",
        "--disable-component-update",
        "--disable-default-apps",
        "--disable-extensions",
        "--disable-sync",
        "--disable-logging",
        "--no-pings",
        "--host-resolver-rules=MAP * ~NOTFOUND",
        "--proxy-server=http://127.0.0.1:0",
        "--proxy-bypass-list=<-loopback>",
        "--password-store=basic",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let mut data = OsString::from("--user-data-dir=");
    data.push(home.join("browser"));
    args.push(data);
    let mut envs = BTreeMap::new();
    for key in [
        "COMSPEC",
        "COMPUTERNAME",
        "LANG",
        "LC_ALL",
        "NUMBER_OF_PROCESSORS",
        "OS",
        "PROCESSOR_ARCHITECTURE",
        "SystemRoot",
        "TZ",
        "WINDIR",
    ] {
        if let Some(value) = env::var_os(key) {
            envs.insert(key, value);
        }
    }
    #[cfg(unix)]
    envs.insert("PATH", "/usr/bin:/bin".into());
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TMP",
        "TEMP",
        "TMPDIR",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        envs.insert(key, home.as_os_str().to_owned());
    }
    let process = Process::start(exe, home, args, envs, read, write).map_err(|_| FAILED)?;
    Ok((process, rx, tx))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_profiles_require_a_real_private_subdirectory_and_get_removed() {
        let dir = tempfile::tempdir().unwrap();
        assert!(temporary(dir.path()).is_err());
        let tmp = dir.path().join("tmp");
        std::fs::create_dir(&tmp).unwrap();
        let profile = temporary(dir.path()).unwrap();
        let path = profile.path().to_owned();
        assert!(path.starts_with(&tmp));
        drop(profile);
        assert!(!path.exists());
    }
}
