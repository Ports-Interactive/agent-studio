//! The worktrees of this computer's chats on their page of Settings: which there are, whether a project's chats
//! have them by turns, the clean-up, and what can be done with each. What the core does of it is tested there
//! (its worktrees/tending/tests.rs).
use super::*;
use crate::{
    model::{Location, Place},
    testing::{dead, disabled, focused, silent},
};
use futures::FutureExt as _;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const GB: u64 = 1 << 30;
const ATLAS: &str = r"C:\Projects\atlas";
const TREES: &str = r"D:\trees\agent-studio-worktrees";
const CARD: &str = "manage_worktrees";

/// The core, as far as the card sees of it: what there is, changed as it is asked to.
struct Core {
    app: Staged,
    told: Arc<Mutex<Value>>,
}

/// Says of each whether a clean-up takes it, as the core does.
fn says_what_goes(told: &mut Value) {
    for project in told["projects"].as_array_mut().unwrap() {
        let reuses = project["reuses"] == true;
        for tree in project["worktrees"].as_array_mut().unwrap() {
            let goes = match tree["state"].as_str().unwrap() {
                "finished" => tree["slot"].is_null(),
                "free" => !reuses && tree["kept"] == false,
                _ => false,
            };
            tree["goes"] = goes.into();
        }
    }
}

impl Core {
    /// What was asked so far with this `op`.
    fn asked(&self, op: &str) -> Vec<Value> {
        let asked = self.app.asked(CARD).into_iter();
        let asked = asked.map(|asked| asked["request"].clone());
        asked.filter(|request| request["op"] == op).collect()
    }

    /// Changes what there is, and tells of it as the core does.
    fn comes_to(&self, change: impl FnOnce(&mut Value), cx: &mut VisualTestContext) {
        {
            let mut told = self.told.lock().unwrap();
            change(&mut told);
            says_what_goes(&mut told);
        }
        cx.update(|_, cx| {
            let client = cx.model().client.clone();
            client.tell("studio-worktrees", &Value::Null, cx);
        });
        settle(cx);
    }
}

/// A worktree of a chat's own, with `more` of it.
fn tree(id: &str, state: &str, more: Value) -> Value {
    let mut tree = json!({
        "slot": null, "id": format!("tree of {id}"), "number": null, "path": format!(r"{TREES}\tide\{id}"),
        "branch": format!("agent-studio/{id}"), "state": state, "kept": false, "chats": [id], "since": null,
        "after": null, "files": 0, "commits": 0, "broken": false, "bytes": GB / 2, "own": 0,
    });
    let more = more.as_object().cloned().unwrap_or_default();
    tree.as_object_mut().unwrap().extend(more);
    tree
}

/// One chats have by turns, `chat`'s or free.
fn slot(number: u64, chat: Option<&str>, more: Value) -> Value {
    let state = if chat.is_some() { "used" } else { "free" };
    let mut slot = tree(chat.unwrap_or("nobody"), state, more);
    slot["slot"] = format!("slot-{number}").into();
    slot["number"] = number.into();
    slot["path"] = format!(r"{TREES}\atlas\{number}").into();
    if chat.is_none() {
        (slot["id"], slot["chats"], slot["branch"]) = (Value::Null, json!([]), Value::Null);
        if slot["files"] != 0 {
            slot["state"] = "holds".into();
        }
    }
    slot
}

fn overview() -> Value {
    let project = |name: &str, reuses: bool, worktrees: Value| {
        json!({ "environmentId": "win", "repository": format!(r"C:\Projects\{name}\.git"), "name": name,
            "folder": format!(r"C:\Projects\{name}"), "distribution": null, "reuses": reuses,
            "worktrees": worktrees })
    };
    // At the moment the clock of the page stands at.
    let now: i64 = 1_797_951_600_000;
    let free = json!({ "since": now - 29 * 60_000, "after": "done", "bytes": 31 * GB });
    let holds = json!({ "since": now - 50 * 3_600_000, "files": 2, "bytes": 30 * GB });
    json!({
        "keepFree": 50, "days": 3, "agreed": false, "hasRead": true, "cleans": false,
        "projects": [
            project("atlas", true, json!([
                slot(1, Some("busy"), json!({ "bytes": 32 * GB })),
                slot(2, None, free),
                slot(3, None, holds),
            ])),
            project("tide", false, json!([
                tree("open", "used", json!({})),
                tree("done", "finished", json!({ "own": GB / 8 })),
                tree("over", "finished", json!({})),
            ])),
            project("empty", false, json!([])),
        ],
    })
}

