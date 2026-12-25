//! The lists of what the chat's agent is given, as they stand in the side panel: what is read, told of,
//! changed and asked for, in a window that is never shown.
use crate::{
    model::{HasModel, next::Start},
    panel::tests::{Desk, FOLDER, chat, open_with, reply, workspace},
    testing::{keys, reads, settle},
};
use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use std::rc::Rc;

const SIGN_IN: &str = "5f3605d1-7c60-4ce7-aeb5-1519a5a550ad";

fn entry(name: &str, kind: &str, status: &str) -> Value {
    json!({ "name": name, "path": format!("{FOLDER}\\{name}"), "kind": kind, "scope": "Project",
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
        "execution": "Windows", "folder": FOLDER, "profile": "C:\\profile", "entries": entries })
}

/// The window with the list `list` of an agent of `provider` open, whose account finds `entries`.
fn open<'a>(
    provider: &str,
    entries: Vec<Value>,
    list: &str,
    cx: &'a mut TestAppContext,
) -> Desk<'a> {
    open_as(provider, inventory(entries), list, |_| {}, cx)
}

fn open_as<'a>(
    provider: &str,
    mut found: Value,
    list: &str,
    answers: impl FnOnce(&crate::model::staged::Staged),
    cx: &'a mut TestAppContext,
) -> Desk<'a> {
    found["provider"] = provider.into();
    let mut own = chat("first", "First", json!([reply("one", json!({}))]));
    own["settings"]["provider"] = provider.into();
    let mut held = workspace(vec![own], json!({}));
    for account in held["fleet"]["accounts"].as_array_mut().unwrap() {
        account["provider"] = provider.into();
    }
    for name in ["own", "spare"] {
        held["accounts"]["statuses"][name]["id"] = provider.into();
    }
    let given = move |staged: &crate::model::staged::Staged| {
        let measured = found.clone();
        staged.answers("read_context", move |_| Ok(found.clone()));
        staged.answers("read_instruction_files", move |_| Ok(measured.clone()));
        answers(staged);
    };
    let mut desk = open_with(held, "first", given, Rc::new(|_, _, _| Vec::new()), cx);
    desk.click("tab/Details");
    desk.click(&format!("reads/{list}"));
    desk
}

/// The actions a manager of the profile was asked for, by their kinds.
fn asked(desk: &Desk, name: &str) -> Vec<String> {
    let asked = desk.staged.asked(name);
    let kinds = asked.iter().map(|asked| &asked["action"]["kind"]);
    kinds
        .map(|kind| kind.as_str().unwrap_or_default().to_owned())
        .collect()
}

fn write(desk: &mut Desk, text: &str) {
    desk.cx.simulate_input(text);
    settle(desk.cx);
}

/// A large file is told of where it stands, until one says that it may be so large.
#[gpui_kit::test]
fn a_large_file_is_told_until_it_is_dismissed(cx: &mut TestAppContext) {
    let files = vec![file("CLAUDE.md", 400_978), file("b.md", 900)];
    let mut desk = open("claude", files, "Instructions", cx);
    desk.click("panel/back");
    desk.is_read("Instructions Large instruction files 2");
    desk.click("reads/Instructions");
    desk.is_seen("Large, about");
    desk.is_told("a large file");
    let large = format!("Instructions/{FOLDER}\\CLAUDE.md/CLAUDE.md");
    desk.click(&large);
    desk.is_told("what can be done with it");
    keys("end enter", desk.cx);
    assert!(!desk.sees().iter().any(|text| text.contains("Large")));
    desk.click("panel/back");
    desk.is_read("Instructions 2");
    // It stays with this device.
    let kept = desk.staged.asked("change_device_settings");
    assert!(
        kept.iter()
            .any(|kept| kept.to_string().contains("CLAUDE.md")),
        "{kept:?}"
    );
}

/// What an agent cuts stays told: that is no question of taste.
#[gpui_kit::test]
fn what_an_agent_cuts_stays_told(cx: &mut TestAppContext) {
    let mut found = inventory(vec![file("AGENTS.md", 50_000)]);
    found["instructionLimit"] = 32_768.into();
    let mut desk = open_as("codex", found, "Instructions", |_| {}, cx);
    desk.is_told("a file that is cut");
    desk.click("panel/back");
    desk.is_read("Instructions Instruction files cut 1");
    desk.is_told("the lists with one cut");
}

