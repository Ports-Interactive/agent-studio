//! What a user reads and does on Context, over the files a stand-in for the app keeps.
use crate::{
    format, frame,
    model::{HasModel, Letter, Model, Place, staged::Staged, user_message},
    testing::{
        choose, choose_all, click, dead, keys, place, places, reads, settle, silent, stage_page,
        told_now,
    },
    usage,
};
use futures::{FutureExt as _, channel::oneshot};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

const NOW: &str = "2026-12-22T15:00:00.000Z";
pub(super) const KEPT: &str = "C:/Users/me/.claude/projects/C--harbour/memory";
pub(super) const CALL: &str = "manage_context_files";

fn now() -> i64 {
    format::parse(NOW).unwrap()
}

/// The files the stand-in keeps, by their paths.
type Disk = Arc<Mutex<BTreeMap<String, String>>>;
/// What its agent proposes, and all there is as a look tells it.
type Proposed = Arc<Mutex<Value>>;
type Told = Arc<Mutex<Value>>;

pub(super) fn used(chats: usize, days: i64) -> Value {
    match chats {
        0 => json!({ "chats": 0, "times": 0, "weeks": [] }),
        _ => {
            json!({ "chats": chats, "times": chats, "last": now() / 1000 - days * 86_400, "weeks": [0, 1, chats] })
        }
    }
}

pub(super) fn item(path: &str, kind: &str, loads: &str, tokens: u64, more: Value) -> Value {
    let name = path.rsplit('/').next().unwrap();
    let name = if kind == "memory" {
        name.trim_end_matches(".md")
    } else {
        name
    };
    let mut own = json!({ "path": path, "kind": kind, "agent": "claude", "of": "yours", "name": name, "loads": loads,
        "tokens": tokens, "used": used(0, 0), "changed": now() / 1000 - 40 * 86_400, "version": "one" });
    own.as_object_mut()
        .unwrap()
        .extend(more.as_object().cloned().unwrap_or_default());
    own
}

fn skill(name: &str, listed: u64, more: Value) -> Value {
    let mut own = item(
        &format!("C:/Users/me/.claude/skills/{name}/SKILL.md"),
        "skill",
        "use",
        900,
        more,
    );
    (own["name"], own["listed"]) = (json!(name), json!(listed));
    own
}

pub(super) fn look() -> Value {
    let chat = json!({ "id": "one", "title": "Boats in the harbour" });
    let project = |name: &str, chats: usize, codex: Value, starts: [u64; 4]| {
        let of = |own: [u64; 4]| json!({ "agent": own[0], "skills": own[1], "instructions": own[2], "lists": own[3] });
        json!({ "name": name, "path": format!("C:/{name}"), "folders": [format!("C:/{name}")], "there": true, "git": true,
            "claude": used(chats, 0), "codex": used(usize::from(!codex.is_null()), 3),
            "claudeStart": of(starts), "codexStart": codex })
    };
    let starts = json!({ "agent": 20_000, "skills": 700, "instructions": 0, "lists": 0 });
    json!({
        "items": [
            item("C:/harbour/CLAUDE.md", "instructions", "start", 1_200, json!({ "project": 0, "used": used(12, 0) })),
            item("C:/Users/me/.claude/CLAUDE.md", "instructions", "start", 600, json!({ "used": used(15, 0) })),
            item(&format!("{KEPT}/MEMORY.md"), "list", "start", 300, json!({ "project": 0, "used": used(12, 0) })),
            item("C:/harbour/.claude/rules/boats.md", "rule", "touch", 2_000,
                json!({ "project": 0, "name": "boats", "paths": ["src/boats/**"], "used": used(5, 1) })),
            item(&format!("{KEPT}/wind.md"), "memory", "look", 800,
                json!({ "project": 0, "about": "When the wind turns", "used": used(4, 2), "writer": chat })),
            item(&format!("{KEPT}/tides.md"), "memory", "look", 3_000, json!({ "project": 0, "flags": ["never", "dead"] })),
            skill("draw", 40, json!({ "used": used(3, 9), "about": "Draws in code" })),
            skill("slides", 30, json!({ "of": "synced", "flags": ["unused"] })),
            json!({ "path": "skill:loop", "kind": "skill", "agent": "claude", "of": "agent", "name": "loop", "loads": "use",
                "tokens": 0, "listed": 20, "used": used(1, 1), "changed": 0, "version": "" }),
        ],
        "projects": [
            project("harbour", 12, Value::Null, [40_000, 90, 1_800, 300]),
            project("pier", 3, starts, [40_000, 90, 600, 0]),
        ],
        "gone": [{ "path": "C:/Users/me/.claude/projects/C--old/memory", "version": "g1", "of": "C:/old", "files": 3, "others": 1, "tokens": 900,
            "same": 1, "changed": now() / 1000 - 90 * 86_400 }],
        "since": now() / 1000 - 100 * 86_400, "at": now() / 1000,
        "undo": [{ "id": "u1", "at": now() / 1000 - 86_400, "says": "Forgot 2 memories" }],
        "proposals": [], "counted": true, "asks": ["claude", "codex"],
    })
}

/// So many memories of a project, for what the page does with a lot.
pub fn many_files(count: usize) -> Value {
    let mut own = look();
    let more = (0..count).map(|at| {
        let more = json!({ "project": 0, "used": used(at % 7, at as i64 % 40) });
        item(
            &format!("{KEPT}/note-{at}.md"),
            "memory",
            "look",
            100 + at as u64,
            more,
        )
    });
    own["items"].as_array_mut().unwrap().extend(more);
    own
}

fn workspace() -> Value {
    let account = |id: &str, name: &str, provider: &str| json!({ "id": id, "name": name, "provider": provider, "purpose": "personal" });
    let connection = |id: &str, account: &str| json!({ "id": id, "accountId": account, "environmentId": "win", "profile": "isolated" });
    let ready = |provider: &str| json!({ "id": provider, "installed": true, "auth": "ready" });
    let reply = json!({ "id": "r1", "role": "assistant", "status": "complete", "createdAt": NOW, "runId": "run",
        "blocks": [{ "type": "markdown", "text": "Done." }], "settings": { "provider": "claude", "connectionId": "a1" } });
    json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "lin", "computerId": "pc", "name": "Ubuntu", "platform": "wsl", "distribution": "Ubuntu", "discoveredOn": "win" },
            ],
            "accounts": [account("a", "Personal", "claude"), account("b", "Work", "claude"), account("x", "ChatGPT", "codex")],
            "connections": [connection("a1", "a"), connection("b1", "b"), connection("x1", "x")],
        },
        "accounts": {
            "statuses": { "a1": ready("claude"), "b1": ready("claude"), "x1": ready("codex") },
            "models": { "a1": [{ "id": "opus", "name": "Opus 5.6", "reasoningLevels": ["low", "max"] },
                { "id": "haiku", "name": "Haiku 5.5", "reasoningLevels": [] }] },
        },
        "preferences": { "lastProvider": "claude" },
        "conversations": [{ "id": "one", "title": "Boats in the harbour", "createdAt": NOW, "updatedAt": NOW,
            "messages": [{ "id": "m1", "role": "user", "createdAt": NOW, "blocks": [{ "type": "markdown", "text": "Hi" }] }, reply],
            "settings": { "provider": "claude", "model": "opus", "connectionId": "a1" } }],
    })
}

/// The page over the stand-in, which answers `look` of what there is.
pub(super) struct Desk<'a> {
    pub(super) staged: Staged,
    disk: Disk,
    proposed: Proposed,
    pub(super) look: Told,
    /// What its clock says.
    at: i64,
    pub(super) cx: &'a mut VisualTestContext,
}

fn version(text: &str) -> String {
    format!("v{}", text.len())
}

pub(super) fn open(look: Value, cx: &mut TestAppContext) -> Desk<'_> {
    open_on(workspace(), look, cx)
}

fn open_on(workspace: Value, look: Value, cx: &mut TestAppContext) -> Desk<'_> {
    opens(workspace, look, proposal(), cx)
}

/// The same where the agent `proposes` something else by then, which the page reads with all there is.
fn open_with(look: Value, proposes: impl FnOnce(&mut Value), cx: &mut TestAppContext) -> Desk<'_> {
    let mut own = proposal();
    proposes(&mut own);
    opens(workspace(), look, own, cx)
}

