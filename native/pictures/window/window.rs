//! A window that shows a scene, and what a user does in it: every step reaches it as the system's
//! own messages would.
use crate::{checks, photo, plays, scenes, shot::Shot};
use agent_studio_core::{App as Core, manage_states, tool_output};
use agent_studio_native::{
    assets::Assets,
    client::Client,
    look, ui, web,
    window::{bind_keys, handle},
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use gpui_kit::{
    AnyView, App, AsyncApp, Bounds, QuitMode, TitlebarOptions, Window, WindowBounds, WindowHandle,
    WindowOptions, base::Root, point, px, size,
};
use serde_json::json;
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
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
            GetFocus, MAPVK_VK_TO_VSC, MapVirtualKeyW, SetFocus, SetKeyboardState,
        },
        WindowsAndMessaging::{
            GetCursor, GetWindowRect, HCURSOR, HTCLIENT, PostMessageW, SendMessageW, WM_CHAR,
            WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
            WM_SETCURSOR,
        },
    },
};

/// How long what a scene loads may take to show.
const LOADS: Duration = Duration::from_secs(30);
/// How long a hand holds a button down.
pub const HOLDS: Duration = Duration::from_millis(60);
/// Where what it has to say goes, since a program on a desktop of its own has no output.
const LOG: &str = "window.log";
/// The log's last line when it all went well.
const WELL: &str = "all went well";

