//! A window that shows a scene, and what a user does in it: every step reaches it as the system's
//! own messages would.
#[cfg(target_os = "macos")]
#[path = "on_mac.rs"]
mod system;
#[cfg(windows)]
#[path = "on_windows.rs"]
mod system;

#[cfg(target_os = "macos")]
pub use system::Part;

use crate::{checks, photo, plays, scenes, shot::Shot};
use agent_studio_core::{App as Core, manage_states, tool_output};
use agent_studio_native::{assets::Assets, client::Client, look, ui, web, window::bind_keys};
use anyhow::{Context as _, Result, anyhow, ensure};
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

/// How long what a scene loads may take to show.
const LOADS: Duration = Duration::from_secs(30);
/// How long a hand holds a button down.
pub const HOLDS: Duration = Duration::from_millis(60);
/// Where what it has to say goes, since a program on a desktop of its own has no output.
const LOG: &str = "window.log";
/// The log's last line when it all went well.
const WELL: &str = "all went well";

/// A key the checks press.
#[derive(Clone, Copy)]
pub enum Key {
    Escape,
    One,
    Plus,
    Tab,
}

/// A key held down beside another: that of the window's own keys, Ctrl on Windows and Command on a Mac, or Shift.
#[derive(Clone, Copy)]
pub enum Held {
    Main,
    Shift,
}

/// Has the windows show what they hold as large as `scale` asks for on this display, whatever look they put on.
pub fn keep_zoom(scale: f32, cx: &mut App) {
    let zoom = f64::from(system::zoom(scale));
    if look::settings(cx).zoom != zoom {
        look::change(cx, |own| own.zoom = zoom);
    }
}

/// Runs the `checks` named, all of them for none. `folder` gets the log.
pub fn run(checks: Vec<String>, folder: PathBuf, scale: f32) -> Result<()> {
    let log = folder.join(LOG);
    let say = move |line: &str| {
        println!("{line}");
        let file = OpenOptions::new().create(true).append(true).open(&log);
        let _ = file.and_then(|mut file| writeln!(file, "{line}"));
    };
    let data = folder.join("data");
    keep_samples(&data)?;
    let asked = |name: &str| checks::is_asked(name, &checks);
    if asked("files") || asked("pace") {
        plays::keep(&data)?;
    }
    if asked("photo") {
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
            match checks::run(&checks, &say, &folder, scale, cx).await {
                Ok(()) => say(WELL),
                Err(error) => say(&format!("{error:#}")),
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
    let film = keep("film.webm", "file-2.webm")?;
    let meta = json!({
        "version": 2,
        "toolId": scenes::web::TOOL,
        "models": [{ "file": "model-0.glb", "format": "glb", "bytes": model }],
        "others": [
            { "file": "file-0.webm", "mediaType": "video/webm", "bytes": video },
            { "file": "file-1.wav", "mediaType": "audio/wav", "bytes": sound },
            { "file": "file-2.webm", "mediaType": "video/webm", "bytes": film },
        ],
    });
    std::fs::write(folder.join("meta.json"), meta.to_string())?;
    Ok(())
}

/// A window that shows a scene.
pub struct Stage {
    window: WindowHandle<Root>,
    /// The window as the system has it (on_mac.rs, on_windows.rs).
    own: system::Own,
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
        let zoom = system::zoom(scale);
        let sides = size(px(width * zoom), px(height * zoom));
        let bounds = Bounds::new(point(px(20.), px(20.)), sides);
        cx.update(|cx| keep_zoom(scale, cx));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                ..TitlebarOptions::default()
            }),
            // As the app's own.
            app_owns_titlebar_drag: true,
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            ..WindowOptions::default()
        };
        let native = Rc::new(Cell::new(None));
        let handle = native.clone();
        let display = Rc::new(Cell::new(scale));
        let actual = display.clone();
        let window = cx.update(|cx| {
            cx.open_window(options, move |window, cx| {
                window.set_content_zoom(zoom, cx);
                handle.set(system::of(window).filter(|_| {
                    let of = window.scale_factor();
                    actual.set(of);
                    (of - scale).abs() < 0.001
                }));
                let view = view(window, cx);
                gpui_kit::AppContext::new(cx, |cx| Root::new(view, window, cx))
            })
        });
        let window = window.await?;
        let display = display.get();
        let own = native.take().with_context(|| {
            format!("the display is at {display}: run it with --scale {display}")
        })?;
        system::lets_go_of_keys();
        system::comes_forward(&own, cx).await?;
        Ok(Self { window, own, scale })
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
        // On a computer that is busy it takes longer, up to a second.
        let is_drawn = |_: &mut Window, cx: &mut App| !cx.global::<ui::Measures>().0.is_empty();
        self.until("a frame", cx, is_drawn).await?;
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

    pub async fn click(&self, name: &str, cx: &mut AsyncApp) -> Result<()> {
        let at = self.middle(name, cx).await?;
        self.click_at(at, cx).await;
        Ok(())
    }

    pub async fn point_at(&self, at: [f32; 2], cx: &AsyncApp) {
        self.moves(at, false);
        self.rest(60, cx).await;
    }

    /// Presses there with the pointer's left button and lets go as a hand does, without waiting for it.
    pub fn press(&self, at: [f32; 2], cx: &AsyncApp) {
        self.button(at, true);
        let release = self.release(at);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(HOLDS).await;
            release();
        })
        .detach();
    }

    pub async fn click_at(&self, at: [f32; 2], cx: &AsyncApp) {
        self.point_at(at, cx).await;
        self.button(at, true);
        self.rest(60, cx).await;
        self.button(at, false);
        self.rest(60, cx).await;
    }

    /// Turns the wheel by `notches`, down for more than none.
    pub fn wheel(&self, at: [f32; 2], notches: i32) {
        self.turns(at, notches)();
    }

    /// Types into whatever has the keyboard.
    pub async fn write(&self, text: &str, cx: &AsyncApp) {
        for letter in text.chars() {
            self.types(letter);
            self.rest(30, cx).await;
        }
    }

    /// What the window shows, what lies beneath its own drawing included.
    pub async fn picture(
        &self,
        [width, height]: [u32; 2],
        cx: &AsyncApp,
    ) -> Result<image::RgbaImage> {
        let picture = self.whole_picture(cx).await?;
        Ok(image::imageops::crop_imm(&picture, 0, 0, width, height).to_image())
    }
}
