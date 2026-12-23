//! Where a chat works and the runs a comparison sends, drawn by the areas themselves over a workspace
//! of their own.
use super::at;
use agent_studio_native::{
    comparisons, format,
    look::HasLook,
    model::{HasModel, Model, Place, Start, staged::Staged},
    ui::measured,
    worktrees,
};
use gpui_kit::{AnyElement, AnyView, App, IntoElement, ParentElement, Styled, Window, div, px};
use serde_json::{Value, json};

const STUDIO: &str = r"C:\Projects\studio";

/// The scenes this holds.
pub const SCENES: [&str; 7] = [
    "branches",
    "branch-commit",
    "worktree-mark",
    "switch-branch",
    "switch-working",
    "remove-worktree",
    "compare-runs",
];

fn workspace() -> Value {
    let place = json!({ "computerId": "pc", "environmentId": "win", "path": STUDIO });
    let chat = |id: &str, path: &str, status: &str| {
        json!({
            "id": id, "title": id,
            "location": { "computerId": "pc", "environmentId": "win", "path": path },
            "settings": { "provider": "claude", "model": "opus", "connectionId": "c1" },
            "messages": [{ "id": format!("{id}-1"), "role": "assistant", "status": status,
                "runId": format!("{id}-run") }],
        })
    };
    let apart = r"C:\Users\someone\AppData\Local\com.vinicius.agentstudio\worktrees\studio\fix-the-parser-1a2b3c\packages\parser";
    let mut apart = chat("apart", apart, "complete");
    apart["worktree"] = json!({ "id": "w1", "folder": STUDIO,
        "branch": "agent-studio/fix-the-parser-1a2b3c" });
    let ready = json!({ "installed": true, "auth": "ready" });
    let levels = json!(["low", "medium", "high", "xhigh"]);
    json!({
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
            ],
            "accounts": [
                { "id": "a1", "name": "Personal", "provider": "claude", "purpose": "personal" },
                { "id": "a2", "name": "Codex", "provider": "codex", "purpose": "personal" },
            ],
            "connections": [
                { "id": "c1", "environmentId": "win", "accountId": "a1", "profile": "existing" },
                { "id": "c2", "environmentId": "win", "accountId": "a2", "profile": "existing" },
            ],
        },
        "accountColors": [
            { "accountId": "a1", "color": "orange" }, { "accountId": "a2", "color": "teal" },
        ],
        "preferences": {
            "lastProvider": "claude",
            "modelByProvider": { "claude": "opus", "codex": "gpt-6.3-astra" },
            "reasoningByProvider": { "claude": { "opus": "high" },
                "codex": { "gpt-6.3-astra": "xhigh" } },
            "recentLocations": [place],
        },
        "conversations": [apart, chat("one", STUDIO, "running"), chat("two", STUDIO, "running")],
        "accounts": {
            "statuses": { "c1": ready, "c2": ready },
            "models": {
                "c1": [{ "id": "opus", "name": "Opus 5.6", "reasoningLevels": levels }],
                "c2": [{ "id": "gpt-6.3-astra", "name": "GPT-6.3-Astra",
                    "reasoningLevels": levels, "fastMode": true }],
            },
        },
    })
}

/// Has the computer answer about repositories as the page's side of `name` does.
fn answers(name: &str, staged: &Staged) {
    let long = "release/a-name-that-takes-more-than-the-room-there-is-beside-its-note";
    let on_a_branch = json!({
        "repository": true, "current": "main", "default": "main",
        "branches": [
            { "name": "feature/search", "remote": "origin" },
            { "name": "develop" },
            { "name": "fix-login", "worktree": r"C:\Projects\studio-login" },
            { "name": "main" },
            { "name": long, "remote": "origin" },
        ],
    });
    let on_none = json!({
        "repository": true, "commit": "a1b2c3d", "default": "main",
        "branches": [{ "name": "develop" }, { "name": "main" }],
    });
    let repository = match name {
        "branch-commit" => on_none,
        _ => on_a_branch,
    };
    staged.answers("release_conversation", |_| Ok(Value::Null));
    staged.answers("manage_repository", move |asked| {
        let request = &asked["request"];
        match request["op"].as_str().unwrap_or_default() {
            "branches" => Ok(repository.clone()),
            "switch" if request["changes"].is_string() => Err("Git: cannot lock the index".into()),
            "switch" => {
                Ok(json!({ "result": "changes", "files": 2, "additions": 14, "deletions": 3 }))
            }
            "inspect" => Ok(json!({ "files": 1, "commits": 2, "kept": true })),
            "remove" => Err("Something still uses it.".into()),
            _ => Err("Nothing asks for this here.".into()),
        }
    });
}

/// Sets the scene `name` up.
pub fn open(name: &str, now: format::Millis, cx: &mut App) {
    let mut workspace = workspace();
    if name != "switch-working" {
        // Nobody else replies in the folder.
        workspace["conversations"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
    }
    let staged = Model::stage(workspace, now, cx);
    answers(name, &staged);
    if name == "worktree-mark" {
        // A new chat whose worktree is never done stands behind the chat that has one.
        staged.holds("manage_repository");
    }
    let next = cx.model().next.clone();
    next.update(cx, |next, cx| next.start(Start::default(), cx));
    let starts_on = |branch: Option<&'static str>, cx: &mut App| {
        next.update(cx, |next, cx| {
            let id = next.scratch().unwrap().id.clone();
            let change = |scratch: &mut agent_studio_native::model::Scratch| {
                scratch.branch = branch.map(Into::into);
                scratch.worktree = Some(branch.is_none());
            };
            next.change_scratch(&id, change, cx);
        });
        worktrees::prepare("Fix the parser", cx).detach();
    };
    match name {
        "worktree-mark" => starts_on(None, cx),
        "switch-branch" | "switch-working" => starts_on(Some("develop"), cx),
        "remove-worktree" => worktrees::ask_to_remove(&"apart".into(), cx),
        "compare-runs" => {
            comparisons::toggle(cx);
            next.update(cx, |next, cx| {
                next.choose_agent(agent_studio_native::model::Provider::Codex, None, cx);
                let fast = agent_studio_native::model::ChatSettings {
                    fast_mode: Some(true),
                    ..next.settings(cx)
                };
                next.change(fast, None, cx);
            });
        }
        _ => {}
    }
}

pub fn draw(name: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let whole = div().size_full();
    match name {
        "branches" | "branch-commit" => {
            whole.child(at(24., 24.).children(worktrees::tool(window, cx)))
        }
        "worktree-mark" => {
            let said = worktrees::notice(window, cx);
            let said = said.map(|said| measured("start", said));
            let nav = cx.model().nav.clone();
            let new = nav.read(cx).place().clone();
            // The chat that has a worktree, for as long as its mark is drawn.
            let shows = |place: Place, cx: &mut App| nav.update(cx, |nav, cx| nav.go(place, cx));
            shows(Place::Chat("apart".into()), cx);
            let mark = worktrees::tool(window, cx);
            shows(new, cx);
            let git = worktrees::git_icon(32., look.text, cx);
            whole
                .child(at(24., 24.).children(mark))
                .child(at(80., 24.).child(measured("git", git)))
                .child(at(24., 64.).children(said))
        }
        "compare-runs" => {
            let chips = comparisons::chips(window, cx);
            whole.child(at(24., 24.).w(px(560.)).children(chips))
        }
        _ => {
            let over: Vec<AnyView> = {
                let over = cx.model().nav.read(cx).over();
                over.map(|(_, view)| view.clone()).collect()
            };
            whole.children(over)
        }
    }
    .into_any_element()
}