/// Opens the page over a computer whose chats have these worktrees.
fn opened(
    change: impl FnOnce(&mut Value),
    cx: &mut TestAppContext,
) -> (Core, &mut VisualTestContext) {
    let chat = |id: &str, title: &str, status: &str| {
        let at = "2026-12-22T14:00:00.000Z";
        json!({ "id": id, "title": title, "createdAt": at, "updatedAt": at,
            "settings": { "provider": "claude", "model": "opus" },
            "location": { "computerId": "pc", "environmentId": "win", "path": ATLAS },
            "messages": [
                { "id": format!("{id}-asked"), "role": "user", "status": "complete", "createdAt": at,
                    "blocks": [{ "type": "markdown", "text": title }] },
                { "id": format!("{id}-said"), "role": "assistant", "status": status, "createdAt": at,
                    "runId": format!("{id}-run"), "blocks": [] },
            ] })
    };
    let mut workspace = computer();
    workspace["conversations"] = json!([
        chat("busy", "Draw the map", "running"),
        chat("open", "Sort the tides", "complete"),
        chat("done", "Fix the login", "complete"),
        chat("over", "Name the bays", "complete"),
    ]);
    workspace["answers"]["live_runs"] = json!([{ "runId": "busy-run", "conversationId": "busy" }]);
    let mut told = overview();
    change(&mut told);
    says_what_goes(&mut told);
    let told = Arc::new(Mutex::new(told));
    workspace["answers"][CARD] = told.lock().unwrap().clone();
    let (Behind { app, .. }, cx) = open("computer", workspace, cx);
    let own = told.clone();
    app.answers(CARD, move |asked| {
        let (request, mut own) = (&asked["request"], own.lock().unwrap());
        match request["op"].as_str().unwrap_or_default() {
            "limits" => {
                for name in ["keepFree", "days"] {
                    own[name] = request[name].clone();
                }
            }
            "reuse" => {
                let mut all = own["projects"].as_array_mut().unwrap().iter_mut();
                let one = all.find(|one| one["repository"] == request["repository"]);
                one.unwrap()["reuses"] = request["on"].clone();
                says_what_goes(&mut own);
            }
            "clean" => return Ok(json!({ "removed": 2, "bytes": GB, "left": 0 })),
            // What lies in the third one now, whatever was told of it before.
            "remove" if request["slot"] == "slot-3" && request["told"] != "now" => {
                let holds = json!({ "files": 3, "commits": 0, "begun": false, "broken": false, "mark": "now" });
                return Ok(json!({ "holds": holds }));
            }
            "remove" => return Ok(json!({})),
            _ => {}
        }
        Ok(own.clone())
    });
    (Core { app, told }, cx)
}

/// Whether one of the lines read aloud has all of `words` in it.
fn hears(words: &str, cx: &mut VisualTestContext) -> bool {
    reads(cx).iter().any(|line| line.contains(words))
}

fn menu_of(tree: &str, cx: &mut VisualTestContext) {
    click(&format!(r"tree/{TREES}\{tree}/more"), cx);
}

