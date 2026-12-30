//! What the chat's agent is told and where it runs, and the lists of what it reads.
use super::*;

fn entry(kind: &str, name: &str, status: &str) -> Value {
    json!({ "name": name, "path": format!("{FOLDER}\\{name}"), "kind": kind, "scope": "Project",
        "status": status, "detail": "" })
}

fn inventory(entries: Vec<Value>) -> Value {
    json!({ "provider": "claude", "model": "opus", "checkedAt": NOW, "execution": "Windows",
        "folder": FOLDER, "profile": "C:\\profile", "entries": entries })
}

fn with<'a>(entries: Vec<Value>, cx: &'a mut TestAppContext) -> Desk<'a> {
    let chats = vec![
        chat("first", "First", json!([reply("one", json!({}))])),
        chat("second", "Second", json!([])),
    ];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let found = inventory(entries);
    let answers = move |staged: &Staged| {
        let measured = found.clone();
        staged.answers("read_context", move |_| Ok(found.clone()));
        staged.answers("read_instruction_files", move |_| Ok(measured.clone()));
    };
    let mut desk = open_with(workspace(chats, json!({})), "first", answers, nothing, cx);
    desk.click("tab/Details");
    desk
}

fn settings(desk: &mut Desk, chat: &str) -> crate::model::ChatSettings {
    desk.cx.update(|_, cx| {
        let workspace = cx.model().workspace.read(cx);
        workspace.row(chat).expect("it is there").settings.clone()
    })
}

/// Instructions are the chat's as they are typed, and of no other.
#[gpui_kit::test]
fn what_is_told_is_the_chats_as_it_is_typed(cx: &mut TestAppContext) {
    let mut desk = with(Vec::new(), cx);
    desk.click("details/told");
    desk.cx.simulate_input("Answer in one line.");
    settle(desk.cx);
    assert_eq!(
        settings(&mut desk, "first").instructions,
        "Answer in one line."
    );
    desk.goes_to("second");
    desk.click("tab/Details");
    assert!(
        !desk
            .sees()
            .iter()
            .any(|text| text.contains("Answer in one line."))
    );
    assert_eq!(settings(&mut desk, "second").instructions, "");
    desk.goes_to("first");
    desk.is_seen("Answer in one line.");
}

/// What a workflow told the chat it started stands there to be read, and nothing changes how that goes on.
#[gpui_kit::test]
fn what_a_run_told_its_chat_is_read_and_not_changed(cx: &mut TestAppContext) {
    let mut desk = with(Vec::new(), cx);
    desk.click("details/told");
    desk.cx.simulate_input("Answer in one line.");
    settle(desk.cx);
    desk.is_of_a_run("first");
    desk.is_seen("Answer in one line.");
    desk.click("details/told");
    desk.cx.simulate_input(" Or two.");
    settle(desk.cx);
    let before = settings(&mut desk, "first");
    assert_eq!(before.instructions, "Answer in one line.");
    let sees = desk.sees();
    assert!(
        !sees.iter().any(|text| text.contains("Or two.")),
        "{sees:#?}"
    );
    assert!(!desk.is_shown("details/more") && !desk.is_shown("details/account"));
    for text in ["Desktop", FOLDER, "Work"] {
        desk.is_seen(text);
    }
    // Its settings are the run's, wherever they would be changed from.
    desk.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            assert!(next.switchable(cx).is_empty());
            let mut other = next.settings(cx);
            other.auto_compact_tokens = Some(200_000);
            next.change(other, None, cx);
        });
    });
    assert_eq!(settings(&mut desk, "first"), before);
    // One that was told nothing says nothing of that.
    desk.is_of_a_run("second");
    desk.goes_to("second");
    desk.click("tab/Details");
    assert!(!desk.is_shown("details/told"));
}

#[gpui_kit::test]
fn where_it_runs_and_more_of_the_model(cx: &mut TestAppContext) {
    let mut desk = with(Vec::new(), cx);
    for text in ["Desktop", FOLDER, "Work"] {
        desk.is_seen(text);
    }
    desk.click("details/more");
    desk.is_told("more of the model");
    desk.click("details/json");
    desk.click("details/schema");
    desk.cx.simulate_input("{ nothing");
    settle(desk.cx);
    assert_eq!(settings(&mut desk, "first").output_schema, None);
    desk.is_told("a schema that is none");
}

