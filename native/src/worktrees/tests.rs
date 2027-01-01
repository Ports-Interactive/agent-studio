//! What a user does with branches and worktrees, over an app a test plays: the checks of 1.x's
//! tests/worktrees.spec.ts that are the window's own.
use super::*;
use crate::{
    kit,
    model::{
        HasModel, How, Location, Mention, Model, Place, Start, settings::Worktree, staged::Staged,
    },
    testing::{click, described, focused, keys, place, settle, stage},
};
use futures::FutureExt as _;
use gpui_kit::{AnyView, IntoElement as _, TestAppContext, VisualTestContext};
use serde_json::{Map, Value, json};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

const STUDIO: &str = r"C:\Projects\studio";

fn repository() -> Value {
    json!({
        "repository": true, "current": "main", "default": "main",
        "branches": [
            { "name": "feature/search", "remote": "origin" },
            { "name": "develop" },
            { "name": "fix-login", "worktree": r"C:\Projects\studio-login" },
            { "name": "main" },
        ],
    })
}

/// The same, whose computer says where a chat's worktree of the folder goes.
fn telling() -> Value {
    let mut repository = repository();
    repository["apart"] = json!({ "before": r"D:\trees\studio\", "after": r"\app" });
    repository
}

/// A chat in `path`, with the worktree of the id given.
fn chat(id: &str, path: &str, worktree: Option<&str>, running: bool) -> Value {
    let status = if running { "running" } else { "complete" };
    let mut chat = json!({
        "id": id, "title": format!("Chat {id}"),
        "location": { "computerId": "pc", "environmentId": "win", "path": path },
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "",
            "connectionId": "c1" },
        "messages": [
            { "id": format!("{id}-1"), "role": "user", "blocks": [], "status": "complete" },
            { "id": format!("{id}-2"), "role": "assistant", "blocks": [], "status": status,
                "runId": format!("{id}-run"),
                "usage": { "contextInput": 250000, "cache": { "at": "", "ttl": 3600 } } },
        ],
    });
    if let Some(worktree) = worktree {
        chat["worktree"] = json!({ "id": worktree, "folder": STUDIO,
            "branch": format!("agent-studio/{worktree}"), "base": "main" });
    }
    chat
}

/// A window that holds the composer's tool, what it prepares and what lies over it, with a control
/// after them.
struct Opened<'a> {
    staged: Staged,
    cx: &'a mut VisualTestContext,
}

fn open(chats: Vec<Value>, cx: &mut TestAppContext) -> Opened<'_> {
    open_with(chats, json!({}), |staged| answers(staged, json!({})), cx)
}

/// The same on a device that keeps `device`, whose app `answers` so.
fn open_with(
    chats: Vec<Value>,
    device: Value,
    answers: impl FnOnce(&Staged),
    cx: &mut TestAppContext,
) -> Opened<'_> {
    let status = json!({ "installed": true, "auth": "ready" });
    let runs = chats
        .iter()
        .filter(|chat| chat["messages"][1]["status"] == "running");
    let live = runs
        .map(|chat| json!({ "runId": chat["messages"][1]["runId"], "conversationId": chat["id"] }));
    let live: Vec<Value> = live.collect();
    let workspace = json!({
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
            ],
            "accounts": [
                { "id": "a1", "name": "Personal", "provider": "claude", "purpose": "personal" },
            ],
            "connections": [
                { "id": "c1", "environmentId": "win", "accountId": "a1", "profile": "existing" },
            ],
        },
        "preferences": {
            "lastProvider": "claude",
            "recentLocations": [{ "computerId": "pc", "environmentId": "win", "path": STUDIO }],
        },
        "answers": { "live_runs": live },
        "device": device,
        "conversations": chats,
        "accounts": { "statuses": { "c1": status } },
    });
    let staged = cx.update(|cx| {
        let staged = Model::stage(workspace, 0, cx);
        staged.answers("release_conversation", |_| Ok(Value::Null));
        answers(&staged);
        cx.model()
            .next
            .clone()
            .update(cx, |next, cx| next.start(Start::default(), cx));
        staged
    });
    let (_, cx) = stage(cx, |_, cx| {
        let over: Vec<AnyView> = {
            let over = cx.model().nav.read(cx).over();
            over.map(|(_, view)| view.clone()).collect()
        };
        let said = preparing(cx).map(|preparing| {
            let stop = preparing.can_stop.then(|| {
                kit::soft("Cancel")
                    .key("stop-start")
                    .press(|_, _, cx| give_up(cx))
            });
            kit::el("p")
                .key("start")
                .child(preparing.status)
                .children(stop)
        });
        let note = kit::el("div.start-note").children(starts(cx));
        let row = cx.model().nav.read(cx).chat().cloned();
        let row = row.and_then(|id| cx.model().workspace.read(cx).row(&id).cloned());
        let head = kit::el("header").children(row.and_then(|row| chip(&row, cx)));
        let whole = kit::page(cx).child(head).child(note).children(said);
        let whole = whole.child(kit::soft("After").key("after").press(|_, _, _| {}));
        over.into_iter()
            .fold(whole, |whole, over| whole.put(over))
            .into_any_element()
    });
    Opened { staged, cx }
}

/// Answers requests about repositories as usual, but for those \`given\` names, whose answer is an
/// error where it is text.
fn answers(staged: &Staged, given: Value) {
    staged.answers("manage_repository", move |asked| {
        let request = &asked["request"];
        let op = request["op"].as_str().unwrap_or_default();
        let changes = request["changes"].as_str().unwrap_or_default();
        let known = [format!("{op} {changes}"), op.to_owned()];
        if let Some(given) = known.iter().find_map(|name| given.get(name.trim())) {
            return match given.as_str() {
                Some(error) => Err(error.to_owned()),
                None => Ok(given.clone()),
            };
        }
        Ok(match op {
            "branches" => repository(),
            "create" => {
                let name = request["name"].as_str().unwrap();
                json!({ "path": format!(r"C:\data\{name}-1a2b3c"),
                    "branch": format!("agent-studio/{name}-1a2b3c"), "base": request["branch"] })
            }
            "switch" => json!({ "result": "done" }),
            "inspect" => json!({ "files": 0, "commits": 0, "kept": false }),
            _ => Value::Null,
        })
    });
}

/// Has a switch put the folder on its branch, as git does. Answers what the folder is on, for a test to
/// put it elsewhere as well.
fn moves(staged: &Staged) -> Arc<Mutex<String>> {
    let current = Arc::new(Mutex::new("main".to_owned()));
    let on = current.clone();
    staged.answers("manage_repository", move |asked| {
        let (request, mut on) = (&asked["request"], on.lock().unwrap());
        Ok(match request["op"].as_str() {
            Some("branches") => {
                let mut repository = repository();
                repository["current"] = on.as_str().into();
                repository
            }
            Some("switch") => {
                *on = request["branch"].as_str().unwrap().to_owned();
                json!({ "result": "done" })
            }
            _ => Value::Null,
        })
    });
    current
}

type Told = Rc<RefCell<Option<Result<Option<Prepared>, String>>>>;

