//! What the reader does in a chat that follows its end, whose reply goes on meanwhile: only scrolling up,
//! or opening something that takes the end out of sight, has it stay where they are.
use super::*;
use crate::look;
use gpui_kit::{App, MouseDownEvent, MouseUpEvent, Point, base::ScrollbarHandle as _, size};

/// Frames as a display shows them for so long, each of which draws what changed and nothing more.
pub(super) fn passes(ms: u64, cx: &mut VisualTestContext) {
    const FRAME: u64 = 8;
    for _ in 0..ms.div_ceil(FRAME) {
        cx.executor().advance_clock(Duration::from_millis(FRAME));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

/// What a reply reports of a command that ran.
pub(super) fn ran(id: &str) -> Value {
    json!({ "kind": "tool", "tool": {
        "id": id, "revision": 1, "category": "tool", "name": "Run command", "status": "complete",
        "operation": "command", "commandRun": true, "command": format!("make {id}"), "shell": "bash",
        "facts": [], "sources": [], "agents": [],
    } })
}

fn wrote(lines: usize) -> Value {
    json!({ "kind": "text", "text": "It goes on for some lines. ".repeat(lines) })
}

/// What it says on the way.
pub(super) fn said(id: &str) -> Value {
    json!({ "kind": "progress", "id": id, "revision": 1, "text": "The next ones take a while." })
}

impl Shown<'_> {
    /// How far its end lies below the view.
    pub(super) fn left(&mut self) -> f64 {
        let column = self.column();
        let high = f64::from(column.viewport_bounds().size.height.as_f32());
        column.with(|column| column.length() - column.past() - high)
    }

    pub(super) fn moves(&mut self) -> bool {
        self.column().with(|column| column.is_moving())
    }

    /// The reply reports these, of which nothing is drawn yet.
    pub(super) fn reports(&mut self, run: &str, events: Vec<Value>) {
        self.app.says(run, events);
        self.cx.run_until_parked();
    }

    /// The chat comes to rest by itself.
    #[track_caller]
    pub(super) fn rests(&mut self) {
        for _ in 0..200 {
            passes(100, self.cx);
            if !self.moves() {
                return;
            }
        }
        panic!("it never rests");
    }

    /// It follows its end, and comes to it.
    #[track_caller]
    pub(super) fn comes_to_its_end(&mut self, after: &str) {
        assert!(self.follows(), "it stopped following after {after}");
        self.rests();
        let left = self.left();
        assert!(left.abs() < 2., "{left} short of its end after {after}");
    }

    /// Where the highest of what shows begins, below the top of the view.
    fn highest(&mut self) -> f64 {
        self.column().with(|column| {
            let shown = column.shown().iter();
            let high = |at| column.height(at).expect("it was laid out");
            let highest = shown.max_by(|a, b| high(a.0).total_cmp(&high(b.0)));
            highest.expect("something shows").1
        })
    }

    /// Where the last words said on the way stand, which open nothing.
    fn words(&mut self) -> Point<Pixels> {
        let rows = self.rows();
        let mut said = rows
            .iter()
            .rev()
            .filter(|(key, _)| key.contains("/progress:"));
        let (key, _) = said.next().expect("they show");
        self.place(key).expect("they show").center()
    }
}

/// What a reader does at some words of a chat that opens nothing and goes nowhere, or down.
type Does = fn(Point<Pixels>, &mut VisualTestContext);

const DOES: [(&str, Does); 8] = [
    ("a click on its text", |at, cx| click_at(at, 1, cx)),
    ("a click beside its text", |at, cx| {
        let messages = place("messages", cx).expect("they show");
        click_at(point(messages.left() + px(4.), at.y), 1, cx);
    }),
    ("a double click", |at, cx| {
        click_at(at, 1, cx);
        click_at(at, 2, cx);
    }),
    ("text that was copied", |at, cx| {
        click_at(at, 2, cx);
        cx.simulate_keystrokes(match cfg!(target_os = "macos") {
            true => "cmd-c",
            false => "ctrl-c",
        });
    }),
    ("text that was chosen", |at, cx| {
        let none = Modifiers::default();
        cx.simulate_mouse_down(at, MouseButton::Left, none);
        for step in 1..12 {
            let to = at + point(px(6. * step as f32), px(0.));
            cx.simulate_mouse_move(to, MouseButton::Left, none);
            passes(16, cx);
        }
        // Let go of beside the chat, which hears of it as well.
        let window = cx.update(|window, _| window.viewport_size());
        cx.simulate_mouse_up(point(at.x, window.height - px(2.)), MouseButton::Left, none);
    }),
    ("a turn of the wheel down", |position, cx| {
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., -3.)),
            ..ScrollEvent::default()
        });
    }),
    ("a key that scrolls down", |at, cx| {
        click_at(at, 1, cx);
        cx.simulate_keystrokes("down");
    }),
    // Its menu lies over the chat after it.
    ("a right click", |at, cx| {
        let none = Modifiers::default();
        cx.simulate_mouse_down(at, MouseButton::Right, none);
        cx.simulate_mouse_up(at, MouseButton::Right, none);
    }),
];

