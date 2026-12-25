//! What one does with a reply's work in the window's own chat: following it while it runs, opening what
//! its calls did and returned, and what stands under it. The rules themselves are tested beside them.
mod after;
mod live;
mod past;
mod shown;

use crate::{
    chat::ChatPage,
    format::{self, Millis},
    model::{HasModel, Model, Place, staged::Staged},
    testing::{self, click, place, settle, stage},
};
use gpui_kit::{
    AppContext as _, Entity, IntoElement, ParentElement, Pixels, Styled, TestAppContext,
    VisualTestContext, div, px, size,
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc, time::Duration};

const CHAT: &str = "chat";
const REPLY: &str = "reply";
const RUN: &str = "run";

fn now() -> Millis {
    format::parse("2026-12-22T12:00:00.000Z").unwrap()
}

/// `fields` with `more` over them.
fn with(mut fields: Value, more: Value) -> Value {
    let more = more.as_object().cloned().unwrap_or_default();
    fields.as_object_mut().unwrap().extend(more);
    fields
}

/// What a call reports of itself, which runs unless `more` says otherwise.
fn call(id: &str, more: Value) -> Value {
    let call = json!({ "id": id, "revision": 1, "category": "tool", "name": "Tool",
        "status": "running", "facts": [], "sources": [], "agents": [] });
    with(call, more)
}

fn command(id: &str, command: &str, more: Value) -> Value {
    let run = json!({ "name": "Run command", "operation": "command", "commandRun": true,
        "command": command, "shell": "bash" });
    call(id, with(run, more))
}

fn read(id: &str, path: &str, more: Value) -> Value {
    let read = json!({ "name": "Read", "operation": "read", "path": path });
    call(id, with(read, more))
}

fn done(revision: u64) -> Value {
    json!({ "revision": revision, "status": "complete" })
}

fn tool(call: Value) -> Value {
    json!({ "kind": "tool", "tool": call })
}

fn comment(id: &str, text: &str) -> Value {
    json!({ "kind": "progress", "id": id, "revision": 1, "text": text })
}

/// A block of a saved reply with a call.
fn block(call: Value) -> Value {
    json!({ "type": "activity", "text": call["name"], "tool": call })
}

fn answer(text: &str) -> Value {
    json!({ "type": "markdown", "text": text })
}

fn asked(id: &str) -> Value {
    json!({ "id": id, "role": "user", "status": "complete", "createdAt": "2026-12-22T11:55:00.000Z",
        "blocks": [answer("Do it")] })
}

fn reply(status: &str, blocks: Vec<Value>, more: Value) -> Value {
    let reply = json!({ "id": REPLY, "role": "assistant", "status": status, "runId": RUN,
        "createdAt": "2026-12-22T11:55:30.000Z", "blocks": blocks,
        "settings": { "provider": "claude", "model": "opus", "connectionId": "c1" } });
    with(reply, more)
}

/// The window's chat, over one that is `messages`.
struct Shown<'a> {
    app: Staged,
    cx: &'a mut VisualTestContext,
    /// What the reply reported, which the app records of it.
    reported: Vec<Value>,
    /// The files it showed.
    sent: Vec<Value>,
}

fn open(messages: Vec<Value>, cx: &mut TestAppContext) -> Shown<'_> {
    let live: Vec<Value> = messages
        .iter()
        .filter(|message| message["status"] == "running")
        .map(|message| {
            json!({ "runId": message["runId"], "conversationId": CHAT, "job": false,
                "ended": false, "seq": 0 })
        })
        .collect();
    let other = json!({ "id": "other", "title": "Other", "messages": [asked("else")],
        "settings": { "provider": "claude" }, "createdAt": "", "updatedAt": "" });
    let workspace = json!({
        "installation": { "id": "here", "computerId": "pc", "name": "PC", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "PC" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "a", "name": "Claude", "provider": "claude",
                "purpose": "personal" }],
            "connections": [{ "id": "c1", "environmentId": "here", "accountId": "a",
                "profile": "existing" }],
        },
        "conversations": [{ "id": CHAT, "title": "Chat", "messages": messages,
            "settings": { "provider": "claude", "connectionId": "c1" },
            "location": { "computerId": "pc", "environmentId": "here", "path": "C:\\studio" },
            "createdAt": "2026-12-22T11:55:00.000Z", "updatedAt": "2026-12-22T11:56:00.000Z" }, other],
        "answers": { "live_runs": live },
    });
    let app = cx.update(|cx| {
        format::set_locale("en-US");
        let app = Model::stage(workspace, now(), cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat(CHAT.into()), cx));
        app
    });
    let made: Rc<RefCell<Option<Entity<ChatPage>>>> = Rc::default();
    let (_, cx) = stage(cx, move |window, cx| {
        let page = made
            .borrow_mut()
            .get_or_insert_with(|| cx.new(|cx| ChatPage::new(window, cx)))
            .clone();
        let chat = div().flex().flex_col().size_full().child(page);
        crate::kit::page(cx).put(chat).into_any_element()
    });
    // What an agent does shows at once, unless a test says otherwise.
    cx.update(|_, cx| crate::look::set("do.pace", "live", cx));
    // All of the chat is on screen, whose column draws nothing else.
    cx.simulate_resize(size(px(900.), px(3000.)));
    settle(cx);
    Shown {
        app,
        cx,
        reported: Vec::new(),
        sent: Vec::new(),
    }
}

