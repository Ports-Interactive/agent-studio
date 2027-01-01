//! Whether the window draws as often as the display shows a frame, every 4.2 ms at 240 Hz, while
//! what it holds moves. A frame is late when the window was not free to draw it in time, or when the display
//! showed the one before it again, as the system tells it: one that is drawn in time may still be shown late. So it may be
//! where the system's compositor is late itself, as for a window that keeps the graphics card busy. Run it with nothing else
//! at work on the computer, which would make frames late as well.
use crate::{
    plays,
    scenes::web::{Chat, VISUAL, VISUALS, shown},
    shown::Asks,
    window::Stage,
};
use agent_studio_native::display::{Shown, Told};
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

/// What the frames of a movement are to the display.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "only Windows has the whole window measured")
)]
enum Kind {
    /// The check moves something on with each of them.
    Moves,
    /// Each is drawn anew, and nothing moves.
    Drawn,
    /// The app moves something now and then, by itself.
    Turns,
    /// Few of them show anything new.
    Rests,
}

impl Kind {
    /// The system has to tell of so many of them one by one, or nobody knows what the display showed.
    fn told_of(self) -> usize {
        match self {
            Kind::Moves | Kind::Drawn => FRAMES * 9 / 10,
            Kind::Turns => FRAMES / 4,
            Kind::Rests => 0,
        }
    }
}

pub async fn frames_keep_pace(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    let refresh = refresh();
    say(&format!("the display shows a frame every {refresh:.2} ms"));
    let mut slow = Vec::new();
    let mut judge = |what: &str, may_be_late: f64, frames: Frames| {
        let pace = Pace::of(frames, refresh);
        let well = pace.late.max(pace.stood_still()) <= may_be_late && pace.is_told();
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
            let took = frames(&stage, cx, Kind::Moves, move |at, _, cx| scroll(at, up, cx)).await?;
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
        let turn = stage.turns(plays::OVER, notches);
        let took = frames(&stage, cx, Kind::Turns, move |at, _, _| {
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
    judge: &mut impl FnMut(&str, f64, Frames),
    cx: &mut AsyncApp,
) -> Result<()> {
    use crate::{whole, window::Key};
    use agent_studio_native::look::{self, HasLook, Mode};
    let stage = whole::open(WINDOW, scale, cx).await?;
    stage.rest(2000, cx).await;
    let all = |_: usize, window: &mut Window, _: &mut App| window.refresh();
    let took = frames(&stage, cx, Kind::Drawn, all).await?;
    judge("a window drawn whole", LATE, took);
    stage.click("search", cx).await?;
    stage.rest(600, cx).await;
    let took = frames(&stage, cx, Kind::Drawn, all).await?;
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
    let took = frames(&stage, cx, Kind::Rests, turn).await?;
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

struct Frames {
    kind: Kind,
    /// How long each took to follow the one before it, in milliseconds.
    took: Vec<f64>,
    shown: Option<Shown>,
}

/// When each frame began, and how far the display was with those before it.
#[derive(Default)]
struct Began {
    at: Vec<Instant>,
    told: Vec<Option<Told>>,
    asks: Asks,
}

/// The frames of a movement, with `step` run at each.
async fn frames(
    stage: &Stage,
    cx: &mut AsyncApp,
    kind: Kind,
    step: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Result<Frames> {
    type Step = Rc<dyn Fn(usize, &mut Window, &mut App)>;
    fn next(
        began: Rc<RefCell<Began>>,
        (kind, step): (Kind, Step),
        window: &mut Window,
        cx: &mut App,
    ) {
        let at = {
            let began = &mut *began.borrow_mut();
            began.at.push(Instant::now());
            began.told.push(began.asks.told(window));
            began.at.len() - 1
        };
        if at < FRAMES {
            step(at, window, cx);
            let again = move |window: &mut Window, cx: &mut App| {
                next(began, (kind, step), window, cx);
            };
            match kind {
                Kind::Moves => window.moves_on(again),
                _ => window.on_next_frame(again),
            }
        }
    }
    let began = Rc::new(RefCell::new(Began::default()));
    let own = began.clone();
    stage.update(cx, |window, _| {
        window.on_next_frame(move |window, cx| next(own, (kind, Rc::new(step)), window, cx));
        window.refresh();
    })?;
    let came = began.clone();
    let all = move |_: &mut Window, _: &mut App| came.borrow().at.len() > FRAMES;
    stage.until("every frame", cx, all).await?;
    let Began { at, told, .. } = began.take();
    let took = at
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).as_secs_f64() * 1000.);
    Ok(Frames {
        kind,
        took: took.collect(),
        shown: Shown::of(&told),
    })
}

struct Pace {
    kind: Kind,
    /// From the quickest to the slowest frame.
    took: Vec<f64>,
    /// How many of a hundred were late.
    late: f64,
    shown: Option<Shown>,
}

impl Pace {
    fn of(
        Frames {
            kind,
            mut took,
            shown,
        }: Frames,
        refresh: f64,
    ) -> Self {
        took.sort_by(f64::total_cmp);
        let late = took.iter().filter(|took| **took > refresh * 1.5).count();
        Self {
            kind,
            late: late as f64 * 100. / took.len() as f64,
            took,
            shown,
        }
    }

    /// How many of a hundred frames of the display had nothing new to show, where the system tells.
    fn stood_still(&self) -> f64 {
        self.shown.as_ref().map_or(0., Shown::stood_still)
    }

    /// Whether the system told of as much of it as it is to. A Mac tells nothing of what it showed.
    fn is_told(&self) -> bool {
        let told = self.shown.as_ref().map_or(0, |shown| shown.times as usize);
        cfg!(target_os = "macos") || told >= self.kind.told_of()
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
        )?;
        match &self.shown {
            Some(shown) => write!(f, "; {shown}")?,
            None => write!(f, "; the system told nothing of what the display showed")?,
        }
        match self.is_told() {
            true => Ok(()),
            false => write!(f, ", of which it is to tell {} times", self.kind.told_of()),
        }
    }
}
