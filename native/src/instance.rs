//! One Agent Studio runs on a computer at a time: another launch shows the running window and
//! ends, before anything of it starts on the same data. 1.x and 2.0 are the same app to each other:
//! they hold the same mutex and answer the same message (Tauri's single-instance plugin), so
//! starting one while the other runs shows that one, and the chats are never open in both.
use crate::desktop::{Ask, Desktop};

/// Holds the app's place until it ends.
pub struct Instance {
    #[cfg(windows)]
    _held: windows::Held,
    #[cfg(unix)]
    _held: unix::Held,
}

/// Takes the app's place, or shows the running app's window and answers nothing. Another launch
/// from now on asks `desktop` to show. Called on the window's thread, which hears it.
pub fn take(identifier: &str, desktop: &Desktop) -> Option<Instance> {
    let desktop = desktop.clone();
    let shown = move || desktop.ask(Ask::Show);
    #[cfg(windows)]
    let _held = windows::take(identifier, Box::new(shown))?;
    #[cfg(unix)]
    let _held = unix::take(identifier, Box::new(shown))?;
    Some(Instance { _held })
}

#[cfg(windows)]
mod windows {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM,
        },
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
        },
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, CREATESTRUCTW, CreateWindowExW, DefWindowProcW,
            DestroyWindow, FindWindowW, GWLP_USERDATA, GetWindowLongPtrW, GetWindowThreadProcessId,
            RegisterClassExW, SendMessageW, SetWindowLongPtrW, WM_COPYDATA, WM_CREATE, WNDCLASSEXW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_OVERLAPPED,
        },
    };

    /// Names the message in the plugin's own terms: 1.x answers no other.
    const LAUNCHED: usize = 1542;
    /// How often a launch looks for the window of one that holds the app's place without it, in milliseconds.
    const LOOKS: u32 = 100;

    type Shown = Box<dyn Fn()>;

    pub struct Held {
        mutex: HANDLE,
        window: HWND,
        /// Read by the window's procedure until the window goes.
        _shown: Box<Shown>,
    }

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: both were made by `take`, on this thread, and go once.
            unsafe {
                DestroyWindow(self.window);
                ReleaseMutex(self.mutex);
                CloseHandle(self.mutex);
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub fn take(identifier: &str, shown: Shown) -> Option<Held> {
        let class = wide(&format!("{identifier}-sic"));
        let name = wide(&format!("{identifier}-siw"));
        let mutex = wide(&format!("{identifier}-sim"));
        // SAFETY: the names end in NUL and live through the calls.
        unsafe {
            let mutex = CreateMutexW(null(), 0, mutex.as_ptr());
            let mut wait = 0;
            loop {
                // That the mutex is there says nothing: Windows takes an app apart that was ended, for more than ten
                // seconds on a computer with much to do. Nobody holds it from the moment its thread is over.
                let held = WaitForSingleObject(mutex, wait);
                // Without it, as where one runs that this one may not open, the app starts all the same.
                if matches!(held, WAIT_OBJECT_0 | WAIT_ABANDONED) || mutex.is_null() {
                    let shown = Box::new(shown);
                    let window = listen(&class, &name, &shown);
                    return Some(Held {
                        mutex,
                        window,
                        _shown: shown,
                    });
                }
                let window = FindWindowW(class.as_ptr(), name.as_ptr());
                if !window.is_null() && tell(window) {
                    CloseHandle(mutex);
                    return None;
                }
                // One that holds it without its window has just started, or is on its way out, however long that takes:
                // a launch that gave up on it would leave its user without a window or a word.
                wait = LOOKS;
            }
        }
    }

    /// Tells the running app of this launch, and answers whether it heard: one that ends just then does not.
    unsafe fn tell(window: HWND) -> bool {
        // Windows lets the program the user has just started bring a window to the front, and
        // not the one that runs already, so this one hands that right over first.
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        if process != 0 {
            unsafe { AllowSetForegroundWindow(process) };
        }
        let folder = std::env::current_dir().unwrap_or_default();
        let arguments: Vec<_> = std::env::args_os()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        let text = format!("{}|{}\0", folder.to_string_lossy(), arguments.join("|"));
        let data = COPYDATASTRUCT {
            dwData: LAUNCHED,
            cbData: text.len() as u32,
            lpData: text.as_ptr() as _,
        };
        unsafe { SendMessageW(window, WM_COPYDATA, 0, &raw const data as LPARAM) != 0 }
    }

    /// The hidden window another launch finds.
    unsafe fn listen(class: &[u16], name: &[u16], shown: &Shown) -> HWND {
        unsafe {
            let module = GetModuleHandleW(null());
            let description = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(heard),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: module,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&description);
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                name.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                &raw const *shown as _,
            )
        }
    }

    unsafe extern "system" fn heard(
        window: HWND,
        message: u32,
        wide: WPARAM,
        long: LPARAM,
    ) -> LRESULT {
        // SAFETY: what each message's parameters hold is Windows' own; the window keeps a pointer
        // to `Held`'s box, which outlives it.
        unsafe {
            match message {
                WM_CREATE => {
                    let made = &*(long as *const CREATESTRUCTW);
                    SetWindowLongPtrW(window, GWLP_USERDATA, made.lpCreateParams as isize);
                    0
                }
                WM_COPYDATA => {
                    let data = &*(long as *const COPYDATASTRUCT);
                    let shown = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Shown;
                    if data.dwData == LAUNCHED && !shown.is_null() {
                        (*shown)();
                    }
                    1
                }
                _ => DefWindowProcW(window, message, wide, long),
            }
        }
    }
}