/// The nth of clicks that follow one another there, held for as long as one holds a button.
fn click_at(position: Point<Pixels>, click_count: usize, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(position, None, Modifiers::default());
    let button = MouseButton::Left;
    cx.simulate_event(MouseDownEvent {
        position,
        button,
        click_count,
        ..MouseDownEvent::default()
    });
    passes(80, cx);
    cx.simulate_event(MouseUpEvent {
        position,
        button,
        click_count,
        ..MouseUpEvent::default()
    });
}

/// A chat with a reply under way, at its end.
pub(super) fn running(cx: &mut TestAppContext) -> (Shown<'_>, String) {
    let workspace = json!({ "conversations": [long("one", 20)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let run = shown.send("one", "Go on");
    shown.reports(&run, vec![ran("first")]);
    // Which shows a few seconds after what was sent.
    passes(4000, shown.cx);
    shown.rests();
    assert!(shown.follows() && shown.left().abs() < 2.);
    (shown, run)
}

/// While a reply goes on, its chat is on the way to its end nearly all the time.
#[gpui_kit::test]
fn nothing_done_on_the_way_to_the_end_but_scrolling_up_leaves_it(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    // What it does shows at once.
    shown.cx.update(|_, cx| look::set("do.pace", "live", cx));
    let steps = |at: usize| (0..4).map(move |step| ran(&format!("{at}-{step}")));
    for (at, (name, does)) in DOES.into_iter().enumerate() {
        let said = said(&format!("said-{at}"));
        shown.reports(&run, [said].into_iter().chain(steps(at)).collect());
        passes(400, shown.cx);
        assert!(shown.moves() && shown.left() > 20., "it is on its way");
        let words = shown.words();
        does(words, shown.cx);
        passes(40, shown.cx);
        shown.reports(&run, vec![ran(&format!("{at}-last"))]);
        shown.comes_to_its_end(name);
    }
    // Scrolling up is a place to read at, on the way as well.
    shown.reports(&run, steps(DOES.len()).collect());
    passes(200, shown.cx);
    assert!(shown.moves());
    shown.wheel(-30.);
    assert!(!shown.follows());
}

/// What is pressed stays under the pointer until it is let go of, and so does the scrollbar's thumb. Where the
/// window does not hear of that, it does with the next move.
#[gpui_kit::test]
fn a_chat_that_is_held_goes_on_once_it_is_let_go_of(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "live", cx));
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let ways = [(false, true), (true, true), (false, false), (true, false)];
    for (at, (on_thumb, heard)) in ways.into_iter().enumerate() {
        let steps = (0..4).map(|step| ran(&format!("{at}-{step}")));
        let said = said(&format!("said-{at}"));
        shown.reports(&run, [said].into_iter().chain(steps).collect());
        passes(400, shown.cx);
        assert!(shown.moves());
        let messages = shown.place("messages").expect("they show");
        let on = match on_thumb {
            // It stands at the foot of the chat, as long as that is.
            true => point(messages.right() - px(5.), messages.bottom() - px(14.)),
            false => shown.words(),
        };
        shown.cx.simulate_mouse_move(on, None, none);
        shown.cx.simulate_mouse_down(on, left, none);
        passes(24, shown.cx);
        let (row, y) = shown.rows()[0].clone();
        shown.reports(&run, vec![ran(&format!("{at}-last"))]);
        passes(600, shown.cx);
        let now = shown.rows()[0].clone();
        let stays = now.0 == row && (now.1 - y).abs() < 0.01;
        assert!(
            stays,
            "{row} at {y} and then {now:?}, on the thumb: {on_thumb}"
        );
        let aside = on - point(px(0.), px(120.));
        match heard {
            true => shown.cx.simulate_mouse_up(on, left, none),
            false => shown.cx.simulate_mouse_move(aside, None, none),
        }
        shown.comes_to_its_end("it was held");
        // The thumb goes with the pointer no longer.
        shown.cx.simulate_mouse_move(on, None, none);
        shown.cx.simulate_mouse_move(aside, None, none);
        shown.comes_to_its_end("the pointer went on");
    }
}

/// The bar of something in the chat is in it as well, such as that of what a command printed in lines wider
/// than their box: what it moves lies still under the pointer.
#[gpui_kit::test]
fn a_chat_is_held_by_the_bar_of_something_in_it(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "live", cx));
    let long = "It goes on for a while. ".repeat(20);
    let output = json!({ "truncated": false, "images": [], "imagesOmitted": 0,
        "stdout": { "text": long, "bytes": long.len(), "complete": true },
        "stderr": { "text": "", "bytes": 0, "complete": true } });
    shown
        .app
        .answers("read_tool_output", move |_| Ok(output.clone()));
    let mut printed = ran("long");
    printed["tool"]["output"] = json!({ "lines": 1, "bytes": long.len() });
    shown.reports(&run, vec![printed]);
    shown.comes_to_its_end("what a command printed");
    shown.reports(&run, (0..4).map(|step| ran(&format!("{step}"))).collect());
    passes(200, shown.cx);
    assert!(shown.moves());
    let bar = |shown: &mut Shown| {
        let bars = places("thumb/across/", shown.cx);
        bars.first().expect("the lines are wider than it").1
    };
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let before = bar(&mut shown);
    // What shows with the message that has the pointer does so there too.
    let above = before.center() - point(px(0.), px(12.));
    let pointed = |shown: &mut Shown| {
        let pointed = |cx: &App| cx.global::<crate::chat::Pointed>().0.clone();
        shown.cx.update(|_, cx| pointed(cx))
    };
    let [on_lines, on_bar] = [above, before.center()].map(|at| {
        shown.cx.simulate_mouse_move(at, None, none);
        pointed(&mut shown)
    });
    assert!(on_lines.is_some() && on_bar == on_lines, "{on_bar:?}");
    shown.cx.simulate_mouse_down(before.center(), left, none);
    passes(24, shown.cx);
    let held = bar(&mut shown);
    shown.reports(&run, vec![ran("last")]);
    passes(600, shown.cx);
    let to = before.center() + point(px(30.), px(-80.));
    shown.cx.simulate_mouse_move(to, left, none);
    passes(24, shown.cx);
    let now = bar(&mut shown);
    assert_eq!(now.bottom(), held.bottom(), "it went on under the pointer");
    let by = (now.left() - held.left()).as_f32();
    assert!((by - 30.).abs() < 0.6, "it went by {by}");
    // It is held as long as any button is down.
    shown.cx.simulate_mouse_down(to, MouseButton::Right, none);
    shown.cx.simulate_mouse_up(to, MouseButton::Right, none);
    passes(600, shown.cx);
    let foot = bar(&mut shown).bottom();
    assert_eq!(foot, held.bottom(), "the left one is down");
    shown.cx.simulate_mouse_down(to, MouseButton::Right, none);
    // Let go of over another message, it is that one's turn without another move.
    let messages = shown.place("messages").expect("they show");
    let up = point(to.x, messages.top() + px(20.));
    shown.cx.simulate_mouse_move(up, left, none);
    passes(24, shown.cx);
    assert_eq!(pointed(&mut shown), on_lines);
    shown.cx.simulate_mouse_up(up, left, none);
    let now = pointed(&mut shown);
    assert!(now.is_some() && now != on_lines, "{now:?}");
    passes(600, shown.cx);
    let foot = bar(&mut shown).bottom();
    assert_eq!(foot, held.bottom(), "the right one is down");
    shown.cx.simulate_mouse_up(up, MouseButton::Right, none);
    shown.comes_to_its_end("it was let go of");
}

