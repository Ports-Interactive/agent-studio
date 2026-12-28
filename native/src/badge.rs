//! How many chats wait for the user, on the app's own icon: amber while one of them needs them, as it asks something
//! or failed, else blue while one says something they have never read, and dark once they have read them all
//! (drawn.rs).
//!
//! On Windows the badge is a taskbar overlay set through Explorer's taskbar (ITaskbarList3), which
//! waits for Explorer to answer. The window's thread never makes that call: while it waits, the
//! window draws nothing and hears no key (docs/DIAGNOSTICS.md). A thread of its own sets the newest
//! count; a count asked for while one is being set waits for that call, and the counts in between
//! are skipped. One that Explorer refuses, as while it is busy, is tried again for a minute. The Dock
//! of macOS draws a badge itself, in its one color.
#[cfg(windows)]
mod drawn;

#[cfg(any(windows, test))]
use crate::kit::many;
#[cfg(any(windows, test))]
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// The chats, and the runs of workflows, that wait for the user (`sidebar::waiting_chats`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Waiting {
    /// Those that need them: one that asks something until it is answered, and one that failed until they saw that.
    pub needs: usize,
    /// Of the others, those that say something they have never read.
    pub unread: usize,
    /// Those they have read, and left there.
    pub read: usize,
}

impl Waiting {
    pub fn all(self) -> usize {
        self.needs + self.unread + self.read
    }

    /// What the badge is called for whoever does not see it.
    #[cfg(any(windows, test))]
    fn says(self) -> String {
        let Self { needs, unread, .. } = self;
        if self.all() == 0 {
            return String::new();
        }
        let mut says = format!("{} waiting", many(self.all(), "chat", "chats"));
        if needs > 0 {
            says += &format!(", {}", many(needs, "needs you", "need you"));
        }
        if unread > 0 {
            says += &format!(", {unread} unread");
        }
        if needs + unread == 0 {
            says += ", all read";
        }
        says
    }
}

/// Shows what waits on the app's icon, and nothing where nothing does.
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
            overlay: Overlay::with(taskbar::set_overlay, Duration::from_secs(1)),
        }
    }

    /// The window whose taskbar button carries the badge. A new window's button shows none yet, so
    /// the one it had is set again.
    /// Called on the window's thread.
    pub fn attach(&self, window: isize) {
        #[cfg(windows)]
        {
            taskbar::follow(&self.overlay, window);
            self.overlay.attach(window);
        }
        #[cfg(not(windows))]
        let _ = window;
    }

    /// Called on the window's thread.
    pub fn show(&self, waiting: Waiting) {
        #[cfg(windows)]
        self.overlay.show(waiting);
        #[cfg(target_os = "macos")]
        dock::set(waiting.all());
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = waiting;
    }
}

/// The window's taskbar overlay, set by a thread of its own.
#[cfg(any(windows, test))]
struct Overlay {
    state: Mutex<State>,
    /// Something of the state is new, for a thread that waits to try again.
    changed: Condvar,
    /// Shows a badge on a window's taskbar button, returning whether it did.
    apply: Apply,
    /// How long after a refusal it is tried again: twice as long after each that follows.
    again: Duration,
}

#[cfg(any(windows, test))]
type Apply = fn(isize, Waiting) -> bool;

/// The window, what its button should show, and which button that is.
#[cfg(any(windows, test))]
type Asked = (isize, Waiting, u64);

/// How often what was refused is tried again before something of it is new: within a minute of the first time.
#[cfg(any(windows, test))]
const TRIES: u32 = 6;

#[cfg(any(windows, test))]
#[derive(Default)]
struct State {
    /// The window's handle, or 0 while there is none.
    window: isize,
    /// What the button should show.
    wanted: Waiting,
    shown: Shown,
    /// How many buttons the taskbar made, and how often one had to be drawn anew: one that is set
    /// meanwhile says nothing of what shows then.
    buttons: u64,
    /// A thread is setting the overlay and looks again when its call returns.
    busy: bool,
}

