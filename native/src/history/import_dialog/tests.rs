//! Importing the chats of the CLIs, over places that are played here.
use crate::{
    model::{HasModel, Model, staged::Staged},
    testing::{click, keys, place, settle, stage_over},
};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const HERE: &str = "10000000-0000-4000-8000-000000000001";
const PC: &str = "20000000-0000-4000-8000-000000000001";
const WINDOWS: &str = "30000000-0000-4000-8000-000000000001";
/// The accounts, and how each is signed in.
const PERSONAL: [&str; 2] = [
    "40000000-0000-4000-8000-000000000001",
    "50000000-0000-4000-8000-000000000001",
];
const WORK: [&str; 2] = [
    "40000000-0000-4000-8000-000000000002",
    "50000000-0000-4000-8000-000000000002",
];

fn chat(key: &str, title: &str, updated: &str, more: Value) -> Value {
    let mut chat = json!({ "key": key, "session": format!("session of {key}"), "title": title,
        "preview": format!("First prompt of {title}"), "path": "C:\\Projects\\voxel",
        "updatedAt": updated, "origin": "desktop", "connectionId": PERSONAL[1],
        "location": { "computerId": PC, "environmentId": WINDOWS, "path": "C:\\Projects\\voxel" } });
    let more = more.as_object().cloned().unwrap_or_default();
    chat.as_object_mut().unwrap().extend(more);
    chat
}

/// The import open over two accounts' places, each listing what it is given, or failing.
fn open(places: [Value; 2], cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let connection = |of: [&str; 2]| json!({ "id": of[1], "accountId": of[0], "environmentId": WINDOWS, "profile": "existing" });
    let workspace = json!({
        "installation": { "id": WINDOWS, "computerId": PC, "name": "PC", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": PC, "name": "PC" }],
            "environments": [
                { "id": WINDOWS, "computerId": PC, "name": "Windows", "platform": "windows" },
            ],
            "accounts": [
                { "id": PERSONAL[0], "name": "Personal", "provider": "claude", "purpose": "personal" },
                { "id": WORK[0], "name": "Work", "provider": "codex", "purpose": "work" },
            ],
            "connections": [connection(PERSONAL), connection(WORK)],
        },
        "conversations": [{ "id": HERE, "title": "Here already", "messages": [],
            "settings": { "provider": "claude", "model": "opus" },
            "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z" }],
        "answers": { "list_import_sources": [
            { "id": "one", "provider": "claude", "environmentId": WINDOWS, "connectionId": PERSONAL[1] },
            { "id": "other", "provider": "codex", "environmentId": WINDOWS, "connectionId": WORK[1] },
        ] },
    });
    let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
    staged.answers("list_importable_chats", move |asked| {
        let at = usize::from(asked["source"] == "other");
        match &places[at] {
            Value::String(why) => Err(why.clone()),
            listed => Ok(json!({ "source": asked["source"], "chats": listed })),
        }
    });
    cx.run_until_parked();
    let cx = stage_over(cx);
    cx.update(|_, cx| crate::history::import(cx));
    settle(cx);
    (staged, cx)
}

/// How many chats are listed.
fn listed(cx: &mut VisualTestContext) -> usize {
    let mut count = 0;
    while place(&format!("chat at {}", count + 1), cx).is_some() {
        count += 1;
    }
    count
}

/// Whether the chat `key` is listed above `other`.
fn is_above(key: &str, other: &str, cx: &mut VisualTestContext) -> bool {
    let mut top = |key: &str| place(&format!("import/{key}/chosen"), cx).unwrap().top();
    top(key) < top(other)
}

fn choose(key: &str, cx: &mut VisualTestContext) {
    click(&format!("import/{key}/chosen"), cx);
}

fn read_as(asked: &Value) -> Value {
    json!({ "title": "Speed up the mesher", "provider": "claude", "model": "claude-opus-5-5",
        "reasoning": "high", "connectionId": asked["connectionId"],
        "createdAt": "2026-09-01T10:00:00Z", "updatedAt": "2026-09-02T10:00:00Z",
        "messages": [
            { "role": "user", "text": "Why?", "status": "complete",
                "createdAt": "2026-09-01T10:00:00Z" },
            { "role": "assistant", "status": "complete", "createdAt": "2026-09-01T10:00:02Z",
                "events": [{ "kind": "text", "text": "Cache the meshes." }] },
        ] })
}