/// A Mac tells of a press with Control as the right button's, and of its end as the left one's where Control came up
/// first: nothing holds the chat after that.
#[gpui_kit::test]
fn a_press_that_ends_as_another_buttons_is_over(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.cx.update(|_, cx| look::set("do.pace", "live", cx));
    let messages = shown.place("messages").expect("they show");
    let on = point(messages.left() + px(4.), messages.center().y);
    let none = Modifiers::default();
    shown.cx.simulate_mouse_move(on, None, none);
    shown.cx.simulate_mouse_down(on, MouseButton::Right, none);
    shown.cx.simulate_mouse_up(on, MouseButton::Left, none);
    shown.reports(&run, (0..6).map(|step| ran(&format!("{step}"))).collect());
    shown.comes_to_its_end("a press that ended as another button's");
}

/// What a reply comes to shows a few seconds later, so that it can be read: nothing of that is what a press
/// just before opened.
#[gpui_kit::test]
fn what_comes_after_a_press_at_the_end_is_followed(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    for (at, (name, does)) in DOES.into_iter().enumerate() {
        // The first shows at once, and the others wait for their time.
        passes(4000, shown.cx);
        shown.reports(&run, vec![said(&format!("said-{at}"))]);
        passes(2800, shown.cx);
        let steps = (0..6).map(|step| ran(&format!("{at}-{step}")));
        shown.reports(&run, steps.collect());
        passes(40, shown.cx);
        assert!(!shown.moves() && shown.left().abs() < 2., "it rests");
        let words = shown.words();
        does(words, shown.cx);
        passes(4000, shown.cx);
        shown.comes_to_its_end(name);
    }
}

