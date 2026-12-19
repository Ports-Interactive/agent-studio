//! WebView2 is a native child of the GPUI window, on a dedicated STA with its
//! own message queue. Never construct, communicate with or drop a WebView on
//! the GPUI thread. Browser callbacks enqueue commands to avoid COM reentry.
mod protocol;
pub(crate) mod published;
mod view;

use crate::{
    Event, Surfaces,
    core::{Command, Controller, Feedback},
};
use async_channel::{Receiver, Sender};
pub(crate) use protocol::Stream;
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr,
    sync::Arc,
    thread,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, WAIT_FAILED},
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    System::Threading::{CreateEventW, INFINITE, SetEvent},
    UI::WindowsAndMessaging::{
        DispatchMessageW, GetWindowThreadProcessId, MSG, MWMO_INPUTAVAILABLE,
        MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
        WM_QUIT,
    },
};

const FAILED: &str = "Could not start the embedded browser.";
const INVALID: &str = "Choose an initialized Agent Studio 2.0 profile.";

pub(crate) struct Wake(isize);
impl Wake {
    fn new() -> Result<Self, String> {
        // SAFETY: unnamed auto-reset event, retained until both sides close.
        let handle = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
        if handle.is_null() {
            Err(FAILED.into())
        } else {
            Ok(Self(handle as isize))
        }
    }
    pub fn signal(&self) {
        // SAFETY: self owns the event handle and no thread closes it early.
        unsafe {
            SetEvent(self.0 as HANDLE);
        }
    }
    fn wait(&self) -> Result<(), String> {
        // SAFETY: one borrowed event handle, no pointer retained.
        let status = unsafe {
            MsgWaitForMultipleObjectsEx(
                1,
                &(self.0 as HANDLE),
                INFINITE,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if status == WAIT_FAILED {
            Err(FAILED.into())
        } else {
            Ok(())
        }
    }
}
impl Drop for Wake {
    fn drop(&mut self) {
        // SAFETY: the last reference to the event has gone away.
        unsafe {
            CloseHandle(self.0 as HANDLE);
        }
    }
}

fn plain(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|data| {
        data.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && if directory {
                data.is_dir()
            } else {
                data.is_file()
            }
    })
}
struct Profile {
    root: PathBuf,
    isolated: bool,
}
impl Profile {
    fn check(root: PathBuf) -> Result<Self, String> {
        if !root.is_absolute() || !plain(&root, true) {
            return Err(INVALID.into());
        }
        let marker = root.join(".studio-gpui");
        let qa = root.join(".studio-qa");
        let native = root.join(".studio-native");
        if !plain(&marker, false)
            || fs::read_to_string(marker).ok().as_deref() != Some("agent-studio/2")
        {
            return Err(INVALID.into());
        }
        let isolated = qa.try_exists().map_err(|_| INVALID)?;
        if isolated == native.try_exists().map_err(|_| INVALID)?
            || !plain(if isolated { &qa } else { &native }, false)
        {
            return Err(INVALID.into());
        }
        Ok(Self { root, isolated })
    }
    fn directory(&self, account: Option<&str>) -> Result<PathBuf, String> {
        if self.isolated && account.is_some() {
            return Err("Published pages are unavailable in an isolated profile.".into());
        }
        self.webview_directory(account)
    }
    fn webview_directory(&self, account: Option<&str>) -> Result<PathBuf, String> {
        fn child(root: &Path, name: &str) -> Result<PathBuf, String> {
            let path = root.join(name);
            if let Err(error) = fs::create_dir(&path)
                && error.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(FAILED.into());
            }
            if !plain(&path, true) {
                return Err(INVALID.into());
            }
            Ok(path)
        }
        // WebView2 environment overrides take precedence over WebContext.
        // Never silently fall back to a shared or externally configured profile.
        if [
            "WEBVIEW2_USER_DATA_FOLDER",
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|s| !s.is_empty()))
        {
            return Err("WebView2 overrides prevent profile isolation.".into());
        }
        match account {
            Some(id) if crate::types::uuid(id) => {
                child(&child(&self.root, "claude-ai")?, &id.to_ascii_lowercase())
            }
            Some(_) => Err(INVALID.into()),
            None => child(&self.root, "web-content"),
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: paired with CoInitializeEx on this thread.
        unsafe {
            CoUninitialize();
        }
    }
}
fn run(
    parent: isize,
    profile: PathBuf,
    wake: Arc<Wake>,
    submit: Feedback,
    commands: Receiver<Command>,
    events: Sender<Event>,
) -> Result<(), String> {
    // SAFETY: this is a new thread owned exclusively by the renderer.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| FAILED)?;
    }
    let _apartment = Apartment;
    let mut browser = Controller::new(
        view::Browser {
            parent: parent as HWND,
            profile: Profile::check(profile)?,
            submit,
        },
        events,
    );
    loop {
        let mut busy = false;
        if let Ok(command) = commands.try_recv() {
            if !browser.handle(command) {
                break;
            }
            busy = true;
        }
        let mut msg = MSG::default();
        // SAFETY: service only the current thread's own message queue. Wry
        // callbacks post to submit; none borrow this controller.
        if unsafe { PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == WM_QUIT {
                break;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            busy = true;
        }
        if !busy {
            wake.wait()?;
        }
    }
    Ok(())
}

pub(super) fn start(parent: isize, profile: &Path) -> Result<Surfaces, String> {
    let mut pid = 0;
    // SAFETY: this only queries the window's process. Child creation checks
    // the owner again, in case the window closed before first placement.
    if parent == 0
        || unsafe { GetWindowThreadProcessId(parent as HWND, &mut pid) } == 0
        || pid != std::process::id()
    {
        return Err("Unknown application window.".into());
    }
    let profile = std::path::absolute(profile).map_err(|_| INVALID)?;
    let (tx, rx) = async_channel::unbounded();
    let (emit, events) = async_channel::unbounded();
    let wake = Arc::new(Wake::new()?);
    let submit = Feedback::windows(tx, wake.clone());
    let feedback = submit.clone();
    let worker = thread::Builder::new()
        .name("studio-web-content".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(parent, profile, wake, feedback, rx, emit.clone())
            }));
            if let Err(message) = result.unwrap_or_else(|_| Err(FAILED.into())) {
                let _ = emit.try_send(Event::Failure { key: None, message });
            }
        })
        .map_err(|_| FAILED)?;
    Ok(Surfaces {
        submit,
        events,
        worker: Some(worker),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_missing_or_ambiguous_profile_markers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_path_buf();
        let check = || Profile::check(path.clone());
        assert!(check().is_err());
        fs::write(path.join(".studio-gpui"), "agent-studio/2").unwrap();
        assert!(check().is_err());
        fs::write(path.join(".studio-qa"), "").unwrap();
        let profile = check().unwrap();
        assert!(profile.isolated);
        assert!(
            profile
                .directory(Some(&uuid::Uuid::new_v4().to_string()))
                .is_err()
        );
        assert!(!path.join("claude-ai").exists());
        fs::write(path.join(".studio-native"), "").unwrap();
        assert!(check().is_err());
        fs::remove_file(path.join(".studio-qa")).unwrap();
        assert!(!check().unwrap().isolated);
        assert!(check().unwrap().directory(Some("../other")).is_err());
        assert!(!path.join("claude-ai").exists());
    }
    #[test]
    fn never_mount_in_foreign_or_missing_window() {
        assert!(start(0, Path::new("anywhere")).is_err());
    }
}
