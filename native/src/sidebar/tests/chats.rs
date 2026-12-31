//! What the user does with a chat from its row, its card and its menu: moving it to History,
//! snoozing, pinning and deleting it.
use super::*;
use crate::{
    kit::css,
    look::HasLook,
    model::Scratch,
    sidebar::{LightState, light_of},
    testing::{click, focused, keys},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// The ids the workspace keeps in a list of its settings, in their order.
fn saved(staged: &Staged, list: &str) -> Vec<String> {
    let settings = staged.settings();
    let kept = settings[list].as_array().cloned().unwrap_or_default();
    let ids = kept
        .iter()
        .map(|one| one["conversationId"].as_str().unwrap());
    ids.map(ToOwned::to_owned).collect()
}

fn in_folder(path: &str) -> Value {
    json!({ "location": at_folder(path) })
}

#[gpui_kit::test]
fn a_row_moves_its_chat_to_history_and_leaves_the_open_one(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    point_at("chat:second", cx);
    click("chat:second/archive", cx);
    assert_eq!(rows(cx), ["first", "third"]);
    assert_eq!(shown(cx).as_deref(), Some("first"));
    assert_eq!(staged.chat("second").unwrap()["archived"], true);
    // Its agent's process closes with it.
    let closed = staged.asked("release_conversation");
    assert_eq!(closed[0]["conversationId"], "second");
    click("list/history", cx);
    assert_eq!(rows(cx), ["second"]);
    assert!(!has("chat:second/archive", cx), "it is there");
    // It is brought back the same way.
    point_at("chat:second", cx);
    click("chat:second/back", cx);
    assert_eq!(rows(cx), [""; 0]);
    click("list/chats", cx);
    assert_eq!(rows(cx), ["second", "first", "third"]);
}

#[gpui_kit::test]
fn the_keyboard_goes_on_to_the_row_in_the_place_of_one_that_left(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    click("list/chats", cx);
    // The list itself, the folder with its button, and the rows.
    tab_to("chat:second", cx);
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("chat:second/archive"));
    keys("enter", cx);
    assert_eq!(rows(cx), ["first", "third"]);
    assert_eq!(focused(cx).as_deref(), Some("chat:third"));
    // The last one leaves the keyboard to the one above it, and then to the tab of the list.
    keys("tab enter", cx);
    assert_eq!(focused(cx).as_deref(), Some("chat:first"));
    keys("tab enter", cx);
    assert_eq!(rows(cx), [""; 0]);
    assert_eq!(focused(cx).as_deref(), Some("list/chats"));
    assert_eq!(place_of(cx), Place::Now, "no chat is left to show");
}

/// Who takes that back stays where they are: a page leads back to the chat, and does not give way to it.
#[gpui_kit::test]
fn a_chat_comes_back_to_the_list_while_a_page_shows(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    cx.update(|_, cx| go(Place::Usage, cx));
    settle(cx);
    point_at("chat:first", cx);
    click("chat:first/archive", cx);
    assert_eq!(place_of(cx), Place::Usage);
    undo(cx);
    assert_eq!(place_of(cx), Place::Usage);
    assert_eq!(rows(cx), ["first", "second", "third"]);
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.toggle(Place::Usage, cx));
    });
    settle(cx);
    assert_eq!(shown(cx).as_deref(), Some("first"));
}

