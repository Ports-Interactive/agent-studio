//! What one does with the composer, over an app a test plays: writing in it and leaving what is
//! written, its lists, sending, steering and stopping, images and templates. Ported from 1.x's
//! browser tests.
mod acts;
mod asked;
mod drafts;
mod engine;
mod images;
mod lists;
mod sending;
mod starts;
mod talk;
mod templates;
mod unsaved;

use super::Composer;
use crate::{
    chat::ChatPage,
    format::{self, Millis},
    model::{ChatSettings, HasModel, How, Model, Place, Start, staged::Staged},
    testing::{click, focused, keys, place, settle, stage},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, IntoElement, ParentElement, SharedString, Styled,
    TestAppContext, VisualTestContext, Window, div, px,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

const HERE: &str = "00000000-0000-4000-8000-000000000101";
const ELSEWHERE: &str = "00000000-0000-4000-8000-000000000102";
const CODEX: &str = "00000000-0000-4000-8000-000000000121";
const CLAUDE: &str = "00000000-0000-4000-8000-000000000122";
const AWAY: &str = "00000000-0000-4000-8000-000000000123";
const ONE: &str = "00000000-0000-4000-8000-000000000301";
const TWO: &str = "00000000-0000-4000-8000-000000000302";

fn now() -> Millis {
    format::parse("2026-12-22T12:00:00.000Z").unwrap()
}

fn folder() -> Value {
    json!({ "computerId": HERE, "environmentId": HERE, "path": "C:\\Projects\\studio" })
}

fn codex() -> Value {
    json!({ "provider": "codex", "model": "", "reasoning": "", "instructions": "",
        "connectionId": CODEX })
}

fn claude() -> Value {
    json!({ "provider": "claude", "model": "", "reasoning": "", "instructions": "",
        "connectionId": CLAUDE })
}

fn message(id: &str, role: &str, text: &str, more: Value) -> Value {
    let mut message = json!({
        "id": id, "role": role, "status": "complete", "createdAt": "2026-12-22T09:00:00.000Z",
        "blocks": [{ "type": "markdown", "text": text }],
    });
    let more = more.as_object().cloned().unwrap_or_default();
    message.as_object_mut().unwrap().extend(more);
    message
}

/// A chat that was asked something and answered, or whose answer is as `reply` says.
fn chat(id: &str, title: &str, settings: Value, reply: Value) -> Value {
    let mut answer = json!({ "runId": format!("run-{id}"), "settings": settings });
    let reply = reply.as_object().cloned().unwrap_or_default();
    answer.as_object_mut().unwrap().extend(reply);
    json!({
        "id": id, "title": title, "titleStatus": "generated", "settings": settings,
        "location": folder(), "createdAt": "2026-12-22T09:00:00.000Z",
        "updatedAt": "2026-12-22T09:00:00.000Z",
        "messages": [
            message(&format!("{id}-u"), "user", "Begin", json!({})),
            message(&format!("{id}-a"), "assistant", "Begun", answer),
        ],
    })
}

/// A computer with an account of Codex and one of Claude, where new chats start in a folder.
fn workspace(chats: Vec<Value>) -> Value {
    let status = |id: &str| json!({ "id": id, "installed": true, "auth": "ready" });
    let account = |id: &str, name: &str, provider: &str| json!({ "id": id, "name": name, "provider": provider, "purpose": "personal" });
    let connection = |id: &str, account: &str| json!({ "id": id, "environmentId": HERE, "accountId": account, "profile": "existing" });
    let model = |id: &str, name: &str, more: Value| {
        let mut model = json!({ "id": id, "name": name, "reasoningLevels": ["low", "high"] });
        let more = more.as_object().cloned().unwrap_or_default();
        model.as_object_mut().unwrap().extend(more);
        model
    };
    json!({
        "version": 3,
        "installation": { "id": HERE, "computerId": HERE, "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": HERE, "name": "Desktop" }],
            "environments": [{ "id": HERE, "computerId": HERE, "name": "Windows",
                "platform": "windows" }],
            "accounts": [account("codex", "Work", "codex"), account("claude", "Home", "claude")],
            "connections": [connection(CODEX, "codex"), connection(CLAUDE, "claude")],
        },
        "preferences": { "lastProvider": "codex", "recentLocations": [folder()] },
        "conversations": chats,
        "accounts": { "statuses": { CODEX: status("codex"), CLAUDE: status("claude") } },
        "answers": {
            "list_models": {
                "codex": [
                    model("", "CLI default", json!({ "fastMode": true })),
                    model("astra", "GPT-6.3 Astra", json!({ "persistent": true })),
                ],
                "claude": [model("", "CLI default", json!({ "fastMode": true }))],
            },
            "read_context": {
                "provider": "codex",
                "commands": [
                    { "name": "fixture:review", "description": "Review with a skill",
                      "argumentHint": "[file]" },
                    { "name": "compact", "description": "Session-only", "argumentHint": "" },
                ],
                "entries": [{ "name": "test-skill", "path": "C:\\skills\\test-skill\\SKILL.md",
                    "kind": "skills", "scope": "User", "status": "reported", "detail": "" }],
            },
            "search_mentions": {
                "entries": [
                    { "kind": "file", "name": "src/my file.ts",
                      "path": "C:\\Projects\\studio/src/my file.ts",
                      "token": "@\"src/my file.ts\"" },
                    { "kind": "file", "name": "src/other.ts",
                      "path": "C:\\Projects\\studio/src/other.ts", "token": "@src/other.ts" },
                ],
                "truncated": false, "notice": "",
            },
            "generate_title": { "title": "A title", "provider": "codex", "model": "small" },
        },
    })
}

