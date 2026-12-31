//! What a user does with comparisons, over an app a test plays: the checks of 1.x's
//! tests/comparisons.spec.ts that are the window's own.
use super::*;
use crate::{
    chat::ChatPage,
    model::{ChatSettings, Model, Start, Status, staged::Staged},
    testing::{click, keys, place, settle, stage},
};
use gpui_kit::{
    Bounds, Entity, IntoElement as _, Modifiers, ParentElement as _, Pixels, ScrollDelta,
    ScrollEvent, Styled as _, TestAppContext, VisualTestContext, div, point, px,
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

const STUDIO: &str = r"C:\Projects\studio";

struct Opened<'a> {
    staged: Staged,
    cx: &'a mut VisualTestContext,
}

/// A new chat in `folder`, on the chat's page, under what the composer shows of comparisons.
fn open<'a>(folder: &str, chats: Vec<Value>, cx: &'a mut TestAppContext) -> Opened<'a> {
    let status = json!({ "installed": true, "auth": "ready" });
    let workspace = json!({
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
            ],
            "accounts": [
                { "id": "a1", "name": "Personal", "provider": "claude", "purpose": "personal" },
                { "id": "a2", "name": "Work", "provider": "claude", "purpose": "work" },
            ],
            "connections": [
                { "id": "c1", "environmentId": "win", "accountId": "a1", "profile": "existing" },
                { "id": "c2", "environmentId": "win", "accountId": "a2", "profile": "isolated" },
            ],
        },
        "preferences": {
            "lastProvider": "claude", "modelByProvider": { "claude": "opus" },
            "connectionByProvider": { "claude": "c1" },
        },
        "conversations": chats,
        "accounts": {
            "statuses": { "c1": status, "c2": { "installed": true, "auth": "login" } },
            "models": { "c1": [{ "id": "opus", "name": "Opus 5.6", "fastMode": true,
                "reasoningLevels": ["low", "high"] }] },
        },
    });
    let staged = cx.update(|cx| {
        let staged = Model::stage(workspace, 0, cx);
        for call in ["release_conversation", "remove_comparison_worktrees"] {
            staged.answers(call, |_| Ok(Value::Null));
        }
        staged.answers("generate_title", |_| {
            Ok(json!({ "title": "The parser", "provider": "claude", "model": "haiku" }))
        });
        staged.answers("manage_repository", |_| {
            Ok(json!({ "repository": true, "current": "main", "branches": [{ "name": "main" }] }))
        });
        staged.answers("create_comparison_worktrees", |asked| {
            let trees = (1..=asked["count"].as_u64().unwrap()).map(|run| {
                json!({ "path": format!(r"C:\data\worktrees\1a2b3c4d-{run}\studio"),
                    "branch": format!("agent-studio/compare-1a2b3c4d-{run}") })
            });
            Ok(json!({ "snapshot": "abc", "worktrees": trees.collect::<Vec<_>>() }))
        });
        let location = json!({ "computerId": "pc", "environmentId": "win", "path": folder });
        let start = Start {
            location: serde_json::from_value(location).ok(),
            ..Start::default()
        };
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.start(start, cx));
        staged
    });
    let page = RefCell::<Option<Entity<ChatPage>>>::default();
    let (_, cx) = stage(cx, move |window, cx| {
        let mut page = page.borrow_mut();
        let page = page.get_or_insert_with(|| cx.new(|cx| ChatPage::new(window, cx)));
        let over = cx.model().nav.read(cx).over();
        let over: Vec<AnyView> = over.map(|(_, view)| view.clone()).collect();
        let whole =
            crate::kit::page(cx).put(div().flex().flex_col().size_full().child(page.clone()));
        over.into_iter()
            .fold(whole, |whole, over| whole.put(over))
            .into_any_element()
    });
    Opened { staged, cx }
}

