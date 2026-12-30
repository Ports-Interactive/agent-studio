//! Whether the window draws as often as the display shows a frame, every 4.2 ms at 240 Hz, while
//! what it holds moves. A frame is late when the display showed the one before it twice. Run it with
//! nothing else at work on the computer, which would make frames late as well.
use crate::{
    plays,
    scenes::web::{Chat, VISUAL, VISUALS, shown},
    window::Stage,
};
use anyhow::{Result, ensure};
use gpui_kit::{App, AsyncApp, Window, point, px};
use std::{cell::RefCell, rc::Rc, time::Instant};

/// The room of a window that fills a 4K display at 150%.
const WINDOW: [f32; 2] = [2500., 1340.];
/// How many frames of each movement are measured.
const FRAMES: usize = 900;
/// How many of a hundred may be late, and how many while web views come and go, which the browser
/// makes graphics memory for. 1.x's own chat of 40 visuals, scrolled the same way in Edge, had 3.6
/// and 2.2 late the first time through, with stalls of up to 0.85 s, and almost none after.
const LATE: f64 = 1.;
const LATE_WITH_PAGES: f64 = 2.;

pub async fn frames_keep_pace(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    let refresh = refresh();
    say(&format!("the display shows a frame every {refresh:.2} ms"));
    let mut slow = Vec::new();
    let mut judge = |what: &str, may_be_late: f64, took: Vec<f64>| {
        let pace = Pace::of(took, refresh);
        let well = pace.late <= may_be_late;
        say(&format!(
            "{} - {what}: {pace}",
            if well { "ok" } else { "slow" }
        ));
        if !well {
            slow.push(what.to_owned());
        }
    };
    for (scene, what, may_be_late) in [
        ("words", "its words alone", LATE),
        ("chat", "with its visuals", LATE_WITH_PAGES),
    ] {
        let stage = Stage::open(scene, WINDOW, scale, cx).await?;
        stage.rest(2000, cx).await;
        for up in [false, true] {
            let took = frames(&stage, cx, move |at, _, cx| scroll(at, up, cx)).await?;
            let way = if up { "up" } else { "down" };
            let what = format!("a long chat scrolls {way}, {what}");
            judge(&what, may_be_late, took);
        }
        stage.close(cx).await;
    }
    // The app's own chat, whose videos get ready beside the view and come past it.
    let stage = plays::open(scale, cx).await?;
    stage.rest(4000, cx).await;
    for (way, notches) in [("up", -1), ("down", 1)] {
        let turn = stage.turns([900., 300.], notches);
        let took = frames(&stage, cx, move |at, _, _| {
            // As a hand turns the wheel, a few notches at a time with a look at what came.
            if at.is_multiple_of(12) && at % 300 < 150 {
                turn();
            }
        });
        let what = format!("a chat scrolls {way} past its videos");
        judge(&what, LATE_WITH_PAGES, took.await?);
        stage.rest(1000, cx).await;
    }
    stage.close(cx).await;
    #[cfg(windows)]
    the_whole_window(scale, &mut judge, cx).await?;
    ensure!(slow.is_empty(), "late frames: {}", slow.join(", "));
    Ok(())
}

/// The app's window over the sample world: all of it drawn anew, then under a dialog, and every color of it as
/// one theme takes another's place.
#[cfg(windows)]
async fn the_whole_window(
    scale: f32,
    judge: &mut impl FnMut(&str, f64, Vec<f64>),
    cx: &mut AsyncApp,
) -> Result<()> {
    use crate::{whole, window::Key};
    use agent_studio_native::look::{self, HasLook, Mode};
    let stage = whole::open(WINDOW, scale, cx).await?;
    stage.rest(2000, cx).await;
    let took = frames(&stage, cx, |_, window, _| window.refresh()).await?;
    judge("a window drawn whole", LATE, took);
    stage.click("search", cx).await?;
    stage.rest(600, cx).await;
    let took = frames(&stage, cx, |_, window, _| window.refresh()).await?;
    judge("a window drawn whole under a dialog", LATE, took);
    stage.key(Key::Escape, &[], cx).await;
    stage.rest(600, cx).await;
    let turn = |at: usize, _: &mut Window, cx: &mut App| {
        if at.is_multiple_of(60) {
            let other = match cx.look().mode {
                Mode::Dark => "light",
                Mode::Light => "dark",
            };
            look::set("mode", other, cx);
        }
    };
    let took = frames(&stage, cx, turn).await?;
    judge("a theme takes another's place", LATE, took);
    cx.update(|cx| look::set("mode", "dark", cx));
    stage.close(cx).await;
    Ok(())
}

