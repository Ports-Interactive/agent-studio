//! The side panel as its reader uses it, in a window that is never shown: what its tabs hold, what opens
//! inside them, and what is asked of the app.
mod context;
mod details;
mod pulls;
mod work;

use super::{Side, side_box};
use crate::{
    frame::{At, Fit},
    kit::{self, el},
    look::arranged::{Arranged, Tab},
    model::{HasModel, Letter, Model, Place, Sent, staged::Staged, user_message},
    panels::{self, SidePanels},
    testing::{choose, click, dead, keys, place, reads, settle, shows_at_once, silent, stage},
    web::tests::Browsing,
};
use gpui_kit::{
    App, IntoElement as _, Modifiers, MouseButton, SharedString, TestAppContext, VisualTestContext,
    point, px, size,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, rc::Rc};

pub const NOW: i64 = 1_797_951_600_000;
pub const ACCOUNT: &str = "00000000-0000-4000-8000-0000000000aa";
pub const FOLDER: &str = "C:\\harbour";

/// A window on the chats of a workspace with the side panel beside the one that shows, and over both
/// what is opened over the window. `main` draws the chat's place.
pub struct Desk<'a> {
    pub staged: Staged,
    pub browsing: Browsing,
    pub cx: &'a mut VisualTestContext,
}

/// A chat whose replies this computer runs in a folder.
pub fn chat(id: &str, title: &str, messages: Value) -> Value {
    json!({
        "id": id, "title": title, "titleStatus": "generated", "messages": messages,
        "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
        "settings": { "provider": "claude", "model": "opus", "connectionId": "own",
            "reasoning": "", "instructions": "" },
        "location": { "computerId": "here", "environmentId": "here", "path": FOLDER },
    })
}

/// A reply that ended, with `more` in place of what it has.
pub fn reply(id: &str, more: Value) -> Value {
    let mut reply = json!({
        "id": id, "role": "assistant", "status": "complete", "runId": format!("run-{id}"),
        "createdAt": "2026-12-22T14:50:00.000Z", "durationMs": 60_000,
        "settings": { "provider": "claude", "model": "opus", "connectionId": "own",
            "reasoning": "", "instructions": "" },
        "blocks": [{ "type": "markdown", "text": "Done." }],
    });
    let more = more.as_object().cloned().unwrap_or_default();
    reply.as_object_mut().unwrap().extend(more);
    reply
}

pub fn workspace(chats: Vec<Value>, more: Value) -> Value {
    let mut workspace = json!({
        "version": 3,
        "installation": { "id": "here", "computerId": "here", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "here", "name": "Desktop" }, { "id": "away", "name": "Laptop" }],
            "environments": [
                { "id": "here", "computerId": "here", "name": "Desktop", "platform": "windows" },
                { "id": "away", "computerId": "away", "name": "Laptop", "platform": "macos" },
            ],
            "accounts": [
                { "id": ACCOUNT, "name": "Work", "provider": "claude", "purpose": "work" },
                { "id": "spare", "name": "Spare", "provider": "claude", "purpose": "work" },
            ],
            "connections": [
                { "id": "own", "environmentId": "here", "accountId": ACCOUNT,
                    "profile": "existing" },
                { "id": "theirs", "environmentId": "away", "accountId": ACCOUNT,
                    "profile": "existing" },
                { "id": "spare", "environmentId": "here", "accountId": "spare",
                    "profile": "isolated" },
            ],
        },
        "accounts": { "statuses": {
            "own": { "id": "claude", "installed": true, "version": "2.1.400", "auth": "ready",
                "location": "Windows" },
            "spare": { "id": "claude", "installed": true, "version": "2.1.400", "auth": "ready",
                "location": "Windows" },
        } },
        "conversations": chats,
    });
    let more = more.as_object().cloned().unwrap_or_default();
    workspace.as_object_mut().unwrap().extend(more);
    workspace
}

type Main = dyn Fn(&SharedString, &mut gpui_kit::Window, &mut App) -> Vec<gpui_kit::AnyElement>;