/// A look at a chat tells the project of one in a worktree, as the heading it stands under does.
#[gpui_kit::test]
fn a_look_at_a_chat_tells_its_project(cx: &mut TestAppContext) {
    let mut apart = chat(
        "apart",
        "Apart",
        "14:00",
        in_folder("C:\\Trees\\apart-1a2b3c"),
    );
    let worktree = json!({ "id": "w", "folder": STUDIO, "branch": "agent-studio/apart" });
    with(&mut apart, json!({ "worktree": worktree }));
    let (_, cx) = open(workspace(vec![apart], json!({})), "", cx);
    point_at("chat:apart", cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    settle(cx);
    let look = place("peek", cx).expect("a look at it shows");
    let texts = cx.update(|window, _| window.drawn_texts());
    let mut within = texts.iter().filter(|(_, at)| look.contains(&at.center()));
    let studio = within.any(|(text, _)| text == "studio");
    assert!(studio, "{texts:?}");
    assert!(!texts.iter().any(|(text, _)| text.contains("apart-1a2b3c")));
}

#[gpui_kit::test]
fn an_open_chat_gives_way_to_the_next_in_its_folder(cx: &mut TestAppContext) {
    let chats = vec![
        chat("newer", "Studio newer", "14:00", json!({})),
        chat("tools", "Tools chat", "13:30", in_folder(TOOLS)),
        chat("older", "Studio older", "13:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "older", cx);
    // The lowest of a folder gives way to the one above it, not to the next folder's.
    point_at("chat:older", cx);
    click("chat:older/archive", cx);
    assert_eq!(shown(cx).as_deref(), Some("newer"));
    // The folder's last gives way to the first there is, and is back where it was at a press.
    point_at("chat:newer", cx);
    click("chat:newer/archive", cx);
    assert_eq!(shown(cx).as_deref(), Some("tools"));
    assert_eq!(rows(cx), ["tools"]);
    undo(cx);
    assert_eq!(shown(cx).as_deref(), Some("newer"));
    assert_eq!(rows(cx), ["newer", "tools"]);
}

#[gpui_kit::test]
fn what_shows_after_a_chat_is_put_away_is_its_reader_s_to_say(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let ways = [("new", Place::NewChat), ("now", Place::Now)];
    for (way, to) in ways {
        cx.update(|_, cx| look::set("do.away", way, cx));
        cx.update(|_, cx| go(Place::Chat("first".into()), cx));
        settle(cx);
        point_at("chat:first", cx);
        click("chat:first/archive", cx);
        assert_eq!(place_of(cx), to, "{way}");
        if to == Place::NewChat {
            let location = cx.update(|_, cx| cx.model().next.read(cx).location(cx));
            assert_eq!(location.unwrap().path, STUDIO, "in its folder");
        }
        undo(cx);
        assert_eq!(rows(cx), ["first", "second", "third"]);
        assert_eq!(shown(cx).as_deref(), Some("first"));
    }
    // One that does not show leaves the window where it is.
    point_at("chat:third", cx);
    click("chat:third/archive", cx);
    assert_eq!(shown(cx).as_deref(), Some("first"));
}

#[gpui_kit::test]
fn a_running_chat_stays_in_active(cx: &mut TestAppContext) {
    let chats = vec![
        running("busy", "Running chat", "14:00", json!({})),
        chat("open", "Open chat", "13:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    point_at("chat:busy", cx);
    assert!(!has("chat:busy/archive", cx));
    let moved = cx.update(|_, cx| super::super::archive(&"busy".into(), cx));
    assert!(!moved);
    staged.ends("busy-run", "complete");
    settle(cx);
    assert!(has("chat:busy/archive", cx));
}

#[gpui_kit::test]
fn a_chat_snoozed_from_its_menu_waits_in_history(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    ask_menu("chat:second", cx);
    assert_eq!(read("menu/Snooze", cx).unwrap()["role"], "MenuItem");
    click("menu/Snooze", cx);
    assert!(!has("menu", cx));
    assert_eq!(shown(cx).as_deref(), Some("first"));
    assert_eq!(rows(cx), ["first", "third"]);
    assert_eq!(saved(&staged, "snoozes"), ["second"]);
    let snooze = staged.settings()["snoozes"][0].clone();
    assert_eq!(snooze["lastMessageId"], "second-said");
    assert_eq!(snooze["at"], NOW);
    // It is taken back as one moved there is.
    undo(cx);
    assert_eq!(rows(cx), ["first", "second", "third"]);
    assert_eq!(saved(&staged, "snoozes"), [""; 0]);
    ask_menu("chat:second", cx);
    click("menu/Snooze", cx);
    // Nothing is back in this session; in History it stands atop the others, and says what it is.
    assert_eq!(of_kind("card:", cx), [""; 0]);
    click("list/history", cx);
    assert_eq!(lines(cx), ["snoozed", "chat:second"]);
    assert_eq!(label("chat:second", cx), "Second chat, studio, snoozed");
    // Another entry of the same menu ends it, and the keyboard stays on the row.
    tab_to("chat:second", cx);
    keys("shift-f10", cx);
    choose("Do not snooze", cx);
    assert_eq!(saved(&staged, "snoozes"), [""; 0]);
    assert!(!has("snoozed", cx));
    assert_eq!(label("chat:second", cx), "Second chat");
    assert_eq!(focused(cx).as_deref(), Some("chat:second"));
}

/// History of three days with chats snoozed until the next start of the app, others since before the
/// last one, of which one is pinned, and one used again after that.
fn with_snoozed(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let away = || json!({ "archived": true });
    let chats = vec![
        chat("active", "Keep working", "14:30", json!({})),
        chat("notes", "Release notes", "12:50", away()),
        chat("voice", "Voice of the guide", "12:40", away()),
        chat("rain", "Sound of the rain", "12:30", away()),
        chat("roadmap", "Roadmap", "12:20", away()),
        chat("words", "Word list", "12:10", away()),
        chat("used", "Used again", "12:00", away()),
        chat("maps", "Maps", "2026-12-21T12:00", away()),
        chat("idea", "Old idea", "2026-12-01T12:00", away()),
        chat("plan", "Old plan", "2026-12-01T11:00", away()),
    ];
    let snooze = |id: &str, last: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-{last}"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let pin = |id: &str| json!({ "conversationId": id, "at": NOW });
    let more = json!({
        "snoozes": [
            snooze("idea", "said", "13:01"),
            snooze("rain", "said", "13:03"),
            snooze("roadmap", "said", "13:02"),
            snooze("used", "before", "13:04"),
            snooze("voice", "said", "14:40"),
        ],
        "pins": [pin("roadmap"), pin("words")],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (staged, cx) = open(workspace(chats, more), "active", cx);
    click("list/history", cx);
    (staged, cx)
}

#[gpui_kit::test]
fn history_begins_with_the_chats_that_are_snoozed(cx: &mut TestAppContext) {
    let (staged, cx) = with_snoozed(cx);
    // Those that are back stand there too, a pinned one as any other, by when each was snoozed.
    let first = ["snoozed", "chat:voice", "chat:rain", "chat:roadmap"];
    assert_eq!(lines(cx)[..4], first);
    let next = ["chat:idea", "pins", "chat:words"];
    assert_eq!(lines(cx)[4..7], next);
    assert_eq!(label("snoozed", cx), "Snoozed 4");
    assert_eq!(testing::silent(cx), [""; 0], "all of it is read aloud");
    // The others are where they were used last, that of a day long past out of sight.
    assert_eq!(rows(cx)[5..], ["notes", "used", "maps"]);
    assert_eq!(label("chat:used", cx), "Used again");
    // One goes back there as its snooze ends.
    ask_menu("chat:rain", cx);
    click("menu/Do not snooze", cx);
    assert_eq!(label("snoozed", cx), "Snoozed 3");
    assert_eq!(rows(cx)[4..], ["notes", "rain", "used", "maps"]);
    // And one brought back to the chats in use waits for no start of the app any more.
    point_at("chat:voice", cx);
    click("chat:voice/back", cx);
    point_at("chat:roadmap", cx);
    click("chat:roadmap/back", cx);
    assert_eq!(saved(&staged, "snoozes"), ["idea"]);
    assert_eq!(lines(cx)[..3], ["snoozed", "chat:idea", "pins"]);
    click("list/chats", cx);
    assert_eq!(of_kind("card:", cx), ["idea"]);
    assert_eq!(rows(cx), ["roadmap", "voice", "active"]);
    assert_eq!(label("chat:voice", cx), "Voice of the guide");
}

#[gpui_kit::test]
fn snoozed_chats_of_history_stand_in_the_box_of_those_back(cx: &mut TestAppContext) {
    let (_, cx) = with_snoozed(cx);
    let hover = cx.update(|_, cx| cx.look().hover);
    let first = [
        "snoozed",
        "chat:voice",
        "chat:rain",
        "chat:roadmap",
        "chat:idea",
    ];
    let (color, beneath) = box_over(&first, cx).expect("a box beneath them");
    assert_eq!(css(color), css(hover));
    assert_eq!(beneath, px(6.), "as far beneath the last as Back again's");
    // Nothing of the kind stands beneath the pinned ones, nor beneath one of the others alone.
    assert_eq!(box_over(&["pins", "chat:words"], cx), None);
    assert_eq!(box_over(&["chat:notes"], cx), None);
    // Folded away, only the heading stands in the box, and no room beneath it.
    click("snoozed", cx);
    let (color, beneath) = box_over(&["snoozed"], cx).expect("its heading still has one");
    assert_eq!(css(color), css(hover));
    assert_eq!(beneath, px(0.));
}

/// What the end of the row `name` says of the project of its chat, and whether with its name: nothing where
/// it stands under that.
fn project_of(name: &str, cx: &mut VisualTestContext) -> Option<bool> {
    let label = place(&format!("{name}/project"), cx)?;
    // The icon is there alone in a narrow list.
    Some(label.size.width > px(20.))
}

#[gpui_kit::test]
fn a_chat_out_of_its_folder_says_which_that_is(cx: &mut TestAppContext) {
    let of = |id: &str, used: &str, path: &str, away: bool| {
        let more = json!({ "location": at_folder(path), "archived": away });
        chat(id, &format!("Chat {id}"), used, more)
    };
    let mut garden = of("garden", "12:20", "D:\\trees\\garden-7f", true);
    let worktree = json!({ "id": "w", "folder": "C:\\Projects\\garden", "branch": "x" });
    with(&mut garden, json!({ "worktree": worktree }));
    let chats = vec![
        of("back", "12:40", TOOLS, true),
        of("alone", "12:30", "", true),
        garden,
        of("plain", "12:10", STUDIO, true),
        running("pinned", "Chat pinned", "14:30", json!({ "blocks": [] })),
        of("quiet", "14:10", TOOLS, false),
    ];
    let snooze = |id: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let pin = json!({ "conversationId": "pinned", "at": NOW });
    let more = json!({
        "snoozes": [snooze("alone", "14:20"), snooze("back", "13:00"), snooze("garden", "14:10")],
        "pins": [pin],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (_, cx) = open(workspace(chats, more), "quiet", cx);
    let wide = |to: i32, cx: &mut VisualTestContext| {
        cx.update(|_, cx| look::set("side.width", to, cx));
        settle(cx);
    };
    wide(430, cx);
    for (name, says) in [
        ("card:back", Some(true)),
        ("chat:pinned", Some(true)),
        // Its folder is over this one.
        ("chat:quiet", None),
    ] {
        assert_eq!(project_of(name, cx), says, "{name}");
    }
    assert_eq!(
        label("card:back/open", cx),
        "Chat back, tools, snoozed until now"
    );
    assert_eq!(label("chat:pinned", cx), "Chat pinned, studio, working");
    assert_eq!(label("chat:quiet", cx), "Chat quiet");
    click("list/history", cx);
    for id in ["alone", "garden", "back"] {
        assert_eq!(project_of(&format!("chat:{id}"), cx), Some(true), "{id}");
    }
    assert_eq!(project_of("chat:plain", cx), None);
    // One without a folder is called as its heading is, and one in a worktree by what that is of.
    assert_eq!(label("chat:alone", cx), "Chat alone, Standalone, snoozed");
    assert_eq!(label("chat:garden", cx), "Chat garden, garden, snoozed");
    assert_eq!(testing::silent(cx), [""; 0]);
    // By sessions alone each says so, and with two lines there instead.
    cx.update(|_, cx| look::set("side.past", "session", cx));
    settle(cx);
    assert_eq!(project_of("chat:plain", cx), Some(true));
    cx.update(|_, cx| look::set("row.lines", 2, cx));
    settle(cx);
    assert_eq!(project_of("chat:garden", cx), None);
    assert_eq!(testing::silent(cx), [""; 0]);
    cx.update(|_, cx| look::set("row.lines", 1, cx));
    // In a narrow list a name leaves its room to the chat's.
    wide(284, cx);
    assert_eq!(project_of("chat:garden", cx), Some(false));
}

/// Two chats of studio, two of tools and two of no folder, snoozed by turns before the app started last, and
/// one in use in each of the folders.
pub(super) fn of_projects(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let of = |id: &str, used: &str, path: &str, away: bool| {
        let more = json!({ "location": at_folder(path), "archived": away });
        chat(id, &format!("Chat {id}"), used, more)
    };
    let chats = vec![
        of("own1", "10:00", "", true),
        of("studio1", "10:01", STUDIO, true),
        of("tools1", "10:02", TOOLS, true),
        of("own2", "10:03", "", true),
        of("studio2", "10:04", STUDIO, true),
        of("tools2", "10:05", TOOLS, true),
        of("studio3", "14:20", STUDIO, false),
        of("tools3", "14:30", TOOLS, false),
    ];
    let snoozed = ["studio1", "own1", "tools1", "tools2", "own2", "studio2"];
    let snoozes = snoozed.iter().enumerate().map(|(at, id)| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T13:0{at}:00.000Z") })
    });
    let more = json!({
        "snoozes": snoozes.collect::<Vec<_>>(),
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (staged, cx) = open(workspace(chats, more), "tools3", cx);
    cx.update(|_, cx| look::set("side.width", 430, cx));
    settle(cx);
    (staged, cx)
}

#[gpui_kit::test]
fn snoozed_chats_stand_by_project_which_the_first_of_each_names(cx: &mut TestAppContext) {
    let (_, cx) = of_projects(cx);
    // The folders as they came, the chats of none after them, and in each the one snoozed last first.
    let by_project = ["studio2", "studio1", "tools2", "tools1", "own2", "own1"];
    for (list, kind) in [("list/chats", "card:"), ("list/history", "chat:")] {
        click(list, cx);
        assert_eq!(of_kind(kind, cx)[..6], by_project, "{list}");
        let rows = by_project.map(|id| place(&format!("{kind}{id}"), cx).unwrap());
        for at in 1..6 {
            // Room for the line that parts two projects.
            let apart = if at % 2 == 0 { 42. } else { 31. };
            assert_eq!(
                rows[at].top() - rows[at - 1].top(),
                px(apart),
                "{list} {at}"
            );
        }
        for (at, id) in by_project.iter().enumerate() {
            let named = (at % 2 == 0).then_some(true);
            assert_eq!(project_of(&format!("{kind}{id}"), cx), named, "{list} {id}");
        }
        assert_eq!(testing::silent(cx), [""; 0], "{list}");
    }
    // Each says its own to who hears the list.
    assert_eq!(label("chat:tools1", cx), "Chat tools1, tools, snoozed");
    assert_eq!(label("chat:own1", cx), "Chat own1, Standalone, snoozed");
    click("list/chats", cx);
    let told = "Chat studio1, studio, snoozed until now";
    assert_eq!(label("card:studio1/open", cx), told);
}

#[gpui_kit::test]
fn the_next_of_a_project_names_it_as_its_first_goes(cx: &mut TestAppContext) {
    let (_, cx) = of_projects(cx);
    click("list/chats", cx);
    let top = |name: &str, cx: &mut VisualTestContext| place(name, cx).unwrap().top();
    let was = top("card:tools2", cx);
    point_at("card:tools2", cx);
    click("card:tools2/again", cx);
    let left = ["studio2", "studio1", "tools1", "own2", "own1"];
    assert_eq!(of_kind("card:", cx), left);
    assert_eq!(top("card:tools1", cx), was, "it is where that was");
    assert_eq!(project_of("card:tools1", cx), Some(true));
    // It is the one snoozed last by now, wherever that stood.
    click("list/history", cx);
    assert_eq!(rows(cx)[2..4], ["tools2", "tools1"]);
    let was = top("chat:own2", cx);
    ask_menu("chat:own2", cx);
    click("menu/Do not snooze", cx);
    assert_eq!(top("chat:own1", cx), was);
    assert_eq!(project_of("chat:own1", cx), Some(true));
    // With the last of a project its line goes as well, and once the list is come to again no room of it is left.
    ask_menu("chat:own1", cx);
    click("menu/Do not snooze", cx);
    click("list/chats", cx);
    click("list/history", cx);
    let all = lines(cx);
    let last = all.iter().position(|line| line == "chat:tools1").unwrap();
    assert!(all[last + 1].starts_with("section:"), "{all:?}");
    let [last, next] = [&all[last], &all[last + 1]].map(|name| place(name, cx).unwrap());
    // What is between two groups, the box beneath the last of them included, and what a day has above its
    // heading.
    assert_eq!(next.top() - last.bottom(), px(6. + 10. + 5.));
}

#[gpui_kit::test]
fn the_snoozed_ones_fold_away_until_one_of_them_opens(cx: &mut TestAppContext) {
    let (_, cx) = with_snoozed(cx);
    let height = |cx: &mut VisualTestContext| {
        let [heading, next] = ["snoozed", "pins"].map(|name| place(name, cx).unwrap());
        next.top() - heading.top()
    };
    assert_eq!(height(cx), px(30. + 4. * 31. + 6. + 10.));
    click("snoozed", cx);
    assert_eq!(read("snoozed", cx).unwrap()["expanded"], false);
    assert_eq!(rows(cx), ["words", "notes", "used", "maps"]);
    assert_eq!(height(cx), px(30. + 10.), "what follows is right beneath");
    // Another chat leaves them so.
    click("chat:notes", cx);
    assert_eq!(rows(cx).len(), 4);
    // One of them opened elsewhere shows where it stands, and the day it was used last stays as it was.
    point_at("now", cx);
    cx.update(|_, cx| go(Place::Chat("idea".into()), cx));
    settle(cx);
    assert_eq!(rows(cx)[..4], ["voice", "rain", "roadmap", "idea"]);
    assert_eq!(read("chat:idea", cx).unwrap()["selected"], true);
    assert!(!has("chat:plan", cx));
}

#[gpui_kit::test]
fn the_keyboard_stays_with_a_chat_whose_snooze_ends(cx: &mut TestAppContext) {
    let (_, cx) = with_snoozed(cx);
    tab_to("chat:rain", cx);
    keys("shift-f10", cx);
    choose("Do not snooze", cx);
    assert_eq!(focused(cx).as_deref(), Some("chat:rain"));
    assert_eq!(rows(cx)[..3], ["voice", "roadmap", "idea"]);
    // One whose day is folded away leaves it to the next.
    click("list/history", cx);
    tab_to("chat:idea", cx);
    keys("shift-f10", cx);
    choose("Do not snooze", cx);
    assert!(!has("chat:idea", cx));
    assert_eq!(focused(cx).as_deref(), Some("chat:words"));
}

#[gpui_kit::test]
fn the_rail_has_what_leads_history_before_its_last_days(cx: &mut TestAppContext) {
    let (_, cx) = with_snoozed(cx);
    cx.update(|_, cx| look::set("side.kind", "rail", cx));
    settle(cx);
    click("rail/history", cx);
    let mut entries = testing::places("menu/", cx);
    entries.sort_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap());
    let entries: Vec<&str> = entries.iter().map(|(name, _)| &name[5..]).collect();
    // Each by the id of its chat, since two may have one name.
    assert_eq!(entries[..4], ["voice", "rain", "roadmap", "idea"]);
    assert_eq!(entries[4..], ["words", "notes", "used", "maps", "plan"]);
}

/// Three chats snoozed before the app started last, the last of them first.
fn due(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let away = || json!({ "archived": true });
    let chats = vec![
        chat("one", "First snoozed", "10:00", away()),
        chat("two", "Second snoozed", "11:00", away()),
        chat("three", "Third snoozed", "12:00", away()),
        chat("active", "Keep working", "14:30", json!({})),
    ];
    let snooze = |id: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let more = json!({
        "snoozes": [snooze("one", "13:03"), snooze("two", "13:02"), snooze("three", "13:01")],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    open(workspace(chats, more), "active", cx)
}

#[gpui_kit::test]
fn a_snoozed_chat_waits_atop_active_once_the_app_started_again(cx: &mut TestAppContext) {
    let (staged, cx) = due(cx);
    let shown_first = lines(cx);
    assert_eq!(shown_first[..3], ["card:one", "card:two", "card:three"]);
    assert_eq!(
        label("card:one/open", cx),
        "First snoozed, studio, snoozed until now"
    );
    assert_eq!(label("card:one/again", cx), "Snooze again");
    assert_eq!(label("card:one/close", cx), "Leave it in History");
    // It opens where it is: its card stays, marked as the open chat's, and so does the tab.
    click("card:one/open", cx);
    assert_eq!(shown(cx).as_deref(), Some("one"));
    assert_eq!(of_kind("card:", cx).len(), 3);
    assert_eq!(kept(cx, |lists| lists.scope().id()), "active");
    point_at("card:two", cx);
    click("card:two/again", cx);
    assert_eq!(of_kind("card:", cx), ["one", "three"]);
    let snoozes = staged.settings()["snoozes"].as_array().cloned().unwrap();
    let again = snoozes
        .iter()
        .find(|snooze| snooze["conversationId"] == "two");
    assert_eq!(again.unwrap()["at"], NOW);
    // Taken back, it is back in its place.
    undo(cx);
    assert_eq!(of_kind("card:", cx), ["one", "two", "three"]);
}

#[gpui_kit::test]
fn cards_keep_the_keyboard_as_each_is_handled(cx: &mut TestAppContext) {
    let (staged, cx) = due(cx);
    click("list/chats", cx);
    tab_to("card:one/close", cx);
    keys("enter", cx);
    assert_eq!(focused(cx).as_deref(), Some("card:two/open"));
    keys("tab enter", cx);
    assert_eq!(focused(cx).as_deref(), Some("card:three/open"));
    keys("tab tab enter", cx);
    assert_eq!(of_kind("card:", cx), [""; 0]);
    assert_eq!(focused(cx).as_deref(), Some("chat:active"));
    assert_eq!(saved(&staged, "snoozes"), ["two"], "it was snoozed again");
}

#[gpui_kit::test]
fn a_chat_let_go_of_by_its_limit_goes_on_or_is_dismissed(cx: &mut TestAppContext) {
    let chats = vec![limited("one", "Translate"), limited("two", "Summarize")];
    let (staged, cx) = open(workspace(chats, json!({})), "", cx);
    assert_eq!(lines(cx), ["card:one", "card:two"]);
    let told = "Translate, studio, its limit has reset";
    assert_eq!(label("card:one/open", cx), told);
    click("list/chats", cx);
    tab_to("card:two/dismiss", cx);
    keys("enter", cx);
    assert_eq!(of_kind("card:", cx), ["one"]);
    let plan = staged.chat("two").unwrap()["messages"][1]["autoContinue"].clone();
    assert_eq!(plan["off"], true);
    assert_eq!(focused(cx).as_deref(), Some("card:one/open"));
    // It goes on as its plan would have, back in Active.
    keys("tab enter", cx);
    let sent = staged.asked("send_message");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["ask"]["conversationId"], "one");
    assert_eq!(sent[0]["ask"]["message"]["sentBy"], "limit");
    assert_eq!(rows(cx), ["one"]);
    assert_eq!(focused(cx).as_deref(), Some("chat:one"));
}

#[gpui_kit::test]
fn a_pinned_chat_leads_its_tab_and_keeps_the_keyboard(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    ask_menu("chat:third", cx);
    click("menu/Pin", cx);
    assert_eq!(lines(cx)[..2], ["pins", "chat:third"]);
    assert_eq!(rows(cx), ["third", "first", "second"]);
    assert_eq!(saved(&staged, "pins"), ["third"]);
    // The one pinned last leads, and the keyboard follows its row there and back.
    tab_to("chat:second", cx);
    keys("shift-f10", cx);
    choose("Pin", cx);
    assert_eq!(rows(cx), ["second", "third", "first"]);
    assert_eq!(focused(cx).as_deref(), Some("chat:second"));
    keys("shift-f10", cx);
    choose("Unpin", cx);
    assert_eq!(rows(cx), ["third", "first", "second"]);
    assert_eq!(focused(cx).as_deref(), Some("chat:second"));
    // One moved to History stays pinned there.
    point_at("chat:third", cx);
    click("chat:third/archive", cx);
    assert_eq!(rows(cx), ["first", "second"]);
    click("list/history", cx);
    assert_eq!(lines(cx), ["pins", "chat:third"]);
}

#[gpui_kit::test]
fn a_chat_is_deleted_once_it_is_confirmed(cx: &mut TestAppContext) {
    let worktree =
        json!({ "worktree": { "id": "w", "folder": STUDIO, "branch": "agent-studio/x" } });
    let mut busy = running("busy", "Rework it", "14:30", json!({}));
    with(&mut busy, worktree);
    let chats = vec![busy, chat("open", "Open chat", "13:00", json!({}))];
    let more = json!({ "pins": [{ "conversationId": "busy", "at": NOW }] });
    let (staged, cx) = open(workspace(chats, more), "open", cx);
    // It holds nothing as they are asked, and its reply writes something before it is stopped.
    let is_over = Arc::new(AtomicBool::new(false));
    let over = is_over.clone();
    staged.answers("manage_repository", move |asked| {
        let files = usize::from(over.load(Ordering::Relaxed));
        let held = json!({ "files": files, "commits": 0, "kept": true, "mark": files.to_string() });
        Ok(match asked["request"]["op"].as_str() {
            Some("inspect") => held,
            _ => Value::Null,
        })
    });
    ask_menu("chat:busy", cx);
    click("menu/Delete", cx);
    assert!(has("delete-chat", cx));
    // Cancel has the keyboard, so that a key pressed by chance keeps the chat.
    keys("enter", cx);
    assert!(!has("delete-chat", cx));
    assert_eq!(rows(cx).len(), 2);
    assert_eq!(
        focused(cx).as_deref(),
        Some("chat:busy"),
        "the row has it back"
    );
    let ends = staged.clone();
    staged.answers("cancel_run", move |_| {
        is_over.store(true, Ordering::Relaxed);
        ends.ends("busy-run", "cancelled");
        Ok(Value::Null)
    });
    ask_menu("chat:busy", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    assert!(has("delete-chat", cx), "it wrote a file meanwhile");
    let released = staged.asked("release_conversation");
    assert_eq!(released.len(), 1, "what it left at work there ended first");
    assert!(staged.chat("busy").is_some());
    click("delete-confirm", cx);
    assert!(!has("delete-chat", cx));
    assert_eq!(rows(cx), ["open"]);
    assert!(staged.chat("busy").is_none());
    assert_eq!(saved(&staged, "pins"), [""; 0]);
    let stopped = staged.asked("cancel_run");
    assert_eq!(stopped.len(), 1, "its reply is stopped first");
    let asked = staged.asked("manage_repository");
    let removed =
        json!({ "op": "remove", "id": "w", "discard": true, "forget": true, "told": "1" });
    assert_eq!(
        asked.last().unwrap()["request"],
        removed,
        "its worktree goes with it, and with what its reply wrote: {asked:?}"
    );
}

/// Its reply ended by itself just before, and its computer could not say at first what the worktree holds. Something goes on
/// writing there: it asks again once, and then goes by what was told.
#[gpui_kit::test]
fn a_deletion_asks_again_whatever_brought_more_into_the_worktree(cx: &mut TestAppContext) {
    let worktree =
        json!({ "worktree": { "id": "w", "folder": STUDIO, "branch": "agent-studio/x" } });
    let mut busy = running("busy", "Rework it", "14:30", json!({}));
    with(&mut busy, worktree);
    let (staged, cx) = open(workspace(vec![busy], json!({})), "busy", cx);
    let is_over = Arc::new(AtomicBool::new(false));
    let (over, looks) = (is_over.clone(), AtomicUsize::new(0));
    staged.answers(
        "manage_repository",
        move |asked| match asked["request"]["op"].as_str() {
            Some("inspect") if !over.load(Ordering::Relaxed) => Err("It is busy.".into()),
            Some("inspect") => {
                let look = looks.fetch_add(1, Ordering::Relaxed) + 1;
                let mark = look.to_string();
                Ok(json!({ "files": look, "commits": 0, "kept": true, "mark": mark }))
            }
            _ => Ok(Value::Null),
        },
    );
    let run = staged.clone();
    staged.answers("cancel_run", move |_| {
        is_over.store(true, Ordering::Relaxed);
        run.ends("busy-run", "complete");
        Ok(Value::Null)
    });
    ask_menu("chat:busy", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    assert!(has("delete-chat", cx) && staged.chat("busy").is_some());
    let removed = |staged: &Staged| {
        let asked = staged.asked("manage_repository").into_iter();
        let asked = asked.map(|asked| asked["request"].clone());
        asked
            .filter(|asked| asked["op"] == "remove")
            .collect::<Vec<_>>()
    };
    assert!(removed(&staged).is_empty());
    click("delete-confirm", cx);
    assert!(staged.chat("busy").is_none());
    let told = json!({ "op": "remove", "id": "w", "discard": true, "forget": true, "told": "1" });
    assert_eq!(removed(&staged), [told]);
}

#[gpui_kit::test]
fn a_chat_is_deleted_without_a_question_where_its_reader_wants_none(cx: &mut TestAppContext) {
    let worktree =
        json!({ "worktree": { "id": "w", "folder": STUDIO, "branch": "agent-studio/x" } });
    let chats = vec![
        chat("mine", "Rework it", "14:30", worktree),
        chat("open", "Open chat", "13:00", json!({})),
        chat("other", "Another", "12:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    let held = json!({ "files": 2, "commits": 0, "kept": true });
    staged.answers("manage_repository", move |_| Ok(held.clone()));
    cx.update(|_, cx| look::set("do.ask", false, cx));
    ask_menu("chat:open", cx);
    click("menu/Delete", cx);
    assert!(!has("delete-chat", cx));
    assert!(staged.chat("open").is_none());
    assert_eq!(
        shown(cx).as_deref(),
        Some("other"),
        "the next of its folder shows"
    );
    // What a worktree holds would be lost: that is asked all the same.
    ask_menu("chat:mine", cx);
    click("menu/Delete", cx);
    assert!(has("delete-chat", cx));
    assert!(staged.chat("mine").is_some());
}

#[gpui_kit::test]
fn a_chat_whose_deletion_cannot_be_saved_stays_as_it_was(cx: &mut TestAppContext) {
    let worktree =
        json!({ "worktree": { "id": "w", "folder": STUDIO, "branch": "agent-studio/x" } });
    let chats = vec![
        chat("mine", "Rework it", "14:30", worktree),
        chat("open", "Open chat", "13:00", json!({})),
    ];
    let waits = json!({ "id": "q", "conversationId": "mine", "text": "Next", "from": "phone",
        "at": NOW, "held": true });
    let more = json!({ "pins": [{ "conversationId": "mine", "at": NOW }],
        "queuedMessages": [waits] });
    let (staged, cx) = open(workspace(chats, more), "open", cx);
    staged.answers("manage_repository", |asked| {
        Ok(match asked["request"]["op"].as_str() {
            Some("inspect") => json!({ "files": 2, "commits": 0, "kept": true }),
            _ => Value::Null,
        })
    });
    let removed = |staged: &Staged| {
        let asked = staged.asked("manage_repository").into_iter();
        let asked = asked.filter(|asked| asked["request"]["op"] == "remove");
        asked.collect::<Vec<_>>()
    };
    staged.answers("change_workspace", |_| Err("The disk is full.".into()));
    ask_menu("chat:mine", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    assert!(has("delete-chat", cx), "it says why");
    let mut left = rows(cx);
    left.sort();
    assert_eq!(left, ["mine", "open"]);
    let settings = cx.update(|_, cx| {
        let settings = cx.model().workspace.read(cx).settings();
        (settings.pins.len(), settings.queued_messages.len())
    });
    assert_eq!(settings, (1, 1), "nothing of it went");
    assert_eq!(removed(&staged), [json!(null); 0], "nor did its worktree");
    // Another device deletes it later: nobody agreed to lose what its worktree holds.
    keys("escape", cx);
    staged.answers("adopt_chats", |_| {
        Ok(json!({ "chats": [{ "id": "mine", "file": null, "chat": null, "kept": [] }] }))
    });
    let gone = json!({ "chats": [], "removed": ["mine"], "meta": false });
    tell("studio-sync", gone, cx);
    settle(cx);
    assert_eq!(rows(cx), ["open"]);
    let removed = removed(&staged);
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0]["request"]["discard"], false);
}

#[gpui_kit::test]
fn a_message_brings_a_chat_back_to_active(cx: &mut TestAppContext) {
    let away = json!({ "archived": true });
    let chats = vec![
        chat("away", "Release notes", "12:00", away),
        chat("other", "Other", "13:00", json!({})),
    ];
    let snooze = json!({ "conversationId": "away", "lastMessageId": "away-said", "at": NOW });
    let more = json!({ "snoozes": [snooze] });
    let (staged, cx) = open(workspace(chats, more), "away", cx);
    assert_eq!(rows(cx), ["away"], "its place in History shows as it opens");
    assert_eq!(label("chat:away", cx), "Release notes, studio, snoozed");
    let letter = crate::model::Letter {
        message: Some(Value::Object(crate::model::user_message("Going on"))),
        ..Default::default()
    };
    cx.update(|_, cx| {
        let replies = cx.model().replies.clone();
        replies.update(cx, |replies, cx| {
            replies.send(&"away".into(), letter, cx).detach();
        });
    });
    settle(cx);
    assert_eq!(rows(cx), ["away", "other"]);
    assert_eq!(kept(cx, |lists| lists.scope().id()), "active");
    // Used again, it is snoozed no more.
    assert_eq!(label("chat:away", cx), "Release notes, working");
    assert_eq!(staged.chat("away").unwrap()["archived"], false);
}

/// A chat, and a comparison of two runs, a and b, of which `shown` shows.
fn compared<'a>(shown: &str, cx: &'a mut TestAppContext) -> (Staged, &'a mut VisualTestContext) {
    let chats = vec![
        chat("a", "Compare parsers", "14:00", json!({})),
        chat("b", "Compare parsers", "14:00", json!({})),
        chat("c", "Something else", "13:00", json!({})),
    ];
    let runs = json!([
        { "conversationId": "a", "worktree": 0, "branch": "x-1" },
        { "conversationId": "b", "worktree": 1, "branch": "x-2" },
    ]);
    let more = json!({ "comparisons": [{ "id": "k", "createdAt": NOW, "at": NOW, "runs": runs,
        "isolation": "worktree", "location": at_folder(STUDIO) }] });
    open(workspace(chats, more), shown, cx)
}

#[gpui_kit::test]
fn a_comparison_s_row_shows_all_of_its_runs(cx: &mut TestAppContext) {
    let (_, cx) = compared("c", cx);
    click("chat:a", cx);
    assert!(has("run-0-header", cx) && has("run-1-header", cx));
    click("run-0/open", cx);
    assert!(!has("run-0-header", cx), "one of them shows by itself");
    click("chat:a", cx);
    assert!(has("run-0-header", cx));
}

/// What shows of a comparison is read and no more: of one run by itself that run, and all of them as they stand side by
/// side again, though the window goes nowhere for either.
#[gpui_kit::test]
fn a_comparison_is_read_as_far_as_it_shows(cx: &mut TestAppContext) {
    let title = "Compare parsers";
    let chats = vec![
        chat("a", title, "14:00", json!({})),
        running("b", title, "14:00", json!({})),
        running("d", title, "14:00", json!({})),
        chat("c", "Something else", "13:00", json!({})),
    ];
    let runs =
        ["a", "b", "d"].map(|id| json!({ "conversationId": id, "worktree": 0, "branch": id }));
    let more = json!({ "comparisons": [{ "id": "k", "createdAt": NOW, "at": NOW, "runs": runs,
        "isolation": "worktree", "location": at_folder(STUDIO) }] });
    let (staged, cx) = open(workspace(chats, more), "c", cx);
    let light = |id: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| light_of(&id.into(), cx).state)
    };
    // Which of its runs hold something new.
    let news = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let watch = crate::sidebar::pending_watch(cx).read(cx);
            ["a", "b", "d"].map(|run| watch.is_unread(run))
        })
    };
    let (new, works) = (Some(LightState::Done), Some(LightState::Works));
    click("chat:a", cx);
    click("run-0/open", cx);
    for (run, ended) in [
        ("b-run", [false, true, false]),
        ("d-run", [false, true, true]),
    ] {
        staged.ends(run, "complete");
        settle(cx);
        assert_eq!(news(cx), ended, "the first alone showed");
    }
    assert_eq!(light("a", cx), new);
    click("chat:c", cx);
    assert_eq!(
        light("a", cx),
        new,
        "and is all that was read as it was left"
    );
    // The one alone stands there again, and tells of the others until they show.
    click("chat:a", cx);
    assert_eq!((light("a", cx), news(cx)), (new, [false, true, true]));
    click("of-comparison", cx);
    assert_eq!((light("a", cx), news(cx)), (None, [false; 3]));

    cx.update(|_, cx| {
        for id in ["b", "d"] {
            crate::composer::say(&id.into(), "Go on", cx);
        }
    });
    settle(cx);
    // One that shows by itself tells of itself alone, and is read alone.
    click("run-1/open", cx);
    assert_eq!(shown(cx).as_deref(), Some("b"));
    let sent = staged.asked("send_message");
    let run = |at: usize| sent[at]["ask"]["runId"].as_str().unwrap().to_owned();
    assert_eq!((light("a", cx), light("b", cx)), (works, works));
    staged.ends(&run(0), "complete");
    settle(cx);
    assert_eq!((light("a", cx), light("b", cx)), (works, None));
    staged.ends(&run(1), "complete");
    settle(cx);
    assert_eq!((light("a", cx), light("b", cx)), (new, None));
    assert_eq!(news(cx), [false, false, true]);
    click("of-comparison", cx);
    assert_eq!(light("a", cx), None);

    // From the first run back to all of them.
    cx.update(|_, cx| crate::composer::say(&"d".into(), "And on", cx));
    settle(cx);
    click("run-0/open", cx);
    let run = staged.asked("send_message")[2]["ask"]["runId"].clone();
    staged.ends(run.as_str().unwrap(), "complete");
    settle(cx);
    assert_eq!(light("a", cx), new);
    click("of-comparison", cx);
    assert_eq!(light("a", cx), None);
}

/// The light of a chat that ends on screen goes out with the look that finds nothing new of it, though no more comes of
/// that chat which would have its row drawn again.
#[gpui_kit::test]
fn the_light_of_a_chat_goes_out_with_the_look_at_its_end(cx: &mut TestAppContext) {
    let chats = vec![
        running("busy", "Rework it", "14:30", json!({})),
        chat("other", "Another", "13:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "busy", cx);
    // It was looked at just now: the next look waits a tenth of a second.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |_, cx| cx.notify());
    });
    cx.run_until_parked();
    staged.ends("busy-run", "complete");
    let works = |cx: &mut VisualTestContext| {
        testing::drawn(cx);
        let told = testing::told(cx);
        told.iter().any(|line| line.contains("Rework it, working"))
    };
    assert!(works(cx), "what came of it is yet to be told");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(150));
    assert!(!works(cx));
}

/// Whoever saw a chat end has read it, also where they left it before the look that tells of that.
#[gpui_kit::test]
fn a_chat_that_was_left_as_it_ended_is_read(cx: &mut TestAppContext) {
    let chats = vec![
        running("busy", "Rework it", "14:30", json!({})),
        chat("other", "Another", "13:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "busy", cx);
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |_, cx| cx.notify());
    });
    cx.run_until_parked();
    staged.ends("busy-run", "complete");
    cx.run_until_parked();
    let light = |cx: &mut VisualTestContext| cx.update(|_, cx| light_of(&"busy".into(), cx).state);
    assert_eq!(light(cx), Some(LightState::Works));
    cx.update(|_, cx| go(Place::Chat("other".into()), cx));
    settle(cx);
    assert_eq!(light(cx), None);
}

/// A comparison another computer began comes to stand where its first run showed, and is read there.
#[gpui_kit::test]
fn a_comparison_that_comes_is_read_where_it_stands(cx: &mut TestAppContext) {
    let chats = vec![
        chat("a", "Compare parsers", "14:00", json!({})),
        chat("b", "Compare parsers", "14:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "a", cx);
    cx.update(|_, cx| {
        let watch = crate::sidebar::pending_watch(cx);
        watch.update(cx, |watch, cx| watch.holds_unread(vec!["b".into()], cx));
        let runs = ["a", "b"].map(|id| json!({ "conversationId": id, "branch": id }));
        let compared = json!([{ "id": "k", "createdAt": NOW, "at": NOW, "runs": runs,
            "isolation": "worktree", "location": at_folder(STUDIO) }]);
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.change_settings(|raw| drop(raw.insert("comparisons".into(), compared)), cx);
        });
    });
    settle(cx);
    assert!(has("run-1-header", cx));
    let light = cx.update(|_, cx| light_of(&"a".into(), cx).state);
    assert_eq!(light, None);
}

#[gpui_kit::test]
fn a_reply_that_takes_its_time_to_stop_is_waited_for(cx: &mut TestAppContext) {
    let chats = vec![
        running("busy", "Rework it", "14:30", json!({})),
        chat("open", "Open chat", "13:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    ask_menu("chat:busy", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    // The app gives an agent's process 20 seconds.
    for _ in 0..180 {
        let wait = std::time::Duration::from_millis(100);
        cx.executor().advance_clock(wait);
        cx.run_until_parked();
    }
    staged.ends("busy-run", "cancelled");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    settle(cx);
    assert!(!has("delete-chat", cx), "it says that it did not stop");
    assert_eq!(rows(cx), ["open"]);
}

#[gpui_kit::test]
fn a_comparison_is_deleted_whole(cx: &mut TestAppContext) {
    let (staged, cx) = compared("b", cx);
    staged.answers("remove_comparison_worktrees", |_| {
        Err("It is in use.".into())
    });
    ask_menu("chat:a", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    assert_eq!(rows(cx), ["c"]);
    let next = Some("c".into());
    assert_eq!(
        shown(cx),
        next,
        "the run that was read gave way to the next chat"
    );
    assert!(staged.chat("b").is_none());
    assert_eq!(staged.settings()["comparisons"], json!([]));
    assert_eq!(staged.asked("remove_comparison_worktrees").len(), 1);
    let told = cx.update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    let kept = "The comparison's worktrees were kept: It is in use.";
    assert_eq!(told.unwrap(), kept);
}

#[gpui_kit::test]
fn chats_that_go_along_with_a_workflow_leave_what_nobody_saw(cx: &mut TestAppContext) {
    let mut worker = running("worker", "Build it", "14:30", json!({}));
    let worktree = json!({ "id": "w", "folder": STUDIO, "branch": "agent-studio/x" });
    with(&mut worker, json!({ "worktree": worktree }));
    let started = json!({ "startedBy": { "chatId": "worker" } });
    let chats = vec![
        worker,
        chat("helper", "Look it up", "14:20", started),
        chat("other", "Other", "13:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "worker", cx);
    staged.answers("cancel_run", |_| Err("Its computer is off.".into()));
    staged.answers("manage_repository", |_| Ok(Value::Null));
    cx.update(|_, cx| super::super::delete_chats(&["worker".into()], cx));
    settle(cx);
    assert_eq!(rows(cx), ["other"]);
    assert_eq!(shown(cx), Some("other".into()));
    // Its worktree goes only where it holds nothing.
    let asked = staged.asked("manage_repository");
    let mut requests = asked.iter().map(|asked| &asked["request"]);
    let removed = requests.find(|request| request["op"] == "remove").unwrap();
    assert_eq!(removed["discard"], false);
}

#[gpui_kit::test]
fn a_draft_is_discarded_by_its_button_or_from_its_menu(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let draft = |id: &'static str, title: &'static str, created_at: i64| Scratch {
        id: id.into(),
        title: title.into(),
        location: serde_json::from_value(at_folder(STUDIO)).ok(),
        created_at,
        filled: true,
        ..Scratch::default()
    };
    cx.update(|_, cx| {
        let drafts = vec![draft("a", "Water the plants", 2), draft("b", "Talk", 1)];
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.restore(drafts, cx));
    });
    settle(cx);
    assert_eq!(of_kind("draft:", cx), ["a", "b"]);
    assert_eq!(label("draft:a", cx), "Unsent draft: Water the plants");
    assert_eq!(rows(cx).len(), 3, "a draft is no chat");
    click("draft:b", cx);
    assert_eq!(shown(cx), None);
    assert_eq!(
        of_kind("draft:", cx),
        ["a", "b"],
        "it stays as it is opened"
    );
    assert_eq!(read("draft:b", cx).unwrap()["selected"], true);
    // Its button discards it at once, and its menu asks first.
    point_at("draft:a", cx);
    click("draft:a/archive", cx);
    assert_eq!(of_kind("draft:", cx), ["b"]);
    ask_menu("draft:b", cx);
    click("menu/Discard draft", cx);
    assert!(has("delete-chat", cx));
    click("delete-confirm", cx);
    assert_eq!(of_kind("draft:", cx), [""; 0]);
}