/// What a taskbar button shows.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Shown {
    /// Nothing was set on it since the taskbar made it.
    #[default]
    Nothing,
    /// This, on the button of this window.
    Of(isize, Waiting),
    /// Something of before, or drawn at another size.
    Old,
}

#[cfg(any(windows, test))]
impl Overlay {
    fn with(apply: Apply, again: Duration) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            apply,
            again,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn attach(self: &Arc<Self>, window: isize) {
        self.set(|state| state.window = window);
    }

    fn show(self: &Arc<Self>, waiting: Waiting) {
        self.set(|state| state.wanted = waiting);
    }

    /// The taskbar made a button for `window`, which shows nothing yet.
    #[cfg(windows)]
    fn button_made(self: &Arc<Self>, window: isize) {
        self.set(|state| {
            if state.window == window {
                state.shown = Shown::Nothing;
                state.buttons += 1;
            }
        });
    }

    /// A display has another scale, by which what the button shows is drawn.
    #[cfg(windows)]
    fn resized(self: &Arc<Self>) {
        self.set(|state| {
            if state.shown != Shown::Nothing {
                state.shown = Shown::Old;
            }
            state.buttons += 1;
        });
    }

    fn set(self: &Arc<Self>, change: impl FnOnce(&mut State)) {
        {
            let mut state = self.lock();
            change(&mut state);
            self.changed.notify_all();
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
        // What was refused last, and how often in a row.
        let mut refused: Option<(Asked, u32)> = None;
        loop {
            let mut state = self.lock();
            if let Some((what, times)) = refused {
                if times > TRIES && state.asks() == Some(what) {
                    state.busy = false;
                    return;
                }
                // Until its time comes, or something of it is new.
                let wait = self.again * 2u32.pow(times - 1);
                let same = |state: &mut State| state.asks() == Some(what);
                let waited = self.changed.wait_timeout_while(state, wait, same);
                state = waited.unwrap_or_else(PoisonError::into_inner).0;
            }
            let Some(next) = state.asks() else {
                state.busy = false;
                return;
            };
            drop(state);
            let (window, waiting, button) = next;
            if !(self.apply)(window, waiting) {
                let before = refused.filter(|(what, _)| *what == next);
                refused = Some((next, before.map_or(0, |(_, times)| times) + 1));
                continue;
            }
            refused = None;
            let mut state = self.lock();
            state.shown = match state.buttons == button {
                true => Shown::Of(window, waiting),
                false => Shown::Old,
            };
        }
    }
}

#[cfg(any(windows, test))]
impl State {
    /// The window and what to set on its button, unless it shows that.
    fn due(&self) -> Option<(isize, Waiting)> {
        let is_due = match self.shown {
            Shown::Of(window, shows) if window == self.window => shows != self.wanted,
            Shown::Old => true,
            // A new window's button shows nothing either.
            Shown::Nothing | Shown::Of(..) => self.wanted != Waiting::default(),
        };
        (self.window != 0 && is_due).then_some((self.window, self.wanted))
    }