#[gpui_kit::test]
fn each_project_tells_what_worktrees_it_has(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    // One that somebody left something in is none that is free to take.
    assert!(hears("atlas, 3 worktrees, 1 free, 93 GB", cx));
    assert!(hears("tide, 3 worktrees, 2 finished, 1.5 GB", cx));
    assert!(hears("empty, No worktrees", cx));
    assert!(!is_there(&format!(r"tree/{TREES}\atlas\1"), cx));
    // One without worktrees has nothing to open.
    click("plot/empty", cx);
    click("plot/atlas", cx);
    // What works in one, or since when it is free, and what somebody left in it.
    assert!(hears("1, Draw the map, ", cx));
    assert!(hears("2, Free, for 29m, after Fix the login, 31 GB", cx));
    assert!(hears("3, No chat, 2 files not committed, 30 GB", cx));
    click("plot/tide", cx);
    assert!(hears("Sort the tides, At rest for 1h, 512 MB", cx));
    assert!(hears("Name the bays, Finished, 512 MB", cx));
    assert_eq!(silent(cx), [""; 0]);
    assert_eq!(dead(cx), [""; 0]);
    click("plot/atlas", cx);
    assert!(!is_there(&format!(r"tree/{TREES}\atlas\1"), cx));
    let holds = |more: Value| tree("over", "holds", more);
    let begun = json!({ "since": 0, "kept": true, "begun": true, "path": "kept" });
    let mut begun = slot(4, None, begun);
    begun["state"] = "holds".into();
    let kinds = json!([
        begun,
        holds(json!({ "files": 3, "commits": 2 })),
        holds(json!({ "commits": 1, "chats": [], "path": "loose" })),
        holds(json!({ "path": "begun" })),
        holds(json!({ "path": "broken", "broken": true })),
        holds(json!({ "path": "small", "submodules": true })),
        tree("done", "closed", json!({ "path": "unread", "bytes": null })),
    ]);
    core.comes_to(|told| told["projects"][1]["worktrees"] = kinds, cx);
    for says in [
        "Name the bays, 3 files not committed, 2 commits not pushed, 512 MB",
        // One whose chat is on no device any more goes by its branch.
        "agent-studio/over, 1 commit not pushed, 512 MB",
        "Name the bays, Its work is not finished, 512 MB",
        // Its user keeps it, and somebody began a merge there.
        "4, No chat, Its work is not finished, Kept, 512 MB",
        "Name the bays, Git cannot read it, 512 MB",
        "Name the bays, It has a submodule, 512 MB",
        "Fix the login, In History",
    ] {
        assert!(hears(says, cx), "{says}");
    }
}

#[gpui_kit::test]
fn a_computer_whose_chats_have_none_has_their_folder_alone(cx: &mut TestAppContext) {
    let (_, cx) = opened(|told| told["projects"] = json!([]), cx);
    assert!(is_there("change-folder", cx));
    for name in [
        "clean-up",
        "Keep free on C:/More",
        "Free ones stay for/More",
    ] {
        assert!(!is_there(name, cx), "{name}");
    }
    assert!(!reads(cx).iter().any(|line| line.contains("Reuse")));
}

/// Nothing is limited, and nothing shows of it, until a project's chats have them by turns.
#[gpui_kit::test]
fn a_project_reuses_its_worktrees_once_that_is_turned_on(cx: &mut TestAppContext) {
    let off = |told: &mut Value| told["projects"][0]["reuses"] = false.into();
    let (core, cx) = opened(off, cx);
    assert!(!is_there("Keep free on C:/More", cx));
    // A free one that nobody takes any more goes with the rest, but not one that holds something of somebody's.
    assert!(hears("3 finished", cx));
    let before = place("reuse/atlas", cx);
    click("reuse/atlas", cx);
    assert_eq!(
        place("reuse/atlas", cx),
        before,
        "it stays under the pointer"
    );
    let asked = core.asked("reuse");
    let wanted = json!({ "op": "reuse", "environmentId": "win", "repository": r"C:\Projects\atlas\.git", "on": true });
    assert_eq!(asked, [wanted]);
    assert!(is_there("Keep free on C:/More", cx) && hears("2 finished", cx));
    click("reuse/atlas", cx);
    assert_eq!(core.asked("reuse")[1]["on"], false);
    assert!(!is_there("Keep free on C:/More", cx));
    // One that cannot be saved is as it was.
    core.app.answers(CARD, {
        let told = core.told.clone();
        move |asked| match asked["request"]["op"] == "look" {
            true => Ok(told.lock().unwrap().clone()),
            false => Err("The disk is full.".into()),
        }
    });
    click("reuse/atlas", cx);
    assert!(says("The disk is full.", cx));
    assert!(!is_there("Keep free on C:/More", cx));
}

