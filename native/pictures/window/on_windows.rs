//! A window of the checks as Windows has it, and what a user does there, as the messages the system sends one.
use super::{HOLDS, Held, Key, Stage};
use agent_studio_native::window::handle;
use anyhow::{Context as _, Result, ensure};
use gpui_kit::{AsyncApp, Window};
use std::sync::{
    LazyLock,
    mpsc::{self, Sender},
};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmGetWindowAttribute},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, SelectObject,
    },
    Storage::Xps::PrintWindow,
    UI::{
        Input::KeyboardAndMouse::{
            GetFocus, MAPVK_VK_TO_VSC, MapVirtualKeyW, SetFocus, SetKeyboardState, VK_CONTROL,
            VK_ESCAPE, VK_OEM_PLUS, VK_SHIFT, VK_TAB,
        },
        WindowsAndMessaging::{
            GetCursor, GetWindowRect, HCURSOR, HTCLIENT, PostMessageW, SendMessageW, WM_CHAR,
            WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
            WM_SETCURSOR,
        },
    },
};

/// Sends a window a turn of its wheel, from a thread of its own as the system does: on a full computer who sends a message
/// may wait, which the window's thread does not for a real one.
fn sends(turn: [isize; 3]) {
    static TURNS: LazyLock<Sender<[isize; 3]>> = LazyLock::new(|| {
        let (turns, came) = mpsc::channel::<[isize; 3]>();
        std::thread::spawn(move || {
            for [window, turned, place] in came {
                // SAFETY: a message of plain numbers, to a window that may have closed.
                unsafe { PostMessageW(window as _, WM_MOUSEWHEEL, turned as usize, place) };
            }
        });
        turns
    });
    TURNS
        .send(turn)
        .expect("the thread that sends them goes on for good");
}

/// The window's own handle.
pub type Own = isize;

pub fn of(window: &Window) -> Option<Own> {
    handle::of(window)
}

/// How large a window shows what it holds for one of its pixels to take `scale` of the display's: as it is, on a
/// display of that scale.
pub fn zoom(_scale: f32) -> f32 {
    1.
}

/// Has this thread's windows know of no key that is held. They begin with those that somebody holds elsewhere just
/// then, and hear of none let go of: with Shift a wheel turns sideways for as long as they are there.
pub fn lets_go_of_keys() {
    // SAFETY: this thread's own keyboard state.
    unsafe { SetKeyboardState([0u8; 256].as_ptr()) };
}

/// Every window here can be used at once: nobody sees them.
pub async fn comes_forward(_: &Own, _: &AsyncApp) -> Result<()> {
    Ok(())
}

impl Key {
    fn code(self) -> u16 {
        match self {
            Self::Escape => VK_ESCAPE,
            Self::One => 0x31,
            Self::Plus => VK_OEM_PLUS,
            Self::Tab => VK_TAB,
        }
    }
}

impl Held {
    fn code(self) -> u16 {
        match self {
            Self::Main => VK_CONTROL,
            Self::Shift => VK_SHIFT,
        }
    }
}

impl Stage {
    /// Its display is another, of this scale.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    /// The window's own handle.
    pub fn native(&self) -> isize {
        self.own
    }

    pub fn post(&self, window: isize, message: u32, wparam: usize, lparam: isize) {
        // SAFETY: a message of plain numbers, to a window that may have closed.
        unsafe { PostMessageW(window as _, message, wparam, lparam) };
    }

    /// A place of the window in its own pixels, as mouse messages hold it.
    pub fn packed(&self, [x, y]: [f32; 2]) -> isize {
        let [x, y] = [x, y].map(|at| (at * self.scale).round() as i32 as u32 & 0xffff);
        (y << 16 | x) as i32 as isize
    }

    /// Moves the pointer there, with its left button held or not.
    pub fn moves(&self, at: [f32; 2], held: bool) {
        self.post(self.own, WM_MOUSEMOVE, usize::from(held), self.packed(at));
    }

    /// Presses the pointer's left button there, or lets it go.
    pub fn button(&self, at: [f32; 2], down: bool) {
        let message = if down { WM_LBUTTONDOWN } else { WM_LBUTTONUP };
        self.post(self.own, message, usize::from(down), self.packed(at));
    }

