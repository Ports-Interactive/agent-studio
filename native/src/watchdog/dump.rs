//! A minidump of the frozen app, saved by a helper process of this same program, which a process
//! cannot safely do for itself. As 1.x saves it (src-tauri/src/watchdog.rs).
#[cfg(windows)]
use agent_studio_core::diagnostics::{FOLDER, prune};
use std::path::Path;
#[cfg(windows)]
use std::time::{Duration, Instant};

/// Starts the helper that saves a minidump of this process.
pub const DUMP: &str = "--write-minidump";
/// How long the helper may take to save one.
#[cfg(windows)]
const DUMP_TIME: Duration = Duration::from_secs(60);
#[cfg(windows)]
const KEEP_DUMPS: usize = 3;

/// A file name the dump helper accepts: the stamp and kind this module writes.
#[cfg(any(windows, test))]
fn valid_name(name: &str) -> bool {
    (1..=80).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Has the helper save a minidump of this process, returning its file name.
#[cfg(windows)]
pub(super) fn dump(folder: &Path, name: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|_| "Cannot locate the app")?;
    let mut helper = std::process::Command::new(exe)
        .args([DUMP, &std::process::id().to_string(), name])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|_| "Cannot start the minidump helper")?;
    let deadline = Instant::now() + DUMP_TIME;
    loop {
        match helper.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("The minidump helper failed".into()),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(200)),
            _ => {
                let _ = helper.kill();
                return Err("The minidump helper did not finish".into());
            }
        }
    }
    prune(folder, KEEP_DUMPS, |name| name.ends_with(".dmp"));
    Ok(format!("{name}.dmp"))
}

#[cfg(not(windows))]
pub(super) fn dump(_folder: &Path, _name: &str) -> Result<String, String> {
    Err("Minidumps are saved on Windows only".into())
}

/// The helper: saves a minidump of the app process `args` names into this app's diagnostics
/// folder, under a name the watch chose. It dumps only a process running this same program.
#[cfg(windows)]
pub fn dump_main(data: &Path, args: &[String]) -> i32 {
    match write_dump(data, args) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}

#[cfg(windows)]
fn write_dump(data: &Path, args: &[String]) -> Result<(), &'static str> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            Diagnostics::Debug::{
                MiniDumpWithHandleData, MiniDumpWithProcessThreadData, MiniDumpWithThreadInfo,
                MiniDumpWithUnloadedModules, MiniDumpWriteDump,
            },
            Threading::{
                OpenProcess, PROCESS_DUP_HANDLE, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
                QueryFullProcessImageNameW,
            },
        },
    };
    let [pid, name] = args else {
        return Err("Expected a process and a name");
    };
    let pid: u32 = pid.parse().map_err(|_| "Invalid process")?;
    if !valid_name(name) {
        return Err("Invalid name");
    }
    let folder = data.join(FOLDER);
    if !folder.is_dir() {
        return Err("No diagnostics folder");
    }
    let own = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|_| "Cannot locate this program")?;
    // SAFETY: the handle is checked, used for this process only and closed below.
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE,
            0,
            pid,
        )
    };
    if process.is_null() {
        return Err("Cannot open the process");
    }
    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: closes the handle OpenProcess returned, once.
            unsafe { CloseHandle(self.0) };
        }
    }
    let process = Owned(process);
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer holds `length` UTF-16 units, which the call updates.
    if unsafe { QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut length) } == 0 {
        return Err("Cannot read the process image");
    }
    let image = std::ffi::OsString::from_wide(&buffer[..length as usize]);
    if std::fs::canonicalize(image).ok().as_ref() != Some(&own) {
        return Err("Not this program");
    }
    let path = folder.join(format!("{name}.dmp"));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| "Cannot create the dump")?;
    // SAFETY: both handles stay open for the call; the optional streams are absent.
    let written = unsafe {
        MiniDumpWriteDump(
            process.0,
            pid,
            file.as_raw_handle() as HANDLE,
            MiniDumpWithHandleData
                | MiniDumpWithUnloadedModules
                | MiniDumpWithProcessThreadData
                | MiniDumpWithThreadInfo,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    drop(file);
    if written == 0 {
        let _ = std::fs::remove_file(&path);
        return Err("Cannot write the dump");
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_helper_takes_only_a_name_the_watch_writes() {
        assert!(valid_name("2026-12-22T01-02-03-004Z-windowThread"));
        for name in ["", "../out", "a.dmp", &"x".repeat(81)] {
            assert!(!valid_name(name), "{name}");
        }
        let folder = tempfile::tempdir().unwrap();
        let args = |pid: &str, name: &str| [pid.to_string(), name.to_string()];
        assert_eq!(
            write_dump(folder.path(), &args("1", "name")),
            Err("No diagnostics folder")
        );
        std::fs::create_dir(folder.path().join(FOLDER)).unwrap();
        assert_eq!(
            write_dump(folder.path(), &args("x", "name")),
            Err("Invalid process")
        );
        assert_eq!(
            write_dump(folder.path(), &args("1", "../n")),
            Err("Invalid name")
        );
        assert_eq!(
            write_dump(folder.path(), &[]),
            Err("Expected a process and a name")
        );
    }

    /// Tells a run of these tests that it is there to be dumped.
    const STANDS_IN: &str = "AGENT_STUDIO_STANDS_IN";

    /// Stands in for the app while its dump is saved, until its input ends.
    #[test]
    #[ignore = "a process for the test of a dump"]
    fn stands_in_for_the_app() {
        if std::env::var_os(STANDS_IN).is_some() {
            let _ = std::io::read_to_string(std::io::stdin());
        }
    }

    #[test]
    fn dumps_a_process_of_this_program() {
        let folder = tempfile::tempdir().unwrap();
        let diagnostics = folder.path().join(FOLDER);
        std::fs::create_dir(&diagnostics).unwrap();
        // Another process than this one, whose other tests a dump would stop: where one of them held
        // what the dump needs, neither would ever go on.
        let mut app = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact"])
            .arg("watchdog::dump::tests::stands_in_for_the_app")
            .env(STANDS_IN, "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // It runs once it says anything.
        let mut says = app.stdout.take().unwrap();
        std::io::Read::read_exact(&mut says, &mut [0]).unwrap();
        let args = [app.id().to_string(), "stamp-windowThread".to_string()];
        let dumped = write_dump(folder.path(), &args);
        drop(app.stdin.take());
        let _ = app.wait();
        assert_eq!(dumped, Ok(()));
        let dump = std::fs::read(diagnostics.join("stamp-windowThread.dmp")).unwrap();
        assert!(dump.starts_with(b"MDMP"));
        // Not one of another program.
        let mut other = std::process::Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let refused = write_dump(folder.path(), &[other.id().to_string(), "other".into()]);
        let _ = other.kill();
        let _ = other.wait();
        assert_eq!(refused, Err("Not this program"));
    }
}
