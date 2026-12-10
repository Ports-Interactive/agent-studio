//! Ctrl+R builds the window again, as Reload window in the tray menu does (requested 2026-12-09:
//! "could you also implement a Ctrl + R to reload/rebuild as well"), also when the window's page
//! takes no keys, as on that day, when its picture froze and took no input while the page and the
//! app ran on. While the window is in front the key is the app's own (`RegisterHotKey`), so Windows
//! hands it to this thread before any window sees it; once another window comes to the front the
//! key goes back to the apps, which keep their own Ctrl+R. Should another app hold the key itself,
//! the window's guard catches Ctrl+R instead while the page takes keys (page_guard.rs).
use crate::window_health::Reason;
use std::cell::Cell;
use tauri::AppHandle;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Accessibility::{SetWinEventHook, HWINEVENTHOOK},
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT},
        WindowsAndMessaging::{
            GetMessageW, EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT, WM_HOTKEY,
        },
    },
};

/// The hotkey's id among this thread's.
const KEY: i32 = 1;
const VK_R: u32 = 0x52;

thread_local! {
    /// The app this thread reloads, and whether it holds the key: both only for its own use.
    static APP: std::cell::RefCell<Option<AppHandle>> = const { std::cell::RefCell::new(None) };
    static HELD: Cell<bool> = const { Cell::new(false) };
}

/// Starts the thread that holds Ctrl+R while the window is in front.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("reload-key".into())
        .spawn(move || run(app));
}

fn run(app: AppHandle) {
    APP.with(|held| *held.borrow_mut() = Some(app.clone()));
    // SAFETY: the callback is a plain function that runs on this thread, out of context, while
    // it waits for its messages below; the hook lasts as long as the thread.
    let _hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            std::ptr::null_mut(),
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    follow(&app);
    // SAFETY: an empty message, filled in by each call; hook callbacks run inside the call.
    let mut message: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        if message.message == WM_HOTKEY
            && message.wParam == KEY as usize
            && crate::window_recovery::in_front(&app)
        {
            crate::window_recovery::reload(&app, Reason::Shortcut);
        }
    }
}

/// Windows' word that another window came to the front.
unsafe extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if let Some(app) = APP.with(|held| held.borrow().clone()) {
        follow(&app);
    }
}

/// Holds the key while the window is in front and gives it back once it is not.
fn follow(app: &AppHandle) {
    let front = crate::window_recovery::in_front(app);
    HELD.with(|held| {
        if front && !held.get() {
            // SAFETY: registers this thread's own hotkey; failing leaves the key to its owner.
            held.set(
                unsafe {
                    RegisterHotKey(std::ptr::null_mut(), KEY, MOD_CONTROL | MOD_NOREPEAT, VK_R)
                } != 0,
            );
        } else if !front && held.get() {
            // SAFETY: unregisters the hotkey this thread registered.
            unsafe { UnregisterHotKey(std::ptr::null_mut(), KEY) };
            held.set(false);
        }
    });
}
