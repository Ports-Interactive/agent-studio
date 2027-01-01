//! The pull requests of a chat: where they show, what opens of one, and what is done to it.
use super::*;

const URL: &str = "https://github.com/tide/pool/pull/214";
/// The commit its branch is at.
const HEAD: &str = "2e9f2bd0aa11bb22cc33dd44ee55ff6677889900";

fn pull(more: Value) -> Value {
    let mut pull = json!({
        "url": URL, "number": 214, "title": "Show the wind", "body": "Under the **tide**.",
        "state": "open", "draft": false, "branch": "wind", "into": "main", "head": HEAD, "added": 142,
        "removed": 18, "files": 1, "createdAt": "2026-12-22T14:00:00.000Z", "conflicts": false,
        "checks": [{ "name": "Types", "standing": "passed", "began": "2026-12-22T14:00:00.000Z",
            "ended": "2026-12-22T14:00:14.000Z" }],
        "commits": [{ "id": "2e9f2bd0aa", "title": "Draw the wind" }],
        "notes": [{ "by": "harborkeeper", "text": "Reads well.",
            "at": "2026-12-22T14:05:00.000Z" }],
    });
    let more = more.as_object().cloned().unwrap_or_default();
    pull.as_object_mut().unwrap().extend(more);
    pull
}

fn with<'a>(listed: Value, cx: &'a mut TestAppContext) -> Desk<'a> {
    after(json!({}), listed, Rc::new(|_, _, _| Vec::new()), cx)
}

/// The chat whose reply has `more`, beside what `main` draws.
fn after<'a>(more: Value, listed: Value, main: Rc<Main>, cx: &'a mut TestAppContext) -> Desk<'a> {
    let chats = vec![chat("first", "First", json!([reply("one", more)]))];
    let answers = move |staged: &Staged| {
        staged.answers("manage_pulls", move |asked| {
            Ok(match asked["request"]["op"].as_str() {
                Some("list") => listed.clone(),
                Some("files") => json!([{ "path": "src/wind.ts", "kind": "added", "added": 1,
                    "removed": 0, "hunks": [{ "oldStart": 0, "oldLines": 0, "newStart": 1,
                        "newLines": 1, "lines": ["+export const wind = 1;"] }] }]),
                _ => Value::Null,
            })
        });
    };
    open_with(workspace(chats, json!({})), "first", answers, main, cx)
}

/// The reply that made one has its card, which says how it stands and opens it.
#[gpui_kit::test]
fn the_reply_that_made_one_has_its_card(cx: &mut TestAppContext) {
    let runs = json!({ "type": "activity", "text": "Run", "tool": { "id": "t", "category": "tool",
        "name": "Bash", "status": "complete", "command": "gh pr create --fill",
        "facts": [], "sources": [], "agents": [] } });
    let says = json!({ "type": "markdown", "text": "The pull request is open." });
    let main: Rc<Main> = Rc::new(|chat, window, cx| {
        let of = crate::chat::Of {
            chat: panels::whole(chat, cx).unwrap(),
            chat_id: chat.clone(),
            message: "one".into(),
            last: true,
            read_only: false,
        };
        let cards = panels::cards(&of, cx).into_iter();
        cards.map(|(_, piece)| (piece.draw)(window, cx)).collect()
    });
    // The reply ran as this one was opened, and long after the other.
    let listed = |minute: &str| {
        let at = format!("2026-12-22T14:{minute}:30.000Z");
        json!({ "branch": "wind", "pulls": [pull(json!({ "createdAt": at }))] })
    };
    let more = json!({ "blocks": [runs, says] });
    let mut desk = after(more.clone(), listed("50"), main.clone(), cx);
    let words = "Show the wind #214 +142 −18 Checks passed";
    desk.is_read(words);
    desk.click("one/pull/214");
    assert_eq!(desk.at(), (Tab::Results, Some(At::of("pr", URL))));
    let mut desk = after(more, listed("10"), main, cx);
    assert!(!desk.is_shown("one/pull/214"));
}