fn opens(workspace: Value, look: Value, proposed: Value, cx: &mut TestAppContext) -> Desk<'_> {
    let wind = "---\ndescription: When the wind turns\n---\n\nIt turns at noon, see [[tides]].\n\n**Why:** boats drift.";
    let disk: Disk = Arc::default();
    disk.lock().unwrap().extend([
        (format!("{KEPT}/wind.md"), wind.to_owned()),
        (format!("{KEPT}/tides.md"), "Two a day.".to_owned()),
    ]);
    let staged = cx.update(|cx| {
        format::set_locale("en-US");
        super::forget(cx);
        let staged = Model::stage(workspace, now(), cx);
        frame::go_usage("context", cx);
        staged
    });
    let files = disk.clone();
    let proposed: Proposed = Arc::new(Mutex::new(proposed));
    let own = proposed.clone();
    let told: Told = Arc::new(Mutex::new(look));
    let look = told.clone();
    staged.answers(CALL, move |asked| {
        if asked["environmentId"] == "lin" {
            return Err("Ubuntu does not run.".into());
        }
        let request = &asked["request"];
        let path = request["path"].as_str().unwrap_or_default();
        let done = json!({ "done": 1, "undo": "u9" });
        Ok(match request["op"].as_str().unwrap() {
            // Of those it can open it has the versions they are of.
            "look" => {
                let mut look = look.lock().unwrap().clone();
                let files = files.lock().unwrap();
                for item in look["items"].as_array_mut().unwrap() {
                    let text = files.get(item["path"].as_str().unwrap());
                    let known = text.filter(|_| item["version"] == "one");
                    if let Some(text) = known {
                        item["version"] = json!(version(text));
                    }
                }
                look
            }
            "open" => {
                let text = files.lock().unwrap().get(path).cloned();
                let lead = json!({ "path": format!("{KEPT}/tides.md"), "name": "tides" });
                let skill = path.ends_with("/draw/SKILL.md");
                json!({ "path": path, "text": text, "version": text.as_deref().map(version),
                    "others": skill.then_some(2), "holds": skill.then_some("held"),
                    "why": text.as_ref().filter(|text| text.contains("Why")).map(|_| "boats drift."),
                    "leads": if path.ends_with("wind.md") { json!([lead]) } else { json!([]) }, "dead": [],
                    "readers": [{ "id": "one", "title": "Boats in the harbour", "last": now() / 1000, "times": 2 }],
                    "story": [{ "at": now() / 1000 - 86_400, "added": 4, "removed": 1, "reply": "r1",
                        "chat": { "id": "one", "title": "Boats in the harbour" }, "asked": "Write it down" }] })
            }
            "write" => {
                let mut files = files.lock().unwrap();
                let own = files.get_mut(path).unwrap();
                if version(own) != request["was"].as_str().unwrap() {
                    return Err("This file was changed meanwhile.".into());
                }
                *own = request["text"].as_str().unwrap().to_owned();
                json!({ "done": 1, "undo": "u9", "version": version(own) })
            }
            "ask" => json!({ "id": "p1", "folder": "C:\\data\\context-proposals\\Context", "title": "Tidy up all my context",
                "message": "Look into all my context." }),
            "proposal" if own.lock().unwrap()["gone"] == true => {
                return Err("This proposal is not there any more.".into());
            }
            // Another one than the last asked for has another title, and nothing its reader could do.
            "proposal" if request["id"] == "p0" => {
                json!({ "id": "p0", "at": now() / 1000 - 9_000, "about": "the context of pier", "ready": true,
                    "changes": [{ "id": "z1", "title": "Tar the pier", "done": false, "files": [] }] })
            }
            "proposal" => own.lock().unwrap().clone(),
            "accept" => {
                let mut own = own.lock().unwrap();
                let chosen = request["changes"].as_array().unwrap();
                let changes = own["changes"].as_array_mut().unwrap().iter_mut();
                let changes = changes.filter(|own| own["done"] == false && chosen.contains(&own["id"]));
                let made: Vec<String> = changes
                    .map(|own| {
                        let undo = format!("u-{}", own["id"].as_str().unwrap());
                        (own["done"], own["undo"]) = (json!(true), json!(undo));
                        undo
                    })
                    .collect();
                // What takes one back is known by that one, and there is none for several.
                match made.as_slice() {
                    [one] => json!({ "done": 1, "undo": one }),
                    more => json!({ "done": more.len() }),
                }
            }
            "undo" => {
                // A change of a proposal that is taken back may be made again.
                let mut own = own.lock().unwrap();
                let changes = own["changes"].as_array_mut().unwrap().iter_mut();
                for own in changes.filter(|own| own["undo"] == request["id"]) {
                    (own["done"], own["undo"]) = (json!(false), Value::Null);
                }
                done
            }
            "dismiss" => {
                let own = own.lock().unwrap();
                let seen = request["changes"].as_array().cloned().unwrap_or_default();
                let changes = own["changes"].as_array().unwrap().iter();
                let mut left = changes.filter(|own| own["done"] == false);
                if request["unread"] != true && left.any(|own| !seen.contains(&own["id"])) {
                    return Err("There are other changes by now.".into());
                }
                let mut look = look.lock().unwrap();
                let all = look["proposals"].as_array_mut().unwrap();
                all.retain(|own| own["id"] != request["id"]);
                Value::Null
            }
            "begun" if own.lock().unwrap()["gone"] == true => {
                return Err("This proposal is not there any more.".into());
            }
            // From here on it is told of with the others.
            "begun" => {
                let mut look = look.lock().unwrap();
                let all = look["proposals"].as_array_mut().unwrap();
                if !all.iter().any(|own| own["id"] == request["id"]) {
                    all.push(json!({ "id": request["id"], "at": now() / 1000, "about": "all my context", "chat": request["chat"] }));
                }
                Value::Null
            }
            _ => done,
        })
    });
    let cx = stage_page(cx, usage::page);
    let mut desk = Desk {
        staged,
        disk,
        proposed,
        look: told,
        at: now(),
        cx,
    };
    desk.settles();
    desk
}

fn proposal() -> Value {
    let file = |path: &str, kind: &str, lines: &[&str]| {
        json!({ "path": path, "name": "memory/wind.md", "project": "harbour",
        "kind": kind, "added": 1, "removed": 1, "was": 800, "now": 300, "hunks": [{ "oldStart": 1, "oldLines": 1,
        "newStart": 1, "newLines": 1, "lines": lines }] })
    };
    json!({ "id": "p1", "at": now() / 1000, "about": "all my context", "ready": true, "summary": "Less at every start.", "less": 425,
        "changes": [
            { "id": "c1", "title": "Shorten the wind", "why": "It said it twice.", "done": false, "less": 410,
                "files": [file("C:/harbour/CLAUDE.md", "updated", &["-It turns at noon.", "+At noon."]),
                    file(&format!("{KEPT}/wind.md"), "updated", &["-Two.", "+One."])] },
            { "id": "c2", "title": "Turn slides off", "why": "Nobody used it.", "done": false, "less": 30, "files": [],
                "skills": [{ "name": "slides", "to": "off" }] },
            { "id": "c3", "title": "Join two notes", "why": "", "done": true, "undo": "u7", "files": [] },
        ] })
}

/// The answers to what the page asks from here on, each by the number of its question and in any order. What it asks
/// after those waits for ever.
struct Answers(Vec<Option<oneshot::Sender<Result<Value, String>>>>);

impl Answers {
    fn of(desk: &Desk, count: usize) -> Self {
        let (mut says, mut comes) = (Vec::new(), VecDeque::new());
        for _ in 0..count {
            let (tell, told) = oneshot::channel();
            says.push(Some(tell));
            comes.push_back(told);
        }
        let comes = Mutex::new(comes);
        desk.staged.answers_in_time(CALL, move |_| {
            let none = futures::future::pending().boxed();
            let next = comes.lock().unwrap().pop_front();
            next.map_or(none, |next| {
                next.map(|own| own.unwrap_or(Err("Nobody answers.".into())))
                    .boxed()
            })
        });
        Self(says)
    }

    #[track_caller]
    fn tells(&mut self, desk: &mut Desk, at: usize, answer: Result<Value, String>) {
        self.0[at].take().unwrap().send(answer).unwrap();
        desk.settles();
    }
}