impl Opened<'_> {
    /// What was asked about repositories so far with this `op`.
    fn calls(&self, op: &str) -> Vec<Value> {
        let asked = self.staged.asked("manage_repository").into_iter();
        let requests = asked.map(|asked| asked["request"].clone());
        requests.filter(|request| request["op"] == op).collect()
    }

    /// Asks for the start of the new chat, as its message `text` is sent.
    fn prepares(&mut self, text: &str) -> Told {
        let told = Told::default();
        let tell = told.clone();
        self.cx.update(|_, cx| {
            let prepared = prepare(text, cx);
            cx.spawn(async move |_| *tell.borrow_mut() = Some(prepared.await))
                .detach();
        });
        settle(self.cx);
        told
    }

    fn scratch(&mut self) -> crate::model::Scratch {
        let scratch = self
            .cx
            .update(|_, cx| cx.model().next.read(cx).scratch().cloned());
        scratch.expect("a new chat is written")
    }

    fn shows(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    fn keys(&mut self, pressed: &str) {
        keys(pressed, self.cx);
    }

    fn changes(&mut self, change: impl FnOnce(&mut crate::model::Scratch)) {
        let id = self.scratch().id;
        self.cx.update(|_, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.change_scratch(&id, change, cx));
        });
        settle(self.cx);
    }

    /// Goes to a new chat in a folder this window has read nothing of yet, whose computer does not answer
    /// before it is let to. `keep` sets what is known of the folder by its key.
    fn in_an_unread_folder(
        &mut self,
        keep: impl FnOnce(&mut Map<String, Value>, String),
    ) -> SharedString {
        let folder = Location {
            computer_id: "pc".into(),
            environment_id: "win".into(),
            path: r"C:\Projects\atlas".into(),
            ..Location::default()
        };
        let (key, path) = (folder.key(), folder.path.clone());
        self.staged.holds("manage_repository");
        self.cx.update(|_, cx| {
            let model = cx.model().clone();
            model.workspace.update(cx, |workspace, cx| {
                workspace.change_settings(|raw| keep(raw, key), cx);
            });
            let start = Start {
                location: Some(folder),
                ..Start::default()
            };
            model.next.update(cx, |next, cx| next.start(start, cx));
        });
        settle(self.cx);
        assert!(!self.shows("start/branch"));
        path
    }

    /// Goes to another new chat.
    fn another(&mut self) {
        self.cx.update(|_, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.start(Start::default(), cx));
        });
        settle(self.cx);
    }

    /// Its user comes back to the window, where the folder may have been put elsewhere meanwhile.
    fn comes_back(&mut self) {
        self.cx.update(|_, cx| look_again(cx));
        settle(self.cx);
    }

    fn chooses(&mut self, branch: &str) {
        self.click("start/branch");
        self.click(&format!("menu/{branch}"));
    }

    /// Where the new chat shown starts, as its button says.
    fn starts(&mut self) -> String {
        let mut told = described(self.cx).into_iter();
        let says = |told: &String| {
            let mut begins = ["A worktree from ", "On ", "At "].into_iter();
            begins.any(|begins| told.starts_with(begins))
        };
        told.find(says).expect("a new chat says where it starts")
    }

    /// The branch last chosen for a new chat in the folder, as it is saved.
    fn last(&mut self) -> Value {
        self.cx.update(|_, cx| {
            let settings = cx.model().workspace.read(cx).settings();
            let folders = &settings.raw()["preferences"]["branchByFolder"];
            folders[r"pc/win/win/C:\Projects\studio"].clone()
        })
    }

    fn notice(&mut self) -> Option<String> {
        let told = self
            .cx
            .update(|_, cx| cx.model().nav.read(cx).notice().cloned());
        told.map(|told| told.to_string())
    }
}

/// What a start answered: where, or none for one given up.
#[track_caller]
fn answered(told: &Told) -> Result<Option<Prepared>, String> {
    told.borrow_mut().take().expect("it answered")
}

#[gpui_kit::test]
fn a_new_chat_starts_in_a_worktree_made_from_the_branch_chosen(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    // Sent as it is, it starts in its folder and asks nothing of its repository.
    let plain = answered(&app.prepares("Hello")).unwrap().unwrap();
    assert_eq!((&plain.id, &*plain.location.path), (&None, STUDIO));
    assert_eq!(plain.worktree, None);

    app.click("start/worktree");
    assert_eq!(app.scratch().worktree, Some(true));
    app.click("start/branch");
    assert!(app.shows("menu/main") && app.shows("menu/fix-login"));
    app.click("menu/develop");
    assert!(!app.shows("menu"));
    assert_eq!(app.scratch().branch.as_deref(), Some("develop"));
    assert!(app.calls("create").is_empty() && app.calls("switch").is_empty());

    let start = answered(&app.prepares("Fix the login page, please!"));
    let start = start.unwrap().unwrap();
    let made = app.calls("create");
    let id = start.id.clone().unwrap();
    assert_eq!(
        made,
        [
            json!({ "op": "create", "id": id, "path": STUDIO, "branch": "develop",
            "name": "fix-the-login-page-please" })
        ]
    );
    let path = r"C:\data\fix-the-login-page-please-1a2b3c";
    assert_eq!(start.location.path, path);
    let worktree = start.worktree.unwrap();
    assert_eq!(worktree.id, Some(id));
    assert_eq!(
        (&*worktree.folder, &*worktree.base.unwrap()),
        (STUDIO, "develop")
    );
    assert_eq!(
        worktree.branch,
        "agent-studio/fix-the-login-page-please-1a2b3c"
    );

    // The next new chat in that folder starts from the branch last chosen there, in a worktree as
    // well, and chose neither itself.
    app.another();
    let next = app.scratch();
    assert_eq!((next.worktree, next.branch), (None, None));
    assert_eq!(app.starts(), "A worktree from develop");
    let start = answered(&app.prepares("Again")).unwrap().unwrap();
    assert!(start.worktree.is_some());
    assert_eq!(app.calls("create")[1]["branch"], "develop");
    assert_eq!(app.last(), json!({ "branch": "develop", "on": "main" }));
    // Another folder has choices of its own.
    app.cx.update(|_, cx| {
        let folders = cx.model().workspace.read(cx);
        let folders = folders.settings().preferences.worktree_folders.clone();
        assert_eq!(folders.unwrap(), [r"pc/win/win/C:\Projects\studio"]);
    });
}

#[gpui_kit::test]
fn a_folder_is_put_on_another_branch_with_its_changes_stashed_or_not(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    let in_the_way = json!({ "result": "changes", "files": 2, "additions": 14, "deletions": 3 });
    answers(
        &app.staged,
        json!({ "switch": in_the_way, "switch stash": { "result": "done" } }),
    );
    app.click("start/branch");
    app.click("menu/develop");
    let told = app.prepares("Look around");
    assert!(app.shows("switch-branch") && told.borrow().is_none());
    // Giving up starts nothing.
    app.click("switch-branch/close");
    assert!(!app.shows("switch-branch"));
    assert_eq!(answered(&told), Ok(None));
    assert_eq!(app.scratch().branch.as_deref(), Some("develop"));
    // The folder is where it was, and is to go there still.
    assert_eq!(app.last(), json!({ "branch": "develop", "on": "main" }));

    // Discarding is confirmed once more.
    let told = app.prepares("Look around");
    app.click("discard");
    assert!(app.shows("sure") && app.calls("switch").len() == 2);
    app.keys("escape");
    assert!(!app.shows("sure") && app.shows("switch-branch"));
    app.click("stash");
    assert!(!app.shows("switch-branch"));
    let start = answered(&told).unwrap().unwrap();
    assert_eq!((&*start.location.path, start.worktree), (STUDIO, None));
    assert_eq!(app.last(), json!({ "branch": "develop" }), "it is there");
    let handled: Vec<Value> = app
        .calls("switch")
        .iter()
        .map(|call| call["changes"].clone())
        .collect();
    assert_eq!(handled, [Value::Null, Value::Null, json!("stash")]);
}