/// While its model is busy one model after another is asked, until the chat waits.
#[gpui_kit::test]
fn a_busy_model_has_others_that_answer_after_it(cx: &mut TestAppContext) {
    let mut desk = with(Vec::new(), cx);
    desk.click("details/more");
    let saved = |desk: &mut Desk| settings(desk, "first").fallback_model;
    assert!(
        place("fallback/1", desk.cx).is_none(),
        "nobody is asked yet"
    );
    choose("fallback/0", "Sonnet", desk.cx);
    assert_eq!(saved(&mut desk).as_deref(), Some("sonnet"));
    choose("fallback/1", "Haiku", desk.cx);
    choose("fallback/2", "Fable", desk.cx);
    assert_eq!(saved(&mut desk).as_deref(), Some("sonnet,haiku,fable"));
    // One asked already is no choice of another.
    desk.click("fallback/1");
    assert!(place("menu/Haiku", desk.cx).is_some() && place("menu/Sonnet", desk.cx).is_none());
    keys("escape", desk.cx);
    choose("fallback/1", "Wait", desk.cx);
    assert_eq!(saved(&mut desk).as_deref(), Some("sonnet"));
    choose("fallback/0", "Wait", desk.cx);
    assert_eq!(saved(&mut desk), None);
    assert!(place("fallback/1", desk.cx).is_none());
}

/// The account of the chat leads to the others it can go on with.
#[gpui_kit::test]
fn the_account_is_changed_from_where_it_runs(cx: &mut TestAppContext) {
    let mut desk = with(Vec::new(), cx);
    desk.click("details/account");
    desk.is_read("Spare");
    keys("end enter", desk.cx);
    assert_eq!(
        settings(&mut desk, "first").connection_id.as_deref(),
        Some("spare")
    );
}

/// Each list opens inside the panel, with what can be done in it.
#[gpui_kit::test]
fn what_the_model_reads_opens_as_lists(cx: &mut TestAppContext) {
    let entries = vec![
        entry("instructions", "CLAUDE.md", "reported"),
        entry("skills", "deploy", "reported"),
        entry("skills", "draw", "disabled"),
        entry("memories", "wind.md", "reported"),
    ];
    let mut desk = with(entries, cx);
    desk.click("tab/Context");
    desk.is_read("Skills 2");
    desk.click("reads/Skills");
    assert_eq!(desk.at(), (Tab::Context, Some(At::of("reads", "Skills"))));
    desk.is_seen("deploy");
    desk.is_told("the skills");
    desk.click("panel/back");
    for list in ["Instructions", "Servers", "Memories", "Hooks", "Plugins"] {
        desk.click(&format!("reads/{list}"));
        desk.is_told(list);
        desk.click("panel/back");
    }
    // What a skill is at can be copied.
    desk.click("reads/Skills");
    desk.click(&format!("skill/{FOLDER}\\deploy/more"));
    desk.click("menu/Copy the path");
    let copied = desk.cx.read_from_clipboard().and_then(|own| own.text());
    assert_eq!(copied, Some(format!("{FOLDER}\\deploy")));
    desk.click("panel/back");
    // Which profile that was read of, and when.
    let when = crate::format::time(NOW, crate::format::Look::Time);
    desk.is_read(&format!("C:\\profile, read {when}"));
    // The question of today's names leads here too.
    desk.click("tab/Work");
    desk.cx.update(|_, cx| crate::context::open(cx));
    settle(desk.cx);
    assert_eq!(desk.at(), (Tab::Context, None));
}

/// Instruction files too large to be read whole are told of on the tab that lists them and on the
/// instrument they fill, before anybody opens either.
#[gpui_kit::test]
fn a_cut_instruction_file_marks_the_tab(cx: &mut TestAppContext) {
    let mut large = entry("instructions", "CLAUDE.md", "reported");
    for (name, count) in [("bytes", 60_000), ("chars", 60_000), ("lines", 900)] {
        large[name] = count.into();
    }
    let mut desk = with(vec![large], cx);
    desk.click("tab/Work");
    desk.is_read("Context, Large instruction files");
    desk.is_told("a tab with a mark");
    desk.click("tab/Context");
    desk.click("reads/Instructions");
    desk.is_seen("Large, about");
}
