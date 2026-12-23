//! What Model context does for the chat the window shows, in a window that is never shown.
mod aloud;

use super::badge;
use crate::{
    model::{HasModel, Letter, Model, Place, Sent, staged::Staged, user_message},
    testing::{click, keys, place, settle, stage_over},
};
use gpui_kit::{TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};

const CHAT: &str = "10000000-0000-4000-8000-000000000001";
const SIGN_IN: &str = "5f3605d1-7c60-4ce7-aeb5-1519a5a550ad";

fn entry(name: &str, kind: &str, status: &str) -> Value {
    json!({ "name": name, "path": format!("C:\\atlas\\{name}"), "kind": kind, "scope": "Project",
        "status": status, "detail": "" })
}

fn file(name: &str, bytes: u64) -> Value {
    let mut file = entry(name, "instructions", "reported");
    file["bytes"] = bytes.into();
    file["chars"] = bytes.into();
    file
}

fn inventory(entries: Vec<Value>) -> Value {
    json!({ "provider": "claude", "model": "opus", "checkedAt": 1_797_951_492_000_i64,
        "execution": "Windows", "folder": "C:\\atlas", "profile": "C:\\profile", "entries": entries })
}

/// The chat of an agent of `provider`, whose account finds `entries`.
fn staged(provider: &str, entries: Vec<Value>, cx: &mut TestAppContext) -> Staged {
    let workspace = json!({
        "installation": { "id": "win", "computerId": "pc", "name": "PC", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "PC" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
            ],
            "accounts": [{ "id": "a", "name": "Work", "provider": provider, "purpose": "work" }],
            "connections": [
                { "id": "c1", "accountId": "a", "environmentId": "win", "profile": "existing" },
            ],
        },
        "conversations": [{
            "id": CHAT, "title": "Atlas", "createdAt": "2026-12-22T10:00:00.000Z",
            "updatedAt": "2026-12-22T10:00:00.000Z",
            "settings": { "provider": provider, "model": "opus", "reasoning": "",
                "instructions": "", "connectionId": "c1" },
            "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\atlas" },
            "messages": [
                { "id": "m1", "role": "user", "status": "complete",
                    "createdAt": "2026-12-22T10:00:00.000Z",
                    "blocks": [{ "type": "markdown", "text": "Hello" }] },
            ],
        }],
    });
    let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
    let found = inventory(entries);
    let measured = found.clone();
    staged.answers("read_context", move |_| Ok(found.clone()));
    staged.answers("read_instruction_files", move |_| Ok(measured.clone()));
    let nav = cx.update(|cx| cx.model().nav.clone());
    cx.run_until_parked();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(CHAT.into()), cx));
    cx.run_until_parked();
    staged
}

/// Opens Model context in a window.
fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let cx = stage_over(cx);
    again(cx);
    cx
}

fn again(cx: &mut VisualTestContext) {
    cx.update(|_, cx| super::open(cx));
    settle(cx);
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    place("model-context", cx).is_some()
}

/// The actions a manager of the profile was asked for, by their kinds.
fn asked(staged: &Staged, name: &str) -> Vec<String> {
    let asked = staged.asked(name);
    let kinds = asked.iter().map(|asked| &asked["action"]["kind"]);
    kinds
        .map(|kind| kind.as_str().unwrap_or_default().to_owned())
        .collect()
}

fn write(field: &str, text: &str, cx: &mut VisualTestContext) {
    click(field, cx);
    cx.simulate_input(text);
    settle(cx);
}

#[gpui_kit::test]
fn a_large_file_is_told_until_it_is_dismissed(cx: &mut TestAppContext) {
    let staged = staged(
        "claude",
        vec![file("CLAUDE.md", 400_978), file("b.md", 900)],
        cx,
    );
    let told = cx.update(|cx| badge(cx)).expect("it is large");
    assert!(!told.cut);
    assert_eq!(told.note, "Large instruction files");
    let cx = open(cx);
    assert!(place("context/warning", cx).is_some());
    click("context/dismiss", cx);
    assert!(place("context/warning", cx).is_none());
    assert_eq!(cx.update(|_, cx| badge(cx)), None);
    // It stays with this device.
    let kept = staged.asked("change_device_settings");
    assert!(
        kept.iter()
            .any(|kept| kept.to_string().contains("CLAUDE.md")),
        "{kept:?}"
    );
    keys("escape", cx);
    again(cx);
    assert!(place("context/warning", cx).is_none());
}