/// The window over `workspace`, showing the chat `shown` with its side panel, and `answers` the app has
/// before anything is drawn.
pub fn open_with<'a>(
    workspace: Value,
    shown: &str,
    answers: impl FnOnce(&Staged),
    main: Rc<Main>,
    cx: &'a mut TestAppContext,
) -> Desk<'a> {
    let shown = SharedString::from(shown.to_owned());
    crate::format::set_locale("en-US");
    let staged = cx.update(|cx| {
        crate::look::init(&BTreeMap::new(), None, cx);
        Model::stage(workspace, NOW, cx)
    });
    answers(&staged);
    let browsing = cx.update(|cx| {
        let browsing = Browsing::stand_in(cx);
        shows_at_once(cx);
        panels::begin(cx);
        Side::forget(cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat(shown), cx));
        SidePanels::of(cx).update(cx, |sides, _| sides.shows_sites = true);
        browsing
    });
    let (_, cx) = stage(cx, move |window, cx| {
        let nav = cx.model().nav.clone();
        let over: Vec<_> = nav.read(cx).over().map(|(_, view)| view.clone()).collect();
        let shown = nav.read(cx).chat().cloned();
        let held = shown.as_ref().map(|shown| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.hold(shown, cx))
        });
        let _ = held;
        let drawn = shown
            .map(|shown| main(&shown, window, cx))
            .unwrap_or_default();
        let main = el("main.main").key("main");
        let main = drawn.into_iter().fold(main, |main, own| main.put(own));
        let beside = side_box(window, cx).map(|(beside, _)| beside);
        let sheet = el("div.sheet")
            .key("sheet")
            .class_if(beside.is_some() && !Fit::of(window).slim(), "with-panel")
            .child(main)
            .children(beside);
        let win = el("div.win").key("win").class("no-side").child(sheet);
        let page = kit::page(cx).child(win);
        let page = over.into_iter().fold(page, |page, view| page.put(view));
        page.put(kit::over(cx)).into_any_element()
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    settle(cx);
    Desk {
        staged,
        browsing,
        cx,
    }
}

/// The window over one chat with these messages, and a second with none.
pub fn open(messages: Value, cx: &mut TestAppContext) -> Desk<'_> {
    let chats = vec![
        chat("first", "First", messages),
        chat("second", "Second", json!([])),
    ];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    open_with(workspace(chats, json!({})), "first", |_| {}, nothing, cx)
}

impl Desk<'_> {
    /// Sends a message in the chat `chat`, whose reply runs until the test ends it.
    pub fn ask(&mut self, chat: &str) -> SharedString {
        let id = SharedString::from(chat.to_owned());
        let sending = self.cx.update(|_, cx| {
            let replies = cx.model().replies.clone();
            let letter = Letter {
                message: Some(Value::Object(user_message("Do it"))),
                ..Letter::default()
            };
            replies.update(cx, |replies, cx| replies.send(&id, letter, cx))
        });
        settle(self.cx);
        match futures::executor::block_on(sending) {
            Ok(Sent::Sent { run }) => run,
            other => panic!("it did not go: {other:?}"),
        }
    }

    pub fn says(&mut self, run: &str, events: Vec<Value>) {
        self.staged.says(run, events);
        settle(self.cx);
    }

    pub fn ends(&mut self, run: &str, status: &str) {
        self.staged.ends(run, status);
        settle(self.cx);
    }

    pub fn goes(&mut self, to: Place) {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
        settle(self.cx);
    }

    pub fn goes_to(&mut self, chat: &str) {
        self.goes(Place::Chat(chat.to_owned().into()));
    }

    /// The chat `chat` turns out to be one that a workflow's run started.
    pub fn is_of_a_run(&mut self, chat: &str) {
        self.cx.update(|_, cx| {
            let flows = cx.model().flows.clone();
            flows.update(cx, |flows, cx| flows.own(&chat.to_owned().into(), cx));
        });
        settle(self.cx);
    }

    pub fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    pub fn is_shown(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    pub fn is_wide(&mut self, wide: f32) {
        self.cx.simulate_resize(size(px(wide), px(900.)));
        settle(self.cx);
    }

    /// What the side panel of the chat that shows has open: its tab, and what stands inside it.
    pub fn at(&mut self) -> (Tab, Option<At>) {
        self.cx.update(|_, cx| {
            let model = cx.model();
            let chat = model.nav.read(cx).chat().cloned().expect("a chat shows");
            let panel = model.frame.read(cx).panel(&chat, cx);
            (panel.tab, panel.at)
        })
    }

    /// Changes how the window is arranged, as Customize does.
    pub fn arranges(&mut self, change: impl FnOnce(&mut Arranged)) {
        self.cx.update(|_, cx| crate::look::change(cx, change));
        settle(self.cx);
    }

    #[track_caller]
    pub fn is_read(&mut self, text: &str) {
        let lines = reads(self.cx);
        let words = |line: &String| line.split_once(' ').map(|(_, words)| words.to_owned());
        let found = lines
            .iter()
            .any(|line| words(line).as_deref() == Some(text));
        assert!(found, "nothing reads {text}: {lines:#?}");
    }

    /// What a reader sees written in the window now, and what assistive technology is told of it.
    pub fn sees(&mut self) -> Vec<String> {
        let mut all = reads(self.cx);
        let drawn = self.cx.update(|window, _| window.drawn_texts());
        all.extend(drawn.into_iter().map(|(text, _)| text.to_string()));
        all
    }

    #[track_caller]
    pub fn is_seen(&mut self, text: &str) {
        let all = self.sees();
        assert!(
            all.iter().any(|own| own.contains(text)),
            "nobody sees {text}: {all:#?}"
        );
    }

    /// All in sight is told to assistive technology, and nothing it offers is dead.
    #[track_caller]
    pub fn is_told(&mut self, what: &str) {
        // What a hint says is of what the pointer rests on.
        self.cx
            .simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::default());
        settle(self.cx);
        let silent = silent(self.cx);
        assert!(silent.is_empty(), "{what}: nobody is told of {silent:#?}");
        let dead = dead(self.cx);
        assert!(dead.is_empty(), "{what}: these do nothing: {dead:#?}");
    }

    /// Drags what is called `name` by so much.
    pub fn drags(&mut self, name: &str, by: [f32; 2]) {
        let from = place(name, self.cx)
            .unwrap_or_else(|| panic!("there is no {name}"))
            .center();
        let to = from + point(px(by[0]), px(by[1]));
        let none = Modifiers::default();
        self.cx.simulate_mouse_move(from, None, none);
        self.cx.simulate_mouse_down(from, MouseButton::Left, none);
        settle(self.cx);
        for part in [0.5, 1.] {
            let on = from + point(px(by[0] * part), px(by[1] * part));
            self.cx
                .simulate_mouse_move(on, Some(MouseButton::Left), none);
            settle(self.cx);
        }
        self.cx.simulate_mouse_up(to, MouseButton::Left, none);
        settle(self.cx);
    }

    /// The app was asked `name` with these among what it was told, last.
    #[track_caller]
    pub fn asked(&mut self, name: &str) -> Value {
        let asked = self.staged.asked(name);
        asked
            .last()
            .cloned()
            .unwrap_or_else(|| panic!("{name} was never asked"))
    }
}

