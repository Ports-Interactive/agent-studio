//! A chat that follows its end, whose reader comes back to its window: covered by another, minimized or
//! hidden it is asked for no frame and draws nothing, and its reply goes on meanwhile. The first frame that
//! shows any of that shows all of it, at its end, and none after it moves there. Nor does a window that stayed
//! in sight beside another go on moving once its reader is back at it.
use crate::{scenes::Staging, shot::Shot, window::Stage};
use agent_studio_native::{chat, ui};
use anyhow::{Context as _, Result, ensure};
use gpui_kit::{App, AsyncApp, SharedString, Window};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::SetActiveWindow,
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_TOP, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
            SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        },
    },
};

const RUN: &str = "returns";
const CHAT: &str = "00000000-0000-4000-8000-000000000be6";
const WINDOW: [f32; 2] = [1100., 760.];
/// All of the screen: no larger than the system lets a window be, which is a little more than that.
const SCREEN: [i32; 4] = [-8, -8, 3858, 2178];
/// Beside the most of the window.
const ASIDE: [i32; 4] = [0, 0, 300, 200];
/// How long after its return the window may show what it showed before, in milliseconds.
const COMES: f64 = 400.;
/// As good as at its end.
const NEAR: f64 = 2.;

/// How the window goes out of sight, and comes back.
#[derive(Clone, Copy, Debug)]
enum Away {
    /// Another window lies over it, and closes.
    Covered,
    /// One does, and stays as its user goes to this one.
    Behind,
    Minimized,
    Hidden,
}

impl Away {
    /// Takes `window` out of sight. The one that covers it, if one does.
    fn goes(self, window: HWND) -> Result<Option<HWND>> {
        // SAFETY: a window of this thread.
        match self {
            Self::Covered | Self::Behind => return another(SCREEN).map(Some),
            Self::Minimized => unsafe { ShowWindow(window, SW_MINIMIZE) },
            Self::Hidden => unsafe { ShowWindow(window, SW_HIDE) },
        };
        Ok(None)
    }

    fn comes_back(self, window: HWND, over: Option<HWND>) {
        // SAFETY: windows of this thread.
        unsafe {
            match (self, over) {
                (Self::Covered, Some(over)) => DestroyWindow(over),
                (Self::Minimized, _) => ShowWindow(window, SW_RESTORE),
                (Self::Hidden, _) => ShowWindow(window, SW_SHOW),
                _ => SetWindowPos(window, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE),
            };
            SetActiveWindow(window);
        }
    }
}