impl Desk<'_> {
    pub(super) fn settles(&mut self) {
        settle(self.cx);
    }

    /// Has a look tell another version of the file at `path`.
    pub(super) fn has_version(&self, path: &str, version: &str) {
        let mut look = self.look.lock().unwrap();
        let mut items = look["items"].as_array_mut().unwrap().iter_mut();
        let item = items.find(|item| item["path"] == path).unwrap();
        item["version"] = json!(version);
    }

    /// Has an agent look into all of it, and shows what it proposes.
    fn asks_an_agent(&mut self) {
        self.click("context/tidy");
        self.click("context/ask");
        self.click("context/ask/start");
        self.agent_ends();
    }

    /// The agent that was asked last comes to the end of its reply.
    fn agent_ends(&mut self) {
        self.is_read("Looking into it");
        let asked = self.staged.asked("send_message");
        let run = asked.last().unwrap()["ask"]["runId"].as_str().unwrap();
        self.staged.ends(run, "complete");
        self.waits(4);
    }

    /// So many seconds go by.
    pub(super) fn waits(&mut self, seconds: i64) {
        for _ in 0..seconds {
            self.at += 1_000;
            let (at, clock) = (self.at, self.cx.update(|_, cx| cx.model().clock.clone()));
            clock.update(self.cx, |clock, cx| clock.put(at, cx));
            let second = std::time::Duration::from_secs(1);
            self.cx.executor().advance_clock(second);
            self.settles();
        }
    }

    /// Asks the chat `id` something, and answers the run of its reply.
    fn asks_chat(&mut self, id: &str, words: &str) -> String {
        let (id, words) = (id.to_owned(), words.to_owned());
        self.cx.update(|_, cx| {
            let replies = cx.model().replies.clone();
            let letter = Letter {
                message: Some(Value::Object(user_message(&words))),
                ..Letter::default()
            };
            replies.update(cx, |replies, cx| {
                replies.send(&id.into(), letter, cx).detach();
            });
        });
        self.settles();
        let asked = self.staged.asked("send_message");
        asked.last().unwrap()["ask"]["runId"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub(super) fn click(&mut self, name: &str) {
        click(name, self.cx);
        self.settles();
    }

    /// Presses what does `id` about the files it is for by now.
    #[track_caller]
    fn does(&mut self, id: &str) {
        let own = places(&format!("context/does/{id}/"), self.cx);
        let (name, _) = own.first().unwrap_or_else(|| panic!("nothing does {id}"));
        self.click(&name.clone());
    }

    /// The button that switches what is open in the way `id` says.
    fn switch(&mut self, id: &str) -> Option<String> {
        let own = places(&format!("context/{id}/"), self.cx);
        own.first().map(|(name, _)| name.clone())
    }

    /// Has `name` pressed, and answers what lets go of it.
    fn holds(&mut self, name: &str) -> impl FnOnce(&mut VisualTestContext) + use<> {
        let at = place(name, self.cx).unwrap().center();
        let (left, none) = (gpui_kit::MouseButton::Left, gpui_kit::Modifiers::none());
        self.cx.simulate_mouse_down(at, left, none);
        self.settles();
        move |cx| cx.simulate_mouse_up(at, left, none)
    }

    /// Opens the file at `path` and writes `text` in place of all of it, yet to be saved.
    fn writes(&mut self, path: &str, text: &str) {
        self.click(&format!("context/{path}"));
        self.click("context/edit");
        self.click("context/area");
        choose_all(self.cx);
        self.cx.simulate_input(text);
        self.settles();
    }

    /// How often this kind of question was asked.
    fn count(&self, op: &str) -> usize {
        let asked = self.staged.asked(CALL);
        asked
            .iter()
            .filter(|own| own["request"]["op"] == op)
            .count()
    }

    #[track_caller]
    pub(super) fn is_read(&mut self, text: &str) {
        let read = reads(self.cx);
        assert!(
            read.iter().any(|line| line.contains(text)),
            "nothing reads {text}: {read:#?}"
        );
    }

    #[track_caller]
    fn is_not_read(&mut self, text: &str) {
        let read = reads(self.cx);
        let found = read.iter().find(|line| line.contains(text));
        assert_eq!(found, None, "{text} is read");
    }

    pub(super) fn is_shown(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    /// Everything that shows is told to assistive technology, and every control takes its press.
    #[track_caller]
    pub(super) fn is_told(&mut self) {
        assert_eq!(silent(self.cx), Vec::<String>::new());
        assert_eq!(dead(self.cx), Vec::<String>::new());
    }

    /// What was asked of the app of this kind, the last of it.
    #[track_caller]
    fn asked(&self, op: &str) -> Value {
        let asked = self.staged.asked(CALL);
        let own = asked.iter().rev().find(|own| own["request"]["op"] == op);
        own.unwrap_or_else(|| panic!("{op} was not asked for"))["request"].clone()
    }

    /// The rows of the table, from its top.
    fn rows(&mut self) -> Vec<String> {
        let mut rows = places("context/row/", self.cx);
        rows.sort_by(|(_, one), (_, other)| one.top().partial_cmp(&other.top()).unwrap());
        let name = |row: String| {
            let parts: Vec<&str> = row.split('/').collect();
            let at = if row.ends_with("SKILL.md") {
                parts.len() - 2
            } else {
                parts.len() - 1
            };
            parts[at].to_owned()
        };
        rows.into_iter().map(|(row, _)| name(row)).collect()
    }
}

#[gpui_kit::test]
fn what_a_chat_starts_with_is_told_by_project(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.is_read("harbour, starts with 42K tokens, 12 chats");
    desk.is_read("pier, starts with 41K tokens, 3 chats");
    // What comes then, with certain files and when it is looked up, stands below the first of them.
    for text in [
        "At every start",
        "Every project",
        "With certain files",
        "boats, loaded by 5 chats, last Yesterday",
        "tides, Never read",
    ] {
        desk.is_read(text);
    }
    desk.is_told();
    desk.click("context/skills");
    desk.is_read("slides, Never used, 30 tokens");
    desk.is_told();
    // The most read first.
    choose("context/order", "Most read", desk.cx);
    let at = |desk: &mut Desk, name: &str| {
        place(&format!("context/{KEPT}/{name}.md"), desk.cx)
            .unwrap()
            .top()
    };
    assert!(at(&mut desk, "wind") < at(&mut desk, "tides"));
    desk.click("context/start/C:/pier");
    assert!(!desk.is_shown(&format!("context/{KEPT}/wind.md")));
    desk.is_read("Every project");
    // Codex has none of these, and was only asked there.
    desk.click("tab/Codex");
    assert!(!desk.is_shown("context/start/C:/harbour") && desk.is_shown("context/start/C:/pier"));
    desk.is_read("pier, starts with 21K tokens, 1 chat");
}

#[gpui_kit::test]
fn every_file_stands_in_a_table_that_sorts_and_finds(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Files");
    let by_size = [
        "tides.md",
        "boats.md",
        "CLAUDE.md",
        "wind.md",
        "CLAUDE.md",
        "MEMORY.md",
        "draw",
        "slides",
        "skill:loop",
    ];
    assert_eq!(desk.rows(), by_size);
    desk.is_read("wind, harbour, 800 tokens, When looked up, read by 4 chats, last 2 days, written by Boats in the harbour");
    desk.is_told();
    desk.click("context/by Name");
    assert_eq!(desk.rows()[..3], ["boats.md", "CLAUDE.md", "CLAUDE.md"]);
    desk.click("context/by Name");
    assert_eq!(desk.rows()[0], "wind.md");
    desk.click("context/by Used");
    assert_eq!(desk.rows()[0], "CLAUDE.md");
    desk.click("tab/Memories");
    assert_eq!(desk.rows(), ["wind.md", "tides.md"]);
    desk.click("tab/All");
    // By its name, what it is about, its project and who wrote it.
    desk.click("context/find");
    desk.cx.simulate_input("the harbour");
    desk.settles();
    assert_eq!(desk.rows(), ["wind.md"]);
    choose_all(desk.cx);
    desk.cx.simulate_input("nothing such");
    desk.settles();
    desk.is_read("Nothing found.");
}

#[gpui_kit::test]
fn the_map_goes_into_a_project_and_by_use_has_the_unused_together(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Map");
    let areas = |desk: &mut Desk| {
        let own = places("context/area/", desk.cx).into_iter();
        own.map(|(name, _)| name.trim_start_matches("context/area/").to_owned())
            .collect::<Vec<_>>()
    };
    let mut all = areas(&mut desk);
    all.sort();
    assert_eq!(all, ["all", "gone", "project C:/harbour", "skills"]);
    desk.is_told();
    desk.click("context/area/project C:/harbour");
    assert_eq!(areas(&mut desk).len(), 5);
    desk.click("tab/By use");
    assert!(areas(&mut desk).contains(&"never".into()));
    desk.click("context/area/never");
    desk.is_read("1 never used");
    assert!(desk.is_shown("context/side"));
    // One of those opens in its place, and leads back to them.
    desk.click(&format!("context/{KEPT}/tides.md"));
    desk.is_read("Two a day.");
    desk.click("context/back");
    desk.is_read("1 never used");
    desk.click("context/close");
    desk.click("context/map/all");
    assert!(areas(&mut desk).contains(&"project C:/harbour".into()));
    // What is gone is told in the list, whatever proposal showed there before.
    desk.asks_an_agent();
    desk.click("tab/Map");
    desk.click("tab/By size");
    desk.click("context/area/gone");
    assert!(desk.is_shown("context/finding/gone") && !desk.is_shown("context/prop/back"));
    desk.is_read("C:/old");
}

/// A kind of which nothing is left is no longer chosen, and what a folder says for the projects in it is not for
/// every project.
#[gpui_kit::test]
fn a_kind_goes_with_its_last_file(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("tab/Files");
    desk.click("tab/Rules");
    assert_eq!(desk.rows(), ["boats.md"]);
    {
        let mut look = desk.look.lock().unwrap();
        let items = look["items"].as_array_mut().unwrap();
        items.retain(|own| own["kind"] != "rule");
        items.push(item(
            "C:/CLAUDE.md",
            "instructions",
            "start",
            500,
            json!({ "within": "C:/work", "used": used(15, 0) }),
        ));
    }
    desk.waits(46);
    assert_eq!(desk.rows().len(), 9);
    desk.is_read("CLAUDE.md, Projects in work, 500 tokens");
    desk.click("tab/Map");
    desk.is_read("Projects in work, 500, 1 file");
}

#[gpui_kit::test]
fn a_file_opens_with_what_it_says_and_how_it_came_to_be(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click(&format!("context/{KEPT}/wind.md"));
    for text in [
        "harbour",
        "When looked up",
        "800 tokens",
        "When the wind turns",
        "It turns at noon",
        "Read by 4 chats",
        "Changed by",
        "Write it down",
        "Leads to",
    ] {
        desk.is_read(text);
    }
    desk.is_told();
    // What it says of itself and where it lies in full are chosen as its text is.
    let own = format!("{KEPT}/wind.md");
    for (part, text) in [
        ("about", "When the wind turns".to_owned()),
        ("path", own.replace('/', "\\")),
    ] {
        let copied = crate::testing::chosen(&format!("context/{part}/{own}"), desk.cx);
        assert_eq!(copied, Some(text));
    }
    // What it says tells why already.
    assert_eq!(
        reads(desk.cx)
            .iter()
            .filter(|line| line.contains("boats drift"))
            .count(),
        1
    );
    desk.click("context/readers");
    assert!(desk.is_shown("context/reader/one"));
    desk.click(&format!("context/lead/{KEPT}/tides.md"));
    desk.is_read("Two a day.");
    desk.is_read("Never read, Links to nothing");
    keys("escape", desk.cx);
    desk.settles();
    desk.is_read("It turns at noon");
    keys("escape", desk.cx);
    desk.settles();
    assert!(!desk.is_shown("context/side"));
    // The chat that changed it opens at the reply that did.
    desk.click(&format!("context/{KEPT}/wind.md"));
    desk.click("context/chat/one/r1");
    let at = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(at, Place::Chat("one".into()));
    let place = desk.cx.update(|_, cx| crate::chat::shows_from("one", cx));
    assert_eq!(place.as_deref(), Some("r1"));
}

#[gpui_kit::test]
fn a_file_is_changed_and_never_over_what_another_wrote(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let own = format!("{KEPT}/wind.md");
    let types = |desk: &mut Desk, text: &str| {
        desk.click("context/area");
        choose_all(desk.cx);
        desk.cx.simulate_input(text);
        desk.settles();
    };
    desk.click(&format!("context/{own}"));
    desk.click("context/edit");
    desk.is_told();
    types(&mut desk, "All day.");
    // Another chat wrote it meanwhile, over which only a second press goes.
    desk.disk
        .lock()
        .unwrap()
        .insert(own.clone(), "Theirs.".into());
    desk.click("context/save");
    desk.is_read("This file was changed meanwhile. Save puts yours in its place.");
    assert_eq!(desk.disk.lock().unwrap()[&own], "Theirs.");
    desk.click("context/save");
    assert_eq!(desk.disk.lock().unwrap()[&own], "All day.");
    assert_eq!(told_now(desk.cx).as_deref(), Some("Saved."));
    desk.is_read("All day.");
    desk.click("context/edit");
    types(&mut desk, "No.");
    // Escape leaves what is typed alone.
    keys("escape", desk.cx);
    desk.settles();
    assert!(desk.is_shown("context/area"));
    desk.click("context/cancel");
    assert_eq!(desk.disk.lock().unwrap()[&own], "All day.");
}

/// What is typed while it is saved goes over what was saved, and never over what another wrote there since.
#[gpui_kit::test]
fn what_is_typed_while_it_is_saved_goes_over_what_was_saved(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let own = format!("{KEPT}/wind.md");
    desk.click(&format!("context/{own}"));
    desk.click("context/edit");
    desk.click("context/area");
    choose_all(desk.cx);
    desk.cx.simulate_input("All day.");
    desk.settles();
    desk.staged.holds(CALL);
    desk.click("context/save");
    desk.click("context/area");
    desk.cx.simulate_input(" More.");
    let mine = json!({ "done": 1, "undo": "u9", "version": "mine" });
    desk.staged.release(CALL, Ok(mine));
    desk.settles();
    // All of it is asked for again once it is saved, and the file, which says another's words by then.
    desk.staged.release(CALL, Ok(look()));
    let theirs = json!({ "path": own, "text": "Theirs.", "version": "theirs" });
    desk.staged.release(CALL, Ok(theirs));
    desk.settles();
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.click("context/save");
    let asked = desk.asked("write");
    assert_eq!(asked["was"], "mine");
    assert!(asked["text"].as_str().unwrap().contains("More."));
}

/// Whoever types on while a text is saved and takes that back has nothing left to save.
#[gpui_kit::test]
fn what_was_saved_is_what_a_text_goes_on_from(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let own = format!("{KEPT}/wind.md");
    desk.writes(&own, "All day.");
    desk.staged.holds(CALL);
    desk.click("context/save");
    desk.click("context/area");
    desk.cx.simulate_input(" More.");
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.click("context/close");
    desk.is_read("Not saved");
    desk.click(&format!("context/draft/{own}"));
    desk.click("context/area");
    choose_all(desk.cx);
    desk.cx.simulate_input("All day.");
    desk.settles();
    desk.click("context/close");
    desk.is_not_read("Not saved");
    assert_eq!(desk.disk.lock().unwrap()[&own], "All day.");
}

/// A text that stands open is read again once a look tells of another version of it, and an editor nobody wrote in is
/// not kept for one that has long been another.
#[gpui_kit::test]
fn what_another_wrote_shows_where_it_stands_open(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let own = format!("{KEPT}/wind.md");
    let writes = |desk: &Desk, text: &str| {
        desk.disk.lock().unwrap().insert(own.clone(), text.into());
        desk.has_version(&own, &version(text));
    };
    desk.click(&format!("context/{own}"));
    desk.is_read("It turns at noon");
    writes(&desk, "It turns at one.");
    desk.waits(46);
    desk.is_read("It turns at one.");
    // It is asked for no more than that once it is known.
    let asked = desk.count("open");
    desk.waits(50);
    assert_eq!(desk.count("open"), asked);
    desk.click("context/edit");
    assert!(desk.is_shown("context/area"));
    desk.click("context/close");
    writes(&desk, "It turns at two.");
    desk.click(&format!("context/{own}"));
    assert!(!desk.is_shown("context/area"));
    desk.is_read("It turns at two.");
}

/// A text stays as long as it is open, or on the way back to it.
#[gpui_kit::test]
fn what_is_closed_is_let_go_of(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let held = |desk: &mut Desk| desk.cx.update(|_, cx| super::files(cx).read(cx).held());
    desk.click(&format!("context/{KEPT}/wind.md"));
    desk.click(&format!("context/lead/{KEPT}/tides.md"));
    assert_eq!(held(&mut desk), 2);
    desk.click("context/back");
    assert_eq!(held(&mut desk), 1);
    desk.click("context/C:/harbour/.claude/rules/boats.md");
    assert_eq!(held(&mut desk), 1);
    desk.click("context/close");
    assert_eq!(held(&mut desk), 0);
}

#[gpui_kit::test]
fn a_file_is_switched_moved_and_deleted(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click(&format!("context/{KEPT}/wind.md"));
    // A memory has no switch.
    assert_eq!(desk.switch("turn-off"), None);
    choose("context/move", "pier", desk.cx);
    desk.settles();
    assert_eq!(desk.asked("move")["to"], "C:/pier");
    assert_eq!(told_now(desk.cx).as_deref(), Some("Moved to pier."));
    desk.click(&format!("context/{KEPT}/wind.md"));
    desk.click("context/delete");
    desk.is_read("Forget this memory?");
    let path = format!("{KEPT}/wind.md").replace('/', "\\");
    desk.is_read(&format!("{path} goes. It can be taken back for a month."));
    desk.click("sure/yes");
    let asked = desk.asked("delete");
    assert_eq!(asked["files"][0]["path"], format!("{KEPT}/wind.md"));
    assert_eq!(
        asked["files"][0]["was"],
        version(&desk.disk.lock().unwrap()[&format!("{KEPT}/wind.md")])
    );
    assert!(!desk.is_shown("context/side"));
    desk.click("toast-way");
    assert_eq!(desk.asked("undo")["id"], "u9");

    desk.click("context/skills");
    desk.click("context/C:/Users/me/.claude/skills/slides/SKILL.md");
    // One that comes from claude.ai is switched, and neither changed nor deleted. A skill is what it is
    // called, whatever its file says by then.
    assert!(!desk.is_shown("context/edit") && !desk.is_shown("context/delete"));
    let name = desk.switch("name").unwrap();
    desk.click(&name);
    assert_eq!(
        desk.asked("switch"),
        json!({ "op": "switch", "to": "name",
        "files": [{ "path": "C:/Users/me/.claude/skills/slides/SKILL.md", "name": "slides" }] })
    );
    let off = desk.switch("turn-off").unwrap();
    desk.click(&off);
    assert_eq!(desk.asked("switch")["to"], "off");
    // A rule is switched off, and never listed by its name.
    desk.click("context/C:/harbour/.claude/rules/boats.md");
    assert!(desk.switch("turn-off").is_some() && desk.switch("name").is_none());
    desk.is_read("src/boats/**");
    // A skill goes with all its folder held as it was opened.
    desk.click("context/C:/Users/me/.claude/skills/draw/SKILL.md");
    desk.is_read("40 at every start, 900 when used");
    desk.click("context/delete");
    desk.is_read("goes, with 2 other files. It can be taken back for a month.");
    desk.click("sure/yes");
    assert_eq!(desk.asked("delete")["files"][0]["holds"], "held");
}

/// A skill is switched as it was called where the press began: called otherwise meanwhile, it is another's button.
#[gpui_kit::test]
fn a_press_is_for_a_skill_as_it_was_called(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("context/skills");
    desk.click("context/C:/Users/me/.claude/skills/draw/SKILL.md");
    let off = desk.switch("turn-off").unwrap();
    let lets_go = desk.holds(&off);
    desk.look.lock().unwrap()["items"][6]["name"] = json!("sketch");
    desk.waits(46);
    desk.is_read("Heading sketch");
    lets_go(desk.cx);
    desk.settles();
    assert_eq!(desk.count("switch"), 0);
    let off = desk.switch("turn-off").unwrap();
    let lets_go = desk.holds(&off);
    lets_go(desk.cx);
    desk.settles();
    assert_eq!(desk.asked("switch")["files"][0]["name"], "sketch");
}

/// One that is off costs nothing before it is on again, and is told so.
#[gpui_kit::test]
fn a_skill_that_is_off_takes_nothing_of_a_start(cx: &mut TestAppContext) {
    let mut all = look();
    all["items"][6]["off"] = json!("off");
    (all["items"][7]["off"], all["items"][7]["named"]) = (json!("name"), json!(4));
    all["items"][8]["off"] = json!("off");
    let mut desk = open(all, cx);
    desk.click("tab/Files");
    desk.click("context/row/C:/Users/me/.claude/skills/draw/SKILL.md");
    desk.is_read("40 at every start when on, 900 when used");
    // To turn it on is another button than to turn it off: a press on one never means the other.
    assert!(desk.switch("turn-on").is_some() && desk.switch("turn-off").is_none());
    desk.click("context/row/skill:loop");
    desk.is_read("20 tokens at every start when on");
    desk.click("context/row/C:/Users/me/.claude/skills/slides/SKILL.md");
    desk.is_read("4 at every start, 900 when used");
    desk.is_read("slides, Every project, 4 tokens");
}

#[gpui_kit::test]
fn what_is_the_matter_is_dealt_with_at_once(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.is_read("To tidy up, 4");
    desk.click("context/tidy");
    for text in [
        "Skills never used, 1",
        "Never read, 1",
        "Links to nothing, 1",
        "Memories of projects that are gone, 3",
        "Forgot 2 memories",
    ] {
        desk.is_read(text);
    }
    desk.is_told();
    desk.does("unused/TurnOff");
    assert_eq!(
        desk.asked("switch"),
        json!({ "op": "switch", "to": "off",
            "files": [{ "path": "C:/Users/me/.claude/skills/slides/SKILL.md", "name": "slides" }] })
    );
    assert_eq!(
        told_now(desk.cx).as_deref(),
        Some("Off from the next chat on, 30 less at every start.")
    );
    desk.does("dead/Mend");
    assert_eq!(
        desk.asked("mend")["files"],
        json!([{ "path": format!("{KEPT}/tides.md"), "was": version("Two a day.") }])
    );
    // What is deleted is asked about first, and is all that its reader saw there and no more.
    desk.does("gone/all");
    desk.is_read("Forget 3 memories?");
    desk.is_read("900 tokens go, with 1 other file. They can be taken back for a month.");
    desk.click("sure/yes");
    assert_eq!(
        desk.asked("drop")["folders"],
        json!([{ "path": "C:/Users/me/.claude/projects/C--old/memory", "was": "g1" }])
    );
    assert_eq!(
        told_now(desk.cx).as_deref(),
        Some("The memories of 1 project are forgotten.")
    );
    desk.click("context/tidy/gone");
    desk.is_read("C:/old");
    desk.click("context/tidy/never");
    desk.is_read("tides, harbour, Never read");
    desk.click("context/does/undo/u1");
    assert_eq!(desk.asked("undo")["id"], "u1");
}

/// What a button would do is what stands beside it: for other files it is another button.
#[gpui_kit::test]
fn a_press_is_for_the_files_its_reader_saw(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("context/tidy");
    let button = |desk: &mut Desk| places("context/does/unused/TurnOff/", desk.cx)[0].0.clone();
    let first = button(&mut desk);
    // Two of three are not reached: what all of them would have saved is not told.
    let more = |name: &str| skill(name, 50, json!({ "flags": ["unused"] }));
    let all = [more("one"), more("two")];
    desk.look.lock().unwrap()["items"]
        .as_array_mut()
        .unwrap()
        .extend(all);
    desk.waits(46);
    desk.is_read("Skills never used, 3");
    assert_ne!(button(&mut desk), first);
    assert!(!desk.is_shown(&first));
    desk.does("unused/TurnOff");
    assert_eq!(
        desk.asked("switch")["files"].as_array().map(Vec::len),
        Some(3)
    );
    assert_eq!(
        told_now(desk.cx).as_deref(),
        Some("Off from the next chat on.")
    );
}

#[gpui_kit::test]
fn an_agent_looks_into_it_and_nothing_changes_before_a_yes(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("context/tidy");
    // The files of a finding alone.
    desk.does("never/Ask");
    desk.is_read("Never read, 1 file");
    desk.is_told();
    desk.click("context/ask/all");
    choose("context/ask/what", "harbour", desk.cx);
    choose("context/ask/account", "Work", desk.cx);
    choose("context/ask/model", "Opus 5.6", desk.cx);
    choose("context/ask/level", "Max", desk.cx);
    desk.click("context/ask/words");
    desk.cx.simulate_input("Keep the wind");
    desk.click("context/ask/start");
    let asked = desk.asked("ask");
    assert_eq!(
        asked,
        json!({ "op": "ask", "projects": ["C:/harbour"], "words": "Keep the wind" })
    );
    // Its chat begins beside the page, which goes on to what it proposes.
    desk.agent_ends();
    let chat = desk.asked("begun")["chat"].as_str().unwrap().to_owned();
    let own = desk.staged.chat(&chat).unwrap();
    assert_eq!(own["title"], "Tidy up all my context");
    assert_eq!(
        own["location"]["path"],
        "C:\\data\\context-proposals\\Context"
    );
    assert_eq!(
        (
            &own["settings"]["connectionId"],
            &own["settings"]["reasoning"]
        ),
        (&json!("b1"), &json!("max"))
    );
    assert_eq!(
        desk.cx
            .update(|_, cx| cx.model().nav.read(cx).place().clone()),
        Place::Usage
    );
    for text in [
        "Proposes 2 changes",
        "Less at every start.",
        "Shorten the wind",
        "It said it twice.",
        // As the core counts it, which knows whose starts each is a part of, and what two of them do of one file.
        "410 less at every start",
        "30 less at every start",
        "425 less at every start",
    ] {
        desk.is_read(text);
    }
    desk.is_told();
    assert!(
        !desk
            .staged
            .asked(CALL)
            .iter()
            .any(|own| own["request"]["op"] == "accept")
    );
    desk.click("context/do/c1");
    assert_eq!(
        desk.asked("accept"),
        json!({ "op": "accept", "id": "p1", "changes": ["c1"] })
    );
    assert_eq!(told_now(desk.cx).as_deref(), Some("Done."));
    desk.click("toast-way");
    assert_eq!(desk.asked("undo")["id"], "u-c1");
    desk.click("context/undo/c3");
    assert_eq!(desk.asked("undo")["id"], "u7");
    // It is asked about before it goes, and says which changes its reader would let go of: those that were
    // taken back are among them again.
    desk.click("context/prop/away");
    desk.is_read("Put this proposal away?");
    desk.is_read("3 changes that you did not do go with it. Its chat stays.");
    desk.click("sure/yes");
    assert_eq!(desk.asked("dismiss")["changes"], json!(["c1", "c2", "c3"]));
    assert!(desk.is_shown("context/finding/never"));
}

#[gpui_kit::test]
fn all_of_a_proposal_is_done_at_once_and_each_taken_back_by_itself(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.asks_an_agent();
    // Its copies may say something else by now, which nobody has seen.
    let more = json!({ "id": "c4", "title": "One more", "why": "", "done": false, "files": [] });
    let add = |desk: &Desk| {
        let mut own = desk.proposed.lock().unwrap();
        own["changes"].as_array_mut().unwrap().push(more.clone());
    };
    add(&desk);
    desk.click("context/prop/away");
    desk.click("sure/yes");
    assert_eq!(
        told_now(desk.cx).as_deref(),
        Some("There are other changes by now.")
    );
    desk.is_read("One more");
    desk.click("context/prop/all/c1,c2,c4");
    assert_eq!(desk.asked("accept")["changes"], json!(["c1", "c2", "c4"]));
    assert_eq!(told_now(desk.cx).as_deref(), Some("3 changes done."));
    assert!(!desk.is_shown("toast-way"));
    desk.is_read("Done");
    // One of them is taken back on another computer: whoever thinks all of it done hears of it.
    let back = |desk: &Desk, done: bool| {
        let mut own = desk.proposed.lock().unwrap();
        own["changes"][1]["done"] = json!(done);
    };
    back(&desk, false);
    desk.click("context/prop/away");
    assert_eq!(desk.asked("dismiss")["changes"], json!([]));
    assert_eq!(
        told_now(desk.cx).as_deref(),
        Some("There are other changes by now.")
    );
    desk.is_read("Proposes 1 change");
    // Once it is done there is nothing to ask about.
    desk.click("context/do/c2");
    desk.click("context/prop/away");
    assert!(!desk.is_shown("sure/yes") && desk.is_shown("context/finding/never"));
}

/// A change that lacks a part cannot be made, alone or with the others, and says why.
#[gpui_kit::test]
fn a_change_that_cannot_be_made_says_why(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    {
        let mut own = desk.proposed.lock().unwrap();
        own["changes"][0]["trouble"] = json!("There is no copy harbour/memory/gone.md.");
        own["changes"].as_array_mut().unwrap().push(
            json!({ "id": "c4", "title": "One more", "why": "", "done": false, "files": [] }),
        );
        own["trouble"] = json!("Its proposal.json says nothing.");
    }
    desk.asks_an_agent();
    desk.is_read("There is no copy harbour/memory/gone.md.");
    desk.is_read("Its proposal.json says nothing.");
    desk.is_told();
    assert!(!desk.is_shown("context/do/c1") && desk.is_shown("context/do/c2"));
    desk.click("context/prop/all/c2,c4");
    assert_eq!(desk.asked("accept")["changes"], json!(["c2", "c4"]));
}

/// An agent another computer began works for a while before anybody says which chat it is of.
#[gpui_kit::test]
fn a_proposal_of_another_computer_waits_for_its_agent(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] = json!([{ "id": "p1", "at": now() / 1000, "about": "all my context" }]);
    let mut desk = open_with(all, |own| own["ready"] = json!(false), cx);
    desk.click("context/tidy");
    desk.is_read("All my context. Looking into it");
    desk.click("context/begun/p1");
    desk.is_read("Shorten the wind");
    assert!(!desk.is_shown("context/do/c1"));
    // The proposal says it before the list does, and that chat is over.
    desk.proposed.lock().unwrap()["chat"] = json!("one");
    desk.waits(8);
    desk.is_read("Proposes 2 changes");
    assert!(desk.is_shown("context/do/c1") && desk.is_shown("context/prop/chat"));
}

/// One nobody ever says that of is what it is after a while.
#[gpui_kit::test]
fn a_proposal_of_no_chat_is_told_as_it_is_after_a_while(cx: &mut TestAppContext) {
    let mut all = look();
    let long = now() / 1000 - 9 * 60;
    all["proposals"] = json!([{ "id": "p1", "at": long, "about": "all my context" }]);
    let mut desk = open(all, cx);
    {
        let mut own = desk.proposed.lock().unwrap();
        (own["ready"], own["at"]) = (json!(false), json!(long));
    }
    desk.click("context/tidy");
    desk.waits(50);
    desk.is_read("All my context. Looking into it");
    desk.waits(20);
    desk.is_read("All my context. Proposes 2 changes");
}

/// What its reader chose or wrote while the last one began is for the next one, and what they went to stays.
#[gpui_kit::test]
fn what_is_chosen_while_an_agent_begins_is_for_the_next(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p0", "at": now() / 1000 - 9_000, "about": "the context of pier" }]);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.click("context/ask");
    choose("context/ask/what", "harbour", desk.cx);
    desk.click("context/ask/words");
    desk.cx.simulate_input("Keep the wind");
    desk.settles();
    desk.staged.holds(CALL);
    desk.click("context/ask/start");
    desk.does("never/Ask");
    let begins = json!({ "id": "p1", "folder": "C:\\data\\Context", "title": "Tidy up harbour", "message": "Look." });
    desk.staged.release(CALL, Ok(begins));
    desk.staged.lets_go(CALL);
    desk.settles();
    assert_eq!(desk.asked("ask")["projects"], json!(["C:/harbour"]));
    assert_eq!(desk.asked("begun")["id"], "p1");
    desk.click("context/prop/back");
    desk.is_read("Never read, 1 file");
    // The words stay with that, for whoever goes on from them.
    desk.is_read("Keep the wind");
    // Nothing of it goes with the section that is folded, either.
    desk.click("context/ask");
    desk.click("context/ask");
    desk.is_read("Never read, 1 file");
    // Whoever looks at another proposal as it begins goes on with that.
    desk.staged.holds(CALL);
    desk.click("context/ask/start");
    desk.click("context/begun/p0");
    let begins = json!({ "id": "p2", "folder": "C:\\data\\Context", "title": "Tidy up", "message": "Look." });
    desk.staged.release(CALL, Ok(begins));
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.is_read("Tar the pier");
    assert!(desk.is_shown("context/do/z1") && !desk.is_shown("context/do/c1"));
}

/// More words for the same project are for that project.
#[gpui_kit::test]
fn words_stay_with_what_they_are_about(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("context/tidy");
    desk.click("context/ask");
    choose("context/ask/what", "harbour", desk.cx);
    desk.staged.holds(CALL);
    desk.click("context/ask/start");
    desk.click("context/ask/words");
    desk.cx.simulate_input("And the tides");
    desk.settles();
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.click("context/prop/back");
    desk.is_read("And the tides");
    desk.click("context/ask/start");
    assert_eq!(
        desk.asked("ask"),
        json!({ "op": "ask", "projects": ["C:/harbour"], "words": "And the tides" })
    );
}

/// What was proposed is read with the page, so that the list of what there is to tidy up says it from its first frame.
#[gpui_kit::test]
fn what_was_proposed_is_there_as_the_list_opens(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] = json!([{ "id": "p1", "at": now() / 1000 - 9_000, "about": "all my context", "chat": "one" }]);
    let mut desk = open(all, cx);
    assert_eq!(desk.count("proposal"), 1);
    // Nothing its computer says from here on is what shows.
    desk.staged.holds(CALL);
    desk.click("context/tidy");
    desk.is_read("All my context. Proposes 2 changes");
}

