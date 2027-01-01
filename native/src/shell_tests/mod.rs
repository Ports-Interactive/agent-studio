//! The whole window, as its user goes through it.
mod back;
mod bars;
mod buttons;
mod focus;
mod keyboard;
mod names;
mod opens;
mod real_chats;
mod seams;
mod standing;
mod swaps;
mod tabs;
mod whose;

use crate::{
    format, frame,
    identity::VERSION,
    look,
    model::{Model, Place, staged::Staged},
    settings::Played,
    shell::Shell,
    testing::{self, settle},
    web::{self, Browser, Live, Opening},
    workflows,
};
use gpui_kit::{
    App, AppContext as _, IntoElement as _, TestAppContext, VisualTestContext, Window, px, size,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, rc::Rc};

/// No page comes in a window nobody sees.
struct NoPages;

impl Browser for NoPages {
    fn open(&self, _: Opening, _: &mut Window, _: &mut App) -> anyhow::Result<Rc<dyn Live>> {
        anyhow::bail!("no pages in this check")
    }
}

const PICTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures");

/// A workspace the pictures of the window are of, by its name there.
pub fn workspace(name: &str) -> Value {
    let path = format!("{PICTURES}/workspaces/{name}.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_str(&text.replace("$version", VERSION)).unwrap()
}

/// A chat of the folder atlas called after its id, whose last reply ended at `used` on the day the
/// tests take place, with `more` in place of what it has.
pub fn chat(id: &str, used: &str, more: Value) -> Value {
    let at = format!("2026-12-22T{used}:00.000Z");
    let title = format!("{}{}", id[..1].to_uppercase(), &id[1..]);
    let mut chat = json!({
        "id": id, "title": title, "titleStatus": "generated", "createdAt": at, "updatedAt": at,
        "settings": { "provider": "claude", "model": "opus", "connectionId": "mine" },
        "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\atlas" },
        "messages": [
            { "id": format!("{id}-asked"), "role": "user", "status": "complete", "createdAt": at,
                "blocks": [{ "type": "markdown", "text": "Look at it." }] },
            { "id": format!("{id}-said"), "role": "assistant", "status": "complete",
                "runId": format!("{id}-run"), "createdAt": at, "durationMs": 1000,
                "modelName": "Opus 5.6",
                "blocks": [{ "type": "markdown", "text": "Done." }] },
        ],
    });
    let more = more.as_object().cloned().unwrap_or_default();
    chat.as_object_mut().unwrap().extend(more);
    chat
}

/// A workspace of these chats on one computer, with `more` beside them.
pub fn chats_of(chats: Vec<Value>, more: Value) -> Value {
    let mut workspace = json!({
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
            "version": "2.1.400", "auth": "ready", "location": "Windows" } } },
        "conversations": chats,
    });
    let more = more.as_object().cloned().unwrap_or_default();
    workspace.as_object_mut().unwrap().extend(more);
    workspace
}

/// The window a scene of the pictures shows, by its workspace and its place there.
fn scene<'a>(
    app: &str,
    place: Option<&str>,
    cx: &'a mut TestAppContext,
) -> (Staged, &'a mut VisualTestContext) {
    let flow = place.and_then(|place| place.strip_prefix("workflow:"));
    let at = match place.filter(|_| flow.is_none()) {
        None => Place::NewChat,
        Some("now") => Place::Now,
        Some(page) if page.starts_with("settings") => Place::Settings,
        Some(page) if page.starts_with("usage") => Place::Usage,
        Some(chat) => Place::Chat(chat.to_owned().into()),
    };
    let (staged, cx) = open(workspace(app), at, cx);
    // One of their pages, as `usage/costs`.
    if let Some((of, page)) = place.and_then(|place| place.split_once('/')) {
        cx.update(|_, cx| match of {
            "settings" => frame::go_setting(page.to_owned(), cx),
            _ => frame::go_usage(page.to_owned(), cx),
        });
        settle(cx);
    }
    if let Some(flow) = flow {
        cx.update(|_, cx| match flow {
            "new" => workflows::new_chat(cx),
            id => workflows::open(id, cx),
        });
        settle(cx);
    }
    (staged, cx)
}

/// The window over `workspace`, showing `place`, while assistive technology reads it.
pub fn open(
    workspace: Value,
    place: Place,
    cx: &mut TestAppContext,
) -> (Staged, &mut VisualTestContext) {
    format::set_locale("en-US");
    let staged = cx.update(|cx| {
        look::init(&BTreeMap::new(), None, cx);
        web::init_with(Rc::new(NoPages), cx);
        Played::stand_in(&workspace["answers"], cx);
        // The day the tests take place, unless the workspace is of another.
        let now = workspace["now"]
            .as_str()
            .unwrap_or("2026-12-22T15:00:00.000Z");
        let now = format::parse(now).unwrap();
        let staged = Model::stage(workspace, now, cx);
        for name in ["release_conversation", "cancel_title"] {
            staged.answers(name, |_| Ok(Value::Null));
        }
        // As the app opens on a place: nobody was anywhere before.
        use crate::model::HasModel;
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.turns(place, cx));
        staged
    });
    let mut shell = None;
    let (_, cx) = testing::stage(cx, move |window, cx| {
        let shell = shell.get_or_insert_with(|| cx.new(|cx| Shell::new(window, cx)));
        shell.clone().into_any_element()
    });
    cx.simulate_resize(size(px(1200.), px(900.)));
    cx.update(|window, _| window.activate_window());
    cx.simulate_accessibility_activation();
    settle(cx);
    (staged, cx)
}

pub fn go(place: Place, cx: &mut App) {
    use crate::model::HasModel;
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(place, cx));
}

/// The tree assistive technology was told last.
fn tree(cx: &mut VisualTestContext) -> Value {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    serde_json::from_str(&tree.expect("a tree")).unwrap()
}

/// The element with the keyboard as assistive technology is told of it: its role and its name, or
/// nothing where it hears of none.
pub fn on(cx: &mut VisualTestContext) -> Option<String> {
    let tree = tree(cx);
    let node = &tree["nodes"][tree["gpui_focus"].as_str()?];
    let aria = &node["aria"];
    let role = aria["role"].as_str().unwrap_or_default();
    let name = aria["label"].as_str().unwrap_or_default();
    Some(format!("{role} {name}"))
}