/// `workspace` with another computer, a laptop that is online, and the account it has of Codex.
fn with_laptop(chats: Vec<Value>) -> Value {
    let mut workspace = workspace(chats);
    let fleet = &mut workspace["fleet"];
    let mut add = |list: &str, item: Value| fleet[list].as_array_mut().unwrap().push(item);
    add("computers", json!({ "id": ELSEWHERE, "name": "Laptop" }));
    add(
        "environments",
        json!({ "id": ELSEWHERE, "computerId": ELSEWHERE, "name": "Windows",
        "platform": "windows" }),
    );
    add(
        "connections",
        json!({ "id": AWAY, "environmentId": ELSEWHERE, "accountId": "codex",
        "profile": "existing" }),
    );
    workspace["accounts"]["presence"] = json!([{ "environmentId": ELSEWHERE, "online": true,
        "queues": true, "connections": [{ "connectionId": AWAY, "id": "codex",
            "installed": true, "auth": "ready" }] }]);
    workspace
}

/// A chat the laptop runs, whose reply is as `reply` says.
fn on_laptop(id: &str, reply: Value) -> Value {
    let mut settings = codex();
    settings["connectionId"] = AWAY.into();
    let mut chat = chat(id, "Away", settings, reply);
    chat["location"] = json!({ "computerId": ELSEWHERE, "environmentId": ELSEWHERE,
        "path": "/home/me/studio" });
    chat
}

/// The window's composer, at the foot of a window.
struct Stand<'a> {
    app: Staged,
    composer: Entity<Composer>,
    cx: &'a mut VisualTestContext,
}

fn open(workspace: Value, to: Place, cx: &mut TestAppContext) -> Stand<'_> {
    open_with(workspace, to, |_| {}, cx)
}

/// Has `app` answer what a test of the composer asks of it: the replies that run in `workspace`,
/// the commands of whichever agent is asked for, and the drafts as they were last saved.
fn plays(app: &Staged, workspace: &Value) {
    let mut live = Vec::new();
    for chat in workspace["conversations"].as_array().unwrap() {
        let messages = chat["messages"].as_array().unwrap().iter();
        let running = messages.filter(|message| message["status"] == "running");
        live.extend(
            running.map(|reply| json!({ "runId": reply["runId"], "conversationId": chat["id"] })),
        );
    }
    app.answers("live_runs", move |_| Ok(json!(live)));
    let context = workspace["answers"]["read_context"].clone();
    app.answers("read_context", move |asked| {
        let mut context = context.clone();
        context["provider"] = asked["provider"].clone();
        Ok(context)
    });
    let disk = Arc::new(Mutex::new(workspace["answers"]["load_drafts"].clone()));
    let written = disk.clone();
    app.answers("load_drafts", move |_| Ok(disk.lock().unwrap().clone()));
    app.answers("save_drafts", move |asked| {
        *written.lock().unwrap() = asked["drafts"].clone();
        Ok(Value::Null)
    });
    app.answers("hold_queued", |asked| Ok(asked["ids"].clone()));
    app.answers("steer_run", |_| Ok(Value::Null));
}