#[gpui_kit::test]
fn what_was_read_last_shows_while_it_is_read_again(cx: &mut TestAppContext) {
    let mut desk = open("claude", vec![file("CLAUDE.md", 900)], "Instructions", cx);
    desk.is_seen("CLAUDE.md");
    // Opened again it is looked at again.
    desk.staged.holds("read_context");
    desk.click("panel/back");
    desk.click("reads/Memories");
    desk.click("panel/back");
    desk.click("reads/Instructions");
    desk.is_seen("CLAUDE.md");
    desk.staged
        .release("read_context", Err("The folder is unavailable.".into()));
    settle(desk.cx);
    desk.is_seen("CLAUDE.md");
    desk.is_seen("The folder is unavailable.");
    desk.is_told("once it could not be read");
    let more = inventory(vec![file("a.md", 1), file("b.md", 2)]);
    desk.staged
        .answers("read_context", move |_| Ok(more.clone()));
    desk.click("reads/again");
    desk.is_seen("b.md");
}

#[gpui_kit::test]
fn a_skill_of_codex_is_turned_off_in_its_profile(cx: &mut TestAppContext) {
    let skills = vec![entry("deploy", "skills", "reported")];
    let answers = |staged: &crate::model::staged::Staged| {
        staged.answers("manage_plugins", |_| Ok(json!({ "message": "Saved" })));
    };
    let mut desk = open_as("codex", inventory(skills), "Skills", answers, cx);
    let read = desk.staged.asked("read_context").len();
    let off = inventory(vec![entry("deploy", "skills", "disabled")]);
    desk.staged
        .answers("read_context", move |_| Ok(off.clone()));
    desk.click("on/deploy");
    let turned = desk.staged.asked("manage_plugins");
    let path = format!("{FOLDER}\\deploy");
    let wants = json!({ "kind": "skill", "path": path, "enabled": false });
    assert_eq!(turned.len(), 1);
    assert_eq!(turned[0]["action"], wants);
    assert_eq!(turned[0]["connectionId"], "own");
    assert_eq!(turned[0]["location"]["path"], FOLDER);
    assert_eq!(
        desk.staged.asked("read_context").len(),
        read + 1,
        "it is read again"
    );
    // One that is off cannot be used, and is turned on again.
    let disabled = crate::testing::disabled(desk.cx);
    assert!(
        disabled.iter().any(|line| line.ends_with("Use deploy")),
        "{disabled:#?}"
    );
    desk.click("on/deploy");
    assert_eq!(
        desk.staged.asked("manage_plugins")[1]["action"]["enabled"],
        true
    );
}

/// A reply that says its skills changed has what is shown of them read again.
#[gpui_kit::test]
fn skills_a_reply_changed_are_read_again(cx: &mut TestAppContext) {
    let mut desk = open(
        "codex",
        vec![entry("deploy", "skills", "reported")],
        "Skills",
        cx,
    );
    let run = desk.ask("first");
    let read = desk.staged.asked("read_context").len();
    let more = inventory(vec![
        entry("deploy", "skills", "reported"),
        entry("review", "skills", "reported"),
    ]);
    desk.staged
        .answers("read_context", move |_| Ok(more.clone()));
    desk.says(&run, vec![json!({ "kind": "text", "text": "Done" })]);
    assert_eq!(desk.staged.asked("read_context").len(), read);
    desk.says(&run, vec![json!({ "kind": "skillschanged" })]);
    assert_eq!(desk.staged.asked("read_context").len(), read + 1);
    desk.is_seen("review");
}

/// A sign-in waits for its CLI, and is let go of with the list.
#[gpui_kit::test]
fn a_sign_in_waits_for_its_cli_and_goes_with_the_list(cx: &mut TestAppContext) {
    let answers = |staged: &crate::model::staged::Staged| {
        staged.answers("manage_mcp", |asked| {
            Ok(match asked["action"]["kind"].as_str() {
                Some("authenticate" | "poll") => json!({
                    "status": "pending", "operationId": SIGN_IN, "callbackAllowed": true,
                    "authorizationUrl": "https://example.com/oauth?state=synthetic",
                    "servers": [], "message": "Waiting for CLI confirmation.",
                }),
                _ => json!({ "status": "complete", "servers": [], "message": "Done." }),
            })
        });
    };
    let found = inventory(vec![entry("docs-mcp", "mcps", "needsAuth")]);
    let mut desk = open_as("claude", found, "Servers", answers, cx);
    assert!(
        desk.staged.asked("manage_mcp").is_empty(),
        "looking signs nobody in"
    );
    desk.click("server/docs-mcp/sign-in");
    assert!(desk.is_shown("servers/open"));
    desk.is_told("a sign-in that waits");
    let held = crate::testing::disabled(desk.cx);
    let adds = held.iter().any(|line| line.ends_with("Add a server"));
    assert!(adds, "nothing else changes meanwhile: {held:#?}");
    for _ in 0..4 {
        settle(desk.cx);
    }
    assert_eq!(asked(&desk, "manage_mcp")[..2], ["authenticate", "poll"]);
    // The page's address is pasted where nobody reads it, and finishes the sign-in.
    desk.click("servers/callback");
    desk.is_told("where its address goes");
    desk.click("servers/address");
    write(&mut desk, "http://127.0.0.1:1/?code=x");
    desk.click("servers/finish");
    let finished = desk.asked("manage_mcp");
    assert_eq!(finished["action"]["kind"], "callback");
    assert_eq!(
        finished["action"]["callbackUrl"],
        "http://127.0.0.1:1/?code=x"
    );
    assert!(!desk.is_shown("servers/open"));
    // One that nobody waits for any more is let go.
    desk.click("server/docs-mcp/sign-in");
    desk.click("panel/back");
    desk.click("reads/Skills");
    let last = desk.asked("manage_mcp");
    assert_eq!(
        last["action"],
        json!({ "kind": "cancel", "operationId": SIGN_IN })
    );
}