/// What could not be told is asked for again, and nothing is changed before what became of the last change is.
#[gpui_kit::test]
fn an_answer_that_failed_is_asked_for_again(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    let mut desk = open_with(all, |own| own["counted"] = json!(false), cx);
    desk.proposed.lock().unwrap()["counted"] = Value::Null;
    // What it did is yet to be counted, for which it is asked again as the list opens.
    desk.waits(11);
    desk.staged.holds(CALL);
    desk.click("context/tidy");
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.is_read("All my context. It is away.");
    let asked = desk.count("proposal");
    desk.waits(6);
    assert_eq!(desk.count("proposal"), asked);
    desk.waits(6);
    desk.is_read("All my context. Proposes 2 changes");
    assert_eq!(desk.count("proposal"), asked + 1);
    // Nor does the last word of an agent that was read while it worked: why it cannot be is told.
    let run = desk.asks_chat("one", "Leave the wind");
    desk.waits(4);
    desk.is_read("All my context. Looking into it");
    desk.staged.holds(CALL);
    desk.staged.ends(&run, "complete");
    desk.waits(4);
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.settles();
    desk.is_read("All my context. It is away.");
    desk.staged.lets_go(CALL);
    desk.waits(11);
    desk.is_read("All my context. Proposes 2 changes");
    let off = |desk: &mut Desk| {
        let read = crate::testing::disabled(desk.cx);
        read.iter().any(|line| line == "Button Turn off")
    };
    desk.staged.holds(CALL);
    desk.does("unused/TurnOff");
    let made = json!({ "done": 1, "undo": "u9" });
    desk.staged.release(CALL, Ok(made));
    desk.settles();
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.is_read("It is away.");
    assert!(off(&mut desk));
    desk.waits(6);
    desk.is_not_read("It is away.");
    assert!(!off(&mut desk));
}