/// What a search found is read once it ended, and makes its step higher as it comes. Nobody opened that,
/// whatever was pressed in its reply before.
#[gpui_kit::test]
fn what_a_step_shows_by_itself_is_followed_long_after_a_press(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.app.holds("read_tool_output");
    passes(4000, shown.cx);
    shown.reports(&run, vec![said("said")]);
    shown.rests();
    let words = shown.words();
    click_at(words, 1, shown.cx);
    passes(6000, shown.cx);
    for at in 0..3 {
        let search = json!({ "kind": "tool", "tool": {
            "id": format!("search-{at}"), "revision": 1, "category": "tool", "name": "Grep",
            "status": "complete", "operation": "grep", "query": "tide",
            "output": { "lines": 12, "bytes": 400 }, "facts": [], "sources": [], "agents": [],
        } });
        shown.reports(&run, vec![search]);
        passes(4000, shown.cx);
        shown.comes_to_its_end("a search");
        let before = shown.column().with(|column| column.length());
        let found = |line: usize| format!("src/part-{line}.ts:{line}:const tide = {line};\n");
        let printed: String = (0..12).map(found).collect();
        let output = json!({ "truncated": false, "images": [], "imagesOmitted": 0,
            "stdout": { "text": printed, "bytes": printed.len(), "complete": true },
            "stderr": { "text": "", "bytes": 0, "complete": true } });
        shown.app.release("read_tool_output", Ok(output));
        passes(400, shown.cx);
        let grew = shown.column().with(|column| column.length()) - before;
        assert!(grew > 10., "what it found takes more room: {grew}");
        shown.comes_to_its_end("what a search found");
    }
}

/// An answer that comes no faster than the chat goes along is followed until it is longer than the view, and
/// from then on shown from where it begins.
#[gpui_kit::test]
fn a_long_answer_stays_where_it_begins_as_it_is_written(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    let mut least = f64::MAX;
    for lines in (4..320).step_by(4) {
        shown.reports(&run, vec![wrote(lines)]);
        passes(320, shown.cx);
        assert!(shown.follows());
        if lines > 60 {
            least = least.min(shown.highest());
        }
    }
    shown.rests();
    assert!(shown.left() > 200., "it goes on below");
    assert_eq!(shown.highest(), least, "it came no further up");
    assert!((20. ..25.).contains(&least), "{least}");
    // Another width has it take other lines, and what is read is there still.
    shown.cx.simulate_resize(size(px(1500.), px(900.)));
    shown.rests();
    let now = shown.highest();
    assert!(shown.follows() && (now - least).abs() < 1., "{now}");
}

/// A text longer than the view shows from where it begins, and goes on below. Whoever goes down to its end
/// reads it as it is written.
#[gpui_kit::test]
fn the_end_of_a_long_text_is_followed_by_who_went_there(cx: &mut TestAppContext) {
    let (mut shown, run) = running(cx);
    shown.reports(&run, vec![wrote(200)]);
    shown.rests();
    assert!(
        shown.follows() && shown.left() > 200.,
        "it shows its beginning"
    );
    shown.wheel(40_000.);
    assert!(shown.follows() && shown.left().abs() < 2.);
    shown.reports(&run, vec![wrote(260)]);
    shown.comes_to_its_end("a long text went on");
}

/// The way back leads to the end from within a long text as well.
#[gpui_kit::test]
fn the_way_back_leads_to_the_end_of_a_long_text(cx: &mut TestAppContext) {
    let mut chat = long("one", 3);
    let text = "It goes on for some lines. ".repeat(400);
    chat["messages"][5] = message("one-a2", "assistant", &text, json!({}));
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    // From the middle of it, and from above it.
    for up in [-900., -40_000.] {
        shown.wheel(up);
        assert!(!shown.follows() && shown.left() > 800.);
        click("jump-to-latest", shown.cx);
        shown.comes_to_its_end("the way back");
    }
}