#[gpui_kit::test]
fn without_a_worktree_a_new_chat_puts_its_folder_on_the_branch_last_chosen_as_well(
    cx: &mut TestAppContext,
) {
    let mut app = open(vec![], cx);
    let folder = moves(&app.staged);
    app.click("start/worktree");
    app.chooses("develop");
    app.another();
    assert_eq!(app.starts(), "A worktree from develop");
    // Turning Worktree off leaves the branch as it is, and the message puts the folder on it.
    app.click("start/worktree");
    assert_eq!(app.starts(), "On develop");
    let start = answered(&app.prepares("In the folder")).unwrap().unwrap();
    assert_eq!((&*start.location.path, start.worktree), (STUDIO, None));
    let switched = json!({ "op": "switch", "path": STUDIO, "branch": "develop" });
    assert_eq!(app.calls("switch"), [switched]);
    assert_eq!(app.last(), json!({ "branch": "develop" }), "it is there");

    // The folder goes on from wherever somebody puts it next, and nothing is asked of it for that.
    app.another();
    assert_eq!(app.starts(), "On develop");
    *folder.lock().unwrap() = "main".into();
    app.comes_back();
    assert_eq!(app.starts(), "On main");
    let read = app.calls("branches").len();
    let start = answered(&app.prepares("Where it is now")).unwrap().unwrap();
    assert_eq!((&*start.location.path, start.worktree), (STUDIO, None));
    assert_eq!(app.calls("branches").len(), read);
    assert_eq!(app.calls("switch").len(), 1);
    // A worktree is made from the last one chosen all the same.
    app.another();
    app.click("start/worktree");
    assert_eq!(app.starts(), "A worktree from develop");
    app.click("start/worktree");
    assert_eq!(app.starts(), "On main");

    // One chosen without a worktree is the next chat's too, also where the first was left before
    // anything was written, until somebody puts the folder elsewhere.
    app.chooses("develop");
    assert_eq!(app.last(), json!({ "branch": "develop", "on": "main" }));
    app.another();
    assert_eq!(app.starts(), "On develop");
    *folder.lock().unwrap() = "feature/search".into();
    app.comes_back();
    assert_eq!(app.starts(), "On feature/search");
}

#[gpui_kit::test]
fn a_message_sent_before_the_repository_was_read_waits_for_where_its_chat_starts(
    cx: &mut TestAppContext,
) {
    let mut app = open(vec![], cx);
    let folder = moves(&app.staged);
    let path = app.in_an_unread_folder(|raw, key| {
        let last = json!({ "branch": "develop", "on": "main" });
        raw["preferences"]["branchByFolder"] = json!({ key: last });
    });
    let told = app.prepares("At once");
    assert!(told.borrow().is_none(), "it waits for the reading");
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    let start = answered(&told).unwrap().unwrap();
    assert_eq!((&start.location.path, start.worktree), (&path, None));
    let switched = json!({ "op": "switch", "path": path, "branch": "develop" });
    assert_eq!(app.calls("switch"), [switched]);
    assert_eq!(*folder.lock().unwrap(), "develop");
}

/// The chat shows as it is sent, and its worktree is made as its first reply begins.
#[gpui_kit::test]
fn a_new_chat_starts_at_once_where_its_worktree_is_to_be(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    answers(&app.staged, json!({ "branches": telling() }));
    app.comes_back();
    app.click("start/worktree");
    // Its start is known before anything else goes on in the window, and nobody is asked for it.
    let starts = |app: &mut Opened| {
        let asked = app.staged.asked("manage_repository").len();
        let text = "Fix the login page, please!";
        let start = app.cx.update(|_, cx| prepare(text, cx).now_or_never());
        settle(app.cx);
        assert_eq!(app.staged.asked("manage_repository").len(), asked);
        start.expect("it waits for nothing").unwrap().unwrap()
    };
    let goes = |start: Prepared, base: Option<&str>| {
        let id = start.id.unwrap();
        let called = format!("fix-the-login-page-please-{}", &id.replace('-', "")[..6]);
        let path = format!(r"D:\trees\studio\{called}\app");
        assert_eq!(start.location.path, path);
        assert_eq!(start.location.environment_id, "win");
        let own = Worktree {
            id: Some(id),
            folder: STUDIO.into(),
            branch: format!("agent-studio/{called}").into(),
            base: base.map(|base| base.to_owned().into()),
        };
        assert_eq!(start.worktree, Some(own));
    };
    goes(starts(&mut app), Some("main"));
    app.chooses("develop");
    goes(starts(&mut app), Some("develop"));
    assert!(app.cx.update(|_, cx| preparing(cx)).is_none());
    // A folder on no branch gives its commit.
    app.another();
    let mut loose = telling();
    (loose["current"], loose["commit"]) = (Value::Null, "a1b2c3d".into());
    loose["branches"] = json!([{ "name": "main" }]);
    answers(&app.staged, json!({ "branches": loose }));
    app.comes_back();
    goes(starts(&mut app), None);
}

#[gpui_kit::test]
fn a_worktree_chosen_is_not_passed_over_where_its_folder_was_yet_to_be_read(
    cx: &mut TestAppContext,
) {
    let mut app = open(vec![], cx);
    let folder = app.in_an_unread_folder(|raw, key| {
        raw["preferences"]["worktreeFolders"] = json!([key]);
    });
    // Its repository cannot be read, twice: it does not start without the worktree, and says why.
    let told = app.prepares("At once");
    let why = "Git is not installed on this computer.";
    for _ in 0..2 {
        assert!(told.borrow().is_none(), "it waits for the reading");
        app.staged.release("manage_repository", Err(why.into()));
        settle(app.cx);
    }
    assert_eq!(answered(&told), Err(why.into()));
    assert!(app.cx.update(|_, cx| preparing(cx)).is_none());
    // Once it can, that is all its start waits for.
    let told = app.prepares("At once");
    app.staged.release("manage_repository", Ok(telling()));
    settle(app.cx);
    let start = answered(&told).unwrap().unwrap();
    assert!(start.location.path.starts_with(r"D:\trees\studio\at-once-"));
    assert_eq!(start.worktree.unwrap().folder, folder);
    assert!(app.calls("create").is_empty());
}

/// Settings has worktrees kept in another folder, and this one cannot be read again just then: its branches show as they
/// were. The folder is put on none by that and no worktree is made, and the message says why it stays.
#[gpui_kit::test]
fn the_branch_last_chosen_holds_as_worktrees_go_elsewhere(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.chooses("develop");
    app.another();
    answers(&app.staged, json!({ "branches": "Git did not answer." }));
    app.cx.update(|_, cx| moved(cx));
    settle(app.cx);
    assert_eq!(app.starts(), "On develop");
    let start = answered(&app.prepares("In the folder"));
    assert_eq!(start, Err("Git did not answer.".into()));
    assert!(app.calls("switch").is_empty());
    app.another();
    app.click("start/worktree");
    let start = answered(&app.prepares("Fix it"));
    assert_eq!(start, Err("Git did not answer.".into()));
    assert!(app.calls("create").is_empty());
    answers(&app.staged, json!({}));
    let start = answered(&app.prepares("Fix it")).unwrap().unwrap();
    assert_eq!(app.calls("create")[0]["branch"], "develop");
    assert_eq!(start.location.path, r"C:\data\fix-it-1a2b3c");
}

