//! The tray owns a hidden, top-level message window on a dedicated thread. Explorer
//! can call back during TrackPopupMenu. Defer every action until the outer dispatch
//! resumes, without keeping a pointer to a Rust object in a foreign window.
use crate::{
    shell::{Command, Core, ISOLATED},
    Event,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    mem::size_of,
    path::Path,
    ptr::{null, null_mut},
    sync::{
        atomic::Ordering,
        mpsc::{Receiver, Sender},
        Arc, OnceLock,
    },
};
use uuid::Uuid;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD,
                NIM_DELETE, NIM_SETFOCUS, NIM_SETVERSION, NINF_KEY, NIN_SELECT, NOTIFYICONDATAW,
                NOTIFYICON_VERSION_4,
            },
            WindowsAndMessaging::*,
        },
    },
};

const CLASS: *const u16 = w!("AgentStudio.GPUI.Shell.2");
const WAKE: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
const ACTIVATE: u32 = WM_APP + 3;
const OPEN: usize = 1;
const RELOAD: usize = 2;
const QUIT: usize = 3;
const UNAVAILABLE: &str = "The tray icon is unavailable. Closing the window quits Agent Studio.";

fn title(root: &Path) -> Vec<u16> {
    let id = Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        root.as_os_str().to_string_lossy().to_lowercase().as_bytes(),
    );
    format!("Agent Studio GPUI {id}\0").encode_utf16().collect()
}

/// Only accept a handle belonging to this process. A destroyed HWND can later
/// refer to another program, so recheck immediately before every OS operation.
pub fn valid(window: isize) -> bool {
    let mut process = 0;
    // SAFETY: the operating system validates the opaque HWND.
    window != 0
        && unsafe { GetWindowThreadProcessId(window as HWND, &mut process) } != 0
        && process == std::process::id()
}

pub fn activate(root: &Path) -> bool {
    let title = title(root);
    // SAFETY: both strings outlive FindWindowW. The message carries no data.
    unsafe {
        let target = FindWindowW(CLASS, title.as_ptr());
        let mut process = 0;
        if target.is_null() || GetWindowThreadProcessId(target, &mut process) == 0 {
            return false;
        }
        if process != std::process::id() {
            AllowSetForegroundWindow(process);
        }
        PostMessageW(target, ACTIVATE, 0, 0) != 0
    }
}

pub fn show(window: isize) {
    if !valid(window) {
        return;
    }
    // SAFETY: the handle belongs to our process. These requests never wait for
    // the GPUI event loop from the Explorer thread.
    unsafe {
        let hwnd = window as HWND;
        ShowWindowAsync(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(hwnd);
    }
}

pub fn hide(window: isize) -> bool {
    // SAFETY: valid checks the handle and current process.
    valid(window) && unsafe { ShowWindowAsync(window as HWND, SW_HIDE) } != 0
}

pub fn foreground(window: isize) -> bool {
    valid(window)
        && unsafe {
            GetForegroundWindow() == window as HWND
                && IsWindowVisible(window as HWND) != 0
                && IsIconic(window as HWND) == 0
        }
}

pub fn wake(window: isize) -> Result<(), String> {
    // SAFETY: the worker's HWND is checked again before posting.
    if !valid(window) || unsafe { PostMessageW(window as HWND, WAKE, 0, 0) } == 0 {
        return Err("Could not reach the tray worker.".into());
    }
    Ok(())
}

/// The worker can be inside the tray menu's nested message loop on shutdown.
pub fn cancel_popup(window: isize) {
    if valid(window) {
        // SAFETY: a process-owned HWND receives a message with no payload.
        unsafe { PostMessageW(window as HWND, WM_CANCELMODE, 0, 0) };
    }
}

enum Action {
    Drain,
    Show,
    Menu(POINT),
    Restart,
    Quit,
}
thread_local! {static PENDING:RefCell<VecDeque<Action>>=const{RefCell::new(VecDeque::new())};}
static TASKBAR: OnceLock<u32> = OnceLock::new();

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let action = match msg {
        WAKE => Action::Drain,
        ACTIVATE => Action::Show,
        // The worker has no close button. Only the main window owns that action.
        WM_CLOSE => return 0,
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        WM_QUERYENDSESSION => return 1,
        WM_ENDSESSION if wp != 0 => Action::Quit,
        TRAY => {
            let event = (lp as u32) & 0xffff;
            let legacy = lp as u32 >> 16 == 0;
            if event == NIN_SELECT
                || event == (NIN_SELECT | NINF_KEY)
                || (legacy && event == WM_LBUTTONUP)
            {
                Action::Show
            } else if event == WM_CONTEXTMENU || (legacy && event == WM_RBUTTONUP) {
                let mut point = POINT {
                    x: wp as i16 as i32,
                    y: (wp >> 16) as i16 as i32,
                };
                if event == WM_RBUTTONUP || (point.x == -1 && point.y == -1) {
                    GetCursorPos(&mut point);
                }
                Action::Menu(point)
            } else {
                return 0;
            }
        }
        _ if msg != 0 && TASKBAR.get() == Some(&msg) => Action::Restart,
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    };
    PENDING.with(|queue| queue.borrow_mut().push_back(action));
    // A synchronous broadcast can arrive inside GetMessage without causing it
    // to return. Wake the outer loop too.
    if InSendMessage() != 0 {
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }
    0
}