/// An answer that comes late never stands for that of a later question, whatever was closed meanwhile.
#[gpui_kit::test]
fn a_late_answer_never_stands_for_a_later_one(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let path = format!("{KEPT}/tides.md");
    let mut answers = Answers::of(&desk, 3);
    let row = format!("context/{path}");
    desk.click(&row);
    desk.click(&row);
    let says = |text: &str| Ok(json!({ "path": path, "text": text, "version": text }));
    answers.tells(&mut desk, 1, says("Two a day."));
    desk.is_read("Two a day.");
    desk.click("context/close");
    desk.click(&row);
    answers.tells(&mut desk, 0, says("One a day."));
    desk.is_not_read("One a day.");
    answers.tells(&mut desk, 2, says("Three a day."));
    desk.is_read("Three a day.");
}

/// What a file said before a look told another version of it is read again, however late that came.
#[gpui_kit::test]
fn a_text_that_was_another_by_then_is_read_again(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let path = format!("{KEPT}/wind.md");
    let mut answers = Answers::of(&desk, 3);
    desk.click(&format!("context/{path}"));
    desk.waits(46);
    desk.has_version(&path, "It turns at one.");
    let told = desk.look.lock().unwrap().clone();
    answers.tells(&mut desk, 1, Ok(told));
    let says = |text: &str| Ok(json!({ "path": path, "text": text, "version": text }));
    answers.tells(&mut desk, 0, says("It turns at noon."));
    // It does not show for as long as the other one takes.
    desk.is_not_read("It turns at noon.");
    assert_eq!(desk.count("open"), 2);
    answers.tells(&mut desk, 2, says("It turns at one."));
    desk.is_read("It turns at one.");
    desk.is_not_read("It turns at noon.");
    desk.waits(20);
    assert_eq!(desk.count("open"), 2);
}

/// What a file said between two looks that had the same of it is not what it says.
#[gpui_kit::test]
fn a_text_that_was_another_between_two_looks_is_read_again(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let path = format!("{KEPT}/wind.md");
    let says = |desk: &Desk, text: &str| {
        let text = text.to_owned();
        desk.disk.lock().unwrap().insert(path.clone(), text)
    };
    let before = says(&desk, "It turns at one.").unwrap();
    desk.click(&format!("context/{path}"));
    desk.is_read("It turns at one.");
    says(&desk, &before);
    desk.waits(46);
    desk.is_read("It turns at noon");
    desk.is_not_read("It turns at one.");
}

