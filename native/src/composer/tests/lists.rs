//! Commands and mentions (tests/commands.spec.ts and mentions.spec.ts).
use super::*;
use crate::model::Provider;

/// Puts the new chat on the account `connection` of `provider`, as the Agent picker does.
fn choose(stand: &mut Stand, provider: Provider, connection: &str) {
    let connection = SharedString::from(connection.to_owned());
    stand.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            next.choose_agent(provider, Some(connection), cx);
        });
    });
    settle(stand.cx);
}

#[gpui_kit::test]
fn the_keyboard_completes_a_skill_that_goes_as_what_it_is(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("message");
    stand.types("/test");
    assert_eq!(stand.options().unwrap(), ["/test-skill"]);
    assert!(stand.shows("suggestions/popover"));
    stand.press("tab");
    assert_eq!(stand.text(), "/test-skill ");
    assert_eq!(stand.options(), None);
    stand.types("check the arguments");
    stand.press("enter");
    assert_eq!(stand.last_text(), "/test-skill check the arguments");
    let skills = &stand.sent()[0]["message"]["skills"];
    let path = "C:\\skills\\test-skill\\SKILL.md";
    assert_eq!(*skills, json!([{ "name": "test-skill", "path": path }]));
}

#[gpui_kit::test]
fn the_arrows_move_through_the_list_and_escape_closes_it(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("message");
    stand.types("/");
    let all = stand.options().unwrap();
    assert!(all.len() > 10 && all[0] == "/help", "{all:?}");
    stand.press("up");
    stand.press("down");
    stand.press("down");
    stand.press("tab");
    // The second of them is /new, which begins another chat.
    assert_eq!(all[1], "/new");
    assert_eq!(stand.text(), "");
    stand.types("/");
    stand.press("escape");
    assert_eq!(stand.options(), None);
    assert_eq!(stand.text(), "/");
}