struct Window(HWND);
impl Window {
    fn create(root: &Path) -> Result<Self, String> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        let name = title(root);
        // SAFETY: class and callback are process-lifetime constants, and name is
        // copied by CreateWindowExW. This hidden window is owned by this thread.
        unsafe {
            let module = GetModuleHandleW(null());
            let registered = REGISTERED.get_or_init(|| {
                RegisterClassW(&WNDCLASSW {
                    hInstance: module,
                    lpszClassName: CLASS,
                    lpfnWndProc: Some(procedure),
                    ..Default::default()
                }) != 0
            });
            if !registered {
                return Err("Could not register the tray worker.".into());
            }
            TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
            if !FindWindowW(CLASS, name.as_ptr()).is_null() {
                return Err("This profile is already open.".into());
            }
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                CLASS,
                name.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err("Could not create the tray worker.".into());
            }
            Ok(Self(hwnd))
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this window was created on this thread.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

/// Preserve the hand-tuned small drawing, including at non-integer display scales.
fn image(bytes: &[u8], desired: usize) -> Option<&[u8]> {
    if bytes.get(..4)? != [0, 0, 1, 0] {
        return None;
    }
    let entries = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?) as usize;
    let entry = bytes
        .get(6..6 + entries * 16)?
        .as_chunks::<16>()
        .0
        .iter()
        .min_by_key(|entry| {
            let size = if entry[0] == 0 {
                256
            } else {
                usize::from(entry[0])
            };
            (size.abs_diff(desired), size < desired)
        })?;
    let length = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let start = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    bytes.get(start..start.checked_add(length)?)
}

struct Icon(HICON);
impl Icon {
    fn new() -> Result<Self, String> {
        let data = include_bytes!("../../assets/studio.ico");
        // SAFETY: reading display metrics has no preconditions.
        let width = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(1);
        let height = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(1);
        let bytes = image(data, width as usize).ok_or(UNAVAILABLE)?;
        // Resource images passed to user32 must start at a DWORD boundary.
        let mut aligned = vec![0u32; bytes.len().div_ceil(4)];
        // SAFETY: the allocation has enough bytes and remains valid through the
        // synchronous call. CreateIconFromResourceEx makes its own copy.
        let icon = unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), aligned.as_mut_ptr().cast(), bytes.len());
            CreateIconFromResourceEx(
                aligned.as_ptr().cast(),
                bytes.len() as u32,
                1,
                0x0003_0000,
                width,
                height,
                LR_DEFAULTCOLOR,
            )
        };
        if icon.is_null() {
            return Err(UNAVAILABLE.into());
        }
        Ok(Self(icon))
    }
}
impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: Icon::new owns a non-shared icon.
        unsafe {
            DestroyIcon(self.0);
        }
    }
}