#[gpui_kit::test]
fn the_room_and_the_days_go_by_steps(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    assert!(hears("Keep free on C:, 50 GB", cx) && hears("Free ones stay for, 3 days", cx));
    click("Keep free on C:/More", cx);
    assert!(hears("Keep free on C:, 55 GB", cx));
    let asked = core.asked("limits");
    assert_eq!(
        asked,
        [json!({ "op": "limits", "keepFree": 55, "days": 3 })]
    );
    let at_its_end = |name: &str, cx: &mut VisualTestContext| {
        disabled(cx).iter().any(|line| line.contains(name))
    };
    for _ in 0..2 {
        click("Free ones stay for/Less", cx);
    }
    assert!(hears("Free ones stay for, 1 day", cx));
    assert!(at_its_end("Less, Free ones stay for", cx));
    let last = core.asked("limits").pop().unwrap();
    assert_eq!(last, json!({ "op": "limits", "keepFree": 55, "days": 1 }));
    // There is no most, and a number of a later app's lies between two of them.
    for (from, less, more) in [(5000, 4900, 5100), (73, 70, 75), (100, 95, 125)] {
        for (name, to) in [("Less", less), ("More", more)] {
            core.comes_to(|told| told["keepFree"] = from.into(), cx);
            click(&format!("Keep free on C:/{name}"), cx);
            assert!(hears(&format!("Keep free on C:, {to} GB"), cx), "{from}");
        }
    }
    for (from, less, more) in [(2, 1, 3), (29, 28, 30), (30, 29, 35), (400, 390, 420)] {
        for (name, to) in [("Less", less), ("More", more)] {
            core.comes_to(|told| told["days"] = from.into(), cx);
            click(&format!("Free ones stay for/{name}"), cx);
            let days = if to == 1 { "day" } else { "days" };
            assert!(
                hears(&format!("Free ones stay for, {to} {days}"), cx),
                "{from}"
            );
        }
    }
    core.comes_to(|told| told["keepFree"] = 0.into(), cx);
    assert!(at_its_end("Less, Keep free on C:", cx));
}

/// Nothing goes before its user saw what does.
#[gpui_kit::test]
fn a_clean_up_tells_what_goes_first(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    assert!(hears("2 finished", cx));
    let row = place("plot/atlas", cx);
    let dialog = "Remove 2 worktrees?";
    click("clean-up", cx);
    assert!(hears(dialog, cx) && hears("2 of 3", cx));
    // Of a project all of whose worktrees stay it says nothing.
    assert!(!hears("of 1", cx));
    let says = "Their chats are in History, and nothing of their work is lost. 128 MB that git ignores stay with 1 chat.";
    let first = "From now on they go by themselves, a day after their chat was used.";
    assert!(hears(&format!("{says} {first}"), cx));
    assert_eq!(dead(cx), [""; 0]);
    click("clean/no", cx);
    assert!(over(cx) == 0 && core.asked("clean").is_empty());
    click("clean-up", cx);
    click("clean/yes", cx);
    assert_eq!(over(cx), 0);
    // What goes is what was told of.
    let named = json!({ "op": "clean", "worktrees": ["tree of done", "tree of over"] });
    assert_eq!(core.asked("clean"), [named]);
    assert_eq!(
        told_now(cx).as_deref(),
        Some("2 worktrees removed. 1.0 GB are free again.")
    );
    // Those that went are not listed any more, and that they go by themselves is said once.
    let left = |told: &mut Value| {
        told["agreed"] = true.into();
        let trees = told["projects"][1]["worktrees"].as_array_mut().unwrap();
        trees.remove(2);
    };
    core.comes_to(left, cx);
    assert!(hears("1 finished", cx));
    click("clean-up", cx);
    assert!(hears(says, cx) && !hears(first, cx) && hears("Remove 1 worktree?", cx));
    click("clean/no", cx);
    let off = |cx: &mut VisualTestContext| {
        let off = disabled(cx).into_iter();
        off.filter(|line| line.contains("Clean up")).count() == 1
    };
    assert!(!off(cx));
    core.comes_to(|told| told["cleans"] = true.into(), cx);
    assert!(hears("Removes them…", cx) && off(cx));
    let gone = |told: &mut Value| {
        told["cleans"] = false.into();
        told["projects"][1]["worktrees"] = json!([]);
    };
    core.comes_to(gone, cx);
    assert!(hears("None finished", cx) && off(cx));
    assert_eq!(place("plot/atlas", cx), row, "nothing moved by any of it");
}