#[gpui_kit::test]
fn a_folder_put_elsewhere_before_it_was_read_stays_there(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    let folder = moves(&app.staged);
    app.chooses("develop");
    app.another();
    assert_eq!(app.starts(), "On develop");
    // Its user has not come back to the window, which shows where it was.
    *folder.lock().unwrap() = "feature/search".into();
    let start = answered(&app.prepares("Now")).unwrap().unwrap();
    assert_eq!((&*start.location.path, start.worktree), (STUDIO, None));
    assert!(app.calls("switch").is_empty());
}

#[gpui_kit::test]
fn a_draft_goes_on_from_the_branch_it_began_with_whatever_other_chats_choose(
    cx: &mut TestAppContext,
) {
    let mut app = open(vec![], cx);
    app.click("start/worktree");
    app.chooses("develop");
    app.another();
    app.changes(|scratch| scratch.filled = true);
    let draft = app.scratch().id;
    app.another();
    app.chooses("feature/search");
    app.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.open(&draft, How::Here, cx));
    });
    settle(app.cx);
    assert_eq!(app.starts(), "A worktree from develop");
    answered(&app.prepares("Later")).unwrap().unwrap();
    assert_eq!(app.calls("create")[0]["branch"], "develop");
    // The next new chat has the one chosen last.
    app.another();
    assert_eq!(app.starts(), "A worktree from feature/search");
}

#[gpui_kit::test]
fn chats_replying_in_the_folder_are_named_before_its_branch_changes(cx: &mut TestAppContext) {
    let mut app = open(vec![chat("busy", STUDIO, None, true)], cx);
    app.changes(|scratch| scratch.branch = Some("develop".into()));
    let told = app.prepares("Work there");
    assert!(app.shows("switch") && app.calls("switch").is_empty());
    // What the folder holds is learned as it is switched.
    let in_the_way = json!({ "result": "changes", "files": 1, "additions": 1, "deletions": 0 });
    let refused = "Git: cannot lock the index";
    answers(
        &app.staged,
        json!({ "switch": in_the_way, "switch commit": refused }),
    );
    app.click("switch");
    app.click("commit");
    assert!(app.shows("commit") && told.borrow().is_none());
    answers(&app.staged, json!({}));
    app.click("commit");
    assert_eq!(answered(&told).unwrap().unwrap().location.path, STUDIO);
}

#[gpui_kit::test]
fn a_branch_another_worktree_has_is_worked_on_there(cx: &mut TestAppContext) {
    let mut app = open(vec![chat("busy", STUDIO, None, true)], cx);
    let there = r"C:\Projects\studio-login";
    answers(
        &app.staged,
        json!({ "switch": { "result": "elsewhere", "path": there } }),
    );
    app.changes(|scratch| scratch.branch = Some("fix-login".into()));
    // The folder stays as it is, so who replies there is not asked about.
    let start = answered(&app.prepares("Go on with it")).unwrap().unwrap();
    assert_eq!(start.location.path, there);
    let worktree = start.worktree.unwrap();
    // It is the user's own, which deleting the chat leaves alone.
    assert_eq!((worktree.id, worktree.base), (None, None));
    assert_eq!(
        (&*worktree.folder, &*worktree.branch),
        (STUDIO, "fix-login")
    );
    // One Agent Studio makes for another chat is shared with that.
    app.another();
    let of = json!({ "result": "elsewhere", "path": there, "id": "w1", "base": "develop" });
    answers(&app.staged, json!({ "switch": of }));
    app.changes(|scratch| scratch.branch = Some("fix-login".into()));
    let start = answered(&app.prepares("Go on with it")).unwrap().unwrap();
    let worktree = start.worktree.unwrap();
    assert_eq!(worktree.id.as_deref(), Some("w1"));
    assert_eq!(worktree.base.as_deref(), Some("develop"));
}

#[gpui_kit::test]
fn a_start_that_fails_says_why_and_one_given_up_leaves_nothing(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.changes(|scratch| scratch.worktree = Some(true));
    answers(
        &app.staged,
        json!({ "create": "Git: no space left on device" }),
    );
    let told = app.prepares("Fix the parser");
    assert_eq!(answered(&told), Err("Git: no space left on device".into()));

    // While it is made the message waits, and Cancel takes it back at once.
    answers(&app.staged, json!({}));
    app.staged.holds("manage_repository");
    let told = app.prepares("Fix the parser");
    let reads = |app: &mut Opened| {
        // Its computer does not say before where a worktree goes: what it says is read first.
        app.staged.release("manage_repository", Ok(repository()));
        settle(app.cx);
    };
    reads(&mut app);
    assert_eq!(app.calls("create").len(), 2);
    let preparing = app.cx.update(|_, cx| preparing(cx)).unwrap();
    assert_eq!(&*preparing.status, "Making the worktree…");
    assert!(preparing.can_stop);
    app.click("start/branch");
    assert!(!app.shows("menu"), "its branch no longer changes");
    app.click("stop-start");
    assert_eq!(answered(&told), Ok(None));
    assert_eq!(app.cx.update(|_, cx| super::preparing(cx)), None);
    assert!(app.calls("remove").is_empty());
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    // What was made meanwhile goes.
    let given_up = app.calls("create")[1]["id"].clone();
    assert_eq!(
        app.calls("remove"),
        [json!({ "op": "remove", "id": given_up, "discard": true, "forget": true })]
    );
    // One given up before that has none made.
    app.staged.holds("manage_repository");
    let told = app.prepares("Fix the parser");
    app.click("stop-start");
    assert_eq!(answered(&told), Ok(None));
    reads(&mut app);
    assert_eq!(app.calls("create").len(), 2);
}

#[gpui_kit::test]
fn a_new_chat_discarded_while_it_is_prepared_starts_nothing(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.changes(|scratch| {
        scratch.worktree = Some(true);
        scratch.filled = true;
    });
    app.staged.holds("manage_repository");
    let told = app.prepares("Second chat");
    let id = app.scratch().id;
    app.staged.release("manage_repository", Ok(repository()));
    settle(app.cx);
    assert_eq!(app.calls("create").len(), 1);
    // Its user goes to another new chat meanwhile, where nothing is being prepared.
    app.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.start(Start::default(), cx));
    });
    settle(app.cx);
    assert!(app.cx.update(|_, cx| preparing(cx)).is_none() && told.borrow().is_none());
    app.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.drop_scratch(&id, cx));
    });
    settle(app.cx);
    assert_eq!(answered(&told), Ok(None));
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    assert_eq!(app.calls("remove").len(), 1);
}

