//! What the page does with the pointer and the keyboard, over an app a test plays: what
//! tests/appearance.spec.ts and the other specs that open Settings check of 1.x's.
mod accounts;
mod appearance;
mod cards;

use super::{Played, page};
use crate::{
    format,
    model::{HasModel, Model, Place, staged::Staged},
    testing::{choose_all, click, focused, keys, place, reads, settle, stage, wheel},
    ui::Measures,
};
use gpui_kit::{
    AnyView, IntoElement, ParentElement, Styled, TestAppContext, VisualTestContext, div, px, size,
};
use serde_json::{Value, json};
use std::rc::Rc;

/// What stands behind the page a test opened.
struct Behind {
    /// The app, which keeps the workspace.
    app: Staged,
    /// The window's own settings.
    window: Rc<Played>,
}

/// A computer of the user's with nothing on it, and what the app and the window answer there.
fn computer() -> Value {
    json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [], "connections": [],
        },
        "preferences": { "lastProvider": "claude" },
        "conversations": [],
        "answers": {
            "desktop_notification_settings": { "enabled": true, "sound": true },
            "pc_settings": { "lullMinutes": 3 },
            "worktree_folder": { "path": "C:\\Data\\worktrees" },
            "cli_update_status": {
                "automatic": { "claude": true, "codex": true, "gemini": true }, "statuses": [],
            },
            "app_update_status": { "phase": "current", "checkedAt": 1_797_950_000_000_u64 },
            "installed_fonts": [
                { "family": "Consolas", "mono": true }, { "family": "Verdana", "mono": false },
            ],
        },
    })
}

/// Opens Settings over `workspace`, in a window high enough for all of it.
fn open(workspace: Value, cx: &mut TestAppContext) -> (Behind, &mut VisualTestContext) {
    let behind = cx.update(|cx| {
        format::set_locale("en-US");
        let window = Played::stand_in(&workspace["answers"], cx);
        let app = Model::stage(workspace, 1_797_951_600_000, cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
        Behind { app, window }
    });
    let mut shown: Option<AnyView> = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let shown = shown.get_or_insert_with(|| page(window, cx)).clone();
        // As the shell lays a page out, so that what does not fit scrolls.
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(shown)
            .into_any_element()
    });
    cx.simulate_resize(size(px(1200.), px(6000.)));
    settle(cx);
    (behind, cx)
}

/// Whether a card says `words`, as what went wrong or what was done.
fn says(words: &str, cx: &mut VisualTestContext) -> bool {
    place("", cx);
    cx.update(|_, cx| {
        let mut names = cx.global::<Measures>().0.keys();
        names.any(|name| {
            let said = name.strip_prefix("alert: ");
            said.or(name.strip_prefix("status: ")) == Some(words)
        })
    })
}

fn is_there(name: &str, cx: &mut VisualTestContext) -> bool {
    place(name, cx).is_some()
}

/// How many dialogs lie over the page.
fn over(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| cx.model().nav.read(cx).over().count())
}

/// Types `text` over all the field `name` holds.
fn fill(name: &str, text: &str, cx: &mut VisualTestContext) {
    click(name, cx);
    choose_all(cx);
    if text.is_empty() {
        keys("backspace", cx);
    } else {
        cx.simulate_input(text);
    }
    settle(cx);
}

/// Chooses the option `id` of the picker `name`.
fn choose(name: &str, id: &str, cx: &mut VisualTestContext) {
    click(name, cx);
    click(&format!("{name}/options/{id}"), cx);
}

/// The workspace's settings as the window holds them.
fn settings(cx: &mut VisualTestContext) -> Value {
    cx.update(|_, cx| Value::Object(cx.model().workspace.read(cx).settings().raw().clone()))
}

/// Has the app refuse to save the workspace.
fn refuse_saves(app: &Staged) {
    app.answers("change_workspace", |_| Err("The disk is full.".into()));
}