#[gpui_kit::test]
fn what_an_agent_cuts_stays_told_after_dismiss(cx: &mut TestAppContext) {
    let mut found = inventory(vec![file("CLAUDE.md", 400_978)]);
    found["provider"] = "codex".into();
    found["instructionLimit"] = 32_768.into();
    let mut own = file("AGENTS.md", 50_000);
    own["scope"] = "User".into();
    found["entries"].as_array_mut().unwrap().push(own);
    let staged = staged("codex", Vec::new(), cx);
    staged.answers("read_context", move |_| Ok(found.clone()));
    let cx = open(cx);
    let told = cx.update(|_, cx| badge(cx)).expect("one is cut");
    assert!(told.cut);
    assert_eq!(told.note, "Instruction files cut");
    let both = place("context/warning", cx)
        .expect("both are told")
        .size
        .height;
    click("context/dismiss", cx);
    let one = place("context/warning", cx)
        .expect("the cut one is")
        .size
        .height;
    assert!(one < both);
    assert!(
        place("context/dismiss", cx).is_none(),
        "nothing is left to dismiss"
    );
    assert!(cx.update(|_, cx| badge(cx)).is_some_and(|badge| badge.cut));
}

#[gpui_kit::test]
fn what_was_read_last_shows_while_it_is_read_again(cx: &mut TestAppContext) {
    let staged = staged("claude", vec![file("CLAUDE.md", 900)], cx);
    let cx = open(cx);
    assert!(place("entry at 1", cx).is_some());
    keys("escape", cx);
    assert!(!is_open(cx));
    staged.holds("read_context");
    again(cx);
    assert!(place("entry at 1", cx).is_some(), "it is known from before");
    staged.release("read_context", Err("The folder is unavailable.".into()));
    settle(cx);
    assert!(
        place("entry at 1", cx).is_some(),
        "and stays when reading fails"
    );
    staged.answers("read_context", |_| {
        Ok(inventory(vec![file("a.md", 1), file("b.md", 2)]))
    });
    click("context/again", cx);
    assert!(place("entry at 2", cx).is_some());
}

#[gpui_kit::test]
fn the_filter_goes_with_its_tab(cx: &mut TestAppContext) {
    let skill = |name| entry(name, "skills", "reported");
    let entries = vec![
        file("CLAUDE.md", 900),
        skill("deploy"),
        skill("draw"),
        skill("review"),
    ];
    staged("claude", entries, cx);
    let cx = open(cx);
    click("context/tab/Skills", cx);
    assert!(place("entry at 3", cx).is_some());
    write("context/filter", "DRAW", cx);
    assert!(place("entry at 1", cx).is_some() && place("entry at 2", cx).is_none());
    click("context/tab/Instructions", cx);
    assert!(
        place("entry at 1", cx).is_some(),
        "each tab begins without one"
    );
}

#[gpui_kit::test]
fn a_skill_of_codex_is_turned_off_in_its_profile(cx: &mut TestAppContext) {
    let staged = staged("codex", vec![entry("deploy", "skills", "reported")], cx);
    staged.answers("manage_plugins", |_| Ok(json!({ "message": "Saved" })));
    let cx = open(cx);
    click("context/tab/Skills", cx);
    let read = staged.asked("read_context").len();
    staged.answers("read_context", |_| {
        Ok(inventory(vec![entry("deploy", "skills", "disabled")]))
    });
    click("turn/C:\\atlas\\deploy", cx);
    let asked = staged.asked("manage_plugins");
    let wants = json!({ "kind": "skill", "path": "C:\\atlas\\deploy", "enabled": false });
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["action"], wants);
    assert_eq!(asked[0]["connectionId"], "c1");
    assert_eq!(asked[0]["location"]["path"], "C:\\atlas");
    assert_eq!(
        staged.asked("read_context").len(),
        read + 1,
        "it is read again"
    );
    // One that is off cannot be used, and is turned on again.
    click("use/C:\\atlas\\deploy", cx);
    assert!(is_open(cx));
    click("turn/C:\\atlas\\deploy", cx);
    assert_eq!(staged.asked("manage_plugins")[1]["action"]["enabled"], true);
}

