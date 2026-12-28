//! What the user does with the sidebar, in the whole window over an app a test plays.
mod app;
mod chats;
mod frame;
mod lists;
mod many;
mod motion;
mod moves;
mod places;
mod rests;
mod started;
mod waiting;

use super::state::{Lists, lists};
use crate::{
    format, look,
    model::{HasModel, Model, Place, staged::Staged},
    shell::Shell,
    testing::{self, place, settle},
    ui::Measures,
};
use gpui_kit::{
    AppContext as _, Hsla, IntoElement as _, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, px, size,
};
use serde_json::{Value, json};

/// When the tests take place.
const NOW: &str = "2026-12-22T15:00:00.000Z";
const STUDIO: &str = "C:\\Projects\\studio";
const TOOLS: &str = "C:\\Projects\\tools";

/// A chat of the folder studio whose last reply ended at `used` on 2026-12-22, unless `used` says
/// the day too, with `more` in place of what it has.
fn chat(id: &str, title: &str, used: &str, more: Value) -> Value {
    let at = match used.contains('T') {
        true => format!("{used}:00.000Z"),
        false => format!("2026-12-22T{used}:00.000Z"),
    };
    let mut chat = json!({
        "id": id, "title": title, "titleStatus": "generated", "createdAt": at, "updatedAt": at,
        "settings": { "provider": "claude", "model": "opus", "connectionId": "mine" },
        "location": at_folder(STUDIO),
        "messages": [
            { "id": format!("{id}-asked"), "role": "user", "status": "complete", "createdAt": at,
                "blocks": [{ "type": "markdown", "text": title }] },
            { "id": format!("{id}-said"), "role": "assistant", "status": "complete",
                "runId": format!("{id}-run"), "createdAt": at, "durationMs": 1000,
                "modelName": "Opus 5.6",
                "blocks": [{ "type": "markdown", "text": "Done." }] },
        ],
    });
    with(&mut chat, more);
    chat
}

/// A chat whose reply runs since `since`, with `more` of the reply.
fn running(id: &str, title: &str, since: &str, more: Value) -> Value {
    let mut chat = chat(id, title, since, json!({}));
    let reply = &mut chat["messages"][1];
    with(
        reply,
        json!({ "status": "running", "blocks": [], "durationMs": null }),
    );
    with(reply, more);
    chat
}

/// A chat of History that a usage limit let go of at 14:01, so that it waits for its user.
fn limited(id: &str, title: &str) -> Value {
    let mut chat = chat(id, title, "2026-12-21T12:00", json!({ "archived": true }));
    let text = "You've hit your session limit · resets 2pm (UTC)";
    let stopped = json!({ "status": "error", "error": text,
        "usageLimit": { "revision": 1, "text": text },
        "autoContinue": { "at": "2026-12-22T14:01:00.000Z", "held": true,
            "changedAt": "2026-12-21T12:30:00.000Z" } });
    with(&mut chat["messages"][1], stopped);
    chat
}

fn at_folder(path: &str) -> Value {
    json!({ "computerId": "pc", "environmentId": "win", "path": path })
}

fn with(value: &mut Value, more: Value) {
    let more = more.as_object().cloned().unwrap_or_default();
    value.as_object_mut().unwrap().extend(more);
}

/// A workspace of these chats on one computer, with `more` beside them.
fn workspace(chats: Vec<Value>, more: Value) -> Value {
    let mut workspace = json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "me", "name": "Personal", "provider": "claude",
                "purpose": "personal" }],
            "connections": [{ "id": "mine", "environmentId": "win", "accountId": "me",
                "profile": "existing" }],
        },
        "accounts": { "statuses": { "mine": { "id": "claude", "installed": true,
            "version": "2.1.400", "auth": "ready", "detail": "Signed in", "location": "Windows" } } },
        "conversations": chats,
    });
    with(&mut workspace, more);
    workspace
}

/// A workspace of three chats of one folder.
fn of_three() -> Value {
    let chats = vec![
        chat("first", "First chat", "14:00", json!({})),
        chat("second", "Second chat", "13:00", json!({})),
        chat("third", "Third chat", "12:00", json!({})),
    ];
    workspace(chats, json!({}))
}

/// The window over them, the first of them open.
fn three(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    open(of_three(), "first", cx)
}