/// The same of a file a proposal is about: what stood in its way is there no more.
#[gpui_kit::test]
fn a_proposal_is_read_again_with_each_look(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let trouble = |desk: &Desk, why: Value| {
        desk.proposed.lock().unwrap()["changes"][0]["trouble"] = why;
    };
    trouble(
        &desk,
        json!("harbour/CLAUDE.md was changed since its agent read it."),
    );
    desk.asks_an_agent();
    assert!(!desk.is_shown("context/do/c1"));
    trouble(&desk, Value::Null);
    desk.waits(48);
    assert!(desk.is_shown("context/do/c1"));
    // So is one that is listed: what was done and taken back between two looks is in neither.
    let done = |desk: &Desk, is: bool| {
        let mut own = desk.proposed.lock().unwrap();
        for at in 0..2 {
            own["changes"][at]["done"] = json!(is);
        }
    };
    done(&desk, true);
    desk.click("context/prop/back");
    desk.waits(48);
    desk.is_read("All my context. Done");
    done(&desk, false);
    desk.waits(48);
    desk.is_read("All my context. Proposes 2 changes");
}

/// Whoever goes back to a file whose text is another by now is not shown that where the new one cannot be read.
#[gpui_kit::test]
fn a_text_that_is_another_does_not_come_back(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let path = format!("{KEPT}/wind.md");
    desk.click(&format!("context/{path}"));
    desk.is_read("It turns at noon");
    desk.click(&format!("context/lead/{KEPT}/tides.md"));
    desk.has_version(&path, "another");
    desk.waits(46);
    desk.staged.holds(CALL);
    desk.click("context/back");
    // It stands until it is read again, and nothing of it can be pressed.
    desk.is_read("It turns at noon");
    let off = |desk: &mut Desk, name: &str| {
        let read = crate::testing::disabled(desk.cx);
        read.iter().any(|line| line == name)
    };
    assert!(off(&mut desk, "Button Edit"));
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.settles();
    desk.is_not_read("It turns at noon");
    desk.is_read("It is away.");
}

/// A text that is known to be another by now shows no more, also where the new one cannot be read at once.
#[gpui_kit::test]
fn a_text_that_is_another_shows_no_more(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let path = format!("{KEPT}/wind.md");
    desk.click(&format!("context/{path}"));
    desk.is_read("It turns at noon");
    desk.has_version(&path, "another");
    desk.staged.holds(CALL);
    desk.waits(46);
    let told = desk.look.lock().unwrap().clone();
    desk.staged.release(CALL, Ok(told));
    desk.settles();
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.settles();
    desk.is_not_read("It turns at noon");
    desk.is_read("It is away.");
    let text = "It turns at one.".to_owned();
    desk.has_version(&path, &version(&text));
    desk.disk.lock().unwrap().insert(path, text);
    desk.staged.lets_go(CALL);
    desk.waits(12);
    desk.is_read("It turns at one.");
}

/// What a second press goes over is the version its reader was told of, however late the answers to others come.
#[gpui_kit::test]
fn a_late_answer_has_nothing_unseen_written_over(cx: &mut TestAppContext) {
    is_refused_twice(false, cx);
}

/// Nor is it that of an earlier question while the last one waits.
#[gpui_kit::test]
fn an_earlier_answer_has_nothing_unseen_written_over(cx: &mut TestAppContext) {
    is_refused_twice(true, cx);
}

fn is_refused_twice(earlier_first: bool, cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let path = format!("{KEPT}/wind.md");
    desk.writes(&path, "Mine.");
    let mut answers = Answers::of(&desk, 4);
    let refused = || Err("This file was changed meanwhile.".to_owned());
    let theirs = |text: &str| Ok(json!({ "path": path, "text": text, "version": text }));
    // It is refused twice, and asked after each time what the file says by now.
    desk.click("context/save");
    answers.tells(&mut desk, 0, refused());
    desk.click("context/save");
    answers.tells(&mut desk, 2, refused());
    if earlier_first {
        answers.tells(&mut desk, 1, theirs("Two."));
        desk.is_not_read("Save puts yours in its place.");
    }
    answers.tells(&mut desk, 3, theirs("One."));
    desk.is_read("Save puts yours in its place.");
    // The first of these questions is answered after somebody wrote it once more.
    if !earlier_first {
        answers.tells(&mut desk, 1, theirs("Two."));
    }
    desk.click("context/save");
    assert_eq!(desk.asked("write")["was"], "One.");
}

/// A text that was taken back is not what its file says, also where that cannot be read at once.
#[gpui_kit::test]
fn what_was_taken_back_shows_no_more(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.writes(&format!("{KEPT}/wind.md"), "All day.");
    desk.click("context/save");
    desk.is_read("All day.");
    desk.staged.holds(CALL);
    desk.click("toast-way");
    let undone = json!({ "done": 1 });
    desk.staged.release(CALL, Ok(undone));
    desk.settles();
    desk.staged.release(CALL, Ok(look()));
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.settles();
    desk.is_not_read("All day.");
    desk.is_read("It is away.");
    // It is asked for again after a while.
    desk.staged.lets_go(CALL);
    let text = "It turns at noon.".to_owned();
    desk.disk
        .lock()
        .unwrap()
        .insert(format!("{KEPT}/wind.md"), text);
    desk.waits(12);
    desk.is_read("It turns at noon.");
}

/// What was saved shows, also where it cannot be read again.
#[gpui_kit::test]
fn a_file_says_what_was_saved(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let own = format!("{KEPT}/wind.md");
    desk.click(&format!("context/{own}"));
    desk.click("context/edit");
    desk.click("context/area");
    choose_all(desk.cx);
    desk.cx.simulate_input("All day.");
    desk.settles();
    desk.staged.holds(CALL);
    desk.click("context/save");
    let mine = json!({ "done": 1, "undo": "u9", "version": "mine" });
    desk.staged.release(CALL, Ok(mine));
    desk.settles();
    // The look and the file are asked for again, and neither comes.
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.staged.release(CALL, Err("It is away.".into()));
    desk.settles();
    desk.is_not_read("It turns at noon");
    desk.is_read("All day.");
    assert_eq!(told_now(desk.cx).as_deref(), Some("Saved."));
    // Why it was written and what it leads to were told of the text before.
    desk.is_not_read("boats drift.");
    assert!(!desk.is_shown(&format!("context/lead/{KEPT}/tides.md")));
}

/// What its reader wrote is there to be saved, or copied, whatever became of the file.
#[gpui_kit::test]
fn what_is_written_outlives_its_file(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click(&format!("context/{KEPT}/tides.md"));
    desk.click("context/edit");
    desk.click("context/close");
    // Nothing was written there.
    desk.is_not_read("Not saved");
    desk.writes(&format!("{KEPT}/wind.md"), "All day.");
    desk.look.lock().unwrap()["items"]
        .as_array_mut()
        .unwrap()
        .retain(|own| own["name"] != "wind.md" && own["name"] != "wind");
    desk.waits(46);
    desk.is_read("All day.");
    desk.is_read("wind.md");
    desk.is_not_read("Not saved");
    // Nothing else leads to it once it is closed, wherever its reader went meanwhile.
    desk.click("context/close");
    desk.is_read("Not saved");
    desk.click("tab/Ubuntu");
    desk.is_not_read("Not saved");
    desk.click("tab/Desktop");
    desk.click(&format!("context/draft/{KEPT}/wind.md"));
    desk.is_read("All day.");
    desk.is_told();
    desk.click("context/save");
    assert_eq!(desk.asked("write")["text"], "All day.");
}

/// One that was put away in another window goes here too, and is asked for no more.
#[gpui_kit::test]
fn a_proposal_put_away_elsewhere_goes(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.asks_an_agent();
    desk.is_read("Proposes 2 changes");
    let told =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    desk.look.lock().unwrap()["proposals"] = told;
    desk.waits(46);
    desk.is_read("Shorten the wind");
    desk.look.lock().unwrap()["proposals"] = json!([]);
    let mut told = None;
    for _ in 0..46 {
        desk.waits(1);
        told = told.or(told_now(desk.cx));
    }
    assert_eq!(
        told.as_deref(),
        Some("This proposal was put away elsewhere.")
    );
    assert!(desk.is_shown("context/finding/never") && !desk.is_shown("context/begun/p1"));
    let asked = desk.count("proposal");
    desk.waits(30);
    assert_eq!(desk.count("proposal"), asked);
}

/// Whoever reads a file meanwhile stays with it, and with what they write there.
#[gpui_kit::test]
fn a_proposal_put_away_elsewhere_closes_nothing_else(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.asks_an_agent();
    desk.click("tab/Starts");
    desk.writes(&format!("{KEPT}/wind.md"), "All day.");
    desk.look.lock().unwrap()["proposals"] = json!([]);
    desk.waits(46);
    desk.is_read("All day.");
    assert!(desk.is_shown("context/start/C:/pier") && !desk.is_shown("context/finding/never"));
    // Nor does it where that stands beside the proposal itself.
    desk.click("context/close");
    desk.asks_an_agent();
    desk.click(&format!("context/draft/{KEPT}/wind.md"));
    assert!(desk.is_shown("context/do/c1"));
    desk.look.lock().unwrap()["proposals"] = json!([]);
    desk.waits(46);
    desk.is_read("All day.");
    assert!(desk.is_shown("context/finding/never") && !desk.is_shown("context/do/c1"));
}

/// Nobody waits for what became of one that goes while a change of it is told anew.
#[gpui_kit::test]
fn a_proposal_that_goes_leaves_every_button_to_be_pressed(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.asks_an_agent();
    desk.staged.holds(CALL);
    desk.click("context/do/c1");
    desk.staged
        .release(CALL, Ok(json!({ "done": 1, "undo": "u-c1" })));
    desk.settles();
    // It was put away elsewhere: all there is no more tells of it, before it says so itself.
    let mut all = look();
    all["undo"] = json!([]);
    desk.staged.release(CALL, Ok(all));
    desk.settles();
    let none = "This proposal is not there any more.";
    desk.staged.release(CALL, Err(none.into()));
    desk.staged.lets_go(CALL);
    desk.settles();
    assert!(desk.is_shown("context/finding/never") && !desk.is_shown("context/do/c1"));
    let off = crate::testing::disabled(desk.cx);
    assert!(!off.iter().any(|line| line == "Button Turn off"), "{off:?}");
}

/// One that was put away elsewhere before its computer ever told of it is waited for no more.
#[gpui_kit::test]
fn a_proposal_nobody_told_of_is_not_asked_for_for_ever(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.proposed.lock().unwrap()["gone"] = json!(true);
    desk.click("context/tidy");
    desk.click("context/ask");
    desk.click("context/ask/start");
    // It is told which chat that is of until nobody can say it is only away.
    desk.waits(20);
    assert_eq!(desk.count("begun"), 5);
    assert!(desk.is_shown("context/finding/never") && !desk.is_shown("context/prop/back"));
    let asked = desk.count("proposal");
    desk.waits(30);
    assert_eq!(desk.count("proposal"), asked);
}

/// Its computer knows that an agent works before anybody else hears of what was written to its chat: nothing it has
/// half made is there to be said yes to.
#[gpui_kit::test]
fn a_proposal_waits_for_as_long_as_its_computer_says(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    let mut desk = open_with(all, |own| own["works"] = json!(true), cx);
    desk.click("context/tidy");
    desk.is_read("All my context. Looking into it");
    desk.click("context/begun/p1");
    desk.is_read("Shorten the wind");
    assert!(!desk.is_shown("context/do/c1"));
    desk.waits(8);
    assert!(!desk.is_shown("context/do/c1"));
    desk.proposed.lock().unwrap()["works"] = json!(false);
    desk.waits(4);
    desk.is_read("Proposes 2 changes");
    assert!(desk.is_shown("context/do/c1"));
}