impl Opened<'_> {
    fn shows(&mut self, name: &str) -> bool {
        place(name, self.cx).is_some()
    }

    fn click(&mut self, name: &str) {
        click(name, self.cx);
    }

    fn does(&mut self, does: impl FnOnce(&mut App)) {
        self.cx.update(|_, cx| does(cx));
        settle(self.cx);
    }

    /// Sends the task, and answers whether its runs began.
    fn sends(&mut self, text: &'static str) -> Option<bool> {
        let told = Rc::new(RefCell::new(None));
        let tell = told.clone();
        self.does(|cx| {
            let sent = send_with(text.into(), Vec::new(), cx);
            cx.spawn(async move |_| *tell.borrow_mut() = Some(sent.await))
                .detach();
        });
        *told.borrow()
    }

    fn trouble(&mut self) -> Option<String> {
        let trouble = self.cx.update(|_, cx| Comparing::trouble(cx));
        trouble.map(|trouble| trouble.to_string())
    }

    /// The comparison the workspace keeps, as it is saved.
    fn kept(&self) -> Value {
        self.staged.settings()["comparisons"][0].clone()
    }

    /// What went to the app so far, as `sends::Ask`.
    fn sent(&self) -> Vec<Value> {
        let asked = self.staged.asked("send_message").into_iter();
        asked.map(|asked| asked["ask"].clone()).collect()
    }

    /// How each run stands, by its column's word.
    fn stand(&mut self) -> Vec<&'static str> {
        self.cx.update(|_, cx| {
            let settings = cx.model().workspace.read(cx).settings();
            let runs = settings.comparisons[0].runs.clone();
            let workspace = cx.model().workspace.read(cx);
            let of = |run: &crate::model::settings::ComparisonRun| {
                let chat = workspace.held(&run.conversation_id).expect("held whole");
                numbers::Standing::of(&chat.read(cx).messages).name()
            };
            runs.iter().map(of).collect()
        })
    }

    fn shown(&mut self) -> Place {
        self.cx
            .update(|_, cx| cx.model().nav.read(cx).place().clone())
    }
}

fn text(value: &Value) -> SharedString {
    value.as_str().unwrap_or_default().to_owned().into()
}