/// Another window, in front and with nothing to see through, which its user is in.
fn another([x, y, width, height]: [i32; 4]) -> Result<HWND> {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let (class, none) = (class.as_ptr(), std::ptr::null_mut());
    let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
    // SAFETY: a plain window of a class of the system's own.
    let window = unsafe {
        let made = std::ptr::null();
        CreateWindowExW(
            0, class, class, style, x, y, width, height, none, none, none, made,
        )
    };
    ensure!(!window.is_null(), "no other window opened");
    // SAFETY: that window.
    unsafe {
        SetWindowPos(window, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SetActiveWindow(window);
    }
    Ok(window)
}

/// A long chat whose reply runs.
fn workspace() -> Value {
    let created = "2026-12-22T14:00:00.000Z";
    let settings = json!({ "provider": "claude", "model": "opus", "reasoning": "",
        "instructions": "" });
    let message = |id: String, role: &str, text: String| {
        json!({ "id": id, "role": role, "status": "complete", "createdAt": created,
            "settings": settings, "blocks": [{ "type": "markdown", "text": text }] })
    };
    let turns = (0..12).flat_map(|at| {
        let answer = "It goes on for some lines. ".repeat(12);
        [
            message(format!("asks-{at}"), "user", format!("Question {at}")),
            message(format!("says-{at}"), "assistant", answer),
        ]
    });
    let mut messages: Vec<Value> = turns.collect();
    messages.extend([
        message("asks".into(), "user", "Go on".into()),
        json!({ "id": "works", "role": "assistant", "status": "running", "createdAt": created,
            "settings": settings, "runId": RUN, "blocks": [] }),
    ]);
    json!({
        "conversations": [{ "id": CHAT, "title": "Returns", "settings": settings,
            "createdAt": created, "updatedAt": created, "messages": messages }],
        "answers": { "live_runs": [{ "runId": RUN, "conversationId": CHAT, "ended": false }] },
    })
}

/// So many steps of a reply, each with some words before it.
fn steps(from: usize, count: usize) -> Vec<Value> {
    let step = |at: usize| {
        let said = format!("Step {at} takes a while.");
        [
            json!({ "kind": "progress", "id": format!("said-{at}"), "revision": 1, "text": said }),
            json!({ "kind": "tool", "tool": { "id": format!("ran-{at}"), "revision": 1,
                "category": "tool", "name": "Run command", "status": "complete",
                "operation": "command", "commandRun": true, "command": format!("make part-{at}"),
                "shell": "bash", "facts": [], "sources": [], "agents": [] } }),
        ]
    };
    (from..from + count).flat_map(step).collect()
}

/// The chat as it stood when a frame began, which is how the one before that was drawn.
struct Stood {
    at: Instant,
    /// How far it was short of its end.
    left: f64,
    /// The names of its rows on screen.
    rows: Vec<SharedString>,
}

impl Stood {
    fn now(cx: &App) -> Self {
        let (left, rows) = chat::stands(cx).unwrap_or((f64::NAN, Vec::new()));
        let at = Instant::now();
        Self { at, left, rows }
    }

    /// Nothing is near its end that nobody can tell the place of.
    fn is_there(&self) -> bool {
        self.left.abs() <= NEAR
    }

    /// Whether the words or the call of a step show.
    fn shows(&self, step: usize) -> bool {
        let names = [
            format!("/progress:said-{step}"),
            format!("/tools:ran-{step}"),
        ];
        let mut rows = self.rows.iter();
        rows.any(|row| names.iter().any(|name| row.ends_with(name)))
    }
}

/// How the chat stood with each frame the window was asked for.
#[derive(Clone, Default)]
struct Trace {
    frames: Rc<RefCell<Vec<Stood>>>,
    ends: Rc<Cell<bool>>,
}

impl Trace {
    fn begin(stage: &Stage, cx: &mut AsyncApp) -> Result<Self> {
        let trace = Self::default();
        let own = trace.clone();
        stage.update(cx, |window, _| own.goes_on(window))?;
        Ok(trace)
    }

    fn goes_on(self, window: &mut Window) {
        window.on_next_frame(move |window, cx| {
            self.frames.borrow_mut().push(Stood::now(cx));
            if !self.ends.get() {
                self.goes_on(window);
            }
        });
    }

    fn end(self) -> Vec<Stood> {
        self.ends.set(true);
        self.frames.take()
    }
}

/// Waits until the chat has stood at its end for a while, with the last step there is.
async fn rests(stage: &Stage, last: usize, cx: &mut AsyncApp) -> Result<()> {
    let began = Instant::now();
    let mut since = began;
    loop {
        let stood = cx.update(|cx| Stood::now(cx));
        if !stood.is_there() || !stood.shows(last) {
            since = stood.at;
        }
        if since.elapsed() > Duration::from_millis(400) {
            return Ok(());
        }
        let long = began.elapsed() > Duration::from_secs(20);
        ensure!(!long, "the chat never came to its end with step {last}");
        stage.rest(20, cx).await;
    }
}

pub async fn a_chat_is_at_its_end_on_return(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut shot = Shot::of("returns", WINDOW, scale);
    (shot.workspace, shot.place) = (Some(workspace()), Some(CHAT.into()));
    let stage = Stage::of_shot(&shot, scale, cx).await?;
    let window = stage.native() as HWND;
    let staged = cx.update(|cx| cx.global::<Staging>().0.clone());
    let mut done = 0;
    // How many steps there are then.
    let mut goes_on = |count: usize| {
        staged.says(RUN, steps(done, count));
        done += count;
        done
    };
    // Some steps, and as many as a long while brings.
    for (away, count) in [
        (Away::Covered, 9),
        (Away::Behind, 60),
        (Away::Minimized, 9),
        (Away::Hidden, 9),
    ] {
        let before = goes_on(3);
        rests(&stage, before - 1, cx).await?;
        let over = away.goes(window)?;
        // What covers it is looked for a few times a second.
        stage.rest(700, cx).await;
        ui::drawn();
        let trace = Trace::begin(&stage, cx)?;
        let last = goes_on(count) - 1;
        // What is new in a reply waits for longer before whoever has just read what came before it.
        stage.rest(1200, cx).await;
        let (frames, drawn) = (trace.frames.borrow().len(), ui::drawn());
        ensure!(
            frames == 0 && drawn.is_empty(),
            "{away:?}, it was asked for {frames} frames and drew {drawn:?}"
        );
        let back = Instant::now();
        away.comes_back(window, over);
        stage.rest(2500, cx).await;
        if let (Away::Behind, Some(over)) = (away, over) {
            // SAFETY: a window of this thread.
            unsafe { DestroyWindow(over) };
        }
        let frames = trace.end();
        let ms = |stood: &Stood| stood.at.duration_since(back).as_secs_f64() * 1000.;
        let is_new = |own: &Stood| (before..=last).any(|step| own.shows(step));
        let first = frames.iter().position(is_new);
        let first = first.with_context(|| format!("{away:?}, nothing of what came shows"))?;
        let at = ms(&frames[first]);
        ensure!(at <= COMES, "{away:?}, it took {at:.0} ms");
        for own in &frames[first..] {
            let (at, left, all) = (ms(own), own.left, own.shows(last));
            ensure!(
                own.is_there() && all,
                "{away:?}, the chat was {left:.0} short of its end at {at:.0} ms, with the last step: {all}"
            );
        }
        let seen = frames.len() - first;
        say(&format!(
            "{away:?}: the last of {count} steps shows at the chat's end {at:.0} ms after it came back, and in all of {seen} frames"
        ));
    }
    say("ok - a chat is at its end as its window comes back, however much came to it meanwhile");

    let before = goes_on(3);
    rests(&stage, before - 1, cx).await?;
    let aside = another(ASIDE)?;
    let last = goes_on(9) - 1;
    let is_going = |_: &mut Window, cx: &mut App| Stood::now(cx).left > 100.;
    stage.until("the way to its end", cx, is_going).await?;
    stage.rest(200, cx).await;
    let trace = Trace::begin(&stage, cx)?;
    let back = Instant::now();
    // SAFETY: windows of this thread.
    unsafe { SetActiveWindow(window) };
    stage.rest(1000, cx).await;
    let frames = trace.end();
    unsafe { DestroyWindow(aside) };
    let is_there = |own: &Stood| own.is_there() && own.shows(last);
    let there = frames.iter().position(is_there);
    let there = there.context("the chat goes on moving once its reader is back at it")?;
    let at = frames[there].at.duration_since(back).as_secs_f64() * 1000.;
    ensure!(
        at <= COMES && frames[there..].iter().all(is_there),
        "it took {at:.0} ms to its end, or left that again"
    );
    say(&format!(
        "ok - a window beside another is at its end {at:.0} ms after its reader is back at it"
    ));
    stage.close(cx).await;
    Ok(())
}