/// As `open`, with an app that is told how to answer first.
fn open_with(
    workspace: Value,
    to: Place,
    answers: impl FnOnce(&Staged),
    cx: &mut TestAppContext,
) -> Stand<'_> {
    let app = cx.update(|cx| {
        let app = Model::stage(workspace.clone(), now(), cx);
        plays(&app, &workspace);
        answers(&app);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(to, cx));
        app
    });
    let made: Rc<RefCell<Option<Entity<Composer>>>> = Rc::default();
    let cx = draws(cx, move |window, cx| {
        let mut made = made.borrow_mut();
        let composer = made.get_or_insert_with(|| cx.new(|cx| Composer::new(window, cx)));
        let foot = div().flex().flex_col().justify_end().size_full();
        foot.p(px(20.)).child(composer.clone()).into_any_element()
    });
    let composer = shown(cx);
    Stand { app, composer, cx }
}

/// Draws what `draw` makes in a window, under what lies over it.
fn draws(
    cx: &mut TestAppContext,
    mut draw: impl FnMut(&mut Window, &mut App) -> AnyElement + 'static,
) -> &mut VisualTestContext {
    let (_, cx) = stage(cx, move |window, cx| {
        let over = cx.model().nav.read(cx).over();
        let over: Vec<_> = over.map(|(_, view)| view.clone()).collect();
        let whole = crate::kit::page(cx).put(draw(window, cx));
        over.into_iter()
            .fold(whole, |whole, over| whole.put(over))
            .into_any_element()
    });
    cx.update(|_, cx| {
        // Every tool there is, as a reader who wants them all has them.
        let tools = [
            "plus",
            "mode",
            "fast",
            "attach",
            "templates",
            "compare",
            "branch",
        ];
        crate::look::set("tools", json!(tools), cx);
    });
    settle(cx);
    cx
}

/// The composer the window shows.
fn shown(cx: &mut VisualTestContext) -> Entity<Composer> {
    let shown = cx.update(|_, cx| super::view::shown(cx).composer.clone());
    let (_, composer) = shown.expect("it was drawn");
    composer.upgrade().unwrap()
}

/// As `open`, on the chat's own page.
fn open_page(workspace: Value, to: Place, cx: &mut TestAppContext) -> Stand<'_> {
    let app = cx.update(|cx| {
        let app = Model::stage(workspace.clone(), now(), cx);
        plays(&app, &workspace);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(to, cx));
        app
    });
    let made: Rc<RefCell<Option<Entity<ChatPage>>>> = Rc::default();
    let cx = draws(cx, move |window, cx| {
        let mut made = made.borrow_mut();
        let page = made.get_or_insert_with(|| cx.new(|cx| ChatPage::new(window, cx)));
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(page.clone())
            .into_any_element()
    });
    let composer = shown(cx);
    Stand { app, composer, cx }
}