/// The name of a part of a reply's work.
fn part(name: &str) -> String {
    format!("{REPLY}/work//{name}")
}

impl Shown<'_> {
    /// The reply reports `events`.
    fn says(&mut self, events: Vec<Value>) {
        for event in &events {
            self.reports(event);
        }
        self.app.says(RUN, events);
        settle(self.cx);
    }

    /// Notes what an event leaves in the reply.
    fn reports(&mut self, event: &Value) {
        let new = match event["kind"].as_str().unwrap_or_default() {
            "tool" => block(event["tool"].clone()),
            "text" => answer(event["text"].as_str().unwrap_or_default()),
            "progress" => json!({ "type": "activity", "text": event["text"],
                "progress": { "id": event["id"], "revision": event["revision"] } }),
            "sentfiles" => return self.sent.push(event["sentFiles"].clone()),
            _ => return,
        };
        let same = |known: &&mut Value| {
            known["type"] == new["type"]
                && known["tool"]["id"] == new["tool"]["id"]
                && known["progress"]["id"] == new["progress"]["id"]
        };
        match self.reported.iter_mut().find(same) {
            Some(known) => *known = new,
            None => self.reported.push(new),
        }
    }

    fn ends(&mut self, status: &str) {
        let mut record = json!({ "blocks": self.reported });
        if !self.sent.is_empty() {
            record["sentFiles"] = json!(self.sent);
        }
        self.app.records(RUN, record);
        self.app.ends(RUN, status);
        settle(self.cx);
    }

    fn go(&mut self, chat: &str) {
        let place = Place::Chat(chat.to_owned().into());
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place, cx));
        });
        settle(self.cx);
    }

    /// The app tells of the work that goes on in the background.
    fn tells(&mut self, payload: Value) {
        self.hears("studio-background-work", payload);
    }

    /// The window hears `event` of its app.
    fn hears(&mut self, event: &str, payload: Value) {
        self.cx.update(|_, cx| {
            let client = cx.model().client.clone();
            client.tell(event, &payload, cx);
        });
        settle(self.cx);
    }

    /// So many seconds go by.
    fn waits(&mut self, seconds: i64) {
        self.cx.update(|_, cx| {
            let clock = cx.model().clock.clone();
            clock.update(cx, |clock, cx| clock.put(now() + seconds * 1000, cx));
        });
        settle(self.cx);
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    fn has(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    /// Everything of `role` in the window, by what assistive technology reads of it.
    fn all(&mut self, role: &str) -> Vec<String> {
        let role = format!("{role} ");
        let lines = testing::reads(self.cx);
        let of = lines.iter().filter_map(|line| line.strip_prefix(&role));
        of.map(str::to_owned).collect()
    }

    /// The entries of the last reply's work that show, from its beginning.
    fn entries(&mut self) -> Vec<String> {
        let places = testing::places(&part(""), self.cx);
        let mut own: Vec<(f32, String)> = places
            .into_iter()
            .filter_map(|(name, at)| {
                let name = name.strip_prefix(&part(""))?.to_owned();
                let kinds = ["call:", "progress:", "reasoning:", "shown:", "compaction:", "note:"];
                let is = kinds.iter().any(|kind| name.starts_with(kind))
                    || name.ends_with("/sum")
                    || name.contains("/step-")
                    || matches!(&*name, "history" | "collapse");
                (is && !name.starts_with("stretch:")).then(|| (at.top().as_f32(), name))
            })
            .collect();
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        own.into_iter().map(|(_, name)| name).collect()
    }

    /// So much time goes by in the window, as frames follow one another.
    fn passes(&mut self, seconds: u64) {
        self.cx.executor().advance_clock(Duration::from_secs(seconds));
        settle(self.cx);
    }

    fn reads(&mut self, text: &str) -> bool {
        self.lines().iter().any(|line| line.contains(text))
    }

    #[track_caller]
    fn is_read(&mut self, text: &str) {
        let lines = self.lines();
        let is = lines.iter().any(|line| line.contains(text));
        assert!(is, "nothing reads {text}: {lines:#?}");
    }

    /// Everything assistive technology reads, a line each.
    fn lines(&mut self) -> Vec<String> {
        testing::reads(self.cx)
    }
}
