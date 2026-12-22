//! How many chats wait for the user, on the app's own icon.
//!
//! On Windows the count is a taskbar overlay set through Explorer's taskbar (ITaskbarList3), which
//! waits for Explorer to answer. The window's thread never makes that call: while it waits, the
//! window draws nothing and hears no key (docs/DIAGNOSTICS.md). A thread of its own sets the newest
//! count; a count asked for while one is being set waits for that call, and the counts in between
//! are skipped.
#[cfg(any(windows, test))]
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Shows `count` on the app's icon, or nothing for 0.
#[derive(Clone)]
pub struct Badge {
    #[cfg(windows)]
    overlay: Arc<Overlay>,
}

impl Default for Badge {
    fn default() -> Self {
        Self::new()
    }
}

impl Badge {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            overlay: Overlay::with(taskbar::set_overlay),
        }
    }

    /// The window whose taskbar button carries the count. A new window's button shows none yet, so
    /// the count it had is set again.
    pub fn attach(&self, window: isize) {
        #[cfg(windows)]
        self.overlay.attach(window);
        #[cfg(not(windows))]
        let _ = window;
    }

    /// Called on the window's thread.
    pub fn show(&self, count: usize) {
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        #[cfg(windows)]
        self.overlay.show(count);
        #[cfg(target_os = "macos")]
        dock::set(count);
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = count;
    }
}

/// The window's taskbar overlay, set by a thread of its own.
#[cfg(any(windows, test))]
struct Overlay {
    state: Mutex<State>,
    /// Shows a count on a window's taskbar button, returning whether it did.
    apply: fn(isize, u32) -> bool,
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct State {
    /// The window's handle, or 0 while there is none.
    window: isize,
    /// The count the button should show.
    wanted: u32,
    /// The window and the count its button shows, unless a call failed.
    shown: Option<(isize, u32)>,
    /// A thread is setting the overlay and looks again when its call returns.
    busy: bool,
}

#[cfg(any(windows, test))]
impl Overlay {
    fn with(apply: fn(isize, u32) -> bool) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
            apply,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn attach(self: &Arc<Self>, window: isize) {
        self.set(|state| state.window = window);
    }

    fn show(self: &Arc<Self>, count: u32) {
        self.set(|state| state.wanted = count);
    }

    fn set(self: &Arc<Self>, change: impl FnOnce(&mut State)) {
        {
            let mut state = self.lock();
            change(&mut state);
            if state.busy || state.due().is_none() {
                return;
            }
            state.busy = true;
        }
        let overlay = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("taskbar-overlay".into())
            .spawn(move || overlay.work());
        if started.is_err() {
            self.lock().busy = false;
        }
    }

    fn work(&self) {
        #[cfg(windows)]
        let _com = taskbar::Apartment::enter();
        let mut failed = None;
        loop {
            let next = {
                let mut state = self.lock();
                let due = state.due().filter(|due| failed != Some(*due));
                if due.is_none() {
                    state.busy = false;
                }
                due
            };
            let Some((window, count)) = next else { return };
            // One that failed is set again when a count or a window is set next.
            if (self.apply)(window, count) {
                self.lock().shown = Some((window, count));
            } else {
                failed = Some((window, count));
            }
        }
    }
}

#[cfg(any(windows, test))]
impl State {
    /// The window and the count to set on its button, unless it shows it.
    fn due(&self) -> Option<(isize, u32)> {
        let wanted = (self.window, self.wanted);
        // A button nothing was set on shows none.
        let shows = match self.shown {
            Some(shown) if shown.0 == self.window => shown.1,
            _ => 0,
        };
        (self.window != 0 && shows != self.wanted).then_some(wanted)
    }
}

#[cfg(windows)]
mod taskbar {
    use windows::{
        Win32::{
            Foundation::HWND,
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::{
                Shell::{ITaskbarList3, TaskbarList},
                WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON},
            },
        },
        core::PCWSTR,
    };

    /// COM for the overlay's own thread, left when the thread ends.
    pub struct Apartment(bool);
    impl Apartment {
        pub fn enter() -> Self {
            // SAFETY: called once on a thread this module started, and balanced in Drop.
            Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: balances the successful CoInitializeEx of this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    pub fn set_overlay(window: isize, count: u32) -> bool {
        // SAFETY: COM was entered on this thread. The taskbar keeps its own copy of the icon,
        // which is destroyed after the call.
        unsafe {
            let taskbar: ITaskbarList3 =
                match CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
                    Ok(taskbar) => taskbar,
                    Err(_) => return false,
                };
            if taskbar.HrInit().is_err() {
                return false;
            }
            let icon = match super::badge_icon(count) {
                Some(rgba) => match icon(&rgba) {
                    Some(icon) => icon,
                    None => return false,
                },
                None => HICON::default(),
            };
            let shown = taskbar
                .SetOverlayIcon(HWND(window as _), icon, PCWSTR::null())
                .is_ok();
            if !icon.is_invalid() {
                let _ = DestroyIcon(icon);
            }
            shown
        }
    }