#[gpui_kit::test]
fn the_chats_of_every_place_are_listed_the_newest_first(cx: &mut TestAppContext) {
    let day = |day: u32| format!("2026-09-0{day}T10:00:00Z");
    let mesher = chat("mesher", "Speed up the voxel mesher", &day(2), json!({}));
    let mut copy = mesher.clone();
    (copy["key"], copy["updatedAt"]) = ("copy".into(), day(1).into());
    let studio = chat(
        "studio",
        "One of ours",
        &day(4),
        json!({ "origin": "studio" }),
    );
    let codex = chat(
        "codex",
        "Tidy the notes",
        &day(3),
        json!({ "connectionId": WORK[1] }),
    );
    let (_, cx) = open([json!([mesher, copy, studio]), json!([codex])], cx);
    assert_eq!(
        listed(cx),
        2,
        "a session shows once, and what the app started not at all"
    );
    assert!(is_above("codex", "mesher", cx));
    click("import/studio", cx);
    assert_eq!(listed(cx), 3);
    click("import/search", cx);
    cx.simulate_input("VOXEL mesher");
    settle(cx);
    assert_eq!(listed(cx), 1);
    keys("backspace", cx);
    crate::testing::choose_all(cx);
    keys("backspace", cx);
    // One account at a time.
    crate::testing::choose("import/account", "Work", cx);
    assert_eq!(listed(cx), 1);
    assert!(place("import/codex/chosen", cx).is_some());
    crate::testing::choose("import/account", "All accounts", cx);
    // Or one agent.
    click("tab/Claude Code", cx);
    assert_eq!(listed(cx), 2);
    assert!(place("import/codex/chosen", cx).is_none());
}

/// Opened again it has what it listed last, until all places are read anew.
#[gpui_kit::test]
fn what_was_listed_shows_at_once_the_next_time(cx: &mut TestAppContext) {
    let one = |key: &str| chat(key, key, "2026-09-02T10:00:00Z", json!({}));
    let (staged, cx) = open([json!([one("a"), one("b")]), json!([])], cx);
    assert_eq!(listed(cx), 2);
    keys("escape", cx);
    assert!(place("chat at 1", cx).is_none());
    staged.holds("list_importable_chats");
    cx.update(|_, cx| crate::history::import(cx));
    assert!(place("comes", cx).is_none());
    assert_eq!(listed(cx), 2);
    let anew = json!({ "source": "one", "chats": [one("c")] });
    staged.release("list_importable_chats", Ok(anew));
    settle(cx);
    assert_eq!(listed(cx), 2, "the other place is yet to be read");
    // What one chooses stays chosen, and is brought in by what there is now alone.
    click("import/all", cx);
    click("import/confirm", cx);
    assert!(staged.asked("import_chat").is_empty());
    staged.release(
        "list_importable_chats",
        Ok(json!({ "source": "other", "chats": [] })),
    );
    settle(cx);
    assert_eq!(listed(cx), 1);
}

/// That some were left out is said of what was listed, and no longer once all were.
#[gpui_kit::test]
fn a_list_is_told_to_be_cut_only_while_it_is(cx: &mut TestAppContext) {
    let one = |key: &str| chat(key, key, "2026-09-02T10:00:00Z", json!({}));
    let (staged, cx) = open([json!([]), json!([])], cx);
    let lists = |cut: bool| {
        let chats = json!([one("a")]);
        staged.answers("list_importable_chats", move |asked| {
            let first = asked["source"] == "one";
            Ok(
                json!({ "source": asked["source"], "truncated": cut && first,
                "chats": if first { chats.clone() } else { json!([]) } }),
            )
        });
    };
    let opens = |cx: &mut VisualTestContext| {
        keys("escape", cx);
        cx.update(|_, cx| crate::history::import(cx));
        settle(cx);
        crate::testing::reads(cx)
            .iter()
            .any(|line| line.contains("most recent chats"))
    };
    lists(true);
    assert!(opens(cx));
    staged.holds("list_importable_chats");
    assert!(opens(cx), "what shows is the cut one still");
    lists(false);
    assert!(!opens(cx));
}