#[gpui_kit::test]
fn the_same_task_runs_twice_side_by_side_in_worktrees_of_their_own(cx: &mut TestAppContext) {
    let mut app = open(STUDIO, vec![], cx);
    assert!(app.shows("start/branch"));
    // It starts with who answers and another beside that, here the same: there is one model alone.
    app.does(toggle);
    assert!(app.shows("compare-runs") && !app.shows("start/branch"));
    app.does(|cx| {
        let first = Comparing::draft(cx).unwrap().choices[0].id.clone();
        Comparing::remove(&first, cx);
    });
    assert_eq!(app.sends("Fix the parser"), Some(false));
    assert_eq!(app.trouble().as_deref(), Some("Add another run."));
    app.click("compare-add");
    assert_eq!(app.trouble(), None);
    let total = app.cx.update(|_, cx| Comparing::draft(cx).unwrap().total());
    assert_eq!(total, 2);
    assert!(app.staged.asked("create_comparison_worktrees").is_empty());
    assert_eq!(app.sends("  Fix the parser "), Some(true));

    // The computer makes a worktree for each run from one snapshot, and each works in its own.
    let made = app.staged.asked("create_comparison_worktrees");
    assert_eq!(made.len(), 1);
    assert_eq!(
        (&made[0]["path"], &made[0]["count"]),
        (&json!(STUDIO), &json!(2))
    );
    let sent = app.sent();
    let [first, second] = [0, 1].map(|at| text(&sent[at]["conversationId"]));
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["message"]["blocks"][0]["text"], "Fix the parser");
    assert_ne!(sent[0]["message"]["id"], sent[1]["message"]["id"]);
    assert_eq!(sent[0]["modelName"], "Opus 5.6");
    for (chat, run) in [(&first, 1), (&second, 2)] {
        let saved = app.staged.chat(chat).unwrap();
        let path = format!(r"C:\data\worktrees\1a2b3c4d-{run}\studio");
        assert_eq!(saved["location"]["path"], path);
        // One title names them all.
        assert_eq!(saved["title"], "The parser");
        assert_eq!(saved["titleStatus"], "generated");
    }
    let kept = app.kept();
    assert_eq!(
        (&kept["isolation"], &kept["id"]),
        (&json!("worktree"), &made[0]["comparisonId"])
    );
    assert_eq!(kept["location"]["path"], STUDIO);
    assert_eq!(
        kept["runs"],
        json!([
            { "conversationId": first, "worktree": 0, "branch": "agent-studio/compare-1a2b3c4d-1" },
            { "conversationId": second, "worktree": 1, "branch": "agent-studio/compare-1a2b3c4d-2" },
        ])
    );
    // The comparison takes the chat's place, listed by its first run, and nothing leads back to the new chat it was.
    assert_eq!(app.shown(), Place::Chat(first.clone()));
    let leads = app
        .cx
        .update(|window, cx| crate::frame::leads_back(window, cx));
    assert_eq!(leads, None);
    assert!(app.shows("run-0-header") && app.shows("run-1-header"));
    assert!(!app.shows("compare-runs"));
    let order: Vec<SharedString> = app.cx.update(|_, cx| {
        let rows = cx.model().workspace.read(cx).rows();
        rows.map(|row| row.id.clone()).collect()
    });
    assert_eq!(order, [first.clone(), second.clone()]);
    assert_eq!(app.stand(), ["Running", "Running"]);

    // Each is live, and says what it came to.
    let run = |at: usize| sent[at]["runId"].as_str().unwrap().to_owned();
    app.staged.says(
        &run(0),
        vec![json!({ "kind": "text", "text": "First answer" })],
    );
    app.staged.ends(&run(0), "complete");
    settle(app.cx);
    assert_eq!(app.stand(), ["Done", "Running"]);
    let used = json!({ "kind": "usage", "input": 1200, "output": 300, "costUsd": 0.42,
        "sessionCostUsd": 0.42, "scope": "reply" });
    app.staged.says(&run(1), vec![used]);
    settle(app.cx);
    let numbers = app.cx.update(|_, cx| {
        let grid = Comparing::of(cx).read(cx).grid.clone().unwrap().1;
        grid.read(cx).numbers_of(&second).unwrap()
    });
    assert_eq!(
        (numbers.tokens(), numbers.cost()),
        ("1.5K".into(), "$0.42".into())
    );
    app.staged.ends(&run(1), "complete");
    settle(app.cx);

    // Picking the second offers its changes to the folder.
    assert!(!app.shows("apply"));
    app.click("run-1/pick");
    assert_eq!(app.kept()["picked"], *second);
    app.staged.answers("comparison_changes", |_| {
        Ok(json!([{ "path": "src/new.ts", "status": "added" }]))
    });
    app.click("apply");
    app.click("confirm");
    assert!(!app.shows("comparison-dialog"));
    let id = made[0]["comparisonId"].clone();
    let applied = |apply: bool| json!({ "comparisonId": id, "run": 1, "apply": apply });
    let asked = app.staged.asked("comparison_changes");
    assert_eq!(asked, [applied(false), applied(true)]);
    assert!(app.kept()["applied"].is_string());
    // Pressed again it is no longer picked.
    app.click("run-1/pick");
    assert!(app.kept().get("picked").is_none());

    // An alert about any run opens the comparison, whose runs are all on screen.
    let runs = [first.clone(), second.clone()];
    app.cx.update(|_, cx| {
        assert_eq!(listed_by(&second, cx), first);
        assert_eq!(on_screen_with(&first, cx), runs);
    });

    // A run opens as a chat of its own, which leads back, also where it is the one listed.
    app.click("run-0/open");
    assert_eq!(app.shown(), Place::Chat(first.clone()));
    assert!(app.shows("of-comparison") && !app.shows("run-0-header"));
    app.cx.update(|_, cx| {
        assert_eq!(on_screen_with(&first, cx), runs[..1]);
    });
    app.click("of-comparison");
    assert!(!app.shows("of-comparison") && app.shows("run-0-header"));
    // As does what goes back in the window.
    app.click("run-0/open");
    let leads = |app: &mut Opened| {
        let leads = app
            .cx
            .update(|window, cx| crate::frame::leads_back(window, cx));
        leads.map(|name| name.to_string())
    };
    assert_eq!(leads(&mut app).as_deref(), Some("the comparison"));
    let goes = |window: &mut Window, cx: &mut App| crate::frame::go_back(window, cx);
    assert!(app.cx.update(goes));
    settle(app.cx);
    assert!(!app.shows("of-comparison") && app.shows("run-0-header"));
    assert_eq!(leads(&mut app), None);
    // Whoever left it by itself comes back to it so, and its own button leads to all of them as the window's does.
    app.click("run-0/open");
    let to = |place: Place, cx: &mut App| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(place, cx));
    };
    app.does(|cx| to(Place::Now, cx));
    assert!(app.cx.update(goes));
    settle(app.cx);
    assert!(app.shows("of-comparison") && !app.shows("run-0-header"));
    assert_eq!(leads(&mut app).as_deref(), Some("the comparison"));
    // So they do where a page closes onto it, or its tab is gone to. One that is opened is the comparison again.
    for way in ["the page closes", "its tab", "the list"] {
        app.does(|cx| to(Place::Settings, cx));
        let first = first.clone();
        app.does(|cx| match way {
            "its tab" => to(Place::Chat(first), cx),
            "the list" => crate::sidebar::open(&first, cx),
            _ => {
                let nav = cx.model().nav.clone();
                nav.update(cx, |nav, cx| nav.close_tab(nav.tab(), cx));
            }
        });
        let alone = way == "the page closes";
        assert_eq!(app.shows("of-comparison"), alone, "{way}");
        assert_eq!(app.shows("run-0-header"), !alone, "{way}");
        if !alone {
            app.click("run-0/open");
        }
    }
    app.click("of-comparison");
    app.does(|cx| to(Place::Now, cx));
    assert!(app.cx.update(goes));
    settle(app.cx);
    assert!(!app.shows("of-comparison") && app.shows("run-0-header"));
    app.click("run-1/open");
    assert_eq!(app.shown(), Place::Chat(second.clone()));
    assert!(app.shows("of-comparison") && !app.shows("run-0-header"));

    // Its worktrees are removed once the CLIs in them were let go of.
    app.click("of-comparison");
    app.click("remove-worktrees");
    app.click("confirm");
    assert_eq!(app.staged.asked("release_conversation").len(), 2);
    assert_eq!(
        app.staged.asked("remove_comparison_worktrees"),
        [json!({ "comparisonId": id })]
    );
    assert!(app.kept()["removed"].is_string());
    assert!(!app.shows("remove-worktrees") && !app.shows("apply"));
}

