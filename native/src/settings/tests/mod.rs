//! What the page does with the pointer and the keyboard, over an app a test plays: what
//! tests/appearance.spec.ts and the other specs that open Settings check of 1.x's.
mod accounts;
mod cards;
mod trees;

use super::{List, Played, page};
use crate::{
    format, frame,
    kit::el,
    model::{HasModel, Model, staged::Staged},
    testing::{choose, choose_all, click, keys, place, reads, settle, stage_page, told_now},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, IntoElement, Render, TestAppContext,
    VisualTestContext, Window,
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
            "pc_settings": { "lullMinutes": 3, "heavy": null, "freeGb": null,
                "suits": { "heavy": 8, "freeGb": 8 } },
            "worktree_folder": { "path": "C:\\Data\\worktrees" },
            "manage_worktrees": {
                "keepFree": 50, "days": 3, "agreed": false, "hasRead": true, "cleans": false,
                "projects": [],
            },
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

/// The page with the list beside it, as the window has the two.
struct Both(Entity<List>, AnyView);

impl Render for Both {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let list = el("div")
            .style("width:284px;height:100%")
            .put(self.0.clone());
        let page = el("div.view").put(self.1.clone());
        el("div")
            .style("display:flex;width:100%;height:100%")
            .child(list)
            .child(page)
    }
}

fn both(window: &mut Window, cx: &mut App) -> AnyView {
    let (list, page) = (cx.new(|cx| List::new(window, cx)), page(window, cx));
    cx.new(|_| Both(list, page)).into()
}

/// Opens the page `id` of Settings over `workspace`.
fn open<'a>(
    id: &'static str,
    workspace: Value,
    cx: &'a mut TestAppContext,
) -> (Behind, &'a mut VisualTestContext) {
    let behind = cx.update(|cx| {
        format::set_locale("en-US");
        let window = Played::stand_in(&workspace["answers"], cx);
        let app = Model::stage(workspace, 1_797_951_600_000, cx);
        frame::go_setting(id, cx);
        Behind { app, window }
    });
    (behind, stage_page(cx, both))
}

/// Goes to another page of it.
fn go(id: &'static str, cx: &mut VisualTestContext) {
    click(&format!("setting/{id}"), cx);
}

/// Whether the page or the window says `words`, as what went wrong or what was done.
fn says(words: &str, cx: &mut VisualTestContext) -> bool {
    is_there(&format!("alert: {words}"), cx) || told_now(cx).as_deref() == Some(words)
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

/// The workspace's settings as the window holds them.
fn settings(cx: &mut VisualTestContext) -> Value {
    cx.update(|_, cx| Value::Object(cx.model().workspace.read(cx).settings().raw().clone()))
}

/// Has the app refuse to save the workspace.
fn refuse_saves(app: &Staged) {
    app.answers("change_workspace", |_| Err("The disk is full.".into()));
}

/// A setting is found by its page's name and by the words for it, and that page shows.
#[gpui_kit::test]
fn a_setting_is_found_by_any_word_for_it(cx: &mut TestAppContext) {
    let (_, cx) = open("accounts", computer(), cx);
    let now = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.model().nav.read(cx).page(&crate::model::Place::Settings))
    };
    fill("find-setting", "chime", cx);
    assert!(is_there("setting/alerts", cx) && !is_there("setting/accounts", cx));
    assert_eq!(now(cx), "alerts");
    assert!(is_there("chime", cx));
    fill("find-setting", "nothing like it", cx);
    assert!(reads(cx).iter().any(|line| line.contains("Nothing found.")));
    assert_eq!(now(cx), "alerts", "what shows stays");
    // The app's own updates and those of the CLIs, each on its page.
    fill("find-setting", "", cx);
    go("computer", cx);
    for (sought, page) in [
        ("updates", "about"),
        ("cli updates", "computer"),
        ("app updates", "about"),
    ] {
        fill("find-setting", sought, cx);
        assert_eq!(now(cx), page, "{sought}");
    }
    fill("find-setting", "", cx);
    go("agents", cx);
    assert_eq!(now(cx), "agents");
    assert!(is_there("compact-claude", cx));
}
