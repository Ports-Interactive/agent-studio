//! The thread the web views live on. WebView2 takes calls only on the thread that made a view, and
//! many of them wait for the browser: making a view, showing one or giving it another size takes as
//! long as several frames, none of which the window may miss.
use super::host::Host;
use anyhow::Context as _;
use http::Response;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::mpsc::{Receiver, Sender, channel},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            LibraryLoader::GetModuleHandleW,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
            PostMessageW, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
            WNDCLASSW,
        },
    },
    core::w,
};

type Work = Box<dyn FnOnce(&Rc<Views>) + Send>;

/// Tells the thread's own window that there is work.
const RING: u32 = WM_APP;

/// What lives on the thread.
#[derive(Default)]
pub struct Views {
    pub environments: super::host::Environments,
    hosts: RefCell<HashMap<u64, Rc<Host>>>,
    /// What pages asked to load and wait for.
    requests: RefCell<HashMap<u64, super::host::Request>>,
    asked: Cell<u64>,
}

impl Views {
    pub fn add(&self, id: u64, host: Rc<Host>) {
        self.hosts.borrow_mut().insert(id, host);
    }

    pub fn get(&self, id: u64) -> Option<Rc<Host>> {
        self.hosts.borrow().get(&id).cloned()
    }

    pub fn close(&self, id: u64) {
        let host = self.hosts.borrow_mut().remove(&id);
        if let Some(host) = host {
            host.close();
        }
    }

    /// Keeps a request until it is answered by the number this gives it.
    pub fn hold(&self, request: super::host::Request) -> u64 {
        let id = self.asked.get() + 1;
        self.asked.set(id);
        self.requests.borrow_mut().insert(id, request);
        id
    }

    pub fn answer(&self, id: u64, answer: Response<Vec<u8>>) {
        let request = self.requests.borrow_mut().remove(&id);
        if let Some(request) = request {
            request.answer(answer);
        }
    }
}

/// Reaches the thread from any other.
#[derive(Clone)]
pub struct Thread {
    work: Sender<Work>,
    window: isize,
}

thread_local! {
    static QUEUE: RefCell<Option<(Receiver<Work>, Rc<Views>)>> = const { RefCell::new(None) };
    static WORKING: Cell<bool> = const { Cell::new(false) };
}

impl Thread {
    /// Starts the thread, for as long as the app runs.
    pub fn start() -> anyhow::Result<Self> {
        let (work, queue) = channel();
        let (tell, told) = channel();
        std::thread::Builder::new()
            .name("web views".into())
            .spawn(move || {
                QUEUE.set(Some((queue, Rc::default())));
                let window = window();
                let started = window.is_ok();
                let _ = tell.send(window);
                if started {
                    pump();
                }
            })?;
        let window = told.recv().context("the web views' thread ended")??;
        Ok(Self { work, window })
    }

    /// Runs `work` on the thread, after what it was given before.
    pub fn run(&self, work: impl FnOnce(&Rc<Views>) + Send + 'static) {
        if self.work.send(Box::new(work)).is_ok() {
            let window = HWND(self.window as _);
            // SAFETY: a message of nothing, to a window that lives as long as the thread.
            let _ = unsafe { PostMessageW(Some(window), RING, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// Makes the window that hears of work, which nobody sees.
fn window() -> anyhow::Result<isize> {
    // SAFETY: the class and its procedure live as long as the program, and the thread's messages
    // are run from here on.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let program = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(ring),
            hInstance: program.into(),
            lpszClassName: w!("AgentStudioWebViews"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!(""),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(program.into()),
            None,
        )?;
        Ok(window.0 as isize)
    }
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: the thread's own messages.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn ring(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message != RING {
        // SAFETY: hands on what the system sent.
        return unsafe { DefWindowProcW(window, message, w, l) };
    }
    // A call that waits for the browser runs the thread's messages meanwhile: what comes then waits
    // until it is done.
    if WORKING.replace(true) {
        return LRESULT(0);
    }
    QUEUE.with_borrow(|queue| {
        let Some((queue, views)) = queue else { return };
        while let Ok(work) = queue.try_recv() {
            // The app's panic hook keeps what went wrong, and the other views go on.
            let _ = catch_unwind(AssertUnwindSafe(|| work(views)));
        }
    });
    WORKING.set(false);
    LRESULT(0)
}
