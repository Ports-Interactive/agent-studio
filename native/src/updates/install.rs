//! Replaces this copy with a verified package, as Tauri's updater does for 1.x: Windows runs the
//! package, an installer that closes what is left of the app and starts it again when asked to;
//! macOS puts the new app in the old one's place.
use crate::autostart::BACKGROUND;
use semver::Version;
use std::{ffi::OsString, io};

/// Installs `bytes`, starting the app again after it when `relaunch` is set. On success the app
/// must end at once.
pub fn run(bytes: &[u8], version: &Version, relaunch: bool) -> io::Result<()> {
    system::run(bytes, version, relaunch)
}

/// What the app was started with, to start it with again: but for starting unseen, which only
/// signing in asks for.
fn arguments() -> impl Iterator<Item = OsString> {
    std::env::args_os()
        .skip(1)
        .filter(|argument| argument != BACKGROUND)
}

#[cfg(windows)]
use windows as system;

#[cfg(windows)]
mod windows {
    use super::{OsString, Version, arguments, io};
    use crate::identity::PRODUCT_NAME;
    use std::{
        ffi::OsStr,
        io::Write,
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::{Path, PathBuf},
    };
    use windows_sys::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOW},
        w,
    };

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Installer {
        Nsis,
        Msi,
    }

    impl Installer {
        /// What a package is, by its first bytes: a program or a Windows Installer database.
        fn of(bytes: &[u8]) -> Option<Self> {
            const DATABASE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
            match bytes {
                [b'M', b'Z', ..] => Some(Self::Nsis),
                _ if bytes.starts_with(DATABASE) => Some(Self::Msi),
                _ => None,
            }
        }

        fn extension(self) -> &'static str {
            match self {
                Self::Nsis => ".exe",
                Self::Msi => ".msi",
            }
        }
    }

    pub fn run(bytes: &[u8], version: &Version, relaunch: bool) -> io::Result<()> {
        let installer = Installer::of(bytes).ok_or(io::ErrorKind::InvalidData)?;
        let path = keep(bytes, version, installer)?;
        let program = match installer {
            Installer::Nsis => path.clone().into_os_string(),
            Installer::Msi => std::env::var_os("SYSTEMROOT").map_or_else(
                || "msiexec.exe".into(),
                |root| Path::new(&root).join(r"System32\msiexec.exe").into(),
            ),
        };
        let again = relaunch.then(|| arguments().collect::<Vec<_>>());
        let parameters = parameters(installer, &path, again.as_deref());
        let (program, parameters) = (wide(&program), wide(&parameters));
        // SAFETY: both strings end in NUL and live through the call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                w!("open"),
                program.as_ptr(),
                parameters.as_ptr(),
                std::ptr::null(),
                SW_SHOW,
            )
        };
        if result as isize <= 32 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// The package in a folder of its own, which outlives this process for the installer.
    fn keep(bytes: &[u8], version: &Version, installer: Installer) -> io::Result<PathBuf> {
        let folder = tempfile::Builder::new()
            .prefix(&format!("{PRODUCT_NAME}-{version}-updater-"))
            .tempdir()?
            .keep();
        let name = format!("{PRODUCT_NAME}-{version}-installer");
        let path = folder.join(name + installer.extension());
        let mut file = std::fs::File::create_new(&path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(path)
    }

    /// The installer's own command line: only its progress shows, and it starts the app again,
    /// with what `again` holds, when there is any.
    fn parameters(installer: Installer, path: &Path, again: Option<&[OsString]>) -> OsString {
        let mut parts: Vec<OsString> = Vec::new();
        match installer {
            Installer::Nsis => {
                parts.extend(["/P", "/UPDATE"].map(Into::into));
                if let Some(again) = again {
                    parts.extend(["/R", "/ARGS"].map(Into::into));
                    parts.extend(again.iter().map(|argument| nsis_argument(argument)));
                }
            }
            Installer::Msi => {
                let mut quoted = OsString::from("\"");
                quoted.push(path);
                quoted.push("\"");
                parts.extend([
                    "/i".into(),
                    quoted,
                    "/passive".into(),
                    "/promptrestart".into(),
                ]);
                if let Some(again) = again {
                    let again: Vec<_> = again
                        .iter()
                        .map(|argument| msi_argument(argument))
                        .collect();
                    parts.push("AUTOLAUNCHAPP=True".into());
                    parts.push(format!("LAUNCHAPPARGS=\"{}\"", again.join(" ")).into());
                }
            }
        }
        parts.join(OsStr::new(" "))
    }

    /// As the standard library quotes an argument, and quoted for a slash too, which NSIS would
    /// take for one of its own.
    fn nsis_argument(argument: &OsStr) -> OsString {
        let quote = argument.is_empty()
            || argument
                .as_encoded_bytes()
                .iter()
                .any(|byte| b" \t/".contains(byte));
        let mark = u16::from(b'"');
        let slash = u16::from(b'\\');
        let mut text: Vec<u16> = Vec::new();
        if quote {
            text.push(mark);
        }
        let mut slashes = 0;
        for unit in argument.encode_wide() {
            if unit == slash {
                slashes += 1;
            } else {
                if unit == mark {
                    text.extend(std::iter::repeat_n(slash, slashes + 1));
                }
                slashes = 0;
            }
            text.push(unit);
        }
        if quote {
            text.extend(std::iter::repeat_n(slash, slashes));
            text.push(mark);
        }
        OsString::from_wide(&text)
    }

    /// An argument inside a property of Windows Installer's, where a quote is written twice.
    fn msi_argument(argument: &OsStr) -> String {
        let text = argument.to_string_lossy();
        if text.is_empty() {
            return "\"\"\"\"".into();
        }
        if !text.contains([' ', '"']) {
            return text.into_owned();
        }
        let text = text.replace('"', "\"\"\"\"");
        match text.split_once('=').filter(|_| text.starts_with('-')) {
            Some((name, value)) => format!("{name}=\"\"{value}\"\""),
            None => format!("\"\"{text}\"\""),
        }
    }

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn installers_get_what_1_x_gave_them() {
            let path = Path::new(r"C:\Temp folder\app.msi");
            let again = [OsString::from("--flag"), OsString::from("a b/c")];
            assert_eq!(
                parameters(Installer::Nsis, path, Some(&again)),
                r#"/P /UPDATE /R /ARGS --flag "a b/c""#
            );
            assert_eq!(parameters(Installer::Nsis, path, None), "/P /UPDATE");
            assert_eq!(
                parameters(Installer::Msi, path, None),
                r#"/i "C:\Temp folder\app.msi" /passive /promptrestart"#
            );
            assert_eq!(
                parameters(Installer::Msi, path, Some(&again)),
                r#"/i "C:\Temp folder\app.msi" /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS="--flag ""a b/c""""#
            );
        }

        #[test]
        fn arguments_reach_the_app_as_they_were() {
            for (argument, written) in [
                ("plain", "plain"),
                ("", r#""""#),
                (r"C:\folder\", r"C:\folder\"),
                (r"C:\a folder\", r#""C:\a folder\\""#),
                (r#"say "hi""#, r#""say \"hi\"""#),
                ("/slash", r#""/slash""#),
            ] {
                assert_eq!(nsis_argument(OsStr::new(argument)), written);
            }
            for (argument, written) in [
                ("plain", "plain"),
                ("", r#""""""#),
                ("a b", r#"""a b"""#),
                ("--name=a b", r#"--name=""a b"""#),
            ] {
                assert_eq!(msi_argument(OsStr::new(argument)), written);
            }
        }

        #[test]
        fn a_package_is_told_by_its_first_bytes() {
            assert_eq!(Installer::of(b"MZ\x90"), Some(Installer::Nsis));
            let database = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
            assert_eq!(Installer::of(&database), Some(Installer::Msi));
            assert_eq!(Installer::of(b"<html>"), None);
            assert!(run(b"<html>", &"2.0.0".parse().unwrap(), false).is_err());
        }
    }
}

#[cfg(target_os = "macos")]
use macos as system;

#[cfg(target_os = "macos")]
mod macos {
    use super::{Version, arguments, io};
    use std::path::{Path, PathBuf};

    /// The bundle this program runs from: `<app>.app/Contents/MacOS/<program>`.
    fn bundle() -> io::Result<PathBuf> {
        let program = std::env::current_exe()?;
        let bundle = program.ancestors().nth(3).unwrap_or(Path::new(""));
        if bundle.extension().is_some_and(|kind| kind == "app") {
            Ok(bundle.into())
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    /// What puts `new` in the place of `app` in a shell. The one that was there lies at `old` meanwhile, and is back
    /// where that fails.
    fn replaces(app: &Path, new: &Path, old: &Path) -> String {
        let [app, new, old] = [app, new, old].map(|path| {
            let text = path.display().to_string();
            format!("'{}'", text.replace('\'', r"'\''"))
        });
        format!(
            "mv {app} {old} && if mv {new} {app}; then rm -rf {old}; else mv {old} {app}; exit 1; fi"
        )
    }

    pub fn run(bytes: &[u8], _: &Version, relaunch: bool) -> io::Result<()> {
        let app = bundle()?;
        let program = std::env::current_exe()?;
        let old = tempfile::Builder::new().prefix("current_app").tempdir()?;
        let new = tempfile::Builder::new().prefix("updated_app").tempdir()?;
        // The archive holds the bundle, under its name.
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
        for entry in archive.entries()? {
            let mut entry = entry?;
            let path: PathBuf = entry.path()?.iter().skip(1).collect();
            let path = new.path().join(path);
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            entry.unpack(&path)?;
        }
        match std::fs::rename(&app, old.path().join("app")) {
            Ok(()) => {
                if let Err(error) = std::fs::rename(new.path(), &app) {
                    // The app that was there stays.
                    let _ = std::fs::rename(old.path().join("app"), &app);
                    return Err(error);
                }
            }
            // An app installed for everyone is replaced with an administrator's word.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                let script = replaces(&app, new.path(), &old.path().join("app"));
                let script = script.replace('\\', r"\\").replace('"', "\\\"");
                let status = std::process::Command::new("/usr/bin/osascript")
                    .args([
                        "-e",
                        &format!("do shell script \"{script}\" with administrator privileges"),
                    ])
                    .status()?;
                if !status.success() {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
            }
            Err(error) => return Err(error),
        }
        // The Finder and the Dock look at the bundle again.
        let _ = std::process::Command::new("touch").arg(&app).status();
        if relaunch {
            std::process::Command::new(program)
                .args(arguments())
                .spawn()?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_app_that_was_there_goes_only_once_the_new_one_stands() {
            let folder = tempfile::tempdir().unwrap();
            let [app, new, old] =
                ["It's an app.app", "new", "old"].map(|name| folder.path().join(name));
            let holds = |path: &Path| std::fs::read_to_string(path.join("version")).ok();
            let made = |path: &Path, version: &str| {
                std::fs::create_dir(path).unwrap();
                std::fs::write(path.join("version"), version).unwrap();
            };
            let runs = || {
                let script = replaces(&app, &new, &old);
                let shell = std::process::Command::new("/bin/sh")
                    .args(["-c", &script])
                    .output();
                shell.unwrap().status.success()
            };
            made(&app, "1");
            assert!(!runs(), "there is none to take its place");
            assert_eq!(holds(&app).as_deref(), Some("1"));
            made(&new, "2");
            assert!(runs());
            assert_eq!(holds(&app).as_deref(), Some("2"));
            assert!(!old.exists() && !new.exists());
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
use other as system;

#[cfg(not(any(windows, target_os = "macos")))]
mod other {
    use super::{Version, io};

    pub fn run(_: &[u8], _: &Version, _: bool) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