struct Tray {
    window: HWND,
    icon: Option<Icon>,
}
impl Tray {
    fn details(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            ..Default::default()
        }
    }
    fn set(&mut self, enabled: bool, isolated: bool) -> Result<bool, String> {
        if isolated {
            return Err(ISOLATED.into());
        }
        if !enabled {
            self.remove();
            return Ok(false);
        }
        if self.icon.is_some() {
            return Ok(true);
        }
        let icon = Icon::new()?;
        let mut data = self.details();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = icon.0;
        let mut tip = [0u16; 128];
        for (target, ch) in tip.iter_mut().zip("Agent Studio".encode_utf16()) {
            *target = ch;
        }
        data.szTip = tip;
        // SAFETY: data is fully initialized. The tray owns icon until removal.
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                return Err(UNAVAILABLE.into());
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
        self.icon = Some(icon);
        Ok(true)
    }
    fn remove(&mut self) {
        if self.icon.is_some() {
            // SAFETY: the icon is identified by this window and uID.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &self.details());
            }
            self.icon = None;
        }
    }
    fn menu(&self, point: POINT, core: &Core) {
        if self.icon.is_none() {
            return;
        }
        // SAFETY: the owner window stays live through the popup. Selection is
        // returned directly to this worker, which frees the menu before acting.
        let choice = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                core.emit(Event::Failure(UNAVAILABLE.into()));
                return;
            }
            let complete = AppendMenuW(menu, MF_STRING, OPEN, w!("Open Agent Studio")) != 0
                && AppendMenuW(menu, MF_STRING, RELOAD, w!("Reload window")) != 0
                && AppendMenuW(menu, MF_SEPARATOR, 0, null()) != 0
                && AppendMenuW(menu, MF_STRING, QUIT, w!("Quit Agent Studio")) != 0;
            if !complete {
                DestroyMenu(menu);
                core.emit(Event::Failure(UNAVAILABLE.into()));
                return;
            }
            SetForegroundWindow(self.window);
            let selected = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                self.window,
                null(),
            ) as usize;
            DestroyMenu(menu);
            PostMessageW(self.window, WM_NULL, 0, 0);
            Shell_NotifyIconW(NIM_SETFOCUS, &self.details());
            selected
        };
        match choice {
            OPEN => core.show(),
            RELOAD => core.reload_from_tray(),
            QUIT => core.quit(),
            _ => {}
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
    }
}

pub fn run(core: Arc<Core>, commands: Receiver<Command>, ready: Sender<Result<(), String>>) {
    let window = match Window::create(&core.root) {
        Ok(window) => window,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    core.worker.store(window.0 as isize, Ordering::Release);
    let mut tray = Tray {
        window: window.0,
        icon: None,
    };
    let enabled = core.behavior().close_to_tray;
    core.icon(enabled, tray.set(enabled, core.isolated));
    if ready.send(Ok(())).is_err() {
        return;
    }
    'messages: loop {
        let mut message = MSG::default();
        // SAFETY: only messages for this thread's windows are dispatched here.
        unsafe {
            if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        while let Some(action) = PENDING.with(|queue| queue.borrow_mut().pop_front()) {
            match action {
                Action::Drain => {
                    for command in commands.try_iter() {
                        if !core.handle(command, |enabled| tray.set(enabled, core.isolated)) {
                            break 'messages;
                        }
                    }
                }
                Action::Show => core.show(),
                Action::Menu(point) => {
                    if !core.closing() {
                        tray.menu(point, &core);
                    }
                }
                Action::Restart => {
                    tray.remove();
                    let enabled = core.behavior().close_to_tray;
                    core.icon(enabled, tray.set(enabled, core.isolated));
                }
                Action::Quit => core.quit(),
            }
        }
    }
    core.worker.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_message_loop_handles_legacy_and_version_four_activations_once() {
        use crate::{settings, Options, Shell};
        use std::{fs, time::Duration};
        let area = tempfile::tempdir().unwrap();
        let root = area.path();
        fs::write(root.join(".studio-gpui"), "agent-studio/2").unwrap();
        fs::write(root.join(".studio-qa"), "").unwrap();
        let shell = Shell::start(root, Options::isolated()).unwrap();
        let events = shell.events();
        let name = title(&settings::profile(root).unwrap().0);
        // SAFETY: the hidden worker is owned by this session. Posting events
        // doesn't interact with Explorer or any other application.
        let worker = unsafe { FindWindowW(CLASS, name.as_ptr()) };
        assert!(valid(worker as isize));
        let post = |message, value: u32| {
            assert_ne!(
                unsafe { PostMessageW(worker, message, 0, value as LPARAM) },
                0
            );
        };
        let wait = Duration::from_secs(5);
        let version_four = 1 << 16;
        post(WM_CLOSE, 0);
        post(TRAY, version_four | WM_LBUTTONUP);
        for event in [
            WM_LBUTTONUP,
            version_four | NIN_SELECT,
            version_four | NIN_SELECT | NINF_KEY,
        ] {
            post(TRAY, event);
            assert_eq!(events.recv_timeout(wait).unwrap(), Event::Show);
        }
        // Drain the pump before checking for duplicate activations.
        shell
            .set_close_to_tray(false)
            .recv_timeout(wait)
            .unwrap()
            .unwrap();
        assert!(matches!(
            events.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        ));
        shell.shutdown();
    }

    #[test]
    fn loads_brand_art_at_the_requested_display_size_without_creating_a_tray_entry() {
        let bytes = include_bytes!("../../assets/studio.ico");
        for size in [16, 20, 24, 32, 48, 64, 128, 256] {
            assert!(!image(bytes, size).unwrap().is_empty());
        }
        assert!(image(&bytes[..10], 16).is_none());
        let _icon = Icon::new().unwrap();
    }
}