    /// Lets the pointer's left button go there, once it is called.
    pub fn release(&self, at: [f32; 2]) -> impl FnOnce() + 'static {
        let (window, place) = (self.own, self.packed(at));
        // SAFETY: as in `post`.
        move || unsafe {
            PostMessageW(window as _, WM_LBUTTONUP, 0, place);
        }
    }

    /// Types one character into whatever has the keyboard.
    pub fn types(&self, letter: char) {
        let mut units = [0; 2];
        for unit in letter.encode_utf16(&mut units) {
            self.post(self.keyboard(), WM_CHAR, usize::from(*unit), 1);
        }
    }

    /// The cursor the window shows with the pointer at a place. The system finds at once that its
    /// own pointer is elsewhere and tells the window that it left, so it is asked before that.
    pub async fn cursor_at(&self, at: [f32; 2], cx: &AsyncApp) -> HCURSOR {
        self.point_at(at, cx).await;
        self.rest(300, cx).await;
        let window = self.own as _;
        let over = ((WM_MOUSEMOVE << 16) | HTCLIENT) as isize;
        // SAFETY: messages of plain numbers to this thread's own window, which nothing uses now.
        unsafe {
            SendMessageW(window, WM_MOUSEMOVE, 0, self.packed(at));
            SendMessageW(window, WM_SETCURSOR, self.own as usize, over);
            GetCursor()
        }
    }

    /// Whether the system draws the window's frame dark.
    pub fn is_framed_dark(&self) -> Result<bool> {
        let mut dark = 0i32;
        // SAFETY: reads a flag of this thread's own window into a number of the size given.
        let read = unsafe {
            DwmGetWindowAttribute(
                self.own as _,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw mut dark).cast(),
                size_of::<i32>() as u32,
            )
        };
        ensure!(read == 0, "the window's frame cannot be read: {read:#x}");
        Ok(dark != 0)
    }

    /// Turns the wheel by `notches`, down for more than none, each time it is called.
    pub fn turns(&self, at: [f32; 2], notches: i32) -> impl Fn() + 'static {
        let mut corner = POINT { x: 0, y: 0 };
        // SAFETY: reads where the window is.
        unsafe { ClientToScreen(self.own as _, &mut corner) };
        let [x, y] = at.map(|at| (at * self.scale).round() as i32);
        let place = ((y + corner.y) as u32 & 0xffff) << 16 | (x + corner.x) as u32 & 0xffff;
        let turned = ((-120 * notches) as i16 as u16 as usize) << 16;
        let window = self.own;
        move || sends([window, turned as isize, place as i32 as isize])
    }

    /// What has the keyboard. The system gives it to a window that opens only where the user is, which
    /// is never here: one that opens after another closed takes it first.
    pub fn keyboard(&self) -> isize {
        // SAFETY: asks of this thread's own windows, and gives one of them the keyboard.
        unsafe {
            if GetFocus().is_null() {
                SetFocus(self.own as _);
            }
            GetFocus() as isize
        }
    }

    /// Whether the window itself has the keyboard, and no page in it.
    pub fn has_keyboard(&self) -> bool {
        self.keyboard() == self.own
    }

    /// Presses a key in whatever has the keyboard, with others `held` down.
    pub async fn key(&self, key: Key, held: &[Held], cx: &AsyncApp) {
        let held: Vec<u16> = held.iter().map(|held| held.code()).collect();
        self.code(key.code(), &held, cx).await;
    }

    /// Presses a key by its virtual code in whatever has the keyboard, with `held` down.
    pub async fn code(&self, key: u16, held: &[u16], cx: &AsyncApp) {
        let focused = self.keyboard();
        // SAFETY: this thread's own keyboard state.
        let scan = unsafe {
            let mut keys = [0u8; 256];
            for held in held {
                keys[usize::from(*held)] = 0x80;
            }
            SetKeyboardState(keys.as_ptr());
            MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC)
        };
        let details = (scan << 16 | 1) as isize;
        self.post(focused, WM_KEYDOWN, usize::from(key), details);
        self.rest(HOLDS.as_millis() as u64, cx).await;
        self.post(focused, WM_KEYUP, usize::from(key), details | 0xc000_0000);
        self.rest(HOLDS.as_millis() as u64, cx).await;
        lets_go_of_keys();
    }

    /// All the window shows, taken off its thread.
    pub async fn whole_picture(&self, cx: &AsyncApp) -> Result<image::RgbaImage> {
        let window = self.own;
        cx.background_executor()
            .spawn(async move { printed(window) })
            .await
    }
}

/// The client area of a window as the system composes it, wherever it is and whatever covers it.
fn printed(window: isize) -> Result<image::RgbaImage> {
    let hwnd = window as _;
    // SAFETY: plain calls on a window of this process; what they make is let go of below, and the
    // bits are read while the bitmap they belong to lives.
    unsafe {
        let mut place: RECT = std::mem::zeroed();
        let mut corner = POINT { x: 0, y: 0 };
        ensure!(GetWindowRect(hwnd, &mut place) != 0, "the window closed");
        ClientToScreen(hwnd, &mut corner);
        let (width, height) = (place.right - place.left, place.bottom - place.top);
        let target = CreateCompatibleDC(std::ptr::null_mut());
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits = std::ptr::null_mut();
        let none = std::ptr::null_mut();
        let bitmap = CreateDIBSection(target, &info, DIB_RGB_COLORS, &mut bits, none, 0);
        ensure!(!bitmap.is_null(), "no room for the picture");
        let before = SelectObject(target, bitmap);
        // PW_RENDERFULLCONTENT: what the compositor shows of it.
        let drawn = PrintWindow(hwnd, target, 2);
        GdiFlush();
        let length = (width * height * 4) as usize;
        let mut pixels = std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec();
        SelectObject(target, before);
        DeleteObject(bitmap);
        DeleteDC(target);
        ensure!(drawn != 0, "the window could not be pictured");
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        let whole = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
            .context("the picture has another size")?;
        let (left, top) = (
            (corner.x - place.left) as u32,
            (corner.y - place.top) as u32,
        );
        let (across, down) = (whole.width() - left, whole.height() - top);
        Ok(image::imageops::crop_imm(&whole, left, top, across, down).to_image())
    }
}