#[gpui_kit::test]
fn going_back_to_the_field_opens_the_list_again(cx: &mut TestAppContext) {
    let chats = vec![chat(ONE, "First", codex(), json!({}))];
    let mut stand = open(workspace(chats), Place::Chat(ONE.into()), cx);
    stand.click("message");
    stand.types("/mod");
    stand.press("escape");
    assert_eq!(stand.options(), None);
    stand.click("message");
    assert_eq!(stand.options().unwrap()[0], "/model");
    // Another control takes the keyboard, and the list goes; a draft that comes back opens none.
    stand.click("fast");
    assert_eq!(stand.options(), None);
    stand.new_chat();
    stand.chat(ONE);
    assert_eq!((stand.text().as_str(), stand.options()), ("/mod", None));
    // One of the list's options is chosen by a click.
    stand.click("message");
    let list = place("suggestions/popover", stand.cx).unwrap();
    let option = gpui_kit::point(list.center().x, list.top() + px(48.));
    stand.cx.simulate_click(option, Default::default());
    settle(stand.cx);
    assert!(stand.shows("model/popover"));
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn an_app_s_own_command_leaves_the_rest_of_the_draft(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.fill("/model keep this draft");
    stand.click("send");
    assert_eq!(stand.text(), "keep this draft");
    assert!(stand.shows("model/popover"));
    stand.press("escape");
    // One nobody knows stays, says so, and makes no chat.
    stand.fill("/unknown-command argument");
    stand.click("send");
    assert!(stand.notice().unwrap().contains("unavailable"));
    assert_eq!(stand.text(), "/unknown-command argument");
    assert!(stand.sent().is_empty());
    assert_eq!(stand.place(), Place::NewChat);
    stand.fill("/fast");
    stand.press("enter");
    let said = "Fast mode on for the next reply; it costs more usage.";
    assert_eq!(stand.told().as_deref(), Some(said));
    stand.fill("/settings");
    stand.press("enter");
    assert_eq!(stand.place(), Place::Settings);
}

#[gpui_kit::test]
fn claude_s_own_commands_go_as_they_are_written(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    choose(&mut stand, Provider::Claude, CLAUDE);
    stand.click("message");
    stand.types("/fixture");
    stand.press("enter");
    assert_eq!(stand.text(), "/fixture:review ");
    assert!(stand.sent().is_empty());
    stand.types("src/file.ts");
    stand.press("enter");
    assert_eq!(stand.last_text(), "/fixture:review src/file.ts");
}

#[gpui_kit::test]
fn commands_read_for_another_agent_are_not_offered(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.app.holds("read_context");
    stand.fill("/");
    choose(&mut stand, Provider::Claude, CLAUDE);
    let late = json!({ "provider": "codex", "commands": [], "entries": [
        { "name": "late-skill", "path": "C:\\late", "kind": "skills", "status": "reported" },
    ] });
    stand.app.release("read_context", Ok(late));
    settle(stand.cx);
    stand.fill("/late");
    assert_eq!(stand.options().unwrap(), Vec::<String>::new());
    // What could not be read leaves the draft, and says so once it is sent.
    stand
        .app
        .answers("read_context", |_| Err("Unavailable.".into()));
    stand.fill("");
    stand.fill("/not-discovered arguments");
    stand.click("send");
    let said = "Could not refresh commands. Reopen / to retry.";
    assert_eq!(stand.notice().as_deref(), Some(said));
    assert_eq!(stand.text(), "/not-discovered arguments");
}

#[gpui_kit::test]
fn a_message_waits_for_the_commands_that_are_being_read(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.app.holds("read_context");
    stand.fill("/test-skill now");
    stand.press("enter");
    assert!(stand.sent().is_empty());
    assert_eq!(stand.text(), "/test-skill now");
    let found = json!({ "provider": "codex", "commands": [], "entries": [
        { "name": "test-skill", "path": "C:\\s", "kind": "skills", "status": "reported" },
    ] });
    stand.app.release("read_context", Ok(found));
    settle(stand.cx);
    assert_eq!(stand.last_text(), "/test-skill now");
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn files_and_apps_go_as_what_they_are(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    let apps = json!({ "truncated": false, "notice": "", "entries": [
        { "kind": "app", "name": "Demo App", "path": "app://demo", "token": "$demo-app" },
        { "kind": "app", "name": "Other", "path": "app://other", "token": "$other" },
    ] });
    let files = workspace(vec![])["answers"]["search_mentions"].clone();
    stand.app.answers("search_mentions", move |asked| {
        Ok(if asked["kind"] == "app" {
            apps.clone()
        } else {
            files.clone()
        })
    });
    stand.click("message");
    stand.types("Review @src");
    assert_eq!(stand.options().unwrap(), ["src/my file.ts", "src/other.ts"]);
    stand.press("tab");
    assert_eq!(stand.text(), "Review @\"src/my file.ts\" ");
    stand.types("with $demo");
    assert_eq!(stand.options().unwrap(), ["$demo-app"]);
    stand.press("enter");
    let whole = "Review @\"src/my file.ts\" with $demo-app ";
    assert_eq!(stand.text(), whole);
    // Leaving for a page and coming back keeps what was chosen.
    let place = stand.place();
    stand.go(Place::Settings);
    stand.go(place);
    assert_eq!(stand.text(), whole);
    stand.click("send");
    let mentions = &stand.sent()[0]["message"]["mentions"];
    let paths: Vec<_> = mentions.as_array().unwrap().iter().collect();
    let paths: Vec<_> = paths
        .iter()
        .map(|it| it["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["C:\\Projects\\studio/src/my file.ts", "app://demo"]);
}

#[gpui_kit::test]
fn a_mention_written_over_names_nothing_any_more(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    // The caret alone opens the list, within what surrounds it.
    stand.fill("Review @src and keep this");
    stand.press("home");
    assert_eq!(stand.options(), None);
    for _ in 0.."Review @src".len() {
        stand.press("right");
    }
    assert_eq!(stand.options().unwrap().len(), 2);
    stand.press("down");
    stand.press("tab");
    assert_eq!(stand.text(), "Review @src/other.ts and keep this");
    assert_eq!(stand.caret(), "Review @src/other.ts ".len());
    stand.fill("Review @src/changed.ts and keep this");
    stand.click("send");
    assert!(stand.sent()[0]["message"].get("mentions").is_none());
}

#[gpui_kit::test]
fn claude_reads_the_path_that_is_written(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    choose(&mut stand, Provider::Claude, CLAUDE);
    stand.click("message");
    stand.types("Read @src");
    stand.press("enter");
    assert_eq!(stand.text(), "Read @\"src/my file.ts\" ");
    // Codex's apps are none of Claude's.
    stand.types("$demo");
    assert_eq!(stand.options(), None);
    stand.press("enter");
    assert_eq!(stand.last_text(), "Read @\"src/my file.ts\" $demo");
    assert!(stand.sent()[0]["message"].get("mentions").is_none());
}

#[gpui_kit::test]
fn a_search_that_fails_leaves_the_draft_and_keeps_enter(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    let why = "File search is unavailable on the selected computer.";
    stand
        .app
        .answers("search_mentions", move |_| Err(why.to_owned()));
    stand.click("message");
    stand.types("Read @src");
    let empty = stand.composer.read_with(stand.cx, |composer, cx| {
        composer.assist.read(cx).listed().unwrap().empty
    });
    assert_eq!(empty, why);
    stand.press("enter");
    assert_eq!(stand.text(), "Read @src");
    assert!(stand.sent().is_empty());
    stand.press("escape");
    assert_eq!(stand.options(), None);
    stand.press("enter");
    assert_eq!(stand.last_text(), "Read @src");
}

#[gpui_kit::test]
fn an_app_s_name_filters_one_search(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.app.holds("search_mentions");
    stand.click("message");
    stand.types("$");
    for letter in ["d", "e", "m", "o"] {
        stand.types(letter);
    }
    assert_eq!(stand.app.asked("search_mentions").len(), 1);
    let apps = json!({ "truncated": false, "notice": "", "entries": [
        { "kind": "app", "name": "Demo App", "path": "app://demo", "token": "$demo-app" },
        { "kind": "app", "name": "Other", "path": "app://other", "token": "$other" },
    ] });
    stand.app.release("search_mentions", Ok(apps));
    settle(stand.cx);
    assert_eq!(stand.options().unwrap(), ["$demo-app"]);
    stand.press("tab");
    assert_eq!(stand.text(), "$demo-app ");
}

#[gpui_kit::test]
fn what_was_chosen_under_one_agent_is_chosen_again_under_another(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("message");
    stand.types("Use @src");
    stand.press("tab");
    choose(&mut stand, Provider::Claude, CLAUDE);
    stand.click("send");
    let said = stand.notice().unwrap();
    assert!(said.contains("mention selection changed"), "{said}");
    assert!(stand.sent().is_empty());
    assert_eq!(stand.text(), "Use @\"src/my file.ts\" ");
    // Without it the message goes.
    stand.fill("Use nothing");
    stand.click("send");
    assert_eq!(stand.last_text(), "Use nothing");
}