    /// The same, and which of the buttons the taskbar made it is for.
    fn asks(&self) -> Option<Asked> {
        self.due()
            .map(|(window, waiting)| (window, waiting, self.buttons))
    }
}

#[cfg(windows)]
mod taskbar {
    use super::{Overlay, Waiting, drawn::drawn};
    use std::{
        mem::ManuallyDrop,
        sync::{Arc, LazyLock},
    };
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::{
                HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
                Shell::{
                    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass,
                    TaskbarList,
                },
                WindowsAndMessaging::{
                    ChangeWindowMessageFilterEx, CreateIcon, DestroyIcon, FindWindowW, HICON,
                    MSGFLT_ALLOW, RegisterWindowMessageW, SM_CXSMICON, WM_DISPLAYCHANGE,
                    WM_DPICHANGED, WM_NCDESTROY,
                },
            },
        },
        core::{HSTRING, w},
    };

    /// What Explorer sends a window once its button is there: as the window first shows, comes back
    /// from the tray, which takes the button away, and as Explorer itself started again.
    pub static BUTTON_MADE: LazyLock<u32> = LazyLock::new(|| {
        // SAFETY: registers a message by its name.
        unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) }
    });
    /// Names what `follow` adds to a window.
    const FOLLOWS: usize = 0x6261_6467;

    /// Has `overlay` told of each button the taskbar makes for `window`, for as long as that lasts.
    pub fn follow(overlay: &Arc<Overlay>, window: isize) {
        let window = HWND(window as _);
        let held = Arc::into_raw(Arc::clone(overlay));
        // SAFETY: called on the window's thread. The window holds the overlay until it is destroyed
        // (`heard`), or it is let go of here.
        unsafe {
            // Explorer would not reach an app run as administrator.
            let _ = ChangeWindowMessageFilterEx(window, *BUTTON_MADE, MSGFLT_ALLOW, None);
            if !SetWindowSubclass(window, Some(heard), FOLLOWS, held as usize).as_bool() {
                drop(Arc::from_raw(held));
            }
        }
    }

    unsafe extern "system" fn heard(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        held: usize,
    ) -> LRESULT {
        // SAFETY: `held` is the overlay `follow` gave the window, let go of once, with its last
        // message.
        unsafe {
            let overlay = ManuallyDrop::new(Arc::from_raw(held as *const Overlay));
            if message == *BUTTON_MADE {
                overlay.button_made(window.0 as isize);
            } else if matches!(message, WM_DISPLAYCHANGE | WM_DPICHANGED) {
                overlay.resized();
            } else if message == WM_NCDESTROY {
                let _ = RemoveWindowSubclass(window, Some(heard), FOLLOWS);
                drop(ManuallyDrop::into_inner(overlay));
            }
            DefSubclassProc(window, message, wparam, lparam)
        }
    }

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

    pub fn set_overlay(window: isize, waiting: Waiting) -> bool {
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
            let side = side();
            let icon = match drawn(waiting, side) {
                Some(rgba) => match icon(&rgba, side) {
                    Some(icon) => icon,
                    None => return false,
                },
                None => HICON::default(),
            };
            // An empty text for none: the button would go on telling the last one's.
            let says = HSTRING::from(waiting.says());
            let shown = taskbar
                .SetOverlayIcon(HWND(window as _), icon, &says)
                .is_ok();
            if !icon.is_invalid() {
                let _ = DestroyIcon(icon);
            }
            shown
        }
    }

    /// How many pixels a side the taskbar has for a badge: those of a small icon at its own scale, which is
    /// another than the window's where they are on two displays.
    fn side() -> u32 {
        // SAFETY: finds the taskbar, and reads its scale and a size.
        unsafe {
            let bar = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
            let dpi = match GetDpiForWindow(bar) {
                0 => GetDpiForSystem(),
                dpi => dpi,
            };
            GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16) as u32
        }
    }

    /// An icon of `side` pixels a side from straight RGBA, as Windows takes one: BGRA, and a mask of whole
    /// words a row, set where a pixel is clear.
    pub fn icon(rgba: &[u8], side: u32) -> Option<HICON> {
        let across = side as usize;
        let row = across.div_ceil(16) * 2;
        let mut bgra = rgba.to_vec();
        let mut mask = vec![0u8; row * across];
        for (index, pixel) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel.swap(0, 2);
            if pixel[3] == 0 {
                let (down, along) = (index / across, index % across);
                mask[down * row + along / 8] |= 0x80 >> (along % 8);
            }
        }
        let side = side as i32;
        // SAFETY: both hold as many rows of as many pixels as the icon has.
        unsafe { CreateIcon(None, side, side, 1, 32, mask.as_ptr(), bgra.as_ptr()) }.ok()
    }
}