#[gpui_kit::test]
fn standalone_runs_go_one_after_another_and_a_waiting_one_starts_when_asked(
    cx: &mut TestAppContext,
) {
    let mut app = open("", vec![], cx);
    app.does(toggle);
    app.click("compare-add");
    app.click("one-at-a-time");
    let turns = app
        .cx
        .update(|_, cx| Comparing::draft(cx).unwrap().one_at_a_time);
    assert!(turns);
    assert_eq!(app.sends("Model a lantern"), Some(true));
    // No worktrees without a folder: each gets a Standalone folder of its own.
    assert!(app.staged.asked("create_comparison_worktrees").is_empty());
    let kept = app.kept();
    assert_eq!(
        (&kept["isolation"], &kept["oneAtATime"]),
        (&json!("standalone"), &json!(true))
    );
    assert_eq!(app.sent().len(), 1);
    assert_eq!(app.stand(), ["Running", "Waiting", "Waiting"]);
    // Those that wait hold the task, which the app's own start of them answers.
    let runs: Vec<SharedString> = kept["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| text(&run["conversationId"]))
        .collect();
    for run in &runs[1..] {
        let messages = app.staged.chat(run).unwrap()["messages"].clone();
        assert_eq!(messages.as_array().unwrap().len(), 1);
        assert_eq!(messages[0]["blocks"][0]["text"], "Model a lantern");
    }
    assert!(app.shows("run-1-waiting") && app.shows("run-2-waiting"));
    app.click("run-2/start");
    assert_eq!(app.stand(), ["Running", "Waiting", "Running"]);
    let sent = app.sent();
    assert_eq!(sent[1]["conversationId"], *runs[2]);
    assert_eq!(sent[1].get("message"), None, "it answers the task it holds");
    // It does not start twice.
    app.does(|cx| send::start_waiting(&runs[2], cx));
    assert_eq!(app.sent().len(), 2);
    assert!(!app.shows("remove-worktrees"));
}

#[gpui_kit::test]
fn a_comparison_that_cannot_start_keeps_what_was_chosen(cx: &mut TestAppContext) {
    let mut app = open(STUDIO, vec![], cx);
    app.does(toggle);
    app.click("compare-add");
    let refused = "Compare needs a git repository, or Standalone.";
    app.staged
        .answers("create_comparison_worktrees", move |_| Err(refused.into()));
    assert_eq!(app.sends("Fix the parser"), Some(false));
    assert_eq!(app.trouble().as_deref(), Some(refused));
    assert!(app.sent().is_empty() && app.kept().is_null());
    assert!(app.shows("compare-runs"));
    // An account that is not signed in cannot run one, which says so before anything is made.
    app.does(|cx| {
        let first = Comparing::draft(cx).unwrap().choices[0].clone();
        let settings = ChatSettings {
            connection_id: Some("c2".into()),
            ..first.settings
        };
        change_run(&first.id, settings, cx);
    });
    assert_eq!(app.sends("Fix the parser"), Some(false));
    let trouble = app.trouble().unwrap();
    assert!(
        trouble.ends_with("cannot run on this computer now."),
        "{trouble}"
    );
    assert_eq!(app.staged.asked("create_comparison_worktrees").len(), 1);
    // Turned off, the new chat is like any other again.
    app.does(toggle);
    assert!(!app.shows("compare-runs") && app.shows("start/branch"));
    assert_eq!(app.trouble(), None);
}

/// Each run has the menu of who answers for itself, and the next message keeps what it had.
#[gpui_kit::test]
fn who_answers_a_run_is_chosen_by_its_chip(cx: &mut TestAppContext) {
    let mut app = open(STUDIO, vec![], cx);
    app.does(toggle);
    let settings = |app: &mut Opened| -> Vec<ChatSettings> {
        app.cx.update(|_, cx| {
            let draft = Comparing::draft(cx).unwrap();
            draft
                .choices
                .iter()
                .map(|choice| choice.settings.clone())
                .collect()
        })
    };
    let id = app
        .cx
        .update(|_, cx| Comparing::draft(cx).unwrap().choices[1].id.clone());
    let before = settings(&mut app);
    app.click(&format!("run/{id}/open"));
    app.click("level/high");
    app.click("fast");
    keys("escape", app.cx);
    let after = settings(&mut app);
    assert_eq!(after[0], before[0]);
    assert_eq!(
        (&*after[1].reasoning, after[1].fast_mode),
        ("high", Some(true))
    );
    let next = app.cx.update(|_, cx| cx.model().next.read(cx).settings(cx));
    assert_ne!(&*next.reasoning, "high");
    // With one run left there is nothing to compare.
    app.click(&format!("run/{id}/remove"));
    assert_eq!(settings(&mut app).len(), 1);
}

#[gpui_kit::test]
fn a_task_left_while_its_runs_are_prepared_starts_out_of_sight(cx: &mut TestAppContext) {
    let mut app = open(STUDIO, vec![], cx);
    app.does(toggle);
    app.staged.holds("create_comparison_worktrees");
    app.sends("Fix the parser");
    assert!(app.cx.update(|_, cx| preparing(cx)));
    // Nothing of it changes meanwhile.
    app.click("compare-add");
    app.does(toggle);
    let total = app.cx.update(|_, cx| Comparing::draft(cx).unwrap().total());
    assert_eq!(total, 2);
    app.does(|cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    });
    app.staged.lets_go("create_comparison_worktrees");
    settle(app.cx);
    assert_eq!(app.sent().len(), 2);
    assert_eq!(app.shown(), Place::Settings);
}