fn asked(desk: &Desk, op: &str) -> Vec<Value> {
    let asked = desk.staged.asked("manage_pulls").into_iter();
    let asked = asked.map(|asked| asked["request"].clone());
    asked.filter(|request| request["op"] == op).collect()
}

#[gpui_kit::test]
fn one_shows_beside_the_work_and_among_the_results(cx: &mut TestAppContext) {
    let mut desk = with(json!({ "branch": "wind", "pulls": [pull(json!({}))] }), cx);
    desk.is_seen("Show the wind");
    desk.is_seen("Ready to merge");
    desk.is_told("the work with a pull request");
    desk.click("tab/Results");
    desk.is_told("the results with a pull request");
    desk.click("pull/214");
    assert_eq!(desk.at(), (Tab::Results, Some(At::of("pr", URL))));
    let whole = [
        "#214",
        "1 of 1",
        "wind.ts",
        "2e9f2bd",
        "Draw the wind",
        "Reads well.",
    ];
    for text in whole {
        desk.is_seen(text);
    }
    assert_eq!(
        asked(&desk, "files"),
        [json!({ "op": "files", "url": URL })]
    );
    desk.is_told("a pull request");
    desk.click("pull/github");
    assert_eq!(desk.cx.opened_url().as_deref(), Some(URL));
}

/// It is merged as one chooses, once every check passed.
#[gpui_kit::test]
fn one_is_merged_as_its_reader_chooses(cx: &mut TestAppContext) {
    let mut desk = with(json!({ "branch": "wind", "pulls": [pull(json!({}))] }), cx);
    desk.click("pull/214");
    desk.click("pull/merge");
    desk.is_told("the question how");
    desk.click("tab/On top");
    desk.click("merge/yes");
    let merges = asked(&desk, "merge");
    assert_eq!(
        merges,
        [
            json!({ "op": "merge", "url": URL, "how": "rebase", "delete": true, "into": "main",
            "head": HEAD })
        ]
    );
}

/// What shows at once was read before this start, and nobody merges by that. The question waits for how the pull request
/// stands now, names the branch it goes into and its last commit, and says what is another than it was.
#[gpui_kit::test]
fn one_is_merged_only_as_it_stands_now(cx: &mut TestAppContext) {
    let kept = json!({ "first": { "branch": "wind", "pulls": [pull(json!({}))] } });
    let device = json!({ "device": { "agent-studio.pull-requests": kept.to_string() } });
    let chats = vec![chat("first", "First", json!([reply("one", json!({}))]))];
    let now = std::sync::Arc::new(std::sync::Mutex::new(json!({})));
    let more = now.clone();
    let held = move |staged: &Staged| {
        staged.answers("manage_pulls", move |asked| {
            let pull = || pull(more.lock().unwrap().clone());
            Ok(match asked["request"]["op"].as_str() {
                Some("list") => json!({ "branch": "wind", "pulls": [pull()] }),
                Some("files") => json!([]),
                _ => Value::Null,
            })
        });
        staged.holds("manage_pulls");
    };
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let mut desk = open_with(workspace(chats, device), "first", held, nothing, cx);
    let stands = |desk: &mut Desk<'_>, more: Value| {
        *now.lock().unwrap() = more;
        desk.staged.lets_go("manage_pulls");
        settle(desk.cx);
    };
    desk.click("pull/214");
    desk.click("pull/merge");
    desk.is_seen("Merge #214 into main?");
    desk.click("merge/yes");
    assert!(
        asked(&desk, "merge").is_empty(),
        "nothing said how it stands"
    );
    // By now it goes into another branch, and a check of it failed.
    let failed = json!([{ "name": "Rust", "standing": "failed" }]);
    stands(&mut desk, json!({ "into": "next", "checks": failed }));
    desk.is_seen("Merge #214 into next?");
    desk.is_seen("It goes into next now.");
    desk.is_seen("A check failed");
    desk.click("merge/yes");
    assert!(asked(&desk, "merge").is_empty(), "it cannot be merged so");
    // The check passes with another commit, which is read as the question still stands there.
    let another = "aa11bb22cc33dd44ee55ff66778899002e9f2bd0";
    desk.staged.holds("manage_pulls");
    desk.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(50));
    settle(desk.cx);
    stands(&mut desk, json!({ "into": "next", "head": another }));
    desk.is_seen("aa11bb2");
    desk.click("merge/yes");
    let merges = asked(&desk, "merge");
    assert_eq!(
        merges,
        [
            json!({ "op": "merge", "url": URL, "how": "squash", "delete": true, "into": "next",
            "head": another })
        ]
    );
}