#[gpui_kit::test]
fn servers_are_signed_out_of_once_confirmed_and_added(cx: &mut TestAppContext) {
    let answers = |staged: &crate::model::staged::Staged| {
        staged.answers("manage_mcp", |_| {
            Ok(json!({ "status": "complete", "servers": [],
                "message": "CLI confirmed the change." }))
        });
    };
    let found = inventory(vec![entry("docs-mcp", "mcps", "connected")]);
    let mut desk = open_as("claude", found, "Servers", answers, cx);
    desk.click("server/docs-mcp/more");
    desk.is_told("what can be done with a server");
    keys("end enter", desk.cx);
    assert!(desk.staged.asked("manage_mcp").is_empty(), "it asks first");
    desk.is_told("whether to sign out");
    let read = desk.staged.asked("read_context").len();
    desk.click("sure/yes");
    assert_eq!(asked(&desk, "manage_mcp"), ["logout"]);
    desk.is_seen("CLI confirmed the change.");
    assert_eq!(desk.staged.asked("read_context").len(), read + 1);
    // Turned off, and on again.
    desk.click("on/docs-mcp");
    assert_eq!(desk.asked("manage_mcp")["action"]["enabled"], false);
    desk.click("servers/add");
    desk.is_told("what adds one");
    let before = asked(&desk, "manage_mcp").len();
    desk.click("servers/save");
    assert_eq!(
        asked(&desk, "manage_mcp").len(),
        before,
        "it has no name yet"
    );
    desk.click("tab/Address");
    desk.click("servers/name");
    write(&mut desk, "new-docs");
    desk.click("servers/endpoint");
    write(&mut desk, "https://example.com/mcp");
    keys("enter", desk.cx);
    let wants = json!({ "kind": "add", "name": "new-docs",
        "server": { "type": "http", "url": "https://example.com/mcp" } });
    assert_eq!(desk.asked("manage_mcp")["action"], wants);
    assert!(
        !desk.is_shown("servers/save"),
        "the form goes once it is there"
    );
}

fn with_plugins(staged: &crate::model::staged::Staged) {
    staged.answers("manage_plugins", |asked| {
        let action = &asked["action"];
        let on = action["kind"] != "toggle" || action["enabled"] == true;
        Ok(json!({
            "plugins": [{ "id": "fixture@local", "name": "Fixture", "version": "1.0",
                "scope": "user", "enabled": on }],
            "details": ["Skills (1)"], "message": "Saved for the next reply.",
        }))
    });
}

#[gpui_kit::test]
fn plugins_are_listed_changed_and_taken_out_once_confirmed(cx: &mut TestAppContext) {
    let mut desk = open_as("claude", inventory(Vec::new()), "Plugins", with_plugins, cx);
    assert_eq!(asked(&desk, "manage_plugins"), ["list"]);
    desk.is_told("the plugins");
    desk.click("plugin/fixture@local/more");
    desk.is_told("what can be done with a plugin");
    keys("home enter", desk.cx);
    desk.is_seen("Skills (1)");
    desk.click("on/Fixture");
    let kinds = ["list", "details", "toggle", "list"];
    assert_eq!(
        asked(&desk, "manage_plugins"),
        kinds,
        "a change lists them again"
    );
    assert_eq!(
        desk.staged.asked("manage_plugins")[2]["action"]["enabled"],
        false
    );
    desk.click("plugin/fixture@local/more");
    keys("end enter", desk.cx);
    assert_eq!(asked(&desk, "manage_plugins"), kinds, "it asks first");
    desk.click("sure/yes");
    assert_eq!(asked(&desk, "manage_plugins")[4..], ["uninstall", "list"]);
    desk.click("plugins/install");
    desk.is_told("what installs one");
    desk.click("plugins/name");
    write(&mut desk, " new@local ");
    keys("enter", desk.cx);
    let installed = desk.staged.asked("manage_plugins")[6].clone();
    assert_eq!(
        installed["action"],
        json!({ "kind": "install", "id": "new@local" })
    );
    assert!(
        !desk.is_shown("plugins/yes"),
        "the form goes once it is there"
    );
}