#[gpui_kit::test]
fn only_a_new_chat_in_a_git_repository_has_them(cx: &mut TestAppContext) {
    let mut app = open(
        vec![chat("apart", r"C:\data\fix-1a2b3c", Some("w1"), false)],
        cx,
    );
    assert!(app.shows("start/branch"));
    // The folder stopped being one, which coming back to the window shows.
    answers(
        &app.staged,
        json!({ "branches": { "repository": false, "branches": [] } }),
    );
    // As the message box does once its user comes back to the window.
    app.cx.update(|_, cx| look_again(cx));
    settle(app.cx);
    assert!(!app.shows("start/branch"));
    answers(&app.staged, json!({}));
    // As the message box does once its user comes back to the window.
    app.cx.update(|_, cx| look_again(cx));
    settle(app.cx);
    assert!(app.shows("start/branch"));
    // A chat that began has none, and one in no folder neither.
    app.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("apart".into()), cx));
    });
    settle(app.cx);
    assert!(!app.shows("start/branch"));
    app.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            next.start(
                Start {
                    computer: Some("pc".into()),
                    ..Start::default()
                },
                cx,
            )
        });
    });
    settle(app.cx);
    assert!(!app.shows("start/worktree") && !app.shows("start/branch"));
}

#[gpui_kit::test]
fn the_keys_go_through_the_branches_into_worktree_and_on(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.keys("tab");
    assert_eq!(focused(app.cx).as_deref(), Some("start/branch"));
    // The field of its menu has the keyboard, and finds what is typed.
    app.keys("enter");
    app.cx.simulate_input("dev");
    settle(app.cx);
    assert!(app.shows("menu/develop") && !app.shows("menu/main"));
    app.keys("escape");
    assert!(!app.shows("menu"));
    assert_eq!(focused(app.cx).as_deref(), Some("start/branch"));
    app.keys("tab space");
    assert_eq!(app.scratch().worktree, Some(true));
    app.keys("tab");
    assert_eq!(focused(app.cx).as_deref(), Some("after"));
}

#[gpui_kit::test]
fn the_first_branch_found_is_taken_by_enter(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.click("start/branch");
    app.cx.simulate_input("sea");
    settle(app.cx);
    assert!(app.shows("menu/feature/search"));
    assert!(!app.shows("menu/main"));
    app.keys("enter");
    assert!(!app.shows("menu"));
    assert_eq!(app.scratch().branch.as_deref(), Some("feature/search"));
}

#[gpui_kit::test]
fn a_new_chat_can_start_on_a_branch_that_is_made_for_it(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.click("start/branch");
    // One that was looked for and is none is made under those words.
    app.cx.simulate_input("sea");
    settle(app.cx);
    assert!(app.shows("menu/New branch"), "there is one like it");
    app.cx.simulate_input(" wind");
    settle(app.cx);
    assert!(!app.shows("menu/feature/search"));
    app.click("menu/New branch “sea wind”");
    let begun = app.calls("branch");
    assert_eq!(
        (&begun[0]["path"], &begun[0]["name"]),
        (&json!(STUDIO), &json!("sea-wind"))
    );
    assert_eq!(app.scratch().branch.as_deref(), Some("sea-wind"));
    // The folder is on it already: nothing is left for another chat to put it on.
    assert_eq!(app.last(), json!({ "branch": "sea-wind" }));
    // Or its maker names it.
    app.click("start/branch");
    app.click("menu/New branch");
    app.cx.simulate_input("moon");
    settle(app.cx);
    app.click("name/yes");
    assert_eq!(app.calls("branch")[1]["name"], "moon");
    assert_eq!(app.scratch().branch.as_deref(), Some("moon"));
}

#[gpui_kit::test]
fn a_worktree_is_removed_while_its_chat_stays(cx: &mut TestAppContext) {
    let path = r"C:\data\fix-1a2b3c";
    let chats = vec![
        chat("mine", path, Some("w1"), false),
        chat("fork", path, Some("w1"), false),
        chat("busy", r"C:\data\other-1a2b3c", Some("w2"), true),
        chat("plain", STUDIO, None, false),
    ];
    let mut app = open(chats, cx);
    let can = app
        .cx
        .update(|_, cx| ["mine", "busy", "plain"].map(|chat| removable(chat, cx)));
    assert_eq!(can, [Some(true), Some(false), None]);
    let held = |mark: &str| json!({ "files": 1, "commits": 2, "kept": true, "mark": mark });
    answers(
        &app.staged,
        json!({ "inspect": held("a-0"), "remove": "Something still uses it." }),
    );
    app.cx.update(|_, cx| ask_to_remove(&"mine".into(), cx));
    settle(app.cx);
    app.click("remove");
    assert!(app.shows("remove-worktree"), "it says why it could not");
    // The CLIs of every chat there were let go of first.
    let released = app.staged.asked("release_conversation");
    assert_eq!(released.len(), 2);
    // Each time it goes with what the question told of, which is asked anew after a refusal.
    answers(
        &app.staged,
        json!({ "inspect": held("b-0"), "remove": "It holds work." }),
    );
    app.click("remove");
    answers(&app.staged, json!({ "inspect": held("c-0") }));
    app.click("remove");
    assert!(!app.shows("remove-worktree"));
    let removed = ["a-0", "a-0", "b-0"].map(|told| {
        json!({ "op": "remove", "id": "w1", "discard": true, "forget": false, "told": told })
    });
    assert_eq!(app.calls("remove"), removed);
    // Nothing compacts the idle chats now, which would make the worktree again.
    let usage = |id: &str| app.staged.chat(id).unwrap()["messages"][1]["usage"].clone();
    assert_eq!(usage("mine"), json!({ "contextInput": 250000 }));
    assert_eq!(usage("fork"), json!({ "contextInput": 250000 }));
    assert!(usage("busy")["cache"].is_object());
}

#[gpui_kit::test]
fn the_worktree_of_deleted_chats_goes_with_the_last_of_them(cx: &mut TestAppContext) {
    let path = r"C:\data\fix-1a2b3c";
    let chats = vec![
        chat("mine", path, Some("w1"), false),
        chat("fork", path, Some("w1"), false),
        chat("other", r"C:\data\other-1a2b3c", Some("w2"), false),
        chat("elsewhere", r"C:\data\third-1a2b3c", Some("w3"), false),
    ];
    let mut app = open(chats, cx);
    let remove = |app: &mut Opened, chat: &'static str| {
        app.cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                workspace.remove_chats(&[chat.into()], cx)
            });
        });
        settle(app.cx);
    };
    // It stays while another chat works in it, which the question does not name it for.
    let asked = app.cx.update(|_, cx| held_by("mine", &[], cx).is_some());
    assert!(!asked);
    let both = app
        .cx
        .update(|_, cx| held_by("mine", &["fork".into()], cx).is_some());
    assert!(both, "deleted together they take it along");
    let seen = Held {
        files: 3,
        kept: true,
        mark: Some("a-0".into()),
        ..Held::default()
    };
    let told = seen.clone();
    app.cx
        .update(|_, cx| deleting(&"mine".into(), Some(told), cx));
    remove(&mut app, "mine");
    assert!(app.calls("remove").is_empty());
    app.cx
        .update(|_, cx| deleting(&"fork".into(), Some(seen), cx));
    remove(&mut app, "fork");
    assert_eq!(
        app.calls("remove"),
        [json!({ "op": "remove", "id": "w1", "discard": true, "forget": true, "told": "a-0" })]
    );
    // One that came to hold work is kept, and said to be.
    let refused = "It holds work that is not committed.";
    answers(&app.staged, json!({ "remove": refused }));
    app.cx.update(|_, cx| deleting(&"other".into(), None, cx));
    remove(&mut app, "other");
    assert_eq!(app.calls("remove")[1]["discard"], false);
    let told = format!("The worktree of “Chat other” was kept: {refused}");
    assert_eq!(app.notice(), Some(told));
    // Nobody was asked about one deleted on another device: it goes only empty, without a word.
    app.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.dismiss(cx));
    });
    remove(&mut app, "elsewhere");
    assert_eq!(app.calls("remove")[2]["discard"], false);
    assert_eq!(app.notice(), None);
}

