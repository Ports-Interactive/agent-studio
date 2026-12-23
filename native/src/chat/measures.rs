//! How long the window's thread takes over a frame of chats longer than anybody's, in a window that
//! is never shown, with the system's own fonts. Run by hand, since the numbers are the computer's:
//! `cargo test --lib --features pictures,checks -- chat::measures --ignored --nocapture`.
use super::{Piece, column};
use crate::{
    assets::Assets,
    format,
    look::{self, HasLook},
    model::{HasModel, Model, Place, staged::Staged},
    shell::Shell,
    ui::{self, TextStyles},
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, HeadlessAppContext, IntoElement, ParentElement,
    PlatformInput, ScrollDelta, ScrollEvent, SharedString, Styled, Window, base::Root, div, point,
    px, size,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// A frame of a display of 240 Hz.
const FRAME: Duration = Duration::from_micros(4167);
const WINDOW: (f32, f32) = (1380., 900.);

/// A window that is never shown over a staged app, whose frames are timed.
pub struct Bench {
    pub app: Staged,
    pub cx: HeadlessAppContext,
    window: AnyWindowHandle,
}

impl Bench {
    pub fn open(workspace: Value, to: Place) -> Self {
        let platform = gpui_kit::platform::current_platform(false);
        let text = platform.text_system();
        let mut cx = HeadlessAppContext::with_platform(text, Arc::new(Assets), || Ok(None));
        let app = cx.update(|cx| {
            look::init(&BTreeMap::new(), None, cx);
            ui::init(cx);
            format::set_locale("en-US");
            let now = format::parse("2026-12-22T12:00:00.000Z").unwrap();
            let app = Model::stage(workspace, now, cx);
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
            app
        });
        let window = cx.open_window(size(px(WINDOW.0), px(WINDOW.1)), |window, cx| {
            let shell = cx.new(|cx| Shell::new(window, cx));
            cx.new(|cx| Root::new(shell, window, cx))
        });
        let window = AnyWindowHandle::from(window.unwrap());
        cx.simulate_window_scale_factor_change(window, 1.5);
        Self { app, cx, window }
    }

    pub fn update<R>(&mut self, change: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let changed = self
            .cx
            .update_window(self.window, |_, window, cx| change(window, cx));
        changed.unwrap()
    }

    /// Draws a frame, and answers how long that took in milliseconds. Views whose content did not
    /// change are drawn from what they were, unless all of the window is drawn `again`.
    fn drawn(&mut self, again: bool) -> f64 {
        self.cx.advance_clock(FRAME);
        self.cx.run_until_parked();
        self.update(|window, cx| {
            let began = Instant::now();
            window.simulate_next_frame(cx);
            if again {
                window.refresh();
            }
            let drawn = window.draw(cx);
            let took = began.elapsed().as_secs_f64() * 1000.;
            drawn.clear(cx);
            took
        })
    }

    pub fn frame(&mut self) -> f64 {
        self.drawn(false)
    }

    pub fn frames(&mut self, count: usize) -> Vec<f64> {
        (0..count).map(|_| self.frame()).collect()
    }

    fn again(&mut self, count: usize) -> Vec<f64> {
        (0..count).map(|_| self.drawn(true)).collect()
    }

    pub fn go(&mut self, to: Place) {
        self.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
    }

    /// Turns the wheel by a notch every tenth of a second, up where `up` says so.
    pub fn scrolls(&mut self, notches: usize, up: bool) -> Vec<f64> {
        let mut times = Vec::new();
        for _ in 0..notches {
            self.update(|window, cx| {
                let event = ScrollEvent {
                    position: point(px(WINDOW.0 * 0.6), px(WINDOW.1 * 0.4)),
                    delta: ScrollDelta::Lines(point(0., if up { 3. } else { -3. })),
                    ..ScrollEvent::default()
                };
                window.dispatch_event(PlatformInput::Scroll(event), cx);
            });
            times.extend(self.frames(24));
        }
        times
    }
}

pub fn say(what: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
    println!(
        "{what:<44} {:>5} frames: middle {:.2} ms, slowest twentieth {:.2}, slowest {:.2}",
        times.len(),
        at(0.5),
        at(0.95),
        at(1.)
    );
}

/// A chat of `count` messages, whose answers are as long as those of a chat about code.
fn chat(id: &str, count: usize) -> Value {
    let words = "The parser takes what the reader hands it, a line at a time, and nothing is read \
        twice. A file cut short says which line it ended on, so that nobody looks for a row that \
        was never written. ";
    let message = |at: usize| {
        let asks = at.is_multiple_of(2);
        let text = match asks {
            true => format!("Question {at}: what happens to a file that is cut short?"),
            false => (0..at % 9 + 1)
                .map(|part| words.repeat(part % 3 + 1))
                .collect::<Vec<_>>()
                .join("\n\n"),
        };
        json!({
            "id": format!("{id}-{at}"), "role": if asks { "user" } else { "assistant" },
            "status": "complete", "createdAt": "2026-12-22T09:00:00.000Z",
            "runId": format!("{id}-run-{at}"), "modelName": "Opus 5.6",
            "settings": { "provider": "claude", "model": "opus" },
            "blocks": [{ "type": "markdown", "text": text }],
        })
    };
    json!({
        "id": id, "title": id, "settings": { "provider": "claude", "model": "opus" },
        "createdAt": "2026-12-22T09:00:00.000Z", "updatedAt": "2026-12-22T09:00:00.000Z",
        "messages": (0..count).map(message).collect::<Vec<_>>(),
    })
}

#[test]
#[ignore = "measures frames, whose numbers are the computer's"]
fn a_chat_of_2000_messages() {
    let workspace = json!({ "conversations": [chat("short", 2), chat("long", 2000)] });
    let mut bench = Bench::open(workspace, Place::Chat("short".into()));
    bench.frames(60);
    say("the short chat, all drawn again", bench.again(120));
    bench.go(Place::Chat("long".into()));
    let first = bench.frame();
    println!(
        "the long chat's first frame: {first:.2} ms, its second: {:.2}",
        bench.frame()
    );
    bench.frames(60);
    say(
        "the long chat at its end, all drawn again",
        bench.again(120),
    );
    say("scrolling up", bench.scrolls(120, true));
    say("scrolling down again", bench.scrolls(120, false));
    let run = {
        let id = SharedString::from("long");
        bench.update(|_, cx| {
            let letter = crate::model::Letter {
                message: Some(Value::Object(crate::model::user_message("Go on"))),
                model_name: "Opus 5.6".into(),
                ..Default::default()
            };
            let replies = cx.model().replies.clone();
            replies.update(cx, |replies, cx| replies.send(&id, letter, cx).detach());
        });
        bench.frames(200);
        let chat = bench.app.chat("long").unwrap();
        let reply = chat["messages"].as_array().unwrap().last().unwrap();
        reply["runId"].as_str().unwrap().to_owned()
    };
    let mut times = Vec::new();
    for lines in 1..200 {
        let text = "The parser takes what the reader hands it, a line at a time. ".repeat(lines);
        bench
            .app
            .says(&run, vec![json!({ "kind": "text", "text": text })]);
        times.extend(bench.frames(2));
    }
    say("an answer that grows at its end", times);
}

/// A message of as many rows as the longest replies have calls.
struct Calls(usize);

impl column::Messages for Calls {
    fn generation(&self, _: usize, _: &SharedString, _: &mut App) -> u64 {
        1
    }

    fn pieces(&self, _: usize, _: &SharedString, _: &mut Window, _: &mut App) -> Vec<Piece> {
        let row = |at: usize| {
            Piece::new(format!("row/{at}"), 0, move |_, cx| {
                let look = cx.look();
                div()
                    .flex()
                    .gap(px(8.))
                    .py(px(4.))
                    .sized(look.text_sm, &look)
                    .child(ui::icon("terminal", 14.))
                    .child(format!("Ran the tests of module {at}"))
                    .into_any_element()
            })
        };
        (0..self.0).map(row).collect()
    }
}

struct Rows(column::Handle);

impl gpui_kit::Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        let lies = column::Lies {
            widest: px(900.),
            aside: px(40.),
            above: px(12.),
            below: px(8.),
        };
        div().size_full().child(column::column(
            "rows",
            &self.0,
            Rc::new(Calls(10_000)),
            lies,
            true,
        ))
    }
}

#[test]
#[ignore = "measures frames, whose numbers are the computer's"]
fn a_reply_of_10000_rows() {
    let workspace = json!({ "conversations": [] });
    let mut bench = Bench::open(workspace, Place::NewChat);
    let handle = column::Handle::default();
    handle.set_messages([("reply".into(), 240_000.)].into_iter());
    let window = bench
        .cx
        .open_window(size(px(WINDOW.0), px(WINDOW.1)), |window, cx| {
            let rows = cx.new(|_| Rows(handle));
            cx.new(|cx| Root::new(rows, window, cx))
        });
    bench.window = AnyWindowHandle::from(window.unwrap());
    println!("its first frame: {:.2} ms", bench.frame());
    bench.frames(10);
    say("all drawn again", bench.again(120));
    say("scrolling up", bench.scrolls(60, true));
}