/// How wide the panel is.
pub fn wide(desk: &mut Desk) -> f32 {
    place("panel", desk.cx)
        .expect("the panel stands")
        .size
        .width
        .as_f32()
}

/// The panel stands beside every chat with its tabs, each of which shows its own.
#[gpui_kit::test]
fn its_tabs_each_show_their_own(cx: &mut TestAppContext) {
    let mut desk = open(json!([]), cx);
    assert!(desk.is_shown("panel"));
    desk.is_seen("Nothing runs here.");
    desk.is_told("the work");
    desk.click("tab/Changes");
    assert_eq!(desk.at(), (Tab::Changes, None));
    desk.is_seen("No file has changed.");
    desk.is_told("the changes");
    desk.click("tab/Results");
    desk.is_seen("Nothing made yet.");
    desk.is_told("the results");
    desk.click("tab/Details");
    desk.is_seen("Where it runs");
    desk.is_told("the details");
    // Each chat has its own.
    desk.goes_to("second");
    assert_eq!(desk.at(), (Tab::Work, None));
    desk.goes_to("first");
    assert_eq!(desk.at(), (Tab::Details, None));
    // Nothing of the window's own has one.
    desk.goes(Place::Settings);
    assert!(!desk.is_shown("panel"));
}

/// Its edge makes it wider and narrower for every chat, and pulled in far enough it closes.
#[gpui_kit::test]
fn its_edge_makes_it_wider_and_closes_it(cx: &mut TestAppContext) {
    let mut desk = open(json!([]), cx);
    let before = wide(&mut desk);
    desk.drags("grip/side panel", [-80., 0.]);
    assert_eq!(wide(&mut desk), before + 80.);
    desk.goes_to("second");
    assert_eq!(wide(&mut desk), before + 80.);
    desk.drags("grip/side panel", [before, 0.]);
    assert!(!desk.is_shown("panel") && !desk.is_shown("grip/side panel"));
    // Closed for that chat alone.
    desk.goes_to("first");
    assert!(desk.is_shown("panel"));
    desk.click("panel/close");
    assert!(!desk.is_shown("panel"));
}

/// Where there is no room beside the page it lies over it, only as one asks for it.
#[gpui_kit::test]
fn a_narrow_window_has_it_over_the_page(cx: &mut TestAppContext) {
    let mut desk = open(json!([]), cx);
    desk.is_wide(700.);
    assert!(!desk.is_shown("panel"));
    desk.cx
        .update(|window, cx| crate::frame::toggle_panel(window, cx));
    settle(desk.cx);
    let (panel, main) = (
        place("panel", desk.cx).unwrap(),
        place("main", desk.cx).unwrap(),
    );
    assert!(
        panel.left() < main.right(),
        "it lies over the page: {panel:?} {main:?}"
    );
    desk.is_told("over the page");
    desk.click("panel/close");
    assert!(!desk.is_shown("panel"));
}