#[gpui_kit::test]
fn chosen_chats_go_into_history_and_a_failed_one_can_be_tried_again(cx: &mut TestAppContext) {
    let day = |day: u32| format!("2026-09-0{day}T10:00:00Z");
    let here = json!({ "conversationId": HERE });
    let chats = json!([
        chat("mesher", "Speed up the mesher", &day(3), json!({})),
        chat("notes", "Tidy the notes", &day(2), json!({})),
        chat("here", "Here already", &day(1), here),
    ]);
    let (staged, cx) = open([chats, json!([])], cx);
    staged.answers("import_chat", |asked| match asked["key"].as_str() {
        Some("mesher") => Ok(read_as(asked)),
        _ => Err("This chat is no longer in its CLI profile".into()),
    });
    // One that is here already can only be opened.
    click("import/all", cx);
    click("import/confirm", cx);
    let asked = staged.asked("import_chat");
    let keys: Vec<_> = asked
        .iter()
        .map(|asked| asked["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["mesher", "notes"]);
    assert_eq!(asked[0]["connectionId"], PERSONAL[1]);
    assert!(place("import/errors", cx).is_some());
    let id = asked[0]["conversationId"].as_str().unwrap().to_owned();
    let saved = staged.chat(&id).unwrap();
    assert_eq!(
        (&saved["title"], &saved["archived"]),
        (&"Speed up the mesher".into(), &true.into())
    );
    assert_eq!(saved["settings"]["connectionId"], PERSONAL[1]);
    assert_eq!(
        saved["messages"][1]["blocks"][0]["text"],
        "Cache the meshes."
    );
    // What failed stays chosen.
    click("import/confirm", cx);
    assert_eq!(staged.asked("import_chat").len(), 3);
    assert_eq!(staged.asked("import_chat")[2]["key"], "notes");
    click("import/mesher/open", cx);
    assert!(place("import-chats", cx).is_none());
    let shown = cx.update(|_, cx| cx.model().nav.read(cx).chat().cloned());
    assert_eq!(shown.unwrap(), id);
}

#[gpui_kit::test]
fn a_chat_no_window_could_read_is_not_imported(cx: &mut TestAppContext) {
    let at = "2026-09-01T10:00:00Z";
    let chats = json!([chat("a", "A", at, json!({}))]);
    let (staged, cx) = open([chats, json!([])], cx);
    staged.answers("import_chat", |asked| {
        let mut read = read_as(asked);
        read["messages"][1]["status"] = "paused".into();
        Ok(read)
    });
    click("import/all", cx);
    click("import/confirm", cx);
    let asked = staged.asked("import_chat");
    let id = asked[0]["conversationId"].as_str().unwrap();
    assert!(
        staged.chat(id).is_none(),
        "every device refuses such a chat"
    );
    assert!(place("import/errors", cx).is_some());
    // It stays chosen, as any that failed.
    click("import/confirm", cx);
    assert_eq!(staged.asked("import_chat").len(), 2);
}

#[gpui_kit::test]
fn a_place_that_cannot_be_read_leaves_the_others_usable(cx: &mut TestAppContext) {
    let one = chat("one", "Readable", "2026-09-01T10:00:00Z", json!({}));
    let (_, cx) = open(
        [
            json!([one]),
            "Could not start Codex to read its chats".into(),
        ],
        cx,
    );
    assert_eq!(listed(cx), 1);
    assert!(place("import/failures", cx).is_some());
    choose("one", cx);
    click("import/close", cx);
    assert!(place("import-chats", cx).is_none());
}

#[gpui_kit::test]
fn a_newer_copy_from_another_place_takes_the_choice_over(cx: &mut TestAppContext) {
    let (staged, cx) = open([json!([]), json!([])], cx);
    staged.holds("list_importable_chats");
    click("import/again", cx);
    let copy = |key: &str, day: u32| {
        let mut copy = chat(
            key,
            "One session",
            &format!("2026-09-0{day}T10:00:00Z"),
            json!({}),
        );
        copy["session"] = "s".into();
        json!({ "source": key, "chats": [copy] })
    };
    staged.release("list_importable_chats", Ok(copy("older", 1)));
    settle(cx);
    choose("older", cx);
    staged.release("list_importable_chats", Ok(copy("newer", 2)));
    settle(cx);
    assert_eq!(listed(cx), 1);
    staged.answers("import_chat", |asked| Ok(read_as(asked)));
    click("import/confirm", cx);
    assert_eq!(staged.asked("import_chat")[0]["key"], "newer");
}

#[gpui_kit::test]
fn an_import_stops_after_the_chat_it_is_at_and_is_not_closed_before(cx: &mut TestAppContext) {
    let at = "2026-09-01T10:00:00Z";
    let chats = json!([chat("a", "A", at, json!({})), chat("b", "B", at, json!({}))]);
    let (staged, cx) = open([chats, json!([])], cx);
    click("import/all", cx);
    staged.holds("import_chat");
    click("import/confirm", cx);
    keys("escape", cx);
    // Opened again it is the same one.
    cx.update(|_, cx| crate::history::import(cx));
    settle(cx);
    click("import/stop", cx);
    let asked = staged.asked("import_chat").remove(0);
    staged.release("import_chat", Ok(read_as(&asked)));
    settle(cx);
    assert_eq!(staged.asked("import_chat").len(), 1);
    assert!(place("import/close", cx).is_some());
    keys("escape", cx);
    assert!(place("import-chats", cx).is_none());
}

/// Another place may have a newer copy of what was chosen: nothing is brought in before all of them were read.
#[gpui_kit::test]
fn nothing_is_brought_in_before_every_place_was_read_again(cx: &mut TestAppContext) {
    let (staged, cx) = open([json!([]), json!([])], cx);
    staged.holds("list_importable_chats");
    click("import/again", cx);
    let copy = |key: &str, day: u32| {
        let at = format!("2026-09-0{day}T10:00:00Z");
        let mut copy = chat(key, "One session", &at, json!({}));
        copy["session"] = "s".into();
        json!({ "source": key, "chats": [copy] })
    };
    staged.release("list_importable_chats", Ok(copy("older", 1)));
    settle(cx);
    choose("older", cx);
    staged.answers("import_chat", |asked| Ok(read_as(asked)));
    click("import/confirm", cx);
    assert_eq!(staged.asked("import_chat"), Vec::<Value>::new());
    staged.release("list_importable_chats", Ok(copy("newer", 2)));
    settle(cx);
    click("import/confirm", cx);
    assert_eq!(staged.asked("import_chat")[0]["key"], "newer");
}