/// A reply that says its skills changed has what is shown of them read again.
#[gpui_kit::test]
fn skills_a_reply_changed_are_read_again(cx: &mut TestAppContext) {
    let staged = staged("codex", vec![entry("deploy", "skills", "reported")], cx);
    let cx = open(cx);
    click("context/tab/Skills", cx);
    let sending = cx.update(|_, cx| {
        let letter = Letter {
            message: Some(Value::Object(user_message("Do it"))),
            ..Letter::default()
        };
        let replies = cx.model().replies.clone();
        replies.update(cx, |replies, cx| replies.send(&CHAT.into(), letter, cx))
    });
    settle(cx);
    let Ok(Sent::Sent { run }) = futures::executor::block_on(sending) else {
        panic!("it did not go");
    };
    let read = staged.asked("read_context").len();
    staged.answers("read_context", |_| {
        Ok(inventory(vec![
            entry("deploy", "skills", "reported"),
            entry("review", "skills", "reported"),
        ]))
    });
    staged.says(&run, vec![json!({ "kind": "text", "text": "Done" })]);
    settle(cx);
    assert_eq!(staged.asked("read_context").len(), read);
    staged.says(&run, vec![json!({ "kind": "skillschanged" })]);
    settle(cx);
    assert_eq!(staged.asked("read_context").len(), read + 1);
    assert!(place("entry at 2", cx).is_some());
}