#[test]
fn a_mention_s_file_is_the_worktree_s() {
    let mention = Mention {
        kind: "file".into(),
        name: "other.ts".into(),
        path: format!(r"{STUDIO}\src\other.ts").into(),
        token: "@src/other.ts".into(),
    };
    let moved = moved_mentions(&[mention], STUDIO, r"C:\data\read-1a2b3c");
    assert_eq!(moved[0].path, r"C:\data\read-1a2b3c\src\other.ts");
}

/// What the device keeps of the folder every chat here works in, once that was read.
const LAST: &str = r#"{"pc/win/win/C:\\Projects\\studio":{"repository":true,"current":"develop","default":"main","branches":[{"name":"develop"},{"name":"main"}]}}"#;

/// The place shown before stands until the branch is read, but only the first time ever.
#[gpui_kit::test]
fn a_branch_read_once_is_kept_for_the_next_start(cx: &mut TestAppContext) {
    let held = |staged: &Staged| staged.holds("manage_repository");
    let app = open_with(vec![chat("one", STUDIO, None, false)], json!({}), held, cx);
    let one = Place::Chat("one".into());
    let mut awaited = |place: &Place| app.cx.update(|_, cx| super::awaits(place, cx));
    assert!(awaited(&one) && awaited(&Place::NewChat));
    let mut read = repository();
    read["current"] = "develop".into();
    // The chat asks, and the new one.
    for _ in 0..2 {
        app.staged.release("manage_repository", Ok(read.clone()));
    }
    settle(app.cx);
    let mut awaited = |place: &Place| app.cx.update(|_, cx| super::awaits(place, cx));
    assert!(!awaited(&one) && !awaited(&Place::NewChat));
    let last: Value = serde_json::from_str(LAST).unwrap();
    let key = last.as_object().unwrap().keys().next().unwrap().clone();
    let kept = app.cx.update(|_, cx| {
        let device = cx.model().device.read(cx);
        serde_json::from_str::<Value>(device.get(kept::KEPT).unwrap()).unwrap()
    });
    assert_eq!(kept[&key]["current"], "develop");
    let names = |kept: &Value| -> Vec<String> {
        let branches = kept[&key]["branches"].as_array().unwrap().iter();
        branches
            .map(|branch| branch["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&kept), ["develop", "main"], "those it shows at once");
    // The one a new chat starts from is chosen, and shows as the app starts again.
    app.cx
        .update(|_, cx| super::Starts::choose_branch("feature/search".into(), cx));
    settle(app.cx);
    let kept = app.cx.update(|_, cx| {
        let device = cx.model().device.read(cx);
        serde_json::from_str::<Value>(device.get(kept::KEPT).unwrap()).unwrap()
    });
    assert_eq!(names(&kept), ["feature/search", "develop", "main"]);
}

#[gpui_kit::test]
fn a_branch_kept_shows_before_the_folder_is_read(cx: &mut TestAppContext) {
    let held = |staged: &Staged| staged.holds("manage_repository");
    let device = json!({ kept::KEPT: LAST });
    let mut app = open_with(vec![chat("one", STUDIO, None, false)], device, held, cx);
    let one = Place::Chat("one".into());
    let awaited = app
        .cx
        .update(|_, cx| super::awaits(&one, cx) || super::awaits(&Place::NewChat, cx));
    assert!(!awaited);
    assert!(app.shows("start/branch"));
    app.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(one, cx));
    });
    settle(app.cx);
    assert!(app.shows("branch"));
    // One that cannot be read now shows as it was, and is waited for by no chat.
    app.staged
        .release("manage_repository", Err("The computer is offline.".into()));
    settle(app.cx);
    assert!(app.shows("branch"));
}

#[gpui_kit::test]
fn a_chat_s_branch_stands_in_its_head_and_is_changed_there(cx: &mut TestAppContext) {
    let chats = vec![
        chat("one", STUDIO, None, false),
        chat("busy", STUDIO, None, true),
        chat("tree", r"C:\data\tree", Some("tree"), false),
    ];
    let mut app = open(chats, cx);
    let shows = |id: &str, app: &mut Opened| {
        let place = Place::Chat(id.to_owned().into());
        app.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place, cx));
        });
        settle(app.cx);
    };
    let on = |branch: &str| {
        let mut on = repository();
        on["current"] = branch.into();
        json!({ "branches": on })
    };
    // The repository's main branch says nothing of itself. The folder is looked at once.
    let before = app.calls("branches").len();
    shows("one", &mut app);
    assert!(!app.shows("branch"));
    assert_eq!(app.calls("branches").len(), before + 1);
    settle(app.cx);
    assert_eq!(app.calls("branches").len(), before + 1);
    // Another does, once a reply that put the folder on it ended.
    answers(&app.staged, on("develop"));
    app.staged.ends("busy-run", "complete");
    shows("busy", &mut app);
    assert!(app.shows("branch"));
    // It can go on in a worktree of its own, which its next message works in.
    app.click("branch");
    app.click("menu/Move to a worktree");
    let made = &app.calls("create")[0];
    assert_eq!(
        (&made["id"], &made["path"], &made["name"]),
        (&json!("busy"), &json!(STUDIO), &json!("chat-busy"))
    );
    let moved = app.staged.chat("busy").unwrap();
    assert_eq!(moved["location"]["path"], r"C:\data\chat-busy-1a2b3c");
    assert_eq!(moved["worktree"]["folder"], STUDIO);
    assert_eq!(moved["worktree"]["branch"], "agent-studio/chat-busy-1a2b3c");
    app.click("branch");
    assert!(!app.shows("menu/Move to a worktree"), "it is in one");
    app.click("menu/main");
    assert!(
        app.shows("switch-branch"),
        "every chat of the folder is told of first"
    );
    answers(&app.staged, on("main"));
    app.click("switch");
    assert_eq!(app.calls("switch")[0]["branch"], "main");
    // A worktree always says so, and another branch can be begun in it.
    assert!(app.shows("branch"));
    shows("tree", &mut app);
    app.click("branch");
    app.cx.simulate_input("night colors");
    settle(app.cx);
    answers(&app.staged, on("night-colors"));
    app.click("menu/New branch “night colors”");
    let begun = &app.calls("branch")[0];
    assert_eq!(
        (&begun["path"], &begun["name"]),
        (&json!(r"C:\data\tree"), &json!("night-colors"))
    );
}

