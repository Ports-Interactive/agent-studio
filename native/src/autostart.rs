//! Starting with the computer: Agent Studio opens hidden in the tray when the user signs in, off
//! unless they choose it. Windows holds the choice itself, as an entry of the user's Run key that
//! Task Manager's Startup apps shows and can turn off too, and that the uninstaller removes with
//! the app; macOS holds it as a launch agent of the user's.
use std::path::Path;

/// Told to a start the user did not ask for, which shows no window.
pub const BACKGROUND: &str = "--background";

/// Whether the app starts as the user signs in.
pub fn enabled() -> bool {
    system::enabled()
}

pub fn set(enabled: bool) -> Result<(), String> {
    let program = std::env::current_exe().map_err(|_| UNSET)?;
    system::set(enabled.then_some(program.as_path())).map_err(|_| UNSET.into())
}

const UNSET: &str = "Could not change whether Agent Studio starts with this computer.";

#[cfg(windows)]
use windows as system;

#[cfg(windows)]
mod windows {
    use super::{BACKGROUND, Path};
    use crate::identity::PRODUCT_NAME;
    use std::io;
    use winreg::{
        RegKey, RegValue,
        enums::{HKEY_CURRENT_USER, RegType::REG_BINARY},
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where Task Manager keeps what the user turned off there, by the same names.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    pub fn enabled() -> bool {
        entry(&RegKey::predef(HKEY_CURRENT_USER), PRODUCT_NAME)
    }

    pub fn set(program: Option<&Path>) -> io::Result<()> {
        write(&RegKey::predef(HKEY_CURRENT_USER), PRODUCT_NAME, program)
    }

    fn entry(user: &RegKey, name: &str) -> bool {
        let runs = user
            .open_subkey(RUN)
            .and_then(|run| run.get_value::<String, _>(name));
        // Its first byte is odd once turned off, with the time it was in the others.
        let off = user
            .open_subkey(APPROVED)
            .and_then(|approved| approved.get_raw_value(name))
            .is_ok_and(|value| value.bytes.first().is_some_and(|state| state & 1 == 1));
        runs.is_ok() && !off
    }

    fn write(user: &RegKey, name: &str, program: Option<&Path>) -> io::Result<()> {
        let (run, _) = user.create_subkey(RUN)?;
        let Some(program) = program else {
            return match run.delete_value(name) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        };
        run.set_value(name, &format!("\"{}\" {BACKGROUND}", program.display()))?;
        // Turned off in Task Manager before, it would stay off.
        if let Ok(approved) = user.open_subkey_with_flags(APPROVED, winreg::enums::KEY_ALL_ACCESS)
            && approved.get_raw_value(name).is_ok()
        {
            let mut on = vec![0u8; 12];
            on[0] = 2;
            approved.set_raw_value(
                name,
                &RegValue {
                    bytes: on,
                    vtype: REG_BINARY,
                },
            )?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A key of the tests' own, removed at the end.
        struct Scratch(RegKey, String);
        impl Scratch {
            fn new() -> Self {
                let path = format!("Software\\agent-studio-test-{}", std::process::id());
                let user = RegKey::predef(HKEY_CURRENT_USER);
                Self(user.create_subkey(&path).unwrap().0, path)
            }
        }
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.1);
            }
        }

        #[test]
        fn the_run_key_holds_the_choice_and_task_managers_counts() {
            let scratch = Scratch::new();
            let user = &scratch.0;
            assert!(!entry(user, "App"));
            // Turning off what is off is no error.
            write(user, "App", None).unwrap();
            write(user, "App", Some(Path::new(r"C:\Some Where\app.exe"))).unwrap();
            assert!(entry(user, "App") && !entry(user, "Other"));
            let run: String = user.open_subkey(RUN).unwrap().get_value("App").unwrap();
            assert_eq!(run, r#""C:\Some Where\app.exe" --background"#);
            // Task Manager's way of turning it off.
            let (approved, _) = user.create_subkey(APPROVED).unwrap();
            let off = RegValue {
                bytes: vec![3, 0, 0, 0, 9, 9, 9, 9, 9, 9, 9, 9],
                vtype: REG_BINARY,
            };
            approved.set_raw_value("App", &off).unwrap();
            assert!(!entry(user, "App"));
            write(user, "App", Some(Path::new(r"C:\app.exe"))).unwrap();
            assert!(entry(user, "App"));
            write(user, "App", None).unwrap();
            assert!(!entry(user, "App"));
        }
    }
}

#[cfg(target_os = "macos")]
use macos as system;

#[cfg(target_os = "macos")]
mod macos {
    use super::{BACKGROUND, Path};
    use crate::identity::IDENTIFIER;
    use std::{io, path::PathBuf};

    fn agent() -> io::Result<PathBuf> {
        let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
        Ok(home
            .join("Library/LaunchAgents")
            .join(format!("{IDENTIFIER}.plist")))
    }

    pub fn enabled() -> bool {
        agent().is_ok_and(|agent| agent.exists())
    }

    pub fn set(program: Option<&Path>) -> io::Result<()> {
        let agent = agent()?;
        let Some(program) = program else {
            return match std::fs::remove_file(agent) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        };
        let program = program
            .display()
            .to_string()
            .replace('&', "&amp;")
            .replace('<', "&lt;");
        std::fs::create_dir_all(agent.parent().unwrap_or(Path::new("/")))?;
        std::fs::write(
            agent,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{IDENTIFIER}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{program}</string>
    <string>{BACKGROUND}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#
            ),
        )
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
use other as system;

#[cfg(not(any(windows, target_os = "macos")))]
mod other {
    use super::Path;
    use std::io;

    pub fn enabled() -> bool {
        false
    }
    pub fn set(_: Option<&Path>) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