/// Why it could not be read is told in the question, which asks again.
#[gpui_kit::test]
fn one_that_cannot_be_read_is_not_merged(cx: &mut TestAppContext) {
    let mut desk = with(json!({ "branch": "wind", "pulls": [pull(json!({}))] }), cx);
    desk.click("pull/214");
    let says = "GitHub does not answer.";
    desk.staged.answers("manage_pulls", move |_| {
        Ok(json!({ "branch": "wind", "pulls": [], "trouble": says }))
    });
    desk.click("pull/merge");
    desk.is_seen(says);
    assert!(!desk.is_shown("merge/yes"));
    desk.staged.answers("manage_pulls", |_| {
        Ok(json!({ "branch": "wind", "pulls": [pull(json!({}))] }))
    });
    desk.click("merge/again");
    desk.click("merge/yes");
    assert_eq!(asked(&desk, "merge").len(), 1);
}

/// The question may stand there for long, and is read anew meanwhile. It is merged as it was told last, until that fails.
#[gpui_kit::test]
fn one_that_cannot_be_read_any_more_is_not_merged(cx: &mut TestAppContext) {
    let mut desk = with(json!({ "branch": "wind", "pulls": [pull(json!({}))] }), cx);
    let later = |desk: &mut Desk<'_>| {
        let later = std::time::Duration::from_secs(50);
        desk.cx.executor().advance_clock(later);
        settle(desk.cx);
    };
    desk.click("pull/214");
    desk.click("pull/merge");
    assert!(desk.is_shown("merge/yes"));
    desk.staged.holds("manage_pulls");
    later(&mut desk);
    desk.is_seen("Merge #214 into main?");
    assert!(desk.is_shown("merge/yes"), "it does not go as it is read");
    let says = "GitHub does not answer.";
    desk.staged.release("manage_pulls", Err(says.into()));
    settle(desk.cx);
    desk.is_seen(says);
    assert!(!desk.is_shown("merge/yes"), "nobody knows how it stands");
    assert!(asked(&desk, "merge").is_empty());
    desk.staged.lets_go("manage_pulls");
    desk.click("merge/again");
    // Asked again meanwhile, it is merged as it was told last.
    desk.staged.holds("manage_pulls");
    later(&mut desk);
    desk.click("merge/yes");
    assert_eq!(asked(&desk, "merge").len(), 1);
}

/// What it changes is what its commit adds to the branch it goes into: with another of either it is read anew.
#[gpui_kit::test]
fn the_files_of_one_are_of_its_commit_and_the_branch_it_goes_into(cx: &mut TestAppContext) {
    let mut desk = with(json!({ "branch": "wind", "pulls": [pull(json!({}))] }), cx);
    let files = |desk: &Desk<'_>, into: &'static str, path: &'static str| {
        desk.staged.answers("manage_pulls", move |asked| {
            Ok(match asked["request"]["op"].as_str() {
                Some("list") => {
                    json!({ "branch": "wind", "pulls": [pull(json!({ "into": into }))] })
                }
                Some("files") => json!([{ "path": path, "kind": "update", "hunks": [],
                    "added": 1, "removed": 0 }]),
                _ => Value::Null,
            })
        });
    };
    files(&desk, "main", "src/wind.ts");
    desk.click("pull/214");
    desk.is_seen("wind.ts");
    files(&desk, "next", "src/tide.ts");
    desk.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(50));
    settle(desk.cx);
    desk.is_seen("tide.ts");
    assert_eq!(asked(&desk, "files").len(), 2);
}