/// The window over `workspace`, showing the chat `shown`, or a new one where it is empty.
fn open<'a>(
    workspace: Value,
    shown: &str,
    cx: &'a mut TestAppContext,
) -> (Staged, &'a mut VisualTestContext) {
    let (staged, cx) = open_unread(workspace, shown, cx);
    cx.simulate_accessibility_activation();
    settle(cx);
    (staged, cx)
}

/// As `open`, with no assistive technology that reads it.
fn open_unread<'a>(
    workspace: Value,
    shown: &str,
    cx: &'a mut TestAppContext,
) -> (Staged, &'a mut VisualTestContext) {
    format::set_locale("en-US");
    let now = format::parse(NOW).unwrap();
    // The app says which replies run on, whose events the window then follows.
    let mut workspace = workspace;
    let chats = workspace["conversations"].as_array().into_iter().flatten();
    let live: Vec<Value> = chats
        .flat_map(|chat| {
            let replies = chat["messages"].as_array().into_iter().flatten();
            let running = replies.filter(|reply| reply["status"] == "running");
            running.map(|reply| {
                json!({ "runId": reply["runId"], "conversationId": chat["id"], "job": false,
                    "ended": false, "seq": 0 })
            })
        })
        .collect();
    workspace["answers"]["live_runs"] = live.into();
    let staged = cx.update(|cx| {
        look::init(&Default::default(), None, cx);
        let staged = Model::stage(workspace, now, cx);
        // Beside what it is asked for by name, it takes what closes and stops things.
        for name in [
            "release_conversation",
            "cancel_title",
            "delete_conversation",
        ] {
            staged.answers(name, |_| Ok(Value::Null));
        }
        if !shown.is_empty() {
            go(Place::Chat(shown.to_owned().into()), cx);
        }
        staged
    });
    let mut shell = None;
    let (_, cx) = testing::stage(cx, move |window, cx| {
        let shell = shell.get_or_insert_with(|| cx.new(|cx| Shell::new(window, cx)));
        shell.clone().into_any_element()
    });
    cx.simulate_resize(size(px(1200.), px(1000.)));
    settle(cx);
    (staged, cx)
}

/// Has the app tell the window `what` of `event`.
fn tell(event: &str, what: Value, cx: &mut VisualTestContext) {
    cx.update(|_, cx| cx.model().client.clone().tell(event, &what, cx));
    cx.run_until_parked();
}

/// A saved workflow as the store lists it, or a run where `more` says so.
fn flow(id: &str, title: &str, more: Value) -> Value {
    let mut flow = json!({ "id": id, "kind": "definition", "revision": 1, "updatedAt": NOW,
        "title": title, "mode": "static" });
    with(&mut flow, more);
    flow
}

/// Has the app keep these workflows, and tell the window so.
fn keeps(flows: Vec<Value>, staged: &Staged, cx: &mut VisualTestContext) {
    keeps_then(1, flows, staged, cx);
}

/// As `keeps`, at the store's revision `revision`: a window reads only one it does not know.
fn keeps_then(revision: u64, flows: Vec<Value>, staged: &Staged, cx: &mut VisualTestContext) {
    let listed = json!({ "revision": revision, "now": 0, "docs": flows, "removed": [],
        "leases": {}, "store": "local" });
    staged.answers("workflow_store", move |_| Ok(listed.clone()));
    tell(
        "studio-workflows",
        json!({ "mode": "local", "revision": revision }),
        cx,
    );
    settle(cx);
}

fn go(place: Place, cx: &mut gpui_kit::App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(place, cx));
}

/// Where the window is.
fn place_of(cx: &mut VisualTestContext) -> Place {
    cx.update(|_, cx| cx.model().nav.read(cx).place().clone())
}

/// Presses Undo in what was told last.
fn undo(cx: &mut VisualTestContext) {
    testing::click("toast-way", cx);
}

/// The chat the window shows.
fn shown(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| cx.model().nav.read(cx).chat().map(ToString::to_string))
}

/// What the lists remember.
fn kept<R>(cx: &mut VisualTestContext, read: impl FnOnce(&Lists) -> R) -> R {
    cx.update(|_, cx| read(lists(cx).read(cx)))
}