/// The window is told of them as they are read, one after another.
#[gpui_kit::test]
fn nothing_is_offered_before_all_of_them_were_read(cx: &mut TestAppContext) {
    let unread = |told: &mut Value| {
        told["hasRead"] = false.into();
        told["projects"][1]["worktrees"][2]["state"] = "closed".into();
    };
    let (core, cx) = opened(unread, cx);
    assert!(hears("Looks at them…", cx));
    let row = place("plot/atlas", cx);
    click("clean-up", cx);
    assert_eq!(over(cx), 0);
    let read = |told: &mut Value| {
        told["hasRead"] = true.into();
        told["projects"][1]["worktrees"][2]["state"] = "finished".into();
    };
    core.comes_to(read, cx);
    assert_eq!(place("plot/atlas", cx), row);
    click("clean-up", cx);
    assert!(hears("Remove 2 worktrees?", cx));
}

#[gpui_kit::test]
fn what_a_clean_up_left_is_told(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    core.app
        .answers(CARD, |_| Ok(json!({ "removed": 1, "bytes": 0, "left": 1 })));
    click("clean-up", cx);
    click("clean/yes", cx);
    let told = told_now(cx);
    assert_eq!(told.as_deref(), Some("1 worktree removed. 1 still in use."));
    core.app
        .answers(CARD, |_| Err("Git is not installed.".into()));
    click("clean-up", cx);
    click("clean/yes", cx);
    assert_eq!(told_now(cx).as_deref(), Some("Git is not installed."));
}