/// What is taken back by itself, here or elsewhere, is a change of its proposal that is yet to be made again.
#[gpui_kit::test]
fn a_proposal_tells_of_what_was_taken_back(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    all["undo"] = json!([{ "id": "u7", "at": now() / 1000, "says": "Join two notes" }]);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.is_read("All my context. Proposes 2 changes");
    desk.click("context/does/undo/u7");
    assert_eq!(desk.asked("undo")["id"], "u7");
    desk.waits(2);
    desk.is_read("All my context. Proposes 3 changes");
    // Another window does one of them.
    desk.proposed.lock().unwrap()["changes"][0]["done"] = json!(true);
    desk.look.lock().unwrap()["undo"] =
        json!([{ "id": "u8", "at": now() / 1000, "says": "Shorten the wind" }]);
    desk.waits(48);
    desk.is_read("All my context. Proposes 2 changes");
    let asked = desk.count("proposal");
    desk.waits(30);
    assert_eq!(desk.count("proposal"), asked);
}

/// What was asked of a proposal before one of its changes was taken back is asked again, however late the answer comes.
#[gpui_kit::test]
fn a_proposal_read_before_a_change_was_taken_back_is_read_again(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    all["undo"] = json!([{ "id": "u7", "at": now() / 1000, "says": "Join two notes" }]);
    let mut desk = open_with(all.clone(), |own| own["counted"] = json!(false), cx);
    // What it did is yet to be counted, for which it is asked again as the list opens.
    desk.waits(11);
    let mut answers = Answers::of(&desk, 4);
    desk.click("context/tidy");
    desk.click("context/does/undo/u7");
    answers.tells(&mut desk, 1, Ok(json!({ "done": 1 })));
    all["undo"] = json!([]);
    answers.tells(&mut desk, 2, Ok(all));
    let mut own = proposal();
    answers.tells(&mut desk, 0, Ok(own.clone()));
    desk.waits(2);
    own["changes"][2]["done"] = json!(false);
    answers.tells(&mut desk, 3, Ok(own));
    desk.is_read("All my context. Proposes 3 changes");
}

/// What somebody does to a file of a proposal, or has done of it on another computer, shows on its page.
#[gpui_kit::test]
fn a_proposal_tells_of_what_happens_elsewhere(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.asks_an_agent();
    assert!(desk.is_shown("context/do/c1") && desk.is_shown("context/prop/all/c1,c2"));
    desk.proposed.lock().unwrap()["changes"][0]["trouble"] =
        json!("harbour/CLAUDE.md was changed since its agent read it.");
    desk.has_version("C:/harbour/CLAUDE.md", "another");
    desk.waits(48);
    desk.is_read("harbour/CLAUDE.md was changed since its agent read it.");
    assert!(!desk.is_shown("context/do/c1") && !desk.is_shown("context/prop/all/c1,c2"));
    // One whose file said so already was made with nothing to be taken back.
    desk.proposed.lock().unwrap()["changes"][1]["done"] = json!(true);
    desk.look.lock().unwrap()["proposals"][0]["done"] = json!(1);
    desk.staged.holds(CALL);
    let told = desk.look.lock().unwrap().clone();
    desk.waits(46);
    desk.staged.release(CALL, Ok(told));
    desk.settles();
    // What is known to be done is not to be pressed until it is told so.
    let off = crate::testing::disabled(desk.cx);
    assert!(off.iter().any(|line| line == "Button Do it"), "{off:?}");
    desk.staged.lets_go(CALL);
    desk.waits(2);
    desk.is_read("Proposes 1 change");
    assert!(!desk.is_shown("context/do/c2"));
    // It is asked for again with each look, and no more often.
    let asked = desk.count("proposal");
    desk.waits(100);
    assert!((2..=3).contains(&(desk.count("proposal") - asked)));
}

/// What its reader saved is news to the proposals about that file.
#[gpui_kit::test]
fn a_proposal_tells_of_what_was_saved(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.asks_an_agent();
    desk.click("tab/Starts");
    desk.writes(&format!("{KEPT}/wind.md"), "All day.");
    desk.proposed.lock().unwrap()["changes"][0]["trouble"] =
        json!("harbour/memory/wind.md was changed since its agent read it.");
    desk.staged.holds(CALL);
    desk.click("context/save");
    let mine = json!({ "done": 1, "undo": "u9", "version": version("All day.") });
    desk.staged.release(CALL, Ok(mine));
    desk.settles();
    // The look that follows takes its time.
    desk.click("context/close");
    desk.click("context/tidy");
    desk.click("context/begun/p1");
    let off = crate::testing::disabled(desk.cx);
    assert!(off.iter().any(|line| line == "Button Do it"), "{off:?}");
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.is_read("harbour/memory/wind.md was changed since its agent read it.");
    assert!(!desk.is_shown("context/do/c1"));
}

/// Which chat it is of may be known before that chat is: it may be at work.
#[gpui_kit::test]
fn a_proposal_whose_chat_is_yet_to_come_waits_for_it(cx: &mut TestAppContext) {
    let mut all = look();
    let chat = "yet-to-come";
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": chat }]);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.is_read("All my context. Looking into it");
    desk.click("context/begun/p1");
    assert!(!desk.is_shown("context/do/c1"));
    // One that never comes was deleted.
    desk.waits(10 * 60);
    desk.is_read("Proposes 2 changes");
    assert!(desk.is_shown("context/do/c1"));
}

/// A list its agent wrote changes by itself as well, and each of the two unfolds alone.
#[gpui_kit::test]
fn a_list_stands_twice_in_a_change(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let list = format!("{KEPT}/MEMORY.md");
    {
        let mut own = desk.proposed.lock().unwrap();
        let hunk = |line: &str| json!([{ "oldStart": 1, "oldLines": 0, "newStart": 1, "newLines": 1, "lines": [line] }]);
        let file = |line: &str, itself: bool| {
            json!({ "path": list, "name": "memory/MEMORY.md", "project": "harbour",
            "kind": "updated", "added": 1, "removed": 0, "was": 9, "now": 9, "itself": itself, "hunks": hunk(line) })
        };
        own["changes"][1]["files"] = json!([file("+A heading", false), file("+A line", true)]);
    }
    desk.asks_an_agent();
    let named = format!("context/file/c2/{list}");
    let lines = |desk: &mut Desk| {
        let read = reads(desk.cx);
        ["A heading", "A line"].map(|own| read.iter().any(|line| line.contains(own)))
    };
    assert_eq!(lines(&mut desk), [true, true]);
    desk.click(&named);
    assert_eq!(lines(&mut desk), [false, true]);
    desk.click(&format!("{named}/itself"));
    desk.click(&named);
    assert_eq!(lines(&mut desk), [true, false]);
}

/// The lines of a change stand among those of its file as that is by now, though the change is the same.
#[gpui_kit::test]
fn a_change_shows_what_stands_around_it_by_now(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    let around = |desk: &Desk, line: &str| {
        let mut own = desk.proposed.lock().unwrap();
        own["changes"][0]["files"][0]["hunks"][0]["lines"] =
            json!([line, "-It turns at noon.", "+At noon."]);
    };
    around(&desk, " Boats come in.");
    desk.asks_an_agent();
    desk.is_read("Boats come in.");
    around(&desk, " Boats go out.");
    desk.click("context/do/c2");
    desk.is_read("Boats go out.");
    desk.is_not_read("Boats come in.");
}

/// What its chat did to the files themselves is known a moment after it ended: until then it is asked for again.
#[gpui_kit::test]
fn a_proposal_is_read_until_all_its_chat_did_is_known(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    let mut desk = open(all, cx);
    desk.proposed.lock().unwrap()["counted"] = json!(false);
    desk.click("context/tidy");
    desk.click("context/begun/p1");
    desk.is_read("Proposes 2 changes");
    {
        let mut own = desk.proposed.lock().unwrap();
        (own["counted"], own["strays"]) = (json!(true), json!(["C:/harbour/CLAUDE.md"]));
    }
    desk.waits(12);
    desk.is_read("Its agent changed 1 file itself, against what it was told: CLAUDE.md");
    let asked = desk.count("proposal");
    desk.waits(30);
    assert_eq!(desk.count("proposal"), asked);
}

/// One whose copies nobody can read goes once its reader knows that, and not before.
#[gpui_kit::test]
fn a_proposal_nobody_can_read_is_put_away_by_who_knows(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.staged.holds(CALL);
    desk.click("context/begun/p1");
    let why = "The copy harbour/memory/wind.md is no UTF-8 text.";
    desk.staged.release(CALL, Err(why.into()));
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.is_read(why);
    desk.click("context/prop/away");
    desk.click("sure/yes");
    assert_eq!(
        desk.asked("dismiss"),
        json!({ "op": "dismiss", "id": "p1", "unread": true })
    );
    assert!(desk.is_shown("context/finding/never") && !desk.is_shown("context/begun/p1"));
}

/// The next one begins with an account that is still there, and with the one that has the most room where new
/// chats do.
#[gpui_kit::test]
fn each_agent_begins_with_an_account_there_is(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("context/tidy");
    desk.click("context/ask");
    choose("context/ask/account", "Work", desk.cx);
    let account = |desk: &mut Desk| {
        desk.cx.update(|_, cx| {
            let files = super::files(cx).read(cx);
            let own = files.ask("win").settings?;
            own.connection_id.map(|id| id.to_string())
        })
    };
    assert_eq!(account(&mut desk).as_deref(), Some("b1"));
    let change = |desk: &mut Desk, change: fn(&mut Map<String, Value>)| {
        desk.cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.change_settings(change, cx));
        });
        desk.settles();
    };
    change(&mut desk, |raw| {
        let all = raw["fleet"]["connections"].as_array_mut().unwrap();
        all.retain(|own| own["id"] != "b1");
    });
    assert_eq!(account(&mut desk).as_deref(), Some("a1"));
    // Where new chats go to the least used account, so does the next one of these, unless one was chosen while the
    // last began.
    change(&mut desk, |raw| {
        raw["preferences"]["balanceAccounts"] = json!(true);
        let all = raw["fleet"]["connections"].as_array_mut().unwrap();
        all.push(
            json!({ "id": "b1", "accountId": "b", "environmentId": "win", "profile": "isolated" }),
        );
    });
    desk.staged.holds(CALL);
    desk.click("context/ask/start");
    let after = account(&mut desk);
    desk.staged.lets_go(CALL);
    desk.settles();
    assert!(after.is_some() && account(&mut desk).is_none());
    desk.click("context/prop/back");
    desk.click("context/ask");
    desk.staged.holds(CALL);
    desk.click("context/ask/start");
    let own = account(&mut desk);
    let (name, id) = match own.as_deref() {
        Some("a1") => ("Work", "b1"),
        _ => ("Personal", "a1"),
    };
    choose("context/ask/account", name, desk.cx);
    desk.staged.lets_go(CALL);
    desk.settles();
    assert_eq!(account(&mut desk).as_deref(), Some(id));
    // Also where it is the very one the last began with, chosen again.
    desk.click("context/prop/back");
    desk.click("context/ask");
    desk.staged.holds(CALL);
    desk.click("context/ask/start");
    let own = account(&mut desk);
    let (other, same) = match own.as_deref() {
        Some("a1") => ("Work", "Personal"),
        _ => ("Personal", "Work"),
    };
    choose("context/ask/account", other, desk.cx);
    choose("context/ask/account", same, desk.cx);
    desk.staged.lets_go(CALL);
    desk.settles();
    assert_eq!(account(&mut desk), own);
}