/// A worktree goes to another chat, or is removed, once its chat is finished, unless its user keeps it.
#[gpui_kit::test]
fn a_worktree_is_kept_from_the_menu_of_its_branch(cx: &mut TestAppContext) {
    const KEEP: &str = "menu/Keep this worktree";
    let chats = vec![
        chat("tree", r"C:\data\tree", Some("w1"), false),
        chat("plain", STUDIO, None, false),
    ];
    let mut app = open(chats, cx);
    let answering = |own: Value| {
        let mut on = repository();
        on["current"] = "develop".into();
        json!({ "branches": on, "own": own })
    };
    let opens = |id: &str, app: &mut Opened| {
        let place = Place::Chat(id.to_owned().into());
        app.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place, cx));
        });
        settle(app.cx);
        app.click("branch");
    };
    let goes = json!({ "kept": false, "goes": true, "number": 4 });
    answers(&app.staged, answering(goes));
    opens("tree", &mut app);
    app.click(KEEP);
    let kept = |kept: bool| json!({ "op": "keep", "id": "w1", "kept": kept });
    assert_eq!(app.calls("own"), [json!({ "op": "own", "id": "w1" })]);
    assert_eq!(app.calls("keep"), [kept(true)]);
    // It is asked for each time, since a chat's own can be kept in Settings too, and let go of as it was kept.
    let stays = json!({ "kept": true, "goes": false, "number": 4 });
    answers(&app.staged, answering(stays));
    app.click("branch");
    app.click(KEEP);
    assert_eq!(app.calls("keep"), [kept(true), kept(false)]);
    // Nothing is offered of one that stays by itself, nor by a computer of before.
    let never = json!({ "kept": false, "goes": false, "number": null });
    for own in [never, "It does not know that.".into(), Value::Null] {
        answers(&app.staged, answering(own.clone()));
        app.click("branch");
        assert!(app.shows("menu/Copy the name") && !app.shows(KEEP), "{own}");
        app.keys("escape");
    }
    let asked = app.calls("own").len();
    opens("plain", &mut app);
    assert!(app.shows("menu/Copy the name") && !app.shows(KEEP));
    assert_eq!(app.calls("own").len(), asked);
}

/// The same folder on a device that read it before, on `develop`, whose app does not answer before it is let to.
fn open_again<'a>(
    chats: Vec<Value>,
    cx: &'a mut TestAppContext,
) -> (Opened<'a>, Arc<Mutex<String>>) {
    let mut on = None;
    let held = |staged: &Staged| {
        on = Some(moves(staged));
        staged.holds("manage_repository");
    };
    let app = open_with(chats, json!({ kept::KEPT: LAST }), held, cx);
    (app, on.unwrap())
}

/// What was read last says at once where a chat would start, and only what the folder is on now decides where it does.
#[gpui_kit::test]
fn a_new_chat_starts_by_what_its_folder_is_on_now(cx: &mut TestAppContext) {
    let (mut app, _) = open_again(Vec::new(), cx);
    // The one last chosen here, while the folder was on `main`, where it is again.
    app.cx.update(|_, cx| {
        let model = cx.model().clone();
        model.workspace.update(cx, |workspace, cx| {
            let last = json!({ "branch": "develop", "on": "main" });
            workspace.change_settings(
                |raw| {
                    raw["preferences"]["branchByFolder"] =
                        json!({ r"pc/win/win/C:\Projects\studio": last });
                },
                cx,
            );
        });
    });
    app.another();
    assert_eq!(app.starts(), "On develop", "as it was read last");
    let told = app.prepares("Go");
    assert!(told.borrow().is_none(), "nobody knows where it stands now");
    assert!(app.shows("start"), "and it says that it is on its way");
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    assert_eq!(answered(&told).unwrap().unwrap().location.path, STUDIO);
    let switched = app.calls("switch");
    assert_eq!(switched.len(), 1);
    assert_eq!(switched[0]["branch"], "develop");
}

/// A list that is not read to its end is not one in which a branch is missing, and it is asked for again.
#[gpui_kit::test]
fn a_branch_is_made_only_where_the_list_has_none_by_now(cx: &mut TestAppContext) {
    const NEW: &str = "menu/New branch “fix-login”";
    let chats = vec![chat("one", STUDIO, None, false)];
    let (mut app, on) = open_again(chats, cx);
    *on.lock().unwrap() = "develop".into();
    let seeks = |button: &str, app: &mut Opened| {
        app.click(button);
        assert!(app.shows("menu/develop"), "what is known shows at once");
        app.cx.simulate_input("fix-login");
        settle(app.cx);
    };
    for button in ["start/branch", "branch"] {
        if button == "branch" {
            app.staged.holds("manage_repository");
            app.cx.update(|_, cx| {
                let nav = cx.model().nav.clone();
                nav.update(cx, |nav, cx| nav.go(Place::Chat("one".into()), cx));
            });
            settle(app.cx);
        }
        seeks(button, &mut app);
        assert!(!app.shows(NEW), "{button}: the rest is on its way");
        // A chat's folder was looked at as it came to show, and again as the menu opened.
        for _ in 0..if button == "branch" { 2 } else { 1 } {
            let offline = Err("The computer is offline.".into());
            app.staged.release("manage_repository", offline);
        }
        settle(app.cx);
        assert!(!app.shows(NEW), "{button}: it could not be read");
        assert!(app.shows("menu/again"), "{button}: and it says so");
        app.keys("escape");
        // It is asked for again as the menu opens, and the rest comes where it stands open.
        let before = app.calls("branches").len();
        seeks(button, &mut app);
        assert_eq!(app.calls("branches").len(), before + 1, "{button}");
        app.staged.lets_go("manage_repository");
        settle(app.cx);
        assert!(app.shows("menu/fix-login") && !app.shows(NEW), "{button}");
        // And one that is none of all there are can be made.
        app.cx.simulate_input("-2");
        settle(app.cx);
        assert!(app.shows("menu/New branch “fix-login-2”"), "{button}");
        app.keys("escape");
    }
}

/// The keyboard stays at the branch it is at as the others come.
#[gpui_kit::test]
fn the_branch_the_keyboard_is_at_stays_as_the_rest_comes(cx: &mut TestAppContext) {
    let (mut app, on) = open_again(Vec::new(), cx);
    // Meanwhile another was worked on, which stands before it from now on.
    *on.lock().unwrap() = "fix-login".into();
    app.click("start/branch");
    app.keys("down");
    assert_eq!(focused(app.cx).as_deref(), Some("menu/develop"));
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    assert!(app.shows("menu/feature/search"), "the rest came");
    assert_eq!(focused(app.cx).as_deref(), Some("menu/develop"));
}

/// Its repository without the branch `name`, which somebody removed meanwhile.
fn without(name: &str) -> Value {
    let mut repository = repository();
    let branches = repository["branches"].as_array_mut().unwrap();
    branches.retain(|branch| branch["name"] != name);
    repository
}

