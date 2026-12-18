use crate::{config::Bundle, release::Package};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn restart(program: &Path) -> Result<(), ()> {
    // Wait for the desktop (and the host's single writer) to close. The helper
    // receives only a numeric pid and the existing local path as positional args.
    #[cfg(target_os = "macos")]
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open "$2""#;
    #[cfg(target_os = "linux")]
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2""#;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("studio-restart")
        .arg(std::process::id().to_string())
        .arg(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| ())
}

#[cfg(target_os = "linux")]
pub(super) fn apply(package: &Package, relaunch: bool) -> Result<(), ()> {
    use std::{io::Read, os::unix::fs::PermissionsExt, path::PathBuf};
    if package.bundle != Bundle::AppImage {
        return Err(());
    }
    let image = PathBuf::from(std::env::var_os("APPIMAGE").ok_or(())?);
    if !image.is_absolute() || !fs::symlink_metadata(&image).is_ok_and(|m| m.is_file()) {
        return Err(());
    }
    let mut installed = fs::File::open(&image).map_err(|_| ())?;
    let permissions = installed.metadata().map_err(|_| ())?.permissions();
    let mut header = [0u8; 11];
    installed.read_exact(&mut header).map_err(|_| ())?;
    if !package.bundle.matches_bytes(&header) || permissions.mode() & 0o111 == 0 {
        return Err(());
    }
    let directory = image.parent().ok_or(())?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| ())?;
    file.write_all(package.bytes()).map_err(|_| ())?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(permissions.mode() & 0o777))
        .map_err(|_| ())?;
    file.as_file().sync_all().map_err(|_| ())?;
    let backup = tempfile::tempdir_in(directory).map_err(|_| ())?;
    let previous = backup.path().join("previous");
    fs::hard_link(&image, &previous).map_err(|_| ())?;
    file.persist(&image).map_err(|_| ())?;
    if relaunch && restart(&image).is_err() {
        if fs::rename(previous, &image).is_err() {
            let _ = backup.keep();
        }
        return Err(());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn apply(package: &Package, relaunch: bool) -> Result<(), ()> {
    if package.bundle != Bundle::Mac {
        return Err(());
    }
    let executable = std::env::current_exe().map_err(|_| ())?;
    let app = executable.ancestors().nth(3).ok_or(())?;
    if app.extension().is_none_or(|ext| ext != "app") {
        return Err(());
    }
    let relative = executable.strip_prefix(app).map_err(|_| ())?;
    if !relative.starts_with("Contents/MacOS") {
        return Err(());
    }
    // A release is a signed universal .app.tar.gz. Extract beside the old
    // bundle on its filesystem and validate its layout before replacing it.
    let stage = tempfile::tempdir_in(app.parent().ok_or(())?).map_err(|_| ())?;
    let mut archive = tempfile::NamedTempFile::new_in(stage.path()).map_err(|_| ())?;
    archive.write_all(package.bytes()).map_err(|_| ())?;
    archive.flush().map_err(|_| ())?;
    let stage_app = stage.path().join("next");
    fs::create_dir(&stage_app).map_err(|_| ())?;
    let result = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive.path())
        .arg("-C")
        .arg(&stage_app)
        .arg("--strip-components=1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| ())?;
    if !result.success()
        || !stage_app.join("Contents/Info.plist").is_file()
        || !stage_app.join(relative).is_file()
    {
        return Err(());
    }
    let backup = stage.path().join("previous");
    fs::rename(app, &backup).map_err(|_| ())?;
    if fs::rename(&stage_app, app).is_err() {
        if fs::rename(&backup, app).is_err() {
            let _ = stage.keep();
        }
        return Err(());
    }
    if relaunch && restart(app).is_err() {
        if fs::rename(app, &stage_app).is_err() || fs::rename(&backup, app).is_err() {
            let _ = stage.keep();
        }
        return Err(());
    }
    Ok(())
}
