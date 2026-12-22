//! The window by its native handle, for what other threads ask of it: whether anyone can see it,
//! and to show or hide it. GPUI keeps no such calls for a window already open.

#[cfg(windows)]
pub use windows::{hide, in_front, minimized, of, reveal, shown, visible};

#[cfg(windows)]
mod windows {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        System::{
            StationsAndDesktops::{
                CloseDesktop, DESKTOP_READOBJECTS, GetThreadDesktop, GetUserObjectInformationW,
                HDESK, OpenInputDesktop, UOI_NAME,
            },
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::{
            GetForegroundWindow, IsIconic, IsWindowVisible, SW_HIDE, SW_SHOW, ShowWindowAsync,
        },
    };

    /// The handle of a window of the app.
    pub fn of(window: &gpui_kit::Window) -> Option<isize> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }

    /// Whether the window is in front and not minimized, on the desktop the keyboard and pointer
    /// use.
    pub fn in_front(window: isize) -> bool {
        // SAFETY: reads which window is in front; a handle that closed meanwhile is in front of
        // nothing.
        let in_front =
            unsafe { GetForegroundWindow() as isize == window && IsIconic(window as _) == 0 };
        in_front && on_input_desktop()
    }

    /// Whether the window can be seen: shown, not minimized and on the desktop the keyboard and
    /// pointer use.
    pub fn shown(window: isize) -> bool {
        // SAFETY: reads whether this window shows; a handle that closed meanwhile shows nothing.
        let shown = unsafe { IsWindowVisible(window as _) != 0 && IsIconic(window as _) == 0 };
        shown && on_input_desktop()
    }

    /// Whether the window is on its desktop, minimized or not, rather than hidden in the tray:
    /// whoever sees that desktop now.
    pub fn visible(window: isize) -> bool {
        // SAFETY: as above.
        unsafe { IsWindowVisible(window as _) != 0 }
    }

    pub fn minimized(window: isize) -> bool {
        // SAFETY: as above.
        unsafe { IsIconic(window as _) != 0 }
    }

    /// Hides the window, which runs on. Posted: Windows would otherwise call into GPUI while it
    /// runs what hides it.
    pub fn hide(window: isize) {
        // SAFETY: a handle that closed meanwhile hides nothing.
        unsafe { ShowWindowAsync(window as _, SW_HIDE) };
    }

    /// Shows a hidden window where it was. GPUI brings it to the front (`activate_window`).
    pub fn reveal(window: isize) {
        // SAFETY: as above.
        unsafe {
            if IsWindowVisible(window as _) == 0 {
                ShowWindowAsync(window as _, SW_SHOW);
            }
        }
    }

    /// Whether this app's desktop is the one the keyboard and pointer use: not while the screen is
    /// locked, nor for a copy of the app on a desktop of its own, as native checks run one. A
    /// window in front there is in front of nobody.
    fn on_input_desktop() -> bool {
        fn name(desktop: HDESK) -> Option<Vec<u16>> {
            let mut text = [0u16; 256];
            let mut needed = 0;
            // SAFETY: the buffer holds `text.len()` UTF-16 units, its size in bytes given.
            let read = unsafe {
                GetUserObjectInformationW(
                    desktop,
                    UOI_NAME,
                    text.as_mut_ptr().cast(),
                    (text.len() * 2) as u32,
                    &mut needed,
                )
            };
            let end = text.iter().position(|&unit| unit == 0);
            (read != 0).then(|| text[..end.unwrap_or(text.len())].to_vec())
        }
        // SAFETY: opens the input desktop to read its name and closes it; this thread's desktop
        // handle is the system's own, never closed.
        unsafe {
            let input = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
            if input.is_null() {
                return false;
            }
            let ours = name(GetThreadDesktop(GetCurrentThreadId()));
            let same = ours.is_some() && name(input) == ours;
            CloseDesktop(input);
            same
        }
    }
}

#[cfg(not(windows))]
mod other {
    /// macOS names its windows by an object only its own thread may use, so other threads are
    /// told only that there is one.
    pub fn of(_: &gpui_kit::Window) -> Option<isize> {
        Some(1)
    }
    pub fn in_front(_: isize) -> bool {
        false
    }
    pub fn shown(_: isize) -> bool {
        true
    }
    pub fn visible(_: isize) -> bool {
        true
    }
    pub fn minimized(_: isize) -> bool {
        false
    }
    pub fn hide(_: isize) {}
    pub fn reveal(_: isize) {}
}
#[cfg(not(windows))]
pub use other::{hide, in_front, minimized, of, reveal, shown, visible};