/// How long the display shows each frame, in milliseconds.
#[cfg(windows)]
fn refresh() -> f64 {
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, VREFRESH};
    // SAFETY: reads a number of the display's, by a handle let go of here.
    let hertz = unsafe {
        let display = GetDC(std::ptr::null_mut());
        let hertz = GetDeviceCaps(display, VREFRESH as i32);
        ReleaseDC(std::ptr::null_mut(), display);
        hertz
    };
    1000. / f64::from(hertz.max(1))
}

#[cfg(target_os = "macos")]
fn refresh() -> f64 {
    let main = objc2::MainThreadMarker::new().expect("the checks run on the main thread");
    let screen = objc2_app_kit::NSScreen::mainScreen(main);
    let hertz = screen.map_or(60, |screen| screen.maximumFramesPerSecond());
    1000. / hertz.max(1) as f64
}

/// Takes the chat to where its frame `at` has it, from its beginning to its end or back.
fn scroll(at: usize, up: bool, cx: &mut App) {
    let share = at as f32 / FRAMES as f32;
    let down = (VISUALS - 4) as f32 * VISUAL * if up { 1. - share } else { share };
    shown::<Chat>(cx).clone().update(cx, |chat, cx| {
        chat.scroll.set_offset(point(px(0.), px(-down)));
        cx.notify();
    });
}

/// How long each frame took to follow the one before it, in milliseconds, with `step` run at each.
async fn frames(
    stage: &Stage,
    cx: &mut AsyncApp,
    step: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Result<Vec<f64>> {
    type Step = Rc<dyn Fn(usize, &mut Window, &mut App)>;
    fn next(times: Rc<RefCell<Vec<Instant>>>, step: Step, window: &mut Window, cx: &mut App) {
        times.borrow_mut().push(Instant::now());
        let at = times.borrow().len() - 1;
        if at < FRAMES {
            step(at, window, cx);
            window.on_next_frame(move |window, cx| next(times, step, window, cx));
        }
    }
    let times = Rc::new(RefCell::new(Vec::with_capacity(FRAMES + 1)));
    let began = times.clone();
    stage.update(cx, |window, _| {
        window.on_next_frame(move |window, cx| next(began, Rc::new(step), window, cx));
        window.refresh();
    })?;
    let came = times.clone();
    let all = move |_: &mut Window, _: &mut App| came.borrow().len() > FRAMES;
    stage.until("every frame", cx, all).await?;
    let times = times.borrow();
    let took = times
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).as_secs_f64() * 1000.);
    Ok(took.collect())
}

struct Pace {
    /// From the quickest to the slowest frame.
    took: Vec<f64>,
    /// How many of a hundred were late.
    late: f64,
}

impl Pace {
    fn of(mut took: Vec<f64>, refresh: f64) -> Self {
        took.sort_by(f64::total_cmp);
        let late = took.iter().filter(|took| **took > refresh * 1.5).count();
        Self {
            late: late as f64 * 100. / took.len() as f64,
            took,
        }
    }

    fn within(&self, share: f64) -> f64 {
        self.took[((self.took.len() - 1) as f64 * share) as usize]
    }
}

impl std::fmt::Display for Pace {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "a frame every {:.2} ms, 90% within {:.2}, 99% within {:.2}, at most {:.2}, {:.1}% late",
            self.within(0.5),
            self.within(0.9),
            self.within(0.99),
            self.within(1.),
            self.late,
        )
    }
}