    /// A 32x32 icon from straight RGBA: BGRA colour and a mask set where a pixel is clear.
    unsafe fn icon(rgba: &[u8]) -> Option<HICON> {
        let mut bgra = rgba.to_vec();
        let mut mask = [0u8; 32 * 32 / 8];
        for (index, pixel) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel.swap(0, 2);
            if pixel[3] == 0 {
                mask[index / 8] |= 0x80 >> (index % 8);
            }
        }
        unsafe { CreateIcon(None, 32, 32, 1, 32, mask.as_ptr(), bgra.as_ptr()) }.ok()
    }
}

#[cfg(target_os = "macos")]
mod dock {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    pub fn set(count: u32) {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(main)
            .dockTile()
            .setBadgeLabel(label.as_deref());
    }
}

/// The badge's 32x32 straight RGBA pixels, or none to clear it.
#[cfg(any(windows, test))]
fn badge_icon(count: u32) -> Option<Vec<u8>> {
    if count == 0 {
        return None;
    }
    let text = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    // Small, crisp 3x5 numerals remain legible when the taskbar scales to 16 px.
    let glyphs = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 1, 1, 1],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
        [0, 2, 7, 2, 0],
    ];
    let mut rgba = vec![0; 32 * 32 * 4];
    let mut paint = |x: usize, y: usize, color: [u8; 4]| {
        rgba[(y * 32 + x) * 4..][..4].copy_from_slice(&color);
    };
    for y in 0..32usize {
        for x in 0..32usize {
            if (x as f32 - 15.5).hypot(y as f32 - 15.5) <= 15.5 {
                paint(x, y, [183, 73, 63, 255]);
            }
        }
    }
    let scale = if text.len() > 2 { 2 } else { 3 };
    let left = (32 - (text.len() * 4 - 1) * scale) / 2;
    let top = (32 - 5 * scale) / 2;
    for (i, digit) in text.bytes().enumerate() {
        let glyph = match digit {
            b'+' => glyphs[10],
            digit => glyphs[usize::from(digit - b'0')],
        };
        for (row, bits) in glyph.iter().enumerate() {
            for column in (0..3).filter(|column| bits & (1 << (2 - column)) != 0) {
                for (dx, dy) in (0..scale * scale).map(|at| (at % scale, at / scale)) {
                    let x = left + (i * 4 + column) * scale + dx;
                    paint(x, top + row * scale + dy, [255; 4]);
                }
            }
        }
    }
    Some(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn until(what: impl Fn() -> bool) {
        let started = Instant::now();
        while !what() {
            assert!(started.elapsed() < Duration::from_secs(10), "it never came");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn the_newest_count_shows_and_those_in_between_are_skipped() {
        static SET: Mutex<Vec<(isize, u32)>> = Mutex::new(Vec::new());
        static SLOW: Mutex<()> = Mutex::new(());
        fn apply(window: isize, count: u32) -> bool {
            SET.lock().unwrap().push((window, count));
            drop(SLOW.lock().unwrap());
            true
        }
        let set = || SET.lock().unwrap().clone();
        let overlay = Overlay::with(apply);
        // Nothing to show it on yet.
        overlay.show(3);
        assert!(set().is_empty());
        let slow = SLOW.lock().unwrap();
        overlay.attach(1);
        until(|| set().len() == 1);
        for count in 4..=9 {
            overlay.show(count);
        }
        drop(slow);
        until(|| overlay.lock().shown == Some((1, 9)) && !overlay.lock().busy);
        assert_eq!(set(), [(1, 3), (1, 9)]);
        // What shows is not set again, and a window built again gets it at once.
        overlay.show(9);
        assert!(!overlay.lock().busy);
        overlay.attach(2);
        until(|| overlay.lock().shown == Some((2, 9)) && !overlay.lock().busy);
        assert_eq!(set().last(), Some(&(2, 9)));
        // A new window's button is clear already.
        overlay.show(0);
        until(|| overlay.lock().shown == Some((2, 0)) && !overlay.lock().busy);
        overlay.attach(3);
        assert_eq!(set().len(), 4);
    }

    #[test]
    fn a_count_explorer_refused_is_set_with_the_next() {
        static REFUSED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        fn apply(_: isize, count: u32) -> bool {
            REFUSED.lock().unwrap().push(count);
            count != 1
        }
        let overlay = Overlay::with(apply);
        overlay.attach(1);
        overlay.show(1);
        until(|| !overlay.lock().busy);
        assert_eq!(*REFUSED.lock().unwrap(), [1]);
        overlay.show(1);
        until(|| !overlay.lock().busy);
        assert_eq!(*REFUSED.lock().unwrap(), [1, 1]);
        overlay.show(2);
        until(|| overlay.lock().shown == Some((1, 2)));
    }

    #[test]
    fn numbers_past_99_say_so_and_none_clears() {
        assert_eq!(badge_icon(0), None);
        let ink = |count| {
            let rgba = badge_icon(count).unwrap();
            assert_eq!(rgba.len(), 32 * 32 * 4);
            rgba.chunks(4).filter(|pixel| *pixel == [255; 4]).count()
        };
        assert_eq!(ink(1), 8 * 9);
        assert_eq!(ink(100), ink(4_000));
        assert_ne!(ink(99), ink(100));
    }
}