#[cfg(target_os = "macos")]
mod dock {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    pub fn set(count: usize) {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(main)
            .dockTile()
            .setBadgeLabel(label.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// How long a test waits before it tries again.
    const SOON: Duration = Duration::from_millis(1);

    fn of(needs: usize, unread: usize, read: usize) -> Waiting {
        Waiting {
            needs,
            unread,
            read,
        }
    }

    fn unread(unread: usize) -> Waiting {
        of(0, unread, 0)
    }

    fn until(what: impl Fn() -> bool) {
        let started = Instant::now();
        while !what() {
            assert!(started.elapsed() < Duration::from_secs(10), "it never came");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn the_newest_count_shows_and_those_in_between_are_skipped() {
        static SET: Mutex<Vec<(isize, Waiting)>> = Mutex::new(Vec::new());
        static SLOW: Mutex<()> = Mutex::new(());
        fn apply(window: isize, waiting: Waiting) -> bool {
            SET.lock().unwrap().push((window, waiting));
            drop(SLOW.lock().unwrap());
            true
        }
        let set = || SET.lock().unwrap().clone();
        let overlay = Overlay::with(apply, SOON);
        // Nothing to show it on yet.
        overlay.show(unread(3));
        assert!(set().is_empty());
        let slow = SLOW.lock().unwrap();
        overlay.attach(1);
        until(|| set().len() == 1);
        for count in 4..=9 {
            overlay.show(unread(count));
        }
        drop(slow);
        let rests_on = |window, waiting| {
            until(|| overlay.lock().shown == Shown::Of(window, waiting) && !overlay.lock().busy);
        };
        rests_on(1, unread(9));
        assert_eq!(set(), [(1, unread(3)), (1, unread(9))]);
        // What shows is not set again, and a window built again gets it at once.
        overlay.show(unread(9));
        assert!(!overlay.lock().busy);
        overlay.attach(2);
        rests_on(2, unread(9));
        assert_eq!(set().last(), Some(&(2, unread(9))));
        // As many, now read, are another color.
        overlay.show(of(0, 0, 9));
        rests_on(2, of(0, 0, 9));
        // A new window's button is clear already.
        overlay.show(Waiting::default());
        rests_on(2, Waiting::default());
        overlay.attach(3);
        assert_eq!(set().len(), 5);
    }

    #[cfg(windows)]
    #[test]
    fn a_button_the_taskbar_makes_again_shows_the_count() {
        use windows::{
            Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, HWND_MESSAGE, SendMessageW, WINDOW_EX_STYLE,
                WINDOW_STYLE, WM_DPICHANGED,
            },
            core::w,
        };
        static SET: Mutex<Vec<(isize, Waiting)>> = Mutex::new(Vec::new());
        fn apply(window: isize, waiting: Waiting) -> bool {
            SET.lock().unwrap().push((window, waiting));
            true
        }
        let set = || SET.lock().unwrap().len();
        let rests = |overlay: &Arc<Overlay>| until(|| !overlay.lock().busy);
        // SAFETY: a window that only takes messages, made, asked and destroyed on this thread.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        };
        let window = window.unwrap();
        let tells = |message| unsafe { SendMessageW(window, message, None, None) };
        let made = || tells(*taskbar::BUTTON_MADE);
        let badge = Badge {
            overlay: Overlay::with(apply, SOON),
        };
        badge.attach(window.0 as isize);
        badge.show(unread(3));
        rests(&badge.overlay);
        badge.show(unread(3));
        assert_eq!(set(), 1);
        // The window came back from the tray, or Explorer started again.
        made();
        rests(&badge.overlay);
        assert_eq!(*SET.lock().unwrap(), [(window.0 as isize, unread(3)); 2]);
        // Its display has another scale from now on, by which the badge is drawn.
        tells(WM_DPICHANGED);
        rests(&badge.overlay);
        assert_eq!(set(), 3);
        // A button with nothing to show stays as it was made.
        badge.show(Waiting::default());
        rests(&badge.overlay);
        made();
        assert_eq!(set(), 4);
        unsafe { DestroyWindow(window) }.unwrap();
        until(|| Arc::strong_count(&badge.overlay) == 1);
    }

    /// Explorer refuses 1 three times, as while it is busy, 2 for good, and nothing else.
    #[test]
    fn a_count_explorer_refused_is_tried_again() {
        static TRIED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        fn apply(_: isize, waiting: Waiting) -> bool {
            let mut tried = TRIED.lock().unwrap();
            tried.push(waiting.unread);
            let times = tried
                .iter()
                .filter(|count| **count == waiting.unread)
                .count();
            !matches!((waiting.unread, times), (1, ..=3) | (2, _))
        }
        let tried = |count| {
            TRIED
                .lock()
                .unwrap()
                .iter()
                .filter(|own| **own == count)
                .count()
        };
        let overlay = Overlay::with(apply, SOON);
        overlay.attach(1);
        overlay.show(unread(1));
        until(|| overlay.lock().shown == Shown::Of(1, unread(1)));
        until(|| !overlay.lock().busy);
        assert_eq!(tried(1), 4);
        // It ends some time, and begins again as the same is asked for anew.
        let times = TRIES as usize + 1;
        for round in 1..=2 {
            overlay.show(unread(2));
            until(|| !overlay.lock().busy);
            assert_eq!(tried(2), round * times);
        }
        overlay.show(unread(3));
        until(|| overlay.lock().shown == Shown::Of(1, unread(3)));
    }

    /// What comes while it waits to try again is set at once.
    #[test]
    fn a_new_count_waits_for_no_other_try() {
        static TRIED: Mutex<usize> = Mutex::new(0);
        fn apply(_: isize, waiting: Waiting) -> bool {
            *TRIED.lock().unwrap() += 1;
            waiting.unread != 1
        }
        let tried = || *TRIED.lock().unwrap();
        let overlay = Overlay::with(apply, Duration::from_secs(3_600));
        overlay.attach(1);
        overlay.show(unread(1));
        until(|| tried() == 1);
        overlay.show(unread(2));
        until(|| overlay.lock().shown == Shown::Of(1, unread(2)) && !overlay.lock().busy);
        // Nor does it hold on to one that is wanted no more.
        overlay.show(unread(1));
        until(|| tried() == 3);
        assert!(overlay.lock().busy, "it waits for its time");
        overlay.show(unread(2));
        until(|| !overlay.lock().busy);
        assert_eq!(tried(), 3);
    }

    /// Which of the two buttons the badge came to nobody knows.
    #[cfg(windows)]
    #[test]
    fn a_button_that_comes_while_one_is_set_shows_the_count_too() {
        static SET: Mutex<usize> = Mutex::new(0);
        static SLOW: Mutex<()> = Mutex::new(());
        fn apply(_: isize, _: Waiting) -> bool {
            *SET.lock().unwrap() += 1;
            drop(SLOW.lock().unwrap());
            true
        }
        let overlay = Overlay::with(apply, SOON);
        let slow = SLOW.lock().unwrap();
        overlay.attach(1);
        overlay.show(unread(3));
        until(|| *SET.lock().unwrap() == 1);
        overlay.button_made(1);
        drop(slow);
        until(|| overlay.lock().shown == Shown::Of(1, unread(3)) && !overlay.lock().busy);
        assert_eq!(*SET.lock().unwrap(), 2);
    }

    /// Explorer refuses to take it away right before the display has another scale: it goes all the same.
    #[cfg(windows)]
    #[test]
    fn one_that_was_not_taken_away_is_not_forgotten() {
        static SET: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        fn apply(_: isize, waiting: Waiting) -> bool {
            let mut set = SET.lock().unwrap();
            set.push(waiting.unread);
            *set != [3, 0]
        }
        let overlay = Overlay::with(apply, Duration::from_secs(3_600));
        let rests_on = |waiting| {
            until(|| overlay.lock().shown == Shown::Of(1, waiting) && !overlay.lock().busy);
        };
        overlay.attach(1);
        overlay.show(unread(3));
        rests_on(unread(3));
        overlay.show(Waiting::default());
        until(|| SET.lock().unwrap().len() == 2);
        overlay.resized();
        rests_on(Waiting::default());
        assert_eq!(*SET.lock().unwrap(), [3, 0, 0]);
    }

    #[test]
    fn it_says_how_many_wait_and_whether_they_were_read() {
        crate::format::set_locale("en-US");
        let says = |needs, unread, read| of(needs, unread, read).says();
        assert_eq!(says(0, 3, 51), "54 chats waiting, 3 unread");
        assert_eq!(says(0, 1, 0), "1 chat waiting, 1 unread");
        assert_eq!(says(0, 0, 2), "2 chats waiting, all read");
        assert_eq!(says(0, 0, 0), "");
        assert_eq!(says(1, 0, 4), "5 chats waiting, 1 needs you");
        assert_eq!(says(1, 3, 50), "54 chats waiting, 1 needs you, 3 unread");
        assert_eq!(says(2, 3, 49), "54 chats waiting, 2 need you, 3 unread");
    }

    /// Windows draws the icon as the badge was drawn, its soft edges over whatever lies beneath among it.
    #[cfg(windows)]
    #[test]
    fn windows_draws_it_as_it_was_drawn() {
        use windows_sys::Win32::{
            Graphics::Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
                DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, SelectObject,
            },
            UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx},
        };
        const BENEATH: [u8; 3] = [0x20, 0x90, 0xe0];
        for side in [16u32, 20, 24, 32] {
            for waiting in [unread(3), of(0, 0, 54), of(1, 3, 50)] {
                let drawn = drawn::drawn(waiting, side).unwrap();
                let icon = taskbar::icon(&drawn, side).unwrap();
                let (across, count) = (side as i32, (side * side) as usize);
                let about = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: across,
                        biHeight: -across,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..BITMAPINFOHEADER::default()
                    },
                    ..BITMAPINFO::default()
                };
                let mut bits = std::ptr::null_mut();
                // SAFETY: a picture of `count` pixels in memory, drawn on and read before it is let go of.
                let shown = unsafe {
                    let canvas = CreateCompatibleDC(std::ptr::null_mut());
                    let none = std::ptr::null_mut();
                    let picture =
                        CreateDIBSection(canvas, &about, DIB_RGB_COLORS, &mut bits, none, 0);
                    let before = SelectObject(canvas, picture);
                    let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), count);
                    let [red, green, blue] = BENEATH;
                    pixels.fill([blue, green, red, 255]);
                    let none = std::ptr::null_mut();
                    let own = icon.0;
                    let drew = DrawIconEx(canvas, 0, 0, own, across, across, 0, none, DI_NORMAL);
                    assert_ne!(drew, 0);
                    GdiFlush();
                    let shown = pixels.to_vec();
                    SelectObject(canvas, before);
                    DeleteObject(picture);
                    DeleteDC(canvas);
                    DestroyIcon(own);
                    shown
                };
                for (at, (own, shown)) in drawn.as_chunks::<4>().0.iter().zip(shown).enumerate() {
                    let part = f32::from(own[3]) / 255.;
                    for (own, (beneath, shown)) in own
                        .iter()
                        .zip(BENEATH.iter().zip([shown[2], shown[1], shown[0]]))
                    {
                        let expected = f32::from(*own) * part + f32::from(*beneath) * (1. - part);
                        let off = (expected - f32::from(shown)).abs();
                        assert!(off <= 2., "{side}: pixel {at} is {shown}, not {expected}");
                    }
                }
            }
        }
    }

    /// The real taskbar shows it, by what that tells assistive technology: on the button of a window that shows, on
    /// the one made anew as it comes back from the tray, and no more once nothing waits. The window lies off the
    /// screen and stands with the app's own, on whose button the badge is seen meanwhile.
    ///
    /// cargo test --lib badge::tests::the_taskbar_shows_it -- --ignored
    #[cfg(windows)]
    #[test]
    #[ignore = "shows a badge on the app's button of the taskbar for some seconds"]
    fn the_taskbar_shows_it() {
        use windows::{
            Win32::UI::{
                Shell::SetCurrentProcessExplicitAppUserModelID,
                WindowsAndMessaging::{
                    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
                    SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, WS_EX_APPWINDOW,
                    WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW,
                },
            },
            core::{HSTRING, w},
        };
        /// Tells of each of the app's buttons its text and the size of what lies over its icon.
        const READS: &str = r#"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$all = [System.Windows.Automation.AutomationElement]
$is = { param($name) New-Object System.Windows.Automation.PropertyCondition $all::ClassNameProperty, $name }
$bar = $all::RootElement.FindFirst('Children', (& $is 'Shell_TrayWnd'))
$walk = [System.Windows.Automation.TreeWalker]::RawViewWalker
foreach ($button in $bar.FindAll('Descendants', (& $is 'Taskbar.TaskListButtonAutomationPeer'))) {
  if ($button.Current.Name -notlike 'Agent Studio*') { continue }
  $over = ''
  for ($part = $walk.GetFirstChild($button); $part; $part = $walk.GetNextSibling($part)) {
    if ($part.Current.AutomationId -eq 'OverlayIcon') { $over = $part.Current.BoundingRectangle.Width }
  }
  "$over|$($button.Current.HelpText)"
}"#;
        // SAFETY: this test's own program and window, which this thread alone shows, hears and ends.
        let window = unsafe {
            let own = HSTRING::from(crate::identity::IDENTIFIER);
            SetCurrentProcessExplicitAppUserModelID(&own).unwrap();
            CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Agent Studio badge check"),
                WS_OVERLAPPEDWINDOW,
                -32_000,
                -32_000,
                320,
                200,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let goes_on = |until: &dyn Fn() -> bool| {
            while !until() {
                let mut message = MSG::default();
                // SAFETY: as above.
                while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let waits = |ms: u64| {
            let until = Instant::now() + Duration::from_millis(ms);
            goes_on(&|| Instant::now() > until);
        };
        let shows = || {
            let read = std::thread::spawn(|| {
                let mut read = std::process::Command::new("powershell");
                read.args(["-NoProfile", "-NonInteractive", "-Command", READS]);
                String::from_utf8_lossy(&read.output().unwrap().stdout).into_owned()
            });
            goes_on(&|| read.is_finished());
            let read = read.join().unwrap();
            println!("{}", read.trim());
            read
        };
        let shown = |showing| unsafe { ShowWindow(window, showing) };
        let badge = Badge::new();
        let _ = shown(SW_SHOWNOACTIVATE);
        waits(700);
        // As the app's own button is now, which may say something by itself.
        let before = shows();
        badge.attach(window.0 as isize);
        badge.show(of(1, 3, 50));
        waits(700);
        let needs = shows();
        badge.show(of(0, 3, 51));
        waits(700);
        let first = shows();
        // To the tray and back, for which the taskbar makes another button.
        let _ = shown(SW_HIDE);
        waits(400);
        let _ = shown(SW_SHOWNOACTIVATE);
        waits(700);
        let again = shows();
        badge.show(of(0, 0, 54));
        waits(700);
        let read = shows();
        badge.show(Waiting::default());
        waits(700);
        let none = shows();
        unsafe { DestroyWindow(window) }.unwrap();
        waits(200);
        // As large as a small icon at any scale of the display.
        let is_there = |told: &str, says: &str| {
            let mut buttons = told.lines().filter_map(|line| line.trim().split_once('|'));
            let has_size = |over: &str| over.parse::<f32>().is_ok_and(|over| over >= 16.);
            buttons.any(|(over, own)| own == says && has_size(over))
        };
        let both = "54 chats waiting, 1 needs you, 3 unread";
        assert!(is_there(&needs, both), "{needs}");
        assert!(is_there(&first, "54 chats waiting, 3 unread"), "{first}");
        assert!(is_there(&again, "54 chats waiting, 3 unread"), "{again}");
        assert!(is_there(&read, "54 chats waiting, all read"), "{read}");
        assert!(before.contains('|'), "it has no button");
        assert_eq!(none, before);
    }
}