#[gpui_kit::test]
fn one_whose_check_failed_is_mended_not_merged(cx: &mut TestAppContext) {
    let checks = json!([{ "name": "Unit tests", "standing": "failed",
        "began": "2026-12-22T14:00:00.000Z", "ended": "2026-12-22T14:01:00.000Z" }]);
    let mut desk = with(json!({ "pulls": [pull(json!({ "checks": checks }))] }), cx);
    desk.is_seen("A check failed");
    desk.click("pull/214");
    let off = crate::testing::disabled(desk.cx);
    assert!(off.iter().any(|line| line.ends_with("Merge")), "{off:#?}");
    desk.click("pull/mend");
    desk.cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held("first").unwrap();
        let chat = chat.read(cx);
        let asked = chat
            .messages
            .iter()
            .rev()
            .find(|message| !message.is_reply())
            .unwrap();
        assert_eq!(
            asked.text(),
            "The check “Unit tests” of #214 failed. Mend it."
        );
    });
}

/// Of a chat that a workflow's run started nothing `asks` its agent, and all that GitHub does stays.
fn is_the_users_on_github_alone(more: Value, asks: &str, cx: &mut TestAppContext) {
    let mut desk = with(json!({ "pulls": [pull(more)] }), cx);
    desk.click("pull/214");
    assert!(desk.is_shown(asks));
    desk.click("pull/more");
    assert!(desk.is_shown("menu/Ask for a review"));
    keys("escape", desk.cx);
    desk.is_of_a_run("first");
    assert!(!desk.is_shown(asks) && desk.is_shown("pull/github"));
    desk.is_seen("Merge");
    desk.click("pull/more");
    assert!(!desk.is_shown("menu/Ask for a review"));
    for act in ["Make it a draft", "Copy the link", "Close it"] {
        assert!(desk.is_shown(&format!("menu/{act}")), "{act}");
    }
}

#[gpui_kit::test]
fn nothing_has_the_agent_of_a_run_mend_a_check(cx: &mut TestAppContext) {
    let checks = json!([{ "name": "Unit tests", "standing": "failed",
        "began": "2026-12-22T14:00:00.000Z", "ended": "2026-12-22T14:01:00.000Z" }]);
    is_the_users_on_github_alone(json!({ "checks": checks }), "pull/mend", cx);
}

#[gpui_kit::test]
fn nothing_has_the_agent_of_a_run_settle_conflicts(cx: &mut TestAppContext) {
    is_the_users_on_github_alone(json!({ "conflicts": true }), "pull/settle", cx);
}

/// A draft is made ready, one can be closed, and a refusal says why.
#[gpui_kit::test]
fn a_draft_is_made_ready_and_one_is_closed(cx: &mut TestAppContext) {
    let mut desk = with(json!({ "pulls": [pull(json!({ "draft": true }))] }), cx);
    desk.click("pull/214");
    desk.is_seen("Draft");
    desk.click("pull/ready");
    assert_eq!(
        asked(&desk, "draft"),
        [json!({ "op": "draft", "url": URL, "draft": false })]
    );
    desk.staged.answers("manage_pulls", |asked| {
        match asked["request"]["op"].as_str() {
            Some("list") => Ok(json!({ "pulls": [pull(json!({}))] })),
            _ => Err("GitHub said no.".into()),
        }
    });
    desk.click("pull/more");
    keys("end enter", desk.cx);
    desk.is_seen("GitHub said no.");
}

/// Without `gh` one short line says so where the chat made a pull request, and nothing anywhere else.
#[gpui_kit::test]
fn without_gh_one_line_says_so(cx: &mut TestAppContext) {
    let says = "gh is not signed in on this computer.";
    let listed = json!({ "pulls": [], "trouble": says });
    let mut desk = with(listed.clone(), cx);
    desk.is_seen("Nothing runs here.");
    desk.click("tab/Results");
    desk.is_seen("Nothing made yet.");
    assert!(!desk.sees().iter().any(|line| line.contains(says)));
    let made = json!({ "type": "activity", "text": "Run", "tool": { "id": "t", "category": "tool",
        "name": "Bash", "status": "complete", "command": "gh pr create --fill",
        "detail": URL, "facts": [], "sources": [], "agents": [] } });
    let told = json!({ "type": "markdown", "text": format!("It is open: {URL}") });
    let more = json!({ "blocks": [made, told] });
    let mut desk = after(more, listed, Rc::new(|_, _, _| Vec::new()), cx);
    desk.click("tab/Results");
    desk.is_seen(says);
    desk.is_told("why there are none");
}