impl Stand<'_> {
    fn go(&mut self, to: Place) {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
        settle(self.cx);
    }

    fn chat(&mut self, id: &str) {
        self.go(Place::Chat(id.to_owned().into()));
    }

    /// A new chat, as the sidebar's plus begins one.
    fn new_chat(&mut self) {
        self.cx
            .update(|_, cx| super::new_chat(Start::default(), cx));
        settle(self.cx);
    }

    /// Writes `text` in place of what the field holds.
    fn fill(&mut self, text: &str) {
        self.composer.update_in(self.cx, |composer, window, cx| {
            let field = composer.field.clone();
            field.update(cx, |field, cx| {
                field.focus(window, cx);
                let whole = 0..field.value().len();
                field.set_selected_range(whole, cx);
                field.replace(text.to_owned(), window, cx);
            });
        });
        settle(self.cx);
    }

    /// Types it, letter by letter, where the caret is.
    fn types(&mut self, text: &str) {
        self.cx.simulate_input(text);
        settle(self.cx);
    }

    fn press(&mut self, stroke: &str) {
        keys(stroke, self.cx);
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    fn shows(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    fn text(&mut self) -> String {
        let field = self.composer.read_with(self.cx, |it, _| it.field.clone());
        field.read_with(self.cx, |field, _| field.value().to_string())
    }

    fn caret(&mut self) -> usize {
        let field = self.composer.read_with(self.cx, |it, _| it.field.clone());
        field.read_with(self.cx, |field, _| field.cursor())
    }

    /// What the button that sends is called, and whether it answers.
    fn button(&mut self) -> (&'static str, bool) {
        self.composer.read_with(self.cx, |composer, cx| {
            let (name, _, usable) = composer.sending(cx);
            (name, usable)
        })
    }

    /// The options of the open list, or none while none is open.
    fn options(&mut self) -> Option<Vec<String>> {
        self.composer.read_with(self.cx, |composer, cx| {
            let listed = composer.assist.read(cx).listed()?;
            let names = listed.options.iter().map(|option| option.name.to_string());
            Some(names.collect())
        })
    }

    /// What stands under the text.
    fn notice(&mut self) -> Option<String> {
        self.composer.read_with(self.cx, |composer, cx| {
            let said = composer.assist.read(cx).notice().map(|(said, _)| said);
            let said = said.or_else(|| composer.trouble.clone());
            said.map(|said| said.to_string())
        })
    }

    /// What the window tells atop itself.
    fn told(&mut self) -> Option<String> {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.read(cx);
            nav.notice().map(ToString::to_string)
        })
    }

    fn place(&mut self) -> Place {
        self.cx
            .update(|_, cx| cx.model().nav.read(cx).place().clone())
    }

    /// The messages the app was asked to send.
    fn sent(&self) -> Vec<Value> {
        let asked = self.app.asked("send_message").into_iter();
        asked.map(|asked| asked["ask"].clone()).collect()
    }

    fn last_text(&self) -> String {
        let last = self.sent().pop().unwrap_or_default();
        let text = &last["message"]["blocks"][0]["text"];
        text.as_str().unwrap_or_default().to_owned()
    }

    fn queued(&self) -> Vec<String> {
        let settings = self.app.settings();
        let queue = settings["queuedMessages"].as_array();
        let texts = queue.into_iter().flatten().map(|queued| &queued["text"]);
        texts
            .map(|text| text.as_str().unwrap().to_owned())
            .collect()
    }

    /// The open chat goes on with something else, as its user picks it above the composer.
    fn chooses(&mut self, change: impl FnOnce(&mut ChatSettings)) {
        self.cx.update(|_, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| {
                let mut settings = next.settings(cx);
                change(&mut settings);
                next.change(settings, None, cx);
            });
        });
        settle(self.cx);
    }

    /// Takes every message that waits in the open chat back into its composer.
    fn takes_back(&mut self) {
        self.composer.update_in(self.cx, |composer, window, cx| {
            let waiting = composer.standing.as_ref().unwrap().queue.clone();
            composer.take_back(waiting, true, window, cx);
        });
        settle(self.cx);
    }

    /// The new chats in the sidebar, by what it calls them.
    fn scratches(&mut self) -> Vec<String> {
        self.cx.update(|_, cx| {
            let scratches = cx.model().next.read(cx).scratches().iter();
            let filled = scratches.filter(|scratch| scratch.filled);
            filled.map(|scratch| scratch.title.to_string()).collect()
        })
    }

    /// What the drafts file holds once what is written was saved.
    fn saved(&mut self) -> Vec<String> {
        settle(self.cx);
        let last = self.app.asked("save_drafts").pop().unwrap_or_default();
        let drafts = last["drafts"]["drafts"].as_array();
        let texts = drafts.into_iter().flatten().map(|draft| &draft["text"]);
        let mut texts: Vec<String> = texts
            .map(|text| text.as_str().unwrap().to_owned())
            .collect();
        texts.sort();
        texts
    }

    /// The reply of the chat `id` that runs ends.
    fn ends(&mut self, id: &str, status: &str) {
        let run = self.cx.update(|_, cx| {
            let replies = cx.model().replies.read(cx);
            replies.running(id, cx).cloned()
        });
        self.app.ends(&run.expect("no reply runs there"), status);
        settle(self.cx);
    }
}

/// The id of the chat a new one became.
fn chat_of(place: Place) -> SharedString {
    match place {
        Place::Chat(id) => id,
        other => panic!("the window shows {other:?}"),
    }
}