/// Below the page, where one arranged it so, its edge makes it higher.
#[gpui_kit::test]
fn it_stands_below_the_page_where_one_wants_it(cx: &mut TestAppContext) {
    let mut desk = open(json!([]), cx);
    desk.arranges(|own| own.panel.at = crate::look::arranged::PanelAt::Bottom);
    let high = |desk: &mut Desk| place("panel", desk.cx).unwrap().size.height;
    let before = high(&mut desk);
    let (panel, main) = (
        place("panel", desk.cx).unwrap(),
        place("main", desk.cx).unwrap(),
    );
    assert!(panel.top() >= main.bottom() - px(1.), "{panel:?} {main:?}");
    desk.drags("grip/side panel", [0., -60.]);
    assert_eq!(high(&mut desk), before + px(60.));
}

/// Its tabs are those one wants there, in their order.
#[gpui_kit::test]
fn it_has_the_tabs_one_wants(cx: &mut TestAppContext) {
    let mut desk = open(json!([]), cx);
    desk.arranges(|own| own.tabs = vec![Tab::Results, Tab::Work]);
    assert!(desk.is_shown("tab/Results") && desk.is_shown("tab/Work"));
    assert!(!desk.is_shown("tab/Changes") && !desk.is_shown("tab/Details"));
}

/// Back, and Escape within it, lead to the tab from what opened inside.
#[gpui_kit::test]
fn what_opens_inside_leads_back(cx: &mut TestAppContext) {
    let mut desk = open(json!([]), cx);
    for (way, tile) in [("back", "tile/time"), ("escape", "tile/limits")] {
        desk.click(tile);
        assert!(desk.at().1.is_some(), "{tile} opens");
        desk.is_told(tile);
        match way {
            "back" => desk.click("panel/back"),
            _ => {
                // A press that ends elsewhere leaves the keyboard on it and does nothing.
                let on = place("panel/back", desk.cx)
                    .expect("the arrow back")
                    .center();
                let (none, away) = (Modifiers::default(), on + point(px(60.), px(200.)));
                desk.cx.simulate_mouse_down(on, MouseButton::Left, none);
                desk.cx
                    .simulate_mouse_move(away, Some(MouseButton::Left), none);
                desk.cx.simulate_mouse_up(away, MouseButton::Left, none);
                settle(desk.cx);
                assert!(
                    desk.at().1.is_some(),
                    "a press that ends elsewhere does nothing"
                );
                keys("escape", desk.cx);
            }
        }
        assert_eq!(desk.at(), (Tab::Work, None), "{way}");
    }
}

/// How often the panel was drawn since the last time.
fn drew() -> usize {
    crate::ui::drawn().remove("panel").unwrap_or(0)
}

/// The words a reply writes, many times a second, show nowhere in its work, which is drawn again for all
/// else the reply tells.
#[gpui_kit::test]
fn the_words_of_a_reply_draw_none_of_its_work(cx: &mut TestAppContext) {
    let mut desk = open(json!([]), cx);
    let run = desk.ask("first");
    let text = |text: &str| vec![json!({ "kind": "text", "text": text })];
    desk.is_seen("Thinking");
    let runs = |status: &str, revision: u64| {
        vec![
            json!({ "kind": "tool", "tool": { "id": "t", "revision": revision, "name": "Bash",
            "category": "tool", "status": status, "command": "npm test", "startMs": 10,
            "facts": [], "sources": [], "agents": [] } }),
        ]
    };
    desk.says(&run, runs("running", 1));
    desk.is_seen("npm test");
    desk.says(&run, runs("complete", 2));
    desk.says(&run, text("Tides"));
    desk.is_seen("Writing");
    drew();
    for says in ["Tides come", "Tides come and go"] {
        desk.staged.says(&run, text(says));
        desk.cx.run_until_parked();
    }
    assert_eq!(drew(), 0);
    // What else it tells shows at once.
    desk.staged
        .says(&run, vec![json!({ "kind": "error", "text": "It broke." })]);
    desk.cx.run_until_parked();
    assert!(drew() > 0);
}

/// Nor does the pointer draw it, which only what it passes over answers.
#[gpui_kit::test]
fn the_pointer_draws_what_it_passes_over_alone(cx: &mut TestAppContext) {
    let desk = open(json!([]), cx);
    let main = place("main", desk.cx).unwrap().center();
    desk.cx
        .simulate_mouse_move(main, None, Modifiers::default());
    settle(desk.cx);
    drew();
    let by = main + point(px(40.), px(20.));
    desk.cx.simulate_mouse_move(by, None, Modifiers::default());
    desk.cx.run_until_parked();
    assert_eq!(drew(), 0);
}