/// A branch goes in a terminal while a new chat shows it. The chat starts there or not at all: never on another.
#[gpui_kit::test]
fn a_branch_that_went_is_said_and_nothing_starts_on_another(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    for apart in [false, true] {
        answers(&app.staged, json!({}));
        app.another();
        if apart {
            app.click("start/worktree");
        }
        app.chooses("develop");
        answers(&app.staged, json!({ "branches": without("develop") }));
        let why = answered(&app.prepares("Go")).expect_err("it starts nowhere else");
        assert!(why.contains("develop"), "{why}");
        // It is what this chat asks for still, and what is sent again says the same.
        assert_eq!(app.scratch().branch.as_deref(), Some("develop"));
        assert!(app.starts().ends_with("develop"), "{}", app.starts());
        assert!(answered(&app.prepares("Go")).is_err());
        assert!(app.calls("create").is_empty() && app.calls("switch").is_empty());
        // The next chat was to start there too, until it was known to be gone.
        answers(&app.staged, json!({}));
        app.comes_back();
        app.another();
        assert!(app.starts().ends_with("develop"));
        answers(&app.staged, json!({ "branches": without("develop") }));
        assert!(answered(&app.prepares("Go")).is_err());
        assert!(app.starts().ends_with("main"), "{}", app.starts());
        answered(&app.prepares("Go")).unwrap().unwrap();
        let begun = app.calls("create");
        assert_eq!(begun.len(), usize::from(apart));
        assert!(begun.iter().all(|call| call["branch"] != "develop"));
    }
}

/// What this device keeps of a repository is not all there is of it: a branch that is not among that is none the less the
/// one its user chose.
#[gpui_kit::test]
fn a_chosen_branch_is_not_dropped_where_the_folder_cannot_be_read(cx: &mut TestAppContext) {
    let (mut app, _) = open_again(Vec::new(), cx);
    app.changes(|scratch| {
        (scratch.branch, scratch.worktree) = (Some("feature/search".into()), Some(true));
    });
    let told = app.prepares("Fix it");
    let why = "The computer is offline.";
    // The new chat asked as it came to show, and its start asks for itself.
    for _ in 0..2 {
        assert!(told.borrow().is_none());
        app.staged.release("manage_repository", Err(why.into()));
        settle(app.cx);
    }
    assert_eq!(answered(&told), Err(why.into()));
    assert_eq!(app.calls("create"), Vec::<Value>::new());
    assert_eq!(app.starts(), "A worktree from feature/search");
}

/// The one that is chosen while its folder is read, which `stands` on another branch or not on the one it was read on
/// last, is the next chat's as well, however soon that begins.
fn is_the_next_chat_s_at_once(apart: bool, stands: &str, cx: &mut TestAppContext) {
    let (mut app, on) = open_again(Vec::new(), cx);
    *on.lock().unwrap() = stands.into();
    if apart {
        app.click("start/worktree");
    }
    app.chooses("main");
    app.another();
    assert!(app.starts().ends_with("main"), "{}", app.starts());
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    assert!(app.starts().ends_with("main"), "{}", app.starts());
    assert_eq!(app.last(), json!({ "branch": "main", "on": stands }));
    app.prepares("Go");
    let begun = app.calls(if apart { "create" } else { "switch" });
    assert_eq!(begun.len(), 1);
    assert_eq!(begun[0]["branch"], "main");
}

#[gpui_kit::test]
fn what_is_chosen_is_the_next_chat_s_at_once_in_a_worktree(cx: &mut TestAppContext) {
    is_the_next_chat_s_at_once(true, "develop", cx);
}

#[gpui_kit::test]
fn what_is_chosen_is_the_next_chat_s_at_once_without_one(cx: &mut TestAppContext) {
    is_the_next_chat_s_at_once(false, "develop", cx);
}

#[gpui_kit::test]
fn what_is_chosen_is_the_next_chat_s_wherever_the_folder_was_by_then(cx: &mut TestAppContext) {
    is_the_next_chat_s_at_once(false, "fix-login", cx);
}

/// Opens the branches and has `sprout` made, which its computer does not answer yet.
fn makes_sprout(app: &mut Opened) {
    app.click("start/branch");
    app.cx.simulate_input("sprout");
    settle(app.cx);
    app.staged.holds("manage_repository");
    app.click("menu/New branch “sprout”");
}

/// Its user goes on with another chat while the branch is made, and chooses another for that.
#[gpui_kit::test]
fn a_branch_that_is_made_is_the_chat_s_it_was_made_in(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.changes(|scratch| scratch.filled = true);
    let first = app.scratch().id;
    makes_sprout(&mut app);
    app.another();
    app.chooses("develop");
    app.staged.release("manage_repository", Ok(Value::Null));
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    assert_eq!(app.scratch().branch.as_deref(), Some("develop"));
    assert_eq!(app.starts(), "On develop");
    assert_eq!(app.last()["branch"], "develop", "it was chosen last");
    app.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.open(&first, How::Here, cx));
    });
    settle(app.cx);
    assert_eq!(app.scratch().branch.as_deref(), Some("sprout"));
}

/// What is sent while its branch is made waits for that, and goes nowhere where it is not made.
#[gpui_kit::test]
fn a_message_sent_as_its_branch_is_made_starts_from_that(cx: &mut TestAppContext) {
    let mut app = open(vec![], cx);
    app.click("start/worktree");
    makes_sprout(&mut app);
    let told = app.prepares("Go");
    assert!(told.borrow().is_none(), "it waits for its branch");
    let why = "fatal: cannot lock ref";
    app.staged.release("manage_repository", Err(why.into()));
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    assert_eq!(answered(&told), Err(why.into()));
    assert!(app.calls("create").is_empty());

    makes_sprout(&mut app);
    let told = app.prepares("Go");
    app.staged.release("manage_repository", Ok(Value::Null));
    let mut made = repository();
    made["current"] = "sprout".into();
    let branches = made["branches"].as_array_mut().unwrap();
    branches.push(json!({ "name": "sprout" }));
    answers(&app.staged, json!({ "branches": made }));
    app.staged.lets_go("manage_repository");
    settle(app.cx);
    answered(&told).unwrap().unwrap();
    assert_eq!(app.calls("create")[0]["branch"], "sprout");
}

/// That it was read whole a moment ago says nothing once it cannot be read: another may have made that branch since.
#[gpui_kit::test]
fn none_is_known_to_be_missing_once_its_list_cannot_be_read(cx: &mut TestAppContext) {
    const NEW: &str = "menu/New branch “sprout”";
    let mut app = open(vec![chat("one", STUDIO, None, false)], cx);
    for button in ["start/branch", "branch"] {
        *moves(&app.staged).lock().unwrap() = "develop".into();
        if button == "branch" {
            app.cx.update(|_, cx| {
                let nav = cx.model().nav.clone();
                nav.update(cx, |nav, cx| nav.go(Place::Chat("one".into()), cx));
            });
            settle(app.cx);
        }
        let seeks = |app: &mut Opened| {
            app.click(button);
            app.cx.simulate_input("sprout");
            settle(app.cx);
        };
        seeks(&mut app);
        assert!(app.shows(NEW) && !app.shows("menu/again"), "{button}");
        app.keys("escape");
        // While it is asked for again nobody knows, and that moves nothing.
        app.staged.holds("manage_repository");
        seeks(&mut app);
        assert!(!app.shows(NEW), "{button}: it is asked for");
        assert!(!app.shows("branches/come"), "{button}: all are there");
        app.staged.lets_go("manage_repository");
        settle(app.cx);
        assert!(app.shows(NEW), "{button}: and there is none");
        app.keys("escape");
        answers(
            &app.staged,
            json!({ "branches": "The computer is offline." }),
        );
        seeks(&mut app);
        assert!(!app.shows(NEW), "{button}: it could not be read");
        assert!(app.shows("menu/again"), "{button}: and it says so");
        app.keys("escape");
    }
}