/// Told for the first time ever after their chat showed, they stand under what shows until one comes back. The next
/// start has them from the first frame.
#[gpui_kit::test]
fn those_told_late_move_nothing_and_are_kept(cx: &mut TestAppContext) {
    let plan = json!({ "plan": { "revision": 1, "steps": [{ "id": "1", "title": "Draw it", "status": "pending" }] } });
    let chats = || vec![chat("first", "First", json!([reply("one", plan.clone())]))];
    let nothing = || -> Rc<Main> { Rc::new(|_, _, _| Vec::new()) };
    let held = |staged: &Staged| staged.holds("manage_pulls");
    let mut desk = open_with(workspace(chats(), json!({})), "first", held, nothing(), cx);
    let at = |text: &str, desk: &mut Desk<'_>| {
        let drawn = desk.cx.update(|window, _| window.drawn_texts());
        let found = drawn.into_iter().find(|(own, _)| own.contains(text));
        found.map(|(_, at)| at)
    };
    let before = at("Plan", &mut desk).expect("the plan");
    let listed = json!({ "branch": "wind", "pulls": [pull(json!({}))] });
    desk.staged.release("manage_pulls", Ok(listed));
    settle(desk.cx);
    assert_eq!(at("Plan", &mut desk), Some(before));
    assert!(at("Show the wind", &mut desk).unwrap().top() > before.top());
    // However often they are read until then, and whatever they say by it.
    for standing in ["runs", "passed"] {
        let checks = json!([{ "name": "Types", "standing": standing }]);
        let listed = json!({ "branch": "wind", "pulls": [pull(json!({ "checks": checks }))] });
        desk.staged.holds("manage_pulls");
        desk.cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(50));
        settle(desk.cx);
        desk.staged.release("manage_pulls", Ok(listed));
        settle(desk.cx);
        assert_eq!(at("Plan", &mut desk), Some(before), "{standing}");
    }
    desk.goes(Place::Now);
    desk.goes_to("first");
    assert!(at("Show the wind", &mut desk).unwrap().top() < at("Plan", &mut desk).unwrap().top());
    let kept = desk.cx.update(|_, cx| {
        let device = cx.model().device.read(cx);
        device.get("agent-studio.pull-requests").map(str::to_owned)
    });
    let kept: Value = serde_json::from_str(&kept.unwrap()).unwrap();
    assert_eq!(kept["first"]["pulls"][0]["number"], 214);
    assert_eq!(
        kept["first"]["pulls"][0]["body"], "",
        "what only its own page shows"
    );
}

#[gpui_kit::test]
fn those_kept_stand_there_before_github_answered(cx: &mut TestAppContext) {
    let kept = json!({ "first": { "branch": "wind", "pulls": [pull(json!({}))] } });
    let device = json!({ "device": { "agent-studio.pull-requests": kept.to_string() } });
    let chats = vec![chat("first", "First", json!([reply("one", json!({}))]))];
    let held = |staged: &Staged| staged.holds("manage_pulls");
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let mut desk = open_with(workspace(chats, device), "first", held, nothing, cx);
    desk.is_seen("Show the wind");
}

/// They are read again after a reply, and as a check runs.
#[gpui_kit::test]
fn they_are_read_again(cx: &mut TestAppContext) {
    let runs = json!([{ "name": "Types", "standing": "runs",
        "began": "2026-12-22T14:59:50.000Z" }]);
    let mut desk = with(json!({ "pulls": [pull(json!({ "checks": runs }))] }), cx);
    let before = asked(&desk, "list").len();
    assert!(before >= 1);
    desk.cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(13));
    settle(desk.cx);
    let after = asked(&desk, "list").len();
    assert!(after > before);
    let run = desk.ask("first");
    let asks = asked(&desk, "list").len();
    desk.ends(&run, "complete");
    assert!(asked(&desk, "list").len() > asks);
}