/// The lines of the list from its top, by the names pictures know them by, and each chat that is back.
fn lines(cx: &mut VisualTestContext) -> Vec<String> {
    const LINES: [&str; 15] = [
        "snoozed",
        "pins",
        "all",
        "doing:",
        "card:",
        "section:",
        "folder:",
        "draft:",
        "chat:",
        "workflow:",
        "agent:",
        "started:",
        "worker:",
        "waiting:",
        "new-workflow",
    ];
    const PARTS: [&str; 9] = [
        "/archive", "/back", "/new", "/open", "/again", "/close", "/go-on", "/dismiss", "/project",
    ];
    place("", cx);
    let measures = cx.update(|_, cx| cx.global::<Measures>().0.clone());
    let mut lines: Vec<_> = measures
        .into_iter()
        .filter(|(name, _)| {
            name == "empty"
                || LINES.iter().any(|kind| name.starts_with(kind))
                    && !PARTS.iter().any(|part| name.ends_with(part))
        })
        .collect();
    lines.sort_by(|a, b| a.1.origin.y.partial_cmp(&b.1.origin.y).unwrap());
    lines
        .into_iter()
        .map(|(name, _)| name.to_string())
        .collect()
}

/// The lines of the kind `kind`, without its name.
fn of_kind(kind: &str, cx: &mut VisualTestContext) -> Vec<String> {
    let lines = lines(cx).into_iter();
    let own = lines.filter_map(|line| line.strip_prefix(kind).map(ToOwned::to_owned));
    own.collect()
}

/// What the row `name` lies on by itself, and how much its chat's mark is veiled.
fn stands_out(name: &str, cx: &mut VisualTestContext) -> (Option<Hsla>, f32) {
    let row = place(name, cx).unwrap();
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quads = window.rendered_scene().quads.iter();
        let quads: Vec<_> = quads
            .filter_map(|quad| {
                let color = quad.background.as_solid().filter(|color| color.a > 0.)?;
                let origin = quad.bounds.origin.map(|at| px(at.as_f32() / scale));
                let size = quad.bounds.size.map(|side| px(side.as_f32() / scale));
                Some((gpui_kit::Bounds { origin, size }, color))
            })
            .collect();
        let near = |one: Pixels, other: Pixels| (one - other).abs() < px(0.7);
        let is_row = |at: &gpui_kit::Bounds<Pixels>| {
            near(at.top(), row.top()) && near(at.bottom(), row.bottom())
        };
        let ground = quads
            .iter()
            .find(|(at, _)| is_row(at) && near(at.size.width, row.size.width));
        // The frame of its print, in the color of the account, and what lies over all of that.
        let marks = quads.iter().filter(|(at, _)| {
            near(at.size.width, px(17.))
                && near(at.center().y, row.center().y)
                && at.left() < row.left() + px(12.)
        });
        let marks: Vec<f32> = marks.map(|(_, color)| color.a).collect();
        assert!(marks.contains(&1.), "its mark is there: {marks:?}");
        let veil = marks.into_iter().find(|shows| *shows < 1.);
        (ground.map(|(_, color)| *color), veil.unwrap_or(0.))
    })
}

/// The ground a group lies on from its heading `name` down, however far that reaches by now: the
/// smallest quad that begins right there and is at least as wide.
fn ground_from(name: &str, cx: &mut VisualTestContext) -> Option<gpui_kit::Bounds<Pixels>> {
    let start = place(name, cx).unwrap();
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let near = |one: Pixels, other: Pixels| (one - other).abs() < px(0.7);
        let found = window.rendered_scene().quads.iter().filter_map(|quad| {
            quad.background.as_solid().filter(|color| color.a > 0.)?;
            let origin = quad.bounds.origin.map(|at| px(at.as_f32() / scale));
            let size = quad.bounds.size.map(|side| px(side.as_f32() / scale));
            let at = gpui_kit::Bounds { origin, size };
            let begins = near(at.top(), start.top())
                && at.left() <= start.left() + px(1.)
                && at.right() >= start.right() - px(1.);
            begins.then_some(at)
        });
        found.min_by(|a, b| a.size.height.partial_cmp(&b.size.height).unwrap())
    })
}