/// What an account keeps to itself is asked of no agent, and nobody knows which chats had it.
#[gpui_kit::test]
fn what_an_account_keeps_to_itself_is_told_apart(cx: &mut TestAppContext) {
    let mut all = look();
    let own = |path: &str, more: Value| item(path, "instructions", "start", 9_000, more);
    let theirs = "C:/data/profiles/claude/b1/CLAUDE.md";
    all["items"].as_array_mut().unwrap().extend([
        own(
            "C:/Users/me/.claude/BIG.md",
            json!({ "flags": ["large"], "used": used(9, 0) }),
        ),
        own(theirs, json!({ "flags": ["large"], "account": "b1" })),
        own(
            "C:/pier/CLAUDE.md",
            json!({ "project": 1, "account": "b1" }),
        ),
    ]);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.is_read("Large, 2");
    desk.does("large/Ask");
    desk.is_read("Large, 1 file");
    desk.click("context/ask/start");
    assert_eq!(
        desk.asked("ask")["files"],
        json!(["C:/Users/me/.claude/BIG.md"])
    );
    desk.click("tab/Map");
    desk.click("context/area/all");
    desk.click("tab/By use");
    assert!(!desk.is_shown("context/area/never"));
    // Nor is it told to have had no use.
    desk.click("context/map/all");
    desk.is_read("pier, 1 file");
    desk.click("context/area/project C:/pier");
    desk.is_read("Which chats had it is not counted.");
    desk.is_not_read("Nothing was used yet.");
}

/// No chat starts with the skills of two projects, so that what both take is no number of any.
#[gpui_kit::test]
fn what_no_chat_has_together_is_not_added_up(cx: &mut TestAppContext) {
    let mut all = look();
    let own = |project: usize, name: &str| {
        skill(name, 50, json!({ "project": project, "flags": ["unused"] }))
    };
    all["items"]
        .as_array_mut()
        .unwrap()
        .retain(|own| own["name"] != "slides");
    all["items"]
        .as_array_mut()
        .unwrap()
        .extend([own(0, "moor"), own(1, "tar")]);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.staged
        .answers(CALL, |asked| match asked["request"]["op"] == "switch" {
            true => Ok(json!({ "done": 2, "undo": "u9" })),
            false => Err("It is away.".into()),
        });
    desk.does("unused/TurnOff");
    assert_eq!(
        told_now(desk.cx).as_deref(),
        Some("Off from the next chat on.")
    );
}

/// What else lies with the memories of a project is told before all of it goes.
#[gpui_kit::test]
fn what_goes_with_the_memories_of_a_project_is_told(cx: &mut TestAppContext) {
    let mut all = look();
    all["gone"][0]["others"] = json!(2);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.does("gone/all");
    desk.is_read("900 tokens go, with 2 other files. They can be taken back for a month.");
}

/// The last its agent wrote is read once it ended, and what it writes when it is asked again too.
#[gpui_kit::test]
fn a_proposal_is_read_once_more_after_its_agent_ended(cx: &mut TestAppContext) {
    let mut all = look();
    all["proposals"] =
        json!([{ "id": "p1", "at": now() / 1000, "about": "all my context", "chat": "one" }]);
    let mut desk = open(all, cx);
    let reads = |desk: &Desk| {
        let asked = desk.staged.asked(CALL).into_iter();
        asked
            .filter(|own| own["request"]["op"] == "proposal")
            .count()
    };
    desk.click("context/tidy");
    desk.is_read("All my context. Proposes 2 changes");
    desk.waits(10);
    assert_eq!(reads(&desk), 1);
    // It is asked for something else, and works on it for a while.
    let run = desk.asks_chat("one", "Leave the wind");
    desk.waits(7);
    desk.is_read("All my context. Looking into it");
    let working = reads(&desk);
    assert!((2..=5).contains(&working), "{working}");
    desk.proposed.lock().unwrap()["changes"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    // What it came to is told once that was read, and not by what was there while it still worked.
    desk.staged.holds(CALL);
    desk.staged.ends(&run, "complete");
    desk.waits(4);
    desk.is_read("All my context. Looking into it");
    desk.staged.lets_go(CALL);
    desk.settles();
    desk.is_read("All my context. Proposes 1 change");
    let ended = reads(&desk);
    desk.waits(20);
    assert_eq!(reads(&desk), ended);
}

/// What nothing can keep is its writer's still, with no proposal left behind that nobody makes.
#[gpui_kit::test]
fn a_chat_that_could_not_be_kept_gives_the_words_back(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    for call in ["change_workspace", "send_message"] {
        desk.staged
            .answers(call, |_| Err("The disk is full.".into()));
    }
    desk.click("context/tidy");
    desk.click("context/ask");
    desk.click("context/ask/words");
    desk.cx.simulate_input("Keep the wind");
    desk.click("context/ask/start");
    desk.settles();
    assert_eq!(desk.asked("dismiss")["id"], "p1");
    assert!(
        !desk
            .staged
            .asked(CALL)
            .iter()
            .any(|own| own["request"]["op"] == "begun")
    );
    assert!(desk.is_shown("context/ask/words") && desk.is_shown("context/finding/never"));
    desk.is_read("Keep the wind");
}

#[gpui_kit::test]
fn each_computer_has_what_was_written_for_its_agent(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("context/tidy");
    desk.does("never/Ask");
    desk.click("context/ask/words");
    desk.cx.simulate_input("Keep the wind");
    desk.settles();
    // The one that shows is no other.
    desk.click("tab/Desktop");
    desk.is_read("Keep the wind");
    desk.click("tab/Ubuntu");
    desk.is_not_read("Keep the wind");
    desk.click("tab/Desktop");
    desk.click("context/tidy");
    desk.is_read("Keep the wind");
    desk.is_read("Never read, 1 file");
    // All of it is all of it, whichever project was chosen before.
    desk.click("context/ask/all");
    choose("context/ask/what", "harbour", desk.cx);
    desk.does("never/Ask");
    desk.click("context/ask/all");
    desk.click("context/ask/start");
    assert_eq!(
        desk.asked("ask"),
        json!({ "op": "ask", "words": "Keep the wind" })
    );
}

/// An agent nobody could keep to its copies there is not to be had.
#[gpui_kit::test]
fn only_agents_that_are_kept_to_their_copies_are_asked(cx: &mut TestAppContext) {
    let mut all = look();
    all["asks"] = json!(["claude"]);
    let mut desk = open(all, cx);
    desk.click("context/tidy");
    desk.click("context/ask");
    assert!(desk.is_shown("context/ask/account") && !desk.is_shown("context/ask/agent"));
}

/// Until every chat was read once nobody knows what was never used.
#[gpui_kit::test]
fn nothing_is_never_used_before_the_chats_are_counted(cx: &mut TestAppContext) {
    let mut all = look();
    all["counted"] = json!(false);
    all["reading"] = json!({ "done": 3, "of": 20 });
    for item in all["items"].as_array_mut().unwrap() {
        (item["used"], item["flags"]) = (used(0, 0), json!([]));
    }
    let mut desk = open(all, cx);
    desk.is_read("tides, Counting, 3.0K tokens");
    desk.is_not_read("Never");
    desk.click("tab/Map");
    desk.is_told();
    desk.click("tab/By use");
    desk.is_read("Counting which chats used what");
    assert!(places("context/area/", desk.cx).is_empty());
    desk.is_read("To tidy up, 1");
}

/// What was changed stands as it was until the page is told anew, and is not changed again meanwhile.
#[gpui_kit::test]
fn nothing_is_changed_again_before_the_page_tells_what_became_of_it(cx: &mut TestAppContext) {
    let mut desk = open(look(), cx);
    desk.click("context/tidy");
    desk.staged.holds(CALL);
    let off = |desk: &mut Desk| {
        let read = crate::testing::disabled(desk.cx);
        read.iter().any(|line| line == "Button Turn off")
    };
    assert!(!off(&mut desk));
    desk.does("unused/TurnOff");
    let asked = desk.staged.asked(CALL).len();
    assert!(off(&mut desk));
    desk.does("unused/TurnOff");
    assert_eq!(desk.staged.asked(CALL).len(), asked);
    // Neither while the change is made nor while its files are gone through again.
    desk.staged
        .release(CALL, Ok(json!({ "done": 1, "undo": "u9" })));
    desk.settles();
    assert!(off(&mut desk));
    desk.staged.lets_go(CALL);
    desk.settles();
    assert!(!off(&mut desk));
}

/// However many computers there are, the page has no more of them side by side than its window has room for, the
/// one that shows among them.
#[gpui_kit::test]
fn computers_give_way_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut own = workspace();
    let all = own["fleet"]["environments"].as_array_mut().unwrap();
    for at in 0..6 {
        let name = format!("A distribution with a long name {at}");
        all.push(
            json!({ "id": format!("w{at}"), "computerId": "pc", "name": name, "platform": "wsl",
            "distribution": name, "discoveredOn": "win" }),
        );
    }
    let mut desk = open_on(own, look(), cx);
    let size = gpui_kit::size(gpui_kit::px(460.), gpui_kit::px(900.));
    desk.cx.simulate_resize(size);
    desk.settles();
    for name in ["context/computers", "context/tidy"] {
        let place = place(name, desk.cx).unwrap();
        assert!(
            place.left() >= gpui_kit::px(0.) && place.right() <= size.width,
            "{name} {place:?}"
        );
    }
    desk.click("tab/Files");
    let kinds = place("context/kinds", desk.cx).unwrap();
    assert!(kinds.right() <= size.width, "{kinds:?}");
    let last = "tab/A distribution with a long name 5";
    let environment: gpui_kit::SharedString = "w5".into();
    desk.cx.update(|_, cx| {
        super::files(cx).update(cx, |files, cx| files.show(environment, cx));
    });
    desk.settles();
    let (row, last) = (
        place("context/computers", desk.cx).unwrap(),
        place(last, desk.cx).unwrap(),
    );
    let near = gpui_kit::px(1.);
    assert!(
        last.left() >= row.left() && last.right() <= row.right() + near,
        "{last:?} in {row:?}"
    );
}

#[gpui_kit::test]
fn another_computer_answers_for_itself(cx: &mut TestAppContext) {
    let mut desk = open(
        json!({ "reading": { "done": 1_200, "of": 2_560 }, "items": [], "projects": [], "gone": [], "since": 0, "at": 0 }),
        cx,
    );
    desk.is_read("Reading 1,200 of 2,560 chats");
    desk.is_read("No chat yet.");
    desk.click("tab/Ubuntu");
    desk.is_read("Ubuntu does not run.");
    desk.is_not_read("No chat yet.");
}
