use crate::{config::Bundle, release::Package};
use std::{
    ffi::{OsStr, OsString},
    fs::OpenOptions,
    io::{Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_SHARE_READ,
    System::SystemInformation::GetSystemDirectoryW,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOW},
};

fn system_installer() -> Result<PathBuf, ()> {
    let mut units = vec![0u16; 260];
    loop {
        let count = unsafe { GetSystemDirectoryW(units.as_mut_ptr(), units.len() as u32) } as usize;
        if count == 0 {
            return Err(());
        }
        if count < units.len() {
            return Ok(PathBuf::from(OsString::from_wide(&units[..count])).join("msiexec.exe"));
        }
        units.resize(count + 1, 0);
    }
}

fn parameters(bundle: Bundle, file: &Path, relaunch: bool) -> Result<(PathBuf, OsString), ()> {
    match bundle {
        Bundle::Nsis => Ok((
            file.to_owned(),
            if relaunch {
                "/P /UPDATE /R /ARGS"
            } else {
                "/P /UPDATE"
            }
            .into(),
        )),
        Bundle::Msi => {
            // The package path is generated locally. Nothing in these arguments
            // comes from a release manifest or the current command line.
            if !file.is_absolute() || file.as_os_str().encode_wide().any(|c| c == 0 || c == 34) {
                return Err(());
            }
            let mut args = OsString::from("/i \"");
            args.push(file);
            args.push("\" /passive /promptrestart");
            if relaunch {
                args.push(" AUTOLAUNCHAPP=True LAUNCHAPPARGS=\"\"");
            }
            Ok((system_installer()?, args))
        }
        _ => Err(()),
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

pub(super) fn apply(root: &Path, package: &Package, relaunch: bool) -> Result<(), ()> {
    let suffix = match package.bundle {
        Bundle::Nsis => ".exe",
        Bundle::Msi => ".msi",
        _ => return Err(()),
    };
    let mut file = tempfile::Builder::new()
        .prefix("studio-update-")
        .suffix(suffix)
        .tempfile_in(root)
        .map_err(|_| ())?;
    file.write_all(package.bytes()).map_err(|_| ())?;
    file.as_file().sync_all().map_err(|_| ())?;
    let path = file.into_temp_path();

    // Keep a read lease that denies writes and replacement while ShellExecute
    // opens the file. Re-check the bytes after the writer releases its handle.
    let mut read = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .map_err(|_| ())?;
    if read.metadata().map_err(|_| ())?.len() != package.bytes().len() as u64 {
        return Err(());
    }
    let mut buffer = [0u8; 16384];
    for chunk in package.bytes().chunks(buffer.len()) {
        read.read_exact(&mut buffer[..chunk.len()])
            .map_err(|_| ())?;
        if &buffer[..chunk.len()] != chunk {
            return Err(());
        }
    }
    let (program, args) = parameters(package.bundle, &path, relaunch)?;
    let program = wide(program.as_os_str());
    let parameters = wide(&args);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            program.as_ptr(),
            parameters.as_ptr(),
            std::ptr::null(),
            SW_SHOW,
        )
    };
    if result as isize <= 32 {
        return Err(());
    }
    // The installer needs the file after the app exits, especially msiexec.
    let _ = path.keep();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive_installer_invocation_preserves_restart_intent_and_path_boundaries() {
        let path = Path::new(r"C:\synthetic test\test-更新.msi");
        let (exe, args) = parameters(Bundle::Msi, path, true).unwrap();
        assert!(exe.is_absolute() && exe.ends_with("msiexec.exe"));
        assert_eq!(
            args,
            "/i \"C:\\synthetic test\\test-更新.msi\" /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS=\"\""
        );
        let (_, args) = parameters(Bundle::Msi, path, false).unwrap();
        assert!(!args.to_string_lossy().contains("LAUNCH"));
        assert!(parameters(Bundle::Msi, Path::new("relative.msi"), false).is_err());
        assert!(parameters(Bundle::Msi, Path::new("C:\\bad\"arg"), true).is_err());
        let path = Path::new(r"C:\synthetic test\test.exe");
        assert_eq!(
            parameters(Bundle::Nsis, path, true).unwrap(),
            (path.into(), "/P /UPDATE /R /ARGS".into())
        );
        assert_eq!(
            parameters(Bundle::Nsis, path, false).unwrap(),
            (path.into(), "/P /UPDATE".into())
        );
        assert!(parameters(Bundle::AppImage, path, false).is_err());
    }
}