/// A quad that spans from the top of `names`' first line to beneath the bottom of its last, at least as
/// wide as they are: the box they stand in together, its color and how much of it is beneath the last.
fn box_over(names: &[&str], cx: &mut VisualTestContext) -> Option<(Hsla, Pixels)> {
    let first = place(names[0], cx).unwrap();
    let last = place(names[names.len() - 1], cx).unwrap();
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let near = |one: Pixels, other: Pixels| (one - other).abs() < px(0.7);
        let found = window.rendered_scene().quads.iter().filter_map(|quad| {
            let color = quad.background.as_solid().filter(|color| color.a > 0.)?;
            let origin = quad.bounds.origin.map(|at| px(at.as_f32() / scale));
            let size = quad.bounds.size.map(|side| px(side.as_f32() / scale));
            let at = gpui_kit::Bounds { origin, size };
            let spans = near(at.top(), first.top())
                && at.left() <= first.left() + px(1.)
                && at.right() >= first.right() - px(1.)
                && at.bottom() >= last.bottom() - px(0.7);
            spans.then_some((at, color))
        });
        let smallest = |a: &(gpui_kit::Bounds<Pixels>, Hsla),
                        b: &(gpui_kit::Bounds<Pixels>, Hsla)| {
            a.0.size.height.partial_cmp(&b.0.size.height).unwrap()
        };
        let (at, color) = found.min_by(smallest)?;
        Some((color, at.bottom() - last.bottom()))
    })
}

/// The chats that have a row of their own, in their order.
fn rows(cx: &mut VisualTestContext) -> Vec<String> {
    of_kind("chat:", cx)
}

/// What assistive technology reads of the element `name`, or nothing where there is none.
fn read(name: &str, cx: &mut VisualTestContext) -> Option<Value> {
    place("", cx);
    let tree = cx.update(|window, _| window.debug_a11y_tree_json())?;
    let tree: Value = serde_json::from_str(&tree).unwrap();
    let name = format!("Name({name:?})");
    let nodes = tree["nodes"].as_object()?;
    let found = nodes
        .values()
        .find(|node| node["element_id"] == name.as_str())?;
    Some(found["aria"].clone())
}

/// The name of an element, as it is read.
fn label(name: &str, cx: &mut VisualTestContext) -> String {
    let read = read(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    read["label"].as_str().unwrap_or_default().to_owned()
}

/// Whether the element is there.
fn has(name: &str, cx: &mut VisualTestContext) -> bool {
    place(name, cx).is_some()
}

/// Has the foot hold a button for each thing there is one of.
fn has_all(cx: &mut VisualTestContext) {
    let all = json!(["usage", "accounts", "settings", "power"]);
    cx.update(|_, cx| look::set("foot", all, cx));
    settle(cx);
}

/// Looks for `words` in History, as its reader writes them there.
fn seek(words: &str, cx: &mut VisualTestContext) {
    testing::click("list/history", cx);
    testing::click("find-in-history", cx);
    cx.simulate_input(words);
    settle(cx);
}

/// Goes to the entry `name` of the menu that is open by the keyboard, and presses it.
fn choose(name: &str, cx: &mut VisualTestContext) {
    let name = format!("menu/{name}");
    for _ in 0..30 {
        if testing::focused(cx).as_ref() == Some(&name) {
            return testing::keys("enter", cx);
        }
        testing::keys("down", cx);
    }
    panic!("the menu has no {name}");
}

/// Presses the right button on what `name` names.
fn ask_menu(name: &str, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let at = at.center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    settle(cx);
}

/// Presses Tab until `name` has the keyboard.
fn tab_to(name: &str, cx: &mut VisualTestContext) {
    for _ in 0..40 {
        if testing::focused(cx).as_deref() == Some(name) {
            return;
        }
        testing::keys("tab", cx);
    }
    panic!("Tab never comes to {name}");
}

/// Goes over what `name` names with the pointer.
fn point_at(name: &str, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    cx.simulate_mouse_move(at.center(), None, Modifiers::default());
    settle(cx);
}

/// Holds what `name` names and moves the pointer to `to`, in steps, without letting go.
fn drag(name: &str, to: Point<Pixels>, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let from = at.center();
    let button = MouseButton::Left;
    cx.simulate_mouse_move(from, None, Modifiers::default());
    cx.simulate_mouse_down(from, button, Modifiers::default());
    for step in 1..=12 {
        let part = step as f32 / 12.;
        let at = from + (to - from) * part;
        cx.simulate_mouse_move(at, button, Modifiers::default());
        cx.run_until_parked();
    }
    settle(cx);
}

fn let_go(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    settle(cx);
}