#[gpui_kit::test]
fn a_chat_begins_in_a_free_worktree(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    core.app.answers("manage_repository", |_| {
        Ok(
            json!({ "repository": true, "current": "main", "default": "main", "commit": "c41f0de",
            "branches": [{ "name": "main" }],
            "apart": { "before": format!(r"{TREES}\atlas\"), "after": "" } }),
        )
    });
    click("plot/atlas", cx);
    // One that holds something of somebody's is none to begin in.
    menu_of(r"atlas\3", cx);
    assert!(!is_there("menu/New chat in it", cx) && is_there("menu/Remove", cx));
    keys("escape", cx);
    menu_of(r"atlas\2", cx);
    assert!(!is_there("menu/Open the chat", cx));
    click("menu/New chat in it", cx);
    let waits = core.asked("next").pop().unwrap();
    let chat = waits["chat"].as_str().unwrap().to_owned();
    let of =
        |begins: bool| json!({ "op": "next", "slot": "slot-2", "chat": chat, "begins": begins });
    assert_eq!(waits, of(true));
    cx.update(|_, cx| {
        let model = cx.model();
        assert_eq!(*model.nav.read(cx).place(), Place::NewChat);
        let scratch = model.next.read(cx).scratch().expect("a new chat");
        let folder = scratch.location.as_ref().expect("in the project's folder");
        let at = (&*folder.computer_id, &*folder.environment_id, &*folder.path);
        assert_eq!(at, ("pc", "win", ATLAS));
        let workspace = model.workspace.read(cx);
        let apart = &workspace.settings().preferences.worktree_folders;
        let key = folder.key();
        assert!(
            apart.iter().flatten().any(|own| *own == key),
            "in a worktree: {apart:?}"
        );
    });
    // Its chat has the id the worktree waits for.
    let prepared = cx.update(|_, cx| crate::worktrees::prepare("Fix it", cx));
    settle(cx);
    let prepared = prepared.now_or_never().expect("at once").unwrap().unwrap();
    assert_eq!(prepared.id.as_deref(), Some(&*chat));
    // It is discarded, and the worktree waits for nobody any more.
    cx.update(|_, cx| {
        let next = cx.model().next.clone();
        let id = next.read(cx).scratch().unwrap().id.clone();
        next.update(cx, |next, cx| next.drop_scratch(&id, cx));
    });
    settle(cx);
    assert_eq!(core.asked("next"), [of(true), of(false)]);
}

/// A new chat begins there only for as long as it is one of that folder.
#[gpui_kit::test]
fn a_new_chat_that_goes_to_another_folder_lets_go_of_its_worktree(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    click("plot/atlas", cx);
    menu_of(r"atlas\2", cx);
    click("menu/New chat in it", cx);
    let begins = || {
        let asked = core.asked("next").into_iter();
        asked
            .map(|asked| asked["begins"].clone())
            .collect::<Vec<_>>()
    };
    let goes_to = |path: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let next = cx.model().next.clone();
            let folder = next.read(cx).scratch().unwrap().location.clone();
            let folder = Location {
                path: path.to_owned().into(),
                ..folder.unwrap()
            };
            next.update(cx, |next, cx| next.choose_location(folder, cx));
        });
        settle(cx);
    };
    goes_to(ATLAS, cx);
    assert_eq!(begins(), [true]);
    goes_to(r"C:\Projects\tide", cx);
    assert_eq!(begins(), [true, false]);
    goes_to(ATLAS, cx);
    assert_eq!(begins(), [true, false], "it is one like any other by now");
}

/// Until that chat is sent it is none that is free, and no second one begins there.
#[gpui_kit::test]
fn a_worktree_that_waits_for_a_new_chat_is_told_of_as_such(cx: &mut TestAppContext) {
    let next = |told: &mut Value| told["projects"][0]["worktrees"][1]["state"] = "next".into();
    let (_, cx) = opened(next, cx);
    assert!(hears("atlas, 3 worktrees, none free, 93 GB", cx));
    click("plot/atlas", cx);
    assert!(hears("2, New chat, Not sent yet, 31 GB", cx));
    menu_of(r"atlas\2", cx);
    assert!(!is_there("menu/New chat in it", cx) && !is_there("menu/Remove", cx));
    assert!(is_there("menu/Keep", cx));
}

#[gpui_kit::test]
fn a_chat_begins_nowhere_else_where_that_worktree_is_gone(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    click("plot/atlas", cx);
    core.app
        .answers(CARD, |_| Err("This worktree is not there any more.".into()));
    menu_of(r"atlas\2", cx);
    click("menu/New chat in it", cx);
    assert!(says("This worktree is not there any more.", cx));
    cx.update(|_, cx| assert_eq!(*cx.model().nav.read(cx).place(), Place::Settings));
}

#[gpui_kit::test]
fn a_free_worktree_is_kept_and_removed(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    click("plot/atlas", cx);
    menu_of(r"atlas\2", cx);
    click("menu/Keep", cx);
    let kept = json!({ "op": "keep", "slot": "slot-2", "kept": true });
    assert_eq!(core.asked("keep"), [kept]);
    let keep = |told: &mut Value| told["projects"][0]["worktrees"][1]["kept"] = true.into();
    core.comes_to(keep, cx);
    assert!(hears(
        "2, Free, for 29m, after Fix the login, Kept, 31 GB",
        cx
    ));
    assert_eq!(silent(cx), [""; 0]);
    menu_of(r"atlas\2", cx);
    click("menu/Keep", cx);
    assert_eq!(core.asked("keep")[1]["kept"], false);
    // What somebody left in one is told of first, as it is now, and nothing more goes with it.
    menu_of(r"atlas\3", cx);
    click("menu/Remove", cx);
    assert!(hears("Remove worktree 3?", cx) && hears("3 files not committed.", cx));
    click("sure/no", cx);
    let asked = |slot: &str, told: Value| json!({ "op": "remove", "slot": slot, "told": told });
    assert_eq!(core.asked("remove"), [asked("slot-3", Value::Null)]);
    menu_of(r"atlas\3", cx);
    click("menu/Remove", cx);
    click("sure/yes", cx);
    assert_eq!(
        core.asked("remove").pop(),
        Some(asked("slot-3", json!("now")))
    );
    assert!(!is_there(&format!(r"tree/{TREES}\atlas\3"), cx));
    // One with nothing in it but what was built goes at once, and says so while it does.
    core.app.holds(CARD);
    menu_of(r"atlas\2", cx);
    click("menu/Remove", cx);
    assert!(hears("2, Removes it…", cx));
    assert!(
        disabled(cx)
            .iter()
            .any(|line| line.contains("More of worktree 2"))
    );
    core.app.release(CARD, Ok(json!({})));
    settle(cx);
    assert_eq!(
        core.asked("remove").pop(),
        Some(asked("slot-2", Value::Null))
    );
    assert_eq!(told_now(cx).as_deref(), Some("31 GB are free again."));
    assert!(!is_there(&format!(r"tree/{TREES}\atlas\2"), cx));
}

/// One that cannot go is as it was, and why is told.
#[gpui_kit::test]
fn a_worktree_that_is_used_stays(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    click("plot/atlas", cx);
    let told = core.told.clone();
    core.app
        .answers(CARD, move |asked| match asked["request"]["op"] == "look" {
            true => Ok(told.lock().unwrap().clone()),
            false => Err("A chat works in it now.".into()),
        });
    menu_of(r"atlas\2", cx);
    click("menu/Remove", cx);
    assert_eq!(told_now(cx).as_deref(), Some("A chat works in it now."));
    assert!(hears("2, Free, for 29m", cx));
}

/// Nothing is reused nor removed while the core cannot tell what a chat has, and the card says why.
#[gpui_kit::test]
fn why_none_is_reused_is_told(cx: &mut TestAppContext) {
    let why = "Cannot read which worktree a chat has (a.json).";
    let (core, cx) = opened(|told| told["stuck"] = why.into(), cx);
    assert!(says(why, cx) && is_there("clean-up", cx));
    core.comes_to(|told| told["stuck"] = Value::Null, cx);
    assert!(!says(why, cx));
}

#[gpui_kit::test]
fn a_worktree_in_use_leads_to_its_chat(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    core.app
        .answers("manage_repository", |_| Ok(json!({ "kept": true })));
    click("plot/atlas", cx);
    menu_of(r"atlas\1", cx);
    for name in ["menu/New chat in it", "menu/Remove"] {
        assert!(!is_there(name, cx), "{name} of one a chat works in");
    }
    click("menu/Keep", cx);
    let asked = core.app.asked("manage_repository");
    let kept = json!({ "op": "keep", "id": "tree of busy", "kept": true });
    assert_eq!(asked.last().unwrap()["request"], kept);
    assert!(core.asked("keep").is_empty());
    menu_of(r"atlas\1", cx);
    click("menu/Show in the file manager", cx);
    assert!(says("The folder is not there.", cx));
    menu_of(r"atlas\1", cx);
    click("menu/Open the chat", cx);
    cx.update(|_, cx| {
        let place = cx.model().nav.read(cx).place().clone();
        assert_eq!(place, Place::Chat("busy".into()));
    });
}

#[gpui_kit::test]
fn the_keyboard_goes_through_a_project_and_its_worktrees(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    for _ in 0..60 {
        if focused(cx).as_deref() == Some("plot/atlas") {
            break;
        }
        keys("tab", cx);
    }
    keys("enter", cx);
    assert!(is_there(&format!(r"tree/{TREES}\atlas\1"), cx));
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("reuse/atlas"));
    keys("tab tab", cx);
    let second = format!(r"tree/{TREES}\atlas\2/more");
    assert_eq!(focused(cx).as_deref(), Some(&*second));
    keys("enter", cx);
    assert!(is_there("menu/New chat in it", cx));
    keys("escape", cx);
    assert_eq!(focused(cx).as_deref(), Some(&*second));
    keys("shift-tab shift-tab space", cx);
    assert_eq!(core.asked("reuse")[0]["on"], false);
    assert_eq!(focused(cx).as_deref(), Some("reuse/atlas"));
}