/// Pictures `shots`, or runs the `checks` named, all of them for none. `folder` gets the pictures and
/// the log.
pub fn run(shots: Vec<Shot>, checks: Vec<String>, folder: PathBuf, scale: f32) -> Result<()> {
    let log = folder.join(LOG);
    let say = move |line: &str| {
        println!("{line}");
        let file = OpenOptions::new().create(true).append(true).open(&log);
        let _ = file.and_then(|mut file| writeln!(file, "{line}"));
    };
    let data = folder.join("data");
    keep_samples(&data)?;
    if shots.is_empty()
        && ["files", "pace"]
            .iter()
            .any(|name| checks::is_asked(name, &checks))
    {
        plays::keep(&data)?;
    }
    if shots.is_empty() && checks::is_asked("photo", &checks) {
        photo::keep(&data)?;
    }
    let core = Core::headless(&data);
    manage_states(&core);
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        cx.set_quit_mode(QuitMode::Explicit);
        look::init(&BTreeMap::new(), None, cx);
        ui::init(cx);
        bind_keys(cx);
        cx.set_global(ui::Measures::default());
        let client = Client::connect(&core, cx);
        cx.set_global(scenes::viewers::Real(client.clone()));
        web::init(Some(client), cx);
        cx.spawn(async move |cx| {
            let mut well = true;
            for shot in &shots {
                if let Err(error) = picture(shot, &folder, scale, cx).await {
                    say(&format!("{}: {error:#}", shot.file));
                    well = false;
                }
            }
            if shots.is_empty()
                && let Err(error) = checks::run(&checks, &say, scale, cx).await
            {
                say(&format!("{error:#}"));
                well = false;
            }
            if well {
                say(WELL);
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    Ok(())
}

/// Keeps the model and the video as the call that showed them left them (the core's
/// `tool_output`).
fn keep_samples(data: &Path) -> Result<()> {
    let folder = data
        .join("tool-output")
        .join(scenes::web::RUN)
        .join(tool_output::key(scenes::web::TOOL));
    std::fs::create_dir_all(&folder)?;
    let keep = |name: &str, as_: &str| {
        std::fs::copy(scenes::web::samples().join(name), folder.join(as_))
            .with_context(|| format!("no sample {name}"))
    };
    let model = keep("figure.glb", "model-0.glb")?;
    let video = keep("clip.webm", "file-0.webm")?;
    let sound = keep("tone.wav", "file-1.wav")?;
    let meta = json!({
        "version": 2,
        "toolId": scenes::web::TOOL,
        "models": [{ "file": "model-0.glb", "format": "glb", "bytes": model }],
        "others": [
            { "file": "file-0.webm", "mediaType": "video/webm", "bytes": video },
            { "file": "file-1.wav", "mediaType": "audio/wav", "bytes": sound },
        ],
    });
    std::fs::write(folder.join("meta.json"), meta.to_string())?;
    Ok(())
}

async fn picture(shot: &Shot, folder: &Path, scale: f32, cx: &mut AsyncApp) -> Result<()> {
    cx.update(|cx| look::init(&shot.kept(), None, cx));
    let stage = Stage::of_shot(shot, scale, cx).await?;
    stage.shown(cx).await?;
    for step in &shot.steps {
        let on = step.get(1).and_then(|on| on.as_str()).unwrap_or("");
        match step.first().and_then(|what| what.as_str()).unwrap_or("") {
            "hover" => stage.point(on, cx).await?,
            "click" => stage.click(on, cx).await?,
            // Where nothing answers the pointer.
            "away" => {
                stage
                    .point_at(shot.window.map(|length| length - 2.), cx)
                    .await
            }
            "wheel" => {
                let at = stage.middle(on, cx).await?;
                let notches = step.get(2).and_then(|notches| notches.as_i64());
                stage.point_at(at, cx).await;
                stage.wheel(at, notches.context("how far?")? as i32);
            }
            other => bail!("a window has no step {other}"),
        }
        stage.rest(700, cx).await;
    }
    let places = stage.places(cx).await?;
    std::fs::write(
        folder.join(format!("{}.json", shot.file)),
        serde_json::to_vec(&places)?,
    )?;
    let size = shot.size.map(|length| (length * scale).round() as u32);
    let image = stage.picture(size, cx).await?;
    image.save(folder.join(format!("{}.png", shot.file)))?;
    stage.close(cx).await;
    Ok(())
}

/// A window that shows a scene.
pub struct Stage {
    window: WindowHandle<Root>,
    native: isize,
    scale: f32,
}

impl Stage {
    pub async fn open(
        scene: &str,
        window: [f32; 2],
        scale: f32,
        cx: &mut AsyncApp,
    ) -> Result<Self> {
        Self::of_shot(&Shot::of(scene, window, scale), scale, cx).await
    }

    /// Opens what `shot` pictures.
    pub async fn of_shot(shot: &Shot, scale: f32, cx: &mut AsyncApp) -> Result<Self> {
        let pictured = shot.clone();
        let scene = move |window: &mut Window, cx: &mut App| {
            let view = scenes::of_shot(&pictured, window, cx);
            view.unwrap_or_else(|| scenes::none(cx)).into()
        };
        Self::over(scene, shot.window, scale, cx).await
    }

    /// Opens what `view` makes.
    pub async fn over(
        view: impl FnOnce(&mut Window, &mut App) -> AnyView + 'static,
        [width, height]: [f32; 2],
        scale: f32,
        cx: &mut AsyncApp,
    ) -> Result<Self> {
        let bounds = Bounds::new(point(px(20.), px(20.)), size(px(width), px(height)));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                ..TitlebarOptions::default()
            }),
            // As the app's own.
            inactive_frame_interval: None,
            ..WindowOptions::default()
        };
        let native = Rc::new(Cell::new(None));
        let handle = native.clone();
        let display = Rc::new(Cell::new(scale));
        let actual = display.clone();
        let window = cx.update(|cx| {
            cx.open_window(options, move |window, cx| {
                handle.set(handle::of(window).filter(|_| {
                    let of = window.scale_factor();
                    actual.set(of);
                    of == scale
                }));
                let view = view(window, cx);
                gpui_kit::AppContext::new(cx, |cx| Root::new(view, window, cx))
            })
        });
        let window = window.await?;
        let display = display.get();
        let native = native.get().with_context(|| {
            format!("the display is at {display}: run it with --scale {display}")
        })?;
        Ok(Self {
            window,
            native,
            scale,
        })
    }

    pub async fn close(self, cx: &mut AsyncApp) {
        let _ = self
            .window
            .update(cx, |_, window, _| window.remove_window());
        self.rest(100, cx).await;
    }

    pub fn update<R>(
        &self,
        cx: &mut AsyncApp,
        change: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> Result<R> {
        self.window.update(cx, |_, window, cx| change(window, cx))
    }

    pub async fn rest(&self, milliseconds: u64, cx: &AsyncApp) {
        cx.background_executor()
            .timer(Duration::from_millis(milliseconds))
            .await;
    }

    /// Waits until `what` came, however often it must look.
    pub async fn until(
        &self,
        what: &str,
        cx: &mut AsyncApp,
        mut came: impl FnMut(&mut Window, &mut App) -> bool,
    ) -> Result<Duration> {
        let began = Instant::now();
        while !self.update(cx, &mut came)? {
            ensure!(began.elapsed() < LOADS, "{what} never came");
            self.rest(10, cx).await;
        }
        Ok(began.elapsed())
    }

    /// Waits until the scene's pages show and have drawn.
    pub async fn shown(&self, cx: &mut AsyncApp) -> Result<Duration> {
        let took = self
            .until("what the pages show", cx, |_, cx| scenes::is_ready(cx))
            .await;
        let took = took.or_else(|error| {
            let pages = self.update(cx, |_, cx| web::on_screen(cx))?;
            Err(error.context(format!("the pages on screen: {pages:?}")))
        })?;
        self.rest(900, cx).await;
        Ok(took)
    }

    /// Where what the scene names is, in the frame drawn now.
    pub async fn places(&self, cx: &mut AsyncApp) -> Result<BTreeMap<String, [f32; 4]>> {
        self.update(cx, |window, cx| {
            cx.global_mut::<ui::Measures>().0.clear();
            window.refresh();
        })?;
        self.rest(100, cx).await;
        Ok(cx.update(|cx| {
            let measures = cx.global::<ui::Measures>().0.iter();
            let place = |bounds: &Bounds<gpui_kit::Pixels>| {
                [
                    bounds.origin.x.as_f32(),
                    bounds.origin.y.as_f32(),
                    bounds.size.width.as_f32(),
                    bounds.size.height.as_f32(),
                ]
            };
            measures
                .map(|(name, bounds)| (name.to_string(), place(bounds)))
                .collect()
        }))
    }

    pub async fn middle(&self, name: &str, cx: &mut AsyncApp) -> Result<[f32; 2]> {
        let places = self.places(cx).await?;
        let place = places.get(name);
        let [x, y, width, height] = place.ok_or_else(|| anyhow!("the scene has no {name}"))?;
        Ok([x + width / 2., y + height / 2.])
    }

    pub async fn point(&self, name: &str, cx: &mut AsyncApp) -> Result<()> {
        let at = self.middle(name, cx).await?;
        self.point_at(at, cx).await;
        Ok(())
    }

    pub async fn click(&self, name: &str, cx: &mut AsyncApp) -> Result<()> {
        let at = self.middle(name, cx).await?;
        self.click_at(at, cx).await;
        Ok(())
    }

    /// The window's own handle.
    #[cfg(feature = "speed")]
    pub fn native(&self) -> isize {
        self.native
    }

    fn post(&self, window: isize, message: u32, wparam: usize, lparam: isize) {
        // SAFETY: a message of plain numbers, to a window that may have closed.
        unsafe { PostMessageW(window as _, message, wparam, lparam) };
    }

    /// A place of the window in its own pixels, as mouse messages hold it.
    fn packed(&self, [x, y]: [f32; 2]) -> isize {
        let [x, y] = [x, y].map(|at| (at * self.scale).round() as i32 as u32 & 0xffff);
        (y << 16 | x) as i32 as isize
    }

    pub async fn point_at(&self, at: [f32; 2], cx: &AsyncApp) {
        self.moves(at, false);
        self.rest(60, cx).await;
    }

    /// Moves the pointer there, with its left button held or not.
    pub fn moves(&self, at: [f32; 2], held: bool) {
        self.post(
            self.native,
            WM_MOUSEMOVE,
            usize::from(held),
            self.packed(at),
        );
    }

    /// Presses the pointer's left button there, or lets it go.
    #[cfg(feature = "speed")]
    pub fn button(&self, at: [f32; 2], down: bool) {
        let message = if down { WM_LBUTTONDOWN } else { WM_LBUTTONUP };
        self.post(self.native, message, usize::from(down), self.packed(at));
    }

    /// Types one character into whatever has the keyboard.
    #[cfg(feature = "speed")]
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
        let window = self.native as _;
        let over = ((WM_MOUSEMOVE << 16) | HTCLIENT) as isize;
        // SAFETY: messages of plain numbers to this thread's own window, which nothing uses now.
        unsafe {
            SendMessageW(window, WM_MOUSEMOVE, 0, self.packed(at));
            SendMessageW(window, WM_SETCURSOR, self.native as usize, over);
            GetCursor()
        }
    }

    /// Presses there with the pointer's left button and lets go as a hand does, without waiting for it.
    pub fn press(&self, at: [f32; 2], cx: &AsyncApp) {
        let (window, place) = (self.native, self.packed(at));
        self.post(window, WM_LBUTTONDOWN, 1, place);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(HOLDS).await;
            // SAFETY: as in `post`.
            unsafe { PostMessageW(window as _, WM_LBUTTONUP, 0, place) };
        })
        .detach();
    }

    pub async fn click_at(&self, at: [f32; 2], cx: &AsyncApp) {
        self.point_at(at, cx).await;
        self.post(self.native, WM_LBUTTONDOWN, 1, self.packed(at));
        self.rest(60, cx).await;
        self.post(self.native, WM_LBUTTONUP, 0, self.packed(at));
        self.rest(60, cx).await;
    }

    /// Whether the system draws the window's frame dark.
    pub fn is_framed_dark(&self) -> Result<bool> {
        let mut dark = 0i32;
        // SAFETY: reads a flag of this thread's own window into a number of the size given.
        let read = unsafe {
            DwmGetWindowAttribute(
                self.native as _,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw mut dark).cast(),
                size_of::<i32>() as u32,
            )
        };
        ensure!(read == 0, "the window's frame cannot be read: {read:#x}");
        Ok(dark != 0)
    }

    /// Turns the wheel by `notches`, down for more than none.
    pub fn wheel(&self, at: [f32; 2], notches: i32) {
        self.turns(at, notches)();
    }

    /// Turns it so each time it is called.
    pub fn turns(&self, at: [f32; 2], notches: i32) -> impl Fn() + 'static {
        let mut corner = POINT { x: 0, y: 0 };
        // SAFETY: reads where the window is.
        unsafe { ClientToScreen(self.native as _, &mut corner) };
        let [x, y] = at.map(|at| (at * self.scale).round() as i32);
        let place = ((y + corner.y) as u32 & 0xffff) << 16 | (x + corner.x) as u32 & 0xffff;
        let turned = ((-120 * notches) as i16 as u16 as usize) << 16;
        let window = self.native;
        // SAFETY: a message of plain numbers, to a window that may have closed.
        move || unsafe {
            PostMessageW(window as _, WM_MOUSEWHEEL, turned, place as i32 as isize);
        }
    }

    /// What has the keyboard. The system gives it to a window that opens only where the user is, which
    /// is never here: one that opens after another closed takes it first.
    fn keyboard(&self) -> isize {
        // SAFETY: asks of this thread's own windows, and gives one of them the keyboard.
        unsafe {
            if GetFocus().is_null() {
                SetFocus(self.native as _);
            }
            GetFocus() as isize
        }
    }

    /// Whether the window itself has the keyboard, and no page in it.
    pub fn has_keyboard(&self) -> bool {
        self.keyboard() == self.native
    }

    /// Presses a key by its virtual code in whatever has the keyboard, with `held` down.
    pub async fn key(&self, key: u16, held: &[u16], cx: &AsyncApp) {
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
        self.rest(60, cx).await;
        self.post(focused, WM_KEYUP, usize::from(key), details | 0xc000_0000);
        self.rest(60, cx).await;
        // SAFETY: as above.
        unsafe { SetKeyboardState([0u8; 256].as_ptr()) };
    }

    /// Types into whatever has the keyboard.
    pub async fn write(&self, text: &str, cx: &AsyncApp) {
        for letter in text.encode_utf16() {
            self.post(self.keyboard(), WM_CHAR, usize::from(letter), 1);
            self.rest(30, cx).await;
        }
    }

    /// What the window shows, what lies beneath its own drawing included.
    pub async fn picture(
        &self,
        [width, height]: [u32; 2],
        cx: &AsyncApp,
    ) -> Result<image::RgbaImage> {
        let window = self.native;
        let picture = cx
            .background_executor()
            .spawn(async move { printed(window) })
            .await?;
        Ok(image::imageops::crop_imm(&picture, 0, 0, width, height).to_image())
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