#[gpui_kit::test]
fn using_a_skill_goes_back_to_the_message(cx: &mut TestAppContext) {
    staged("claude", vec![entry("deploy", "skills", "reported")], cx);
    let cx = open(cx);
    click("context/tab/Skills", cx);
    click("use/C:\\atlas\\deploy", cx);
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn a_sign_in_waits_for_its_cli_and_goes_with_the_dialog(cx: &mut TestAppContext) {
    let staged = staged("claude", vec![entry("docs-mcp", "mcps", "needsAuth")], cx);
    staged.answers("manage_mcp", |asked| {
        Ok(match asked["action"]["kind"].as_str() {
            Some("authenticate" | "poll") => json!({
                "status": "pending", "operationId": SIGN_IN, "callbackAllowed": true,
                "authorizationUrl": "https://example.com/oauth?state=synthetic", "servers": [],
                "message": "Waiting for CLI confirmation.",
            }),
            _ => json!({ "status": "complete", "servers": [], "message": "Done." }),
        })
    });
    let cx = open(cx);
    click("context/tab/MCPs", cx);
    assert!(
        staged.asked("manage_mcp").is_empty(),
        "looking signs nobody in"
    );
    click("server/docs-mcp/sign-in", cx);
    assert!(place("servers/open", cx).is_some());
    click("servers/add", cx);
    assert!(
        place("servers/editor", cx).is_none(),
        "nothing else changes meanwhile"
    );
    for _ in 0..4 {
        settle(cx);
    }
    assert_eq!(asked(&staged, "manage_mcp")[..2], ["authenticate", "poll"]);
    // The page's address is pasted where nobody reads it, and finishes the sign-in.
    click("servers/callback", cx);
    write("servers/redirect", "http://127.0.0.1:1/?code=x", cx);
    click("servers/finish", cx);
    let finished = staged.asked("manage_mcp").pop().unwrap();
    assert_eq!(finished["action"]["kind"], "callback");
    assert_eq!(
        finished["action"]["callbackUrl"],
        "http://127.0.0.1:1/?code=x"
    );
    assert!(place("servers/open", cx).is_none());
    // One that nobody waits for any more is let go.
    click("server/docs-mcp/sign-in", cx);
    keys("escape", cx);
    assert!(!is_open(cx));
    let last = staged.asked("manage_mcp").pop().unwrap();
    assert_eq!(
        last["action"],
        json!({ "kind": "cancel", "operationId": SIGN_IN })
    );
}

#[gpui_kit::test]
fn servers_are_signed_out_of_once_confirmed_and_added(cx: &mut TestAppContext) {
    let staged = staged("claude", vec![entry("docs-mcp", "mcps", "connected")], cx);
    let done =
        json!({ "status": "complete", "servers": [], "message": "CLI confirmed the change." });
    staged.answers("manage_mcp", move |_| Ok(done.clone()));
    let cx = open(cx);
    click("context/tab/MCPs", cx);
    click("server/docs-mcp/sign-out", cx);
    assert!(staged.asked("manage_mcp").is_empty(), "it asks first");
    let read = staged.asked("read_context").len();
    click("server/docs-mcp/confirm", cx);
    assert_eq!(asked(&staged, "manage_mcp"), ["logout"]);
    assert!(place("servers/operation", cx).is_some());
    assert_eq!(staged.asked("read_context").len(), read + 1);
    click("servers/add", cx);
    click("servers/save", cx);
    assert_eq!(
        asked(&staged, "manage_mcp"),
        ["logout"],
        "it has no name yet"
    );
    write("servers/name", "new-docs", cx);
    write("servers/endpoint", "https://example.com/mcp", cx);
    keys("enter", cx);
    let added = staged.asked("manage_mcp").pop().unwrap();
    let wants = json!({ "kind": "add", "name": "new-docs",
        "server": { "type": "http", "url": "https://example.com/mcp" } });
    assert_eq!(added["action"], wants);
    assert!(
        place("servers/editor", cx).is_none(),
        "the form goes once it is there"
    );
}

#[gpui_kit::test]
fn plugins_are_listed_changed_and_taken_out_once_confirmed(cx: &mut TestAppContext) {
    let staged = staged("claude", Vec::new(), cx);
    staged.answers("manage_plugins", |asked| {
        let action = &asked["action"];
        let on = action["kind"] != "toggle" || action["enabled"] == true;
        Ok(json!({
            "plugins": [{ "id": "fixture@local", "name": "Fixture", "version": "1.0",
                "scope": "user", "enabled": on }],
            "details": ["Skills (1)"], "message": "Saved for the next reply.",
        }))
    });
    let cx = open(cx);
    click("context/tab/Plugins", cx);
    assert_eq!(asked(&staged, "manage_plugins"), ["list"]);
    click("plugin/fixture@local/details", cx);
    click("plugin/fixture@local/toggle", cx);
    let kinds = ["list", "details", "toggle", "list"];
    assert_eq!(
        asked(&staged, "manage_plugins"),
        kinds,
        "a change lists them again"
    );
    assert_eq!(
        staged.asked("manage_plugins")[2]["action"]["enabled"],
        false
    );
    click("plugin/fixture@local/uninstall", cx);
    assert_eq!(asked(&staged, "manage_plugins"), kinds, "it asks first");
    click("plugin/fixture@local/confirm", cx);
    assert_eq!(asked(&staged, "manage_plugins")[4..], ["uninstall", "list"]);
    write("plugins/id", " new@local ", cx);
    keys("enter", cx);
    let installed = &staged.asked("manage_plugins")[6];
    assert_eq!(
        installed["action"],
        json!({ "kind": "install", "id": "new@local" })
    );
    // The name went with it.
    click("plugins/install", cx);
    assert_eq!(asked(&staged, "manage_plugins").len(), 8);
}

#[gpui_kit::test]
fn an_evaluation_costs_what_was_allowed_and_ends_with_the_dialog(cx: &mut TestAppContext) {
    let staged = staged("claude", Vec::new(), cx);
    let listed = json!({ "plugins": [{ "id": "p@local", "name": "P", "enabled": true }] });
    staged.answers("manage_plugins", move |_| Ok(listed.clone()));
    let cx = open(cx);
    click("context/tab/Plugins", cx);
    click("plugin/p@local/evaluate", cx);
    click("plugins/evaluate", cx);
    assert_eq!(
        asked(&staged, "manage_plugins"),
        ["list"],
        "it is not trusted yet"
    );
    click("plugins/trusted/box", cx);
    staged.holds("manage_plugins");
    click("plugins/evaluate", cx);
    let began = staged.asked("manage_plugins").pop().unwrap();
    assert_eq!(began["action"]["kind"], "eval");
    assert_eq!(began["action"]["maxCostUsd"], 1.);
    assert_eq!(began["action"]["trusted"], true);
    keys("escape", cx);
    let ended = staged.asked("manage_plugins").pop().unwrap();
    assert_eq!(ended["action"]["kind"], "cancel");
    assert_eq!(
        ended["action"]["operationId"],
        began["action"]["operationId"]
    );
}

fn recorded(text: &str) -> Value {
    json!({ "checkedAt": 1_797_951_492_000_i64, "notice": "", "studioGuidance": "Guidance",
        "blocks": [{ "label": "System prompt", "text": text, "version": "2.1.339" }] })
}

#[gpui_kit::test]
fn a_recorded_prompt_is_read_on_demand_and_goes_when_that_fails(cx: &mut TestAppContext) {
    let staged = staged("claude", Vec::new(), cx);
    staged.answers("read_native_instructions", |_| {
        Ok(recorded("Exact <b>text</b>\n"))
    });
    let cx = open(cx);
    assert!(staged.asked("read_native_instructions").is_empty());
    click("context/tab/Native prompt", cx);
    let asked = staged.asked("read_native_instructions");
    let wants = json!({ "conversationId": CHAT, "provider": "claude", "connectionId": "c1" });
    assert_eq!(asked, [wants], "no session or path of the window's own");
    click("prompt/0", cx);
    assert!(place("prompt/0/text/0", cx).is_some());
    click("prompt/copy/0", cx);
    let copied = cx.read_from_clipboard().and_then(|copied| copied.text());
    assert_eq!(copied.as_deref(), Some("Exact <b>text</b>\n"));
    staged.answers("read_native_instructions", |_| Err("Gone".into()));
    click("prompt/again", cx);
    assert!(place("prompt/0", cx).is_none() && place("prompt/0/text/0", cx).is_none());
}

#[gpui_kit::test]
fn a_prompt_nobody_waits_for_is_let_go(cx: &mut TestAppContext) {
    let staged = staged("claude", Vec::new(), cx);
    staged.holds("read_native_instructions");
    let cx = open(cx);
    click("context/tab/Native prompt", cx);
    keys("escape", cx);
    again(cx);
    click("context/tab/Native prompt", cx);
    staged.release("read_native_instructions", Ok(recorded("Old")));
    settle(cx);
    assert!(
        place("prompt/0", cx).is_none(),
        "it was asked for the closed one"
    );
    staged.release("read_native_instructions", Ok(recorded("New")));
    settle(cx);
    assert!(place("prompt/0", cx).is_some());
}

#[gpui_kit::test]
fn a_short_window_scrolls_it_whole_between_its_heading_and_its_end(cx: &mut TestAppContext) {
    let entries = (0..20).map(|at| file(&format!("{at}.md"), 900));
    staged("claude", entries.collect(), cx);
    let cx = open(cx);
    let list = place("context/filter", cx).expect("it stands above the list");
    cx.simulate_resize(size(px(1000.), px(420.)));
    settle(cx);
    assert!(place("context/filter", cx).is_some_and(|now| now.top() < list.top()));
    let end = place("context/done", cx).expect("it can be closed");
    assert!(end.bottom() <= px(420.), "{end:?}");
    assert!(place("model-context/close", cx).is_some_and(|close| close.top() >= px(0.)));
}

#[gpui_kit::test]
fn it_closes_as_the_window_goes_elsewhere(cx: &mut TestAppContext) {
    staged("claude", vec![file("CLAUDE.md", 900)], cx);
    let cx = open(cx);
    assert!(is_open(cx));
    let nav = cx.update(|_, cx| cx.model().nav.clone());
    nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    settle(cx);
    assert!(!is_open(cx));
}