/// Git is asked about each of them, which only somebody who looks at the page is to pay for.
#[gpui_kit::test]
fn they_are_looked_at_while_the_page_shows(cx: &mut TestAppContext) {
    let (core, cx) = opened(|_| {}, cx);
    let count = core.asked("look").len();
    core.comes_to(|told| told["projects"][2]["name"] = "bays".into(), cx);
    assert!(hears("bays, No worktrees", cx));
    assert_eq!(core.asked("look").len(), count + 1);
    cx.executor().advance_clock(Duration::from_secs(61));
    settle(cx);
    assert_eq!(core.asked("look").len(), count + 2);
    // Several that come while one is read are read once more.
    core.app.holds(CARD);
    for _ in 0..3 {
        core.comes_to(|_| {}, cx);
    }
    assert_eq!(core.asked("look").len(), count + 3);
    let told = core.told.lock().unwrap().clone();
    core.app.release(CARD, Ok(told.clone()));
    settle(cx);
    assert_eq!(core.asked("look").len(), count + 4);
    core.app.release(CARD, Ok(told));
    settle(cx);
    assert_eq!(core.asked("look").len(), count + 4);
    go("alerts", cx);
    core.comes_to(|_| {}, cx);
    assert_eq!(core.asked("look").len(), count + 4);
}

