//! Pictures the scenes as the native controls draw them, with the graphics each system's windows
//! use but no window: `pictures <shots.json> <folder> <scale>`. compare.mjs runs it, and sets each
//! picture beside 1.x's of the same scene.
#[allow(dead_code, reason = "some are for the checks in a window alone")]
mod scenes;
mod shot;

use agent_studio_native::{assets::Assets, look, ui};
use anyhow::{Context as _, Result, anyhow, bail};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, HeadlessAppContext, KeyUpEvent, Keystroke, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, OperatingSystem, PlatformInput,
    Point, TextRenderingMode, point, px, size,
};
use shot::Shot;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let shots = args.next().context("which shots?")?;
    let folder = PathBuf::from(args.next().context("into which folder?")?);
    let scale: f32 = args.next().context("at which scale?")?.parse()?;
    let shots: Vec<Shot> = serde_json::from_slice(&std::fs::read(shots)?)?;
    std::fs::create_dir_all(&folder)?;
    // One made to be headless has no text on Windows; this one opens no window either.
    let platform = gpui_kit::platform::current_platform(false);
    let text = platform.text_system();
    let mut failed = false;
    for shot in &shots {
        if let Err(error) = picture(shot, text.clone(), &folder, scale) {
            eprintln!("{}: {error:#}", shot.file);
            failed = true;
        }
    }
    if failed {
        bail!("some shots failed");
    }
    Ok(())
}

fn picture(
    shot: &Shot,
    text: Arc<dyn gpui_kit::PlatformTextSystem>,
    folder: &std::path::Path,
    scale: f32,
) -> Result<()> {
    let mut stage = Stage::open(shot, text, scale)?;
    let mut settled = false;
    for (at, step) in shot.steps.iter().enumerate() {
        let what = step.first().and_then(|what| what.as_str()).unwrap_or("");
        let on = step.get(1).and_then(|on| on.as_str()).unwrap_or("");
        // Each step starts once what the one before it set off has settled.
        if at > 0 && what != "wait" {
            stage.settle()?;
        }
        match what {
            "wait" => {
                let after = step.get(1).and_then(|after| after.as_u64());
                stage.pass(Duration::from_millis(after.context("how long?")?), 4)?;
                settled = true;
                continue;
            }
            "hover" => stage.point(on)?,
            "press" => {
                stage.point(on)?;
                stage.settle()?;
                stage.button(true)?;
            }
            "click" => {
                stage.point(on)?;
                stage.settle()?;
                stage.button(true)?;
                stage.button(false)?;
            }
            "release" => stage.button(false)?,
            // Where nothing answers the pointer.
            "away" => {
                let [width, height] = shot.window;
                stage.pointer = point(px(width - 2.), px(height - 2.));
                stage.moved()?;
            }
            "key" => {
                let times = step.get(2).and_then(|times| times.as_u64()).unwrap_or(1);
                for _ in 0..times {
                    stage.key(on)?;
                }
            }
            "type" => stage.write(on)?,
            other => bail!("there is no step {other}"),
        }
        settled = false;
    }
    let hovers = shot.steps.last().is_some_and(|step| step[0] == "hover");
    if hovers {
        // Before its hover text comes, which no picture of a page has.
        stage.pass(Duration::from_millis(450), 50)?;
    } else if !settled {
        stage.settle()?;
    }
    let places = stage.places()?;
    std::fs::write(
        folder.join(format!("{}.json", shot.file)),
        serde_json::to_vec(&places)?,
    )?;
    let window = stage.window;
    let mut image = stage.cx.capture_screenshot(window)?;
    let [width, height] = shot.size.map(|length| (length * scale).round() as u32);
    let image = image::imageops::crop(&mut image, 0, 0, width, height).to_image();
    image.save(folder.join(format!("{}.png", shot.file)))?;
    Ok(())
}

/// A window that is never shown, whose clock moves only as told.
struct Stage {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pointer: Point<gpui_kit::Pixels>,
}

impl Stage {
    fn open(shot: &Shot, text: Arc<dyn gpui_kit::PlatformTextSystem>, scale: f32) -> Result<Self> {
        let mut cx = HeadlessAppContext::with_platform(text, Arc::new(Assets), headless_renderer);
        let kept = shot.kept();
        cx.update(|cx| {
            // As WebView2 draws text over what is opaque, at any scale of the display.
            cx.set_text_rendering_mode(TextRenderingMode::Subpixel);
            look::init(&kept, None, cx);
            ui::init(cx);
            cx.set_global(ui::Measures::default());
        });
        let [width, height] = shot.window;
        let scene = shot.scene.clone();
        let mut missing = false;
        let window = cx.open_window(size(px(width), px(height)), |window, cx| {
            let view = scenes::open(&scene, window, cx).unwrap_or_else(|| {
                missing = true;
                scenes::none(cx)
            });
            // What a real window stands on (`gpui_kit::open_window`).
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
        })?;
        if missing {
            bail!("there is no scene {scene}");
        }
        let window = AnyWindowHandle::from(window);
        cx.simulate_window_scale_factor_change(window, scale);
        let mut stage = Self {
            cx,
            window,
            pointer: point(px(-1.), px(-1.)),
        };
        // Fonts, pictures and what a first frame measures for the next.
        stage.pass(Duration::from_millis(500), 50)?;
        Ok(stage)
    }