/// As the plugin holds it on macOS: a socket another launch connects to.
#[cfg(unix)]
mod unix {
    use std::{
        io::{Read, Write},
        os::unix::net::{UnixListener, UnixStream},
        path::PathBuf,
    };

    pub struct Held(PathBuf);

    impl Drop for Held {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    pub fn take(identifier: &str, shown: Box<dyn Fn() + Send>) -> Option<Held> {
        let name = identifier.replace(['.', '-'], "_");
        let socket = PathBuf::from(format!("/tmp/{name}_si.sock"));
        if let Ok(mut running) = UnixStream::connect(&socket) {
            let folder = std::env::current_dir().unwrap_or_default();
            let arguments: Vec<_> = std::env::args().collect();
            let text = format!("{}\0\0{}", folder.display(), arguments.join("\0"));
            let _ = running.write_all(text.as_bytes());
            return None;
        }
        // One left by an app that ended without removing it.
        let _ = std::fs::remove_file(&socket);
        if let Ok(listener) = UnixListener::bind(&socket) {
            std::thread::spawn(move || {
                for mut launch in listener.incoming().flatten() {
                    let _ = launch.read_to_end(&mut Vec::new());
                    shown();
                }
            });
        }
        Some(Held(socket))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    };

    #[test]
    fn another_launch_shows_the_running_one_and_ends() {
        let identifier = format!("agent-studio-test-{}", std::process::id());
        let (desktop, mut asked) = Desktop::new();
        let first = take(&identifier, &desktop).expect("nothing runs yet");
        // Another launch is a process of its own; a mutex counts for this one's threads too.
        let second = std::thread::spawn({
            let identifier = identifier.clone();
            move || take(&identifier, &Desktop::new().0).is_none()
        });
        while !second.is_finished() {
            // SAFETY: an empty message, filled in by the call.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
        }
        assert!(second.join().unwrap());
        assert_eq!(asked.try_recv().unwrap(), Ask::Show);
        drop(first);
        assert!(take(&identifier, &desktop).is_some());
    }

    /// Its thread is over, and all it had open is there until Windows took it apart, which a full computer takes its
    /// time for.
    #[test]
    fn an_app_that_was_ended_leaves_its_place_at_once() {
        let identifier = format!("agent-studio-test-ended-{}", std::process::id());
        let (desktop, mut asked) = Desktop::new();
        let ended = std::thread::spawn({
            let (identifier, desktop) = (identifier.clone(), desktop.clone());
            move || std::mem::forget(take(&identifier, &desktop).expect("nothing runs yet"))
        });
        ended.join().unwrap();
        assert!(take(&identifier, &desktop).is_some());
        assert!(asked.try_recv().is_err(), "there was nobody to show");
    }
}