/// Where nothing can be told of them it says why, and the folder is chosen as ever.
#[gpui_kit::test]
fn what_cannot_be_told_says_why(cx: &mut TestAppContext) {
    let why = "The chats cannot be read now.";
    let (Behind { app, .. }, cx) = open("computer", computer(), cx);
    assert!(is_there("change-folder", cx) && !is_there("clean-up", cx));
    let tells = |answer: Result<Value, String>, cx: &mut VisualTestContext| {
        app.answers(CARD, move |_| answer.clone());
        cx.executor().advance_clock(Duration::from_secs(61));
        settle(cx);
    };
    tells(Err(why.into()), cx);
    assert!(says(why, cx) && is_there("change-folder", cx));
    let mut told = overview();
    says_what_goes(&mut told);
    tells(Ok(told), cx);
    assert!(!says(why, cx) && is_there("clean-up", cx));
    // What was told before stands meanwhile.
    tells(Err(why.into()), cx);
    assert!(says(why, cx) && is_there("clean-up", cx));
}

/// Its user chose the folder of a free one for a chat by hand: it is that chat's.
#[gpui_kit::test]
fn one_a_chat_works_in_by_its_own_folder_is_none_that_is_free(cx: &mut TestAppContext) {
    let by_hand = |told: &mut Value| {
        let tree = &mut told["projects"][0]["worktrees"][1];
        (tree["state"], tree["chats"]) = ("used".into(), json!(["open"]));
    };
    let (_, cx) = opened(by_hand, cx);
    assert!(hears("atlas, 3 worktrees, none free, 93 GB", cx));
    click("plot/atlas", cx);
    assert!(hears("2, Sort the tides, At rest for 1h, 31 GB", cx));
    menu_of(r"atlas\2", cx);
    for name in ["menu/New chat in it", "menu/Remove"] {
        assert!(!is_there(name, cx), "{name} of one a chat works in");
    }
    assert!(is_there("menu/Open the chat", cx));
}

/// What is long gives way, and what it takes and its menu are where they are beside a short name.
#[gpui_kit::test]
fn a_long_name_leaves_the_rest_its_room(cx: &mut TestAppContext) {
    let long =
        "Draw the map of every bay and every harbour of the islands with their depths by the hour";
    let (_, cx) = opened(|_| {}, cx);
    click("plot/atlas", cx);
    let of = |cx: &mut VisualTestContext| {
        let more = place(&format!(r"tree/{TREES}\atlas\1/more"), cx).unwrap();
        let sizes = cx.update(|window, _| window.drawn_texts()).into_iter();
        let sizes: Vec<_> = sizes.filter(|(text, _)| text.ends_with(" GB")).collect();
        (more, sizes)
    };
    let before = of(cx);
    for name in [long.to_owned(), long.replace(' ', "")] {
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                for id in ["busy", "done"] {
                    let title = json!(name);
                    let change = move |raw: &mut serde_json::Map<String, Value>| {
                        raw.insert("title".into(), title);
                    };
                    workspace.change_chat(id, change, cx);
                }
            });
        });
        settle(cx);
        assert!(hears(&name, cx));
        assert_eq!(of(cx), before);
    }
}