    fn update<R>(
        &mut self,
        change: impl FnOnce(&mut gpui_kit::Window, &mut App) -> R,
    ) -> Result<R> {
        self.cx
            .update_window(self.window, |_, window, cx| change(window, cx))
    }

    /// Draws a frame, as the display asks a window for one.
    fn frame(&mut self) -> Result<()> {
        self.cx.run_until_parked();
        self.update(|window, cx| {
            window.simulate_next_frame(cx);
            cx.global_mut::<ui::Measures>().0.clear();
            window.refresh();
            window.draw(cx).clear(cx);
        })
    }

    /// Lets `time` pass, drawing a frame every `every` milliseconds and one at its end.
    fn pass(&mut self, time: Duration, every: u64) -> Result<()> {
        let every = Duration::from_millis(every);
        let mut left = time;
        self.frame()?;
        while !left.is_zero() {
            let step = every.min(left);
            left -= step;
            self.cx.advance_clock(step);
            self.frame()?;
        }
        Ok(())
    }

    /// Lets everything that moves come to its end.
    fn settle(&mut self) -> Result<()> {
        self.pass(Duration::from_secs(1), 50)
    }

    fn send(&mut self, event: PlatformInput) -> Result<()> {
        self.update(|window, cx| window.dispatch_event(event, cx))?;
        self.frame()
    }

    fn point(&mut self, name: &str) -> Result<()> {
        let place = self
            .cx
            .update(|cx| cx.global::<ui::Measures>().0.get(name).copied());
        let place = place.ok_or_else(|| anyhow!("the scene has no {name}"))?;
        self.pointer = place.center();
        self.moved()
    }

    fn moved(&mut self) -> Result<()> {
        let position = self.pointer;
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            ..Default::default()
        }))
    }

    fn button(&mut self, down: bool) -> Result<()> {
        let position = self.pointer;
        let button = MouseButton::Left;
        self.send(if down {
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                click_count: 1,
                modifiers: Modifiers::default(),
            })
        })
    }

    /// Presses a key by the name the page knows it by.
    fn key(&mut self, name: &str) -> Result<()> {
        let lower = name.to_lowercase();
        let name = match name {
            "ArrowDown" => "down",
            "ArrowUp" => "up",
            "ArrowLeft" => "left",
            "ArrowRight" => "right",
            "Shift+Tab" => "shift-tab",
            _ => lower.as_str(),
        };
        let keystroke = Keystroke::parse_with_os(name, OperatingSystem::Windows)?;
        let released = KeyUpEvent {
            keystroke: keystroke.clone(),
        };
        self.update(|window, cx| window.dispatch_keystroke(keystroke, cx))?;
        self.send(PlatformInput::KeyUp(released))
    }

    fn write(&mut self, text: &str) -> Result<()> {
        for letter in text.chars() {
            let keystroke = Keystroke {
                key: letter.to_lowercase().to_string(),
                key_char: Some(letter.to_string()),
                ..Default::default()
            };
            self.update(|window, cx| window.dispatch_keystroke(keystroke, cx))?;
        }
        self.frame()
    }

    /// Where what the scene names is, as the page answers it.
    fn places(&mut self) -> Result<BTreeMap<String, [f32; 4]>> {
        Ok(self.cx.update(|cx| {
            let measures = &cx.global::<ui::Measures>().0;
            let place = |bounds: &gpui_kit::Bounds<gpui_kit::Pixels>| {
                [
                    bounds.origin.x.as_f32(),
                    bounds.origin.y.as_f32(),
                    bounds.size.width.as_f32(),
                    bounds.size.height.as_f32(),
                ]
            };
            measures
                .iter()
                .map(|(name, bounds)| (name.to_string(), place(bounds)))
                .collect()
        }))
    }
}

/// The graphics this system's windows are drawn with, into a picture.
fn headless_renderer() -> Result<Option<Box<dyn gpui_kit::PlatformHeadlessRenderer>>> {
    // GPUI 0.3.0 has none for Windows; the fork's comes from the GPUI after it.
    #[cfg(windows)]
    return Ok(Some(Box::new(
        gpui_platform_windows::D3D11HeadlessRenderer::new()?,
    )));
    #[cfg(not(windows))]
    gpui_kit::platform::current_headless_renderer()
}
