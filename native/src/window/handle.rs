//! The window by its native handle, for what other threads ask of it: whether anyone can see it,
//! and to show or hide it. GPUI keeps no such calls for a window already open.

#[cfg(not(any(windows, target_os = "macos")))]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(not(windows))]
pub use other::{follow, in_front, shown};
#[cfg(not(windows))]
pub use system::{hide, minimized, reveal, visible};
#[cfg(windows)]
pub use windows::{follow, hide, in_front, minimized, of, reveal, shown, visible};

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

    /// The handle of a window that was just opened.
    pub fn follow<T>(window: &mut gpui_kit::Window, _: &mut gpui_kit::Context<T>) -> Option<isize> {
        of(window)
    }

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

/// Elsewhere only the thread of the windows may ask one how it is, so other threads are answered what that
/// thread was told of it last. A window goes by a number.
#[cfg(not(windows))]
mod other {
    use gpui_kit::{Context, Window};
    use std::{
        collections::BTreeMap,
        sync::{Mutex, MutexGuard, PoisonError},
    };

    /// How a window was last.
    #[derive(Clone, Copy, Default)]
    struct Stands {
        seen: bool,
        in_front: bool,
    }

    /// Those that are open, by their numbers. One is built beside another before that goes (window/mod.rs).
    static OPEN: Mutex<BTreeMap<isize, Stands>> = Mutex::new(BTreeMap::new());

    fn open() -> MutexGuard<'static, BTreeMap<isize, Stands>> {
        OPEN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn of(window: isize) -> Stands {
        open().get(&window).copied().unwrap_or_default()
    }

    /// The number of a window that was just opened, and has what becomes of it told from now on.
    pub fn follow<T: 'static>(window: &mut Window, cx: &mut Context<T>) -> Option<isize> {
        let own = super::system::number(window)?;
        let tells = move |window: &Window| {
            let stands = Stands {
                seen: window.is_visible(),
                in_front: window.is_window_active(),
            };
            open().insert(own, stands);
        };
        tells(window);
        cx.observe_window_visibility(window, move |_, _, window, _| tells(window))
            .detach();
        cx.observe_window_activation(window, move |_, window, _| tells(window))
            .detach();
        cx.on_release(move |_, _| _ = open().remove(&own)).detach();
        Some(own)
    }

    /// Whether the window is in front with the keyboard, in the app that is.
    pub fn in_front(window: isize) -> bool {
        of(window).in_front
    }

    /// Whether anybody can see some of the window: it is not hidden, in the Dock or beneath others, and the
    /// display is on.
    pub fn shown(window: isize) -> bool {
        of(window).seen
    }
}

/// What the window's own thread asks of a window on macOS, by the number the system gave it.
#[cfg(target_os = "macos")]
mod macos {
    use gpui_kit::Window;
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_app_kit::{NSApplication, NSView, NSWindow};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    pub fn number(window: &Window) -> Option<isize> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        // SAFETY: the view of a window that is open, on the thread it belongs to.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        view.window().map(|window| window.windowNumber())
    }

    fn of(window: isize) -> Option<Retained<NSWindow>> {
        let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
        app.windowWithWindowNumber(window)
    }

    /// Whether the window is on the screen or in the Dock, rather than hidden, whether or not others cover it.
    pub fn visible(window: isize) -> bool {
        of(window).is_some_and(|window| window.isVisible() || window.isMiniaturized())
    }

    pub fn minimized(window: isize) -> bool {
        of(window).is_some_and(|window| window.isMiniaturized())
    }

    /// Hides the window, which runs on, as an app that stays open does here once its last window closes.
    pub fn hide(window: isize) {
        if let Some(window) = of(window) {
            window.orderOut(None);
        }
    }

    /// Takes a window out of the Dock. GPUI shows a hidden one as it brings it to the front (`activate_window`).
    pub fn reveal(window: isize) {
        if let Some(window) = of(window).filter(|window| window.isMiniaturized()) {
            window.deminiaturize(None);
        }
    }
}

/// Nothing on Linux hides a window yet: its app ends with it (tray.rs).
#[cfg(not(any(windows, target_os = "macos")))]
mod linux {
    use gpui_kit::Window;
    use std::sync::atomic::{AtomicIsize, Ordering};

    pub fn number(_: &Window) -> Option<isize> {
        static LAST: AtomicIsize = AtomicIsize::new(0);
        Some(LAST.fetch_add(1, Ordering::SeqCst) + 1)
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