/// An evaluation costs what was allowed, asked for apart, and ends with the list.
#[gpui_kit::test]
fn an_evaluation_costs_what_was_allowed_and_ends_with_the_list(cx: &mut TestAppContext) {
    let mut desk = open_as("claude", inventory(Vec::new()), "Plugins", with_plugins, cx);
    desk.click("plugin/fixture@local/more");
    keys("e enter", desk.cx);
    desk.is_told("what an evaluation may cost");
    desk.click("plugins/evaluate");
    assert_eq!(
        asked(&desk, "manage_plugins"),
        ["list"],
        "it is not trusted yet"
    );
    desk.click("plugins/trusted");
    desk.staged.holds("manage_plugins");
    desk.click("plugins/evaluate");
    let began = desk.asked("manage_plugins");
    assert_eq!(began["action"]["kind"], "eval");
    assert_eq!(began["action"]["maxCostUsd"], 1.);
    assert_eq!(began["action"]["trusted"], true);
    desk.is_told("an evaluation");
    desk.click("panel/back");
    desk.click("reads/Skills");
    let ended = desk.asked("manage_plugins");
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

/// The recorded prompt is read as one looks at it, by no session or path of the window's own.
#[gpui_kit::test]
fn a_recorded_prompt_is_read_on_demand_and_goes_when_that_fails(cx: &mut TestAppContext) {
    let answers = |staged: &crate::model::staged::Staged| {
        staged.answers("read_native_instructions", |_| {
            Ok(recorded("Exact <b>text</b>\n"))
        });
    };
    let mut desk = open_as("claude", inventory(Vec::new()), "Skills", answers, cx);
    assert!(desk.staged.asked("read_native_instructions").is_empty());
    desk.click("panel/back");
    desk.click("reads/Recorded prompt");
    let wants = json!({ "conversationId": "first", "provider": "claude", "connectionId": "own" });
    assert_eq!(desk.staged.asked("read_native_instructions"), [wants]);
    desk.is_told("what was recorded");
    desk.click("prompt/0");
    desk.is_seen("Exact <b>text</b>");
    desk.click("prompt/copy");
    let copied = desk
        .cx
        .read_from_clipboard()
        .and_then(|copied| copied.text());
    assert_eq!(copied.as_deref(), Some("Exact <b>text</b>\n"));
    keys("escape", desk.cx);
    desk.staged
        .answers("read_native_instructions", |_| Err("Gone".into()));
    desk.click("panel/back");
    desk.click("reads/Skills");
    desk.click("panel/back");
    desk.click("reads/Recorded prompt");
    assert!(desk.is_shown("prompt/again") && !desk.is_shown("prompt/0"));
    let told = reads(desk.cx);
    assert!(
        told.iter()
            .any(|line| line.ends_with("could not be read. Gone")),
        "{told:#?}"
    );
}

/// Each chat's agent is given its own.
#[gpui_kit::test]
fn what_is_read_follows_the_account(cx: &mut TestAppContext) {
    let mut desk = open("claude", vec![file("CLAUDE.md", 900)], "Instructions", cx);
    let read = desk.staged.asked("read_context").len();
    desk.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            let settings = crate::model::ChatSettings {
                connection_id: Some("spare".into()),
                ..next.settings(cx)
            };
            next.change(settings, Some(crate::model::Picked::Agent), cx);
        });
    });
    settle(desk.cx);
    assert!(desk.staged.asked("read_context").len() > read);
    assert_eq!(desk.asked("read_context")["connectionId"], "spare");
}

/// A new chat has no panel yet: what its agent will be given opens in a dialog, list by list.
#[gpui_kit::test]
fn what_a_new_chat_will_read_opens_in_a_dialog(cx: &mut TestAppContext) {
    let mut desk = open("claude", vec![file("CLAUDE.md", 900)], "Skills", cx);
    desk.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        let folder = json!({ "computerId": "here", "environmentId": "here", "path": FOLDER });
        let folder = serde_json::from_value(folder).unwrap();
        next.update(cx, |next, cx| {
            next.start(Start::default(), cx);
            next.choose_location(folder, cx);
        });
    });
    desk.cx.update(|_, cx| super::open(cx));
    settle(desk.cx);
    desk.is_read("Instructions 1");
    desk.click("reads/Instructions");
    desk.is_seen("CLAUDE.md");
    desk.is_told("the instructions of a new chat");
    desk.click("model-context/back");
    desk.click("model-context/close");
    let open = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).over().count());
    assert_eq!(open, 0);
}