#[gpui_kit::test]
fn a_comparison_goes_with_its_runs_and_its_worktrees(cx: &mut TestAppContext) {
    let mut app = open(STUDIO, vec![], cx);
    app.does(toggle);
    app.sends("Fix the parser");
    for ask in app.sent() {
        app.staged.ends(ask["runId"].as_str().unwrap(), "cancelled");
    }
    settle(app.cx);
    assert_eq!(app.stand(), ["Stopped", "Stopped"]);
    let runs = app.kept()["runs"].clone();
    let runs: Vec<SharedString> = [0, 1].map(|at| text(&runs[at]["conversationId"])).into();
    // One deleted by itself, as on another device, leaves its place.
    let remove = |cx: &mut App, chat: &SharedString| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.remove_chats(std::slice::from_ref(chat), cx)
        });
    };
    app.does(|cx| remove(cx, &runs[1]));
    assert!(app.shows("run-1-header"));
    let error = "Something still uses them.";
    app.staged
        .answers("remove_comparison_worktrees", move |_| Err(error.into()));
    app.does(|cx| {
        remove(cx, &runs[0]);
        deleted(&runs[0], cx);
    });
    assert_eq!(app.staged.asked("remove_comparison_worktrees").len(), 1);
    assert!(app.kept().is_null());
    let told = app
        .cx
        .update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    assert_eq!(
        told.as_deref(),
        Some("The comparison's worktrees were kept: Something still uses them.")
    );
}

/// A run of an earlier start of the app, whose task was answered so often, the last one `status`.
fn old(id: &str, answers: usize, status: &str) -> Value {
    let message = |at: usize| {
        let (role, status) = match at {
            0 => ("user", "complete"),
            at if at == answers => ("assistant", status),
            _ => ("assistant", "complete"),
        };
        json!({ "id": format!("{id}-{at}"), "role": role, "status": status,
            "blocks": [{ "type": "markdown", "text": "It goes on for some lines. ".repeat(20) }] })
    };
    json!({ "id": id, "title": "Old", "settings": { "provider": "claude", "model": "opus" },
        "messages": (0..=answers).map(message).collect::<Vec<_>>() })
}

/// The window shows the comparison of the chats `runs`, whose worktrees are gone.
fn shows(app: &mut Opened, runs: &[&str]) {
    let runs = runs.iter().map(|id| json!({ "conversationId": id }));
    let comparison = json!({ "id": "old", "createdAt": "", "at": "",
        "isolation": "worktree", "removed": "2026-11-24T10:00:00.000Z",
        "location": { "computerId": "pc", "environmentId": "win", "path": STUDIO },
        "runs": runs.collect::<Vec<_>>() });
    app.does(|cx| {
        let comparison = serde_json::from_value(comparison).unwrap();
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.change_settings(|raw| list::add(raw, &comparison), cx);
        });
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("a".into()), cx));
    });
}

#[gpui_kit::test]
fn a_run_is_named_over_its_messages_however_far_they_are_scrolled(cx: &mut TestAppContext) {
    let chats = ["a", "b", "c", "d"].map(|id| old(id, 12, "complete"));
    let mut app = open(STUDIO, chats.into(), cx);
    shows(&mut app, &["a", "b", "c", "d"]);
    let of = |name: &str, app: &mut Opened| -> Bounds<Pixels> {
        place(name, app.cx).unwrap_or_else(|| panic!("there is no {name}"))
    };
    let scroll = |by: [f32; 2], app: &mut Opened| {
        let at = of("run-0-header", app).center() + point(px(0.), px(200.));
        app.cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(by[0]), px(by[1]))),
            modifiers: Modifiers::default(),
            ..ScrollEvent::default()
        });
        settle(app.cx);
    };
    let (heading, column) = (of("run-0-header", &mut app), of("run-0", &mut app));
    scroll([0., -400.], &mut app);
    assert_eq!(of("run-0-header", &mut app), heading);
    assert_eq!(of("run-0", &mut app), column);
    // Four of them are wider than the window: their headings go sideways with them.
    scroll([-150., 0.], &mut app);
    let aside = of("run-0-header", &mut app);
    assert_eq!(aside.top(), heading.top());
    assert!(aside.left() < heading.left() - px(100.));
    assert_eq!(of("run-2-header", &mut app).top(), heading.top());
}

#[gpui_kit::test]
fn a_run_stands_as_its_reply_does_whatever_started_it(cx: &mut TestAppContext) {
    // One of them failed.
    let chats = vec![old("a", 1, "complete"), old("b", 1, "error")];
    let mut app = open(STUDIO, chats, cx);
    shows(&mut app, &["a", "b"]);
    assert_eq!(app.stand(), ["Done", "Failed"]);
    let latest = app.cx.update(|_, cx| {
        let row = cx.model().workspace.read(cx).row("b").unwrap();
        row.latest_reply().unwrap().status
    });
    assert_eq!(latest, Status::Error);
    // Nothing is left to apply or remove.
    app.click("run-0/pick");
    assert!(!app.shows("apply") && !app.shows("remove-worktrees"));
}
