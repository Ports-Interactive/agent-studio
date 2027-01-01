//! The projects over the box of a new chat, and Choose a folder, from them and from elsewhere.
use super::*;
use crate::chat::{FolderAsk, ask_for_folder};
use gpui_kit::Task;

/// Folders as a computer has them: each lists those within it.
fn folders(asked: &Value) -> Result<Value, String> {
    let path = match asked["path"].as_str() {
        None | Some("") => r"C:\Users\dev",
        Some(path) => path,
    };
    let (parent, names): (_, &[&str]) = match path {
        r"C:\" => (None, &["Projects", "Users"]),
        r"C:\Projects" => (Some(r"C:\"), &["archive", "atlas", "tools"]),
        r"C:\Projects\atlas" | r"C:\Projects\tools" | r"C:\Projects\archive" => {
            (Some(r"C:\Projects"), &[])
        }
        r"C:\Users\dev" => (Some(r"C:\Users"), &["Desktop"]),
        _ => return Err("Drive not ready".into()),
    };
    let entry = |name: &&str| {
        let path = format!(r"{}\{name}", path.trim_end_matches('\\'));
        json!({ "name": name, "path": path, "hidden": false, "repository": *name == "atlas" })
    };
    let entries: Vec<Value> = names.iter().map(entry).collect();
    Ok(json!({
        "path": path, "parent": parent, "entries": entries, "truncated": false,
        "places": [{ "kind": "home", "name": "Home", "path": r"C:\Users\dev" },
            { "kind": "drive", "name": r"D:\", "path": r"D:\" }],
    }))
}

/// Opens Choose a folder from the projects of a new chat.
fn browse(cx: &mut TestAppContext) -> Shown<'_> {
    let shown = open(pictured(), Place::NewChat, cx);
    shown.app.answers("list_folders", folders);
    click("place/browse", shown.cx);
    assert!(place("folders", shown.cx).is_some(), "the dialog");
    shown
}

#[gpui_kit::test]
fn the_folder_dialog_closes_as_the_window_goes_to_a_chat(cx: &mut TestAppContext) {
    let mut shown = browse(cx);
    shown.go(Place::Chat(id(201).into()));
    assert!(shown.place("folders").is_none());
}

fn row(path: &str) -> String {
    format!("folders/folder/{path}")
}

/// A folder is looked at on its computer before a new chat works in it.
#[gpui_kit::test]
fn a_new_chat_works_in_the_project_that_is_pressed(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    assert_eq!(shown.next().1, r"C:\Projects\atlas");
    shown.app.answers("list_folders", |asked| {
        Ok(json!({ "path": asked["path"], "entries": [] }))
    });
    click(r"place/C:\Projects\garden-planner", shown.cx);
    assert_eq!(shown.next().1, r"C:\Projects\garden-planner");
    // One that is gone says so and changes nothing.
    shown
        .app
        .answers("list_folders", |_| Err("The folder does not exist.".into()));
    click(r"place/C:\Projects\atlas", shown.cx);
    assert_eq!(shown.next().1, r"C:\Projects\garden-planner");
    let told = shown.cx.update(|_, cx| {
        let over = crate::kit::over(cx);
        over.read(cx).toast().map(|toast| toast.text.clone())
    });
    assert_eq!(told.as_deref(), Some("The folder does not exist."));
    click("place/none", shown.cx);
    assert_eq!(shown.next().1, "");
}

/// Alt with a digit is a key of the page: while another is there it chooses nothing.
#[gpui_kit::test]
fn a_new_chat_behind_settings_keeps_its_project(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    shown.app.answers("list_folders", |asked| {
        Ok(json!({ "path": asked["path"], "entries": [] }))
    });
    let before = shown.next().1;
    let press = |shown: &mut Shown| {
        let event = gpui_kit::KeyDownEvent {
            keystroke: gpui_kit::Keystroke::parse("alt-2").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        let did = shown
            .cx
            .update(|_, cx| crate::frame::keys::pressed(&event, cx));
        settle(shown.cx);
        did
    };
    shown.cx.update(|_, cx| crate::frame::customize("row", cx));
    assert!(!press(&mut shown));
    assert_eq!(shown.next().1, before);
    shown.cx.update(|_, cx| crate::frame::customize("", cx));
    assert!(press(&mut shown));
    assert_ne!(shown.next().1, before);
}

/// Alt with a digit chooses the project at that place, and one after the last no folder, while the
/// projects stay where they are.
#[gpui_kit::test]
fn projects_are_chosen_by_their_places(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    shown.app.answers("list_folders", |asked| {
        Ok(json!({ "path": asked["path"], "entries": [] }))
    });
    let lies = |shown: &mut Shown| shown.place(r"place/C:\Projects\garden-planner");
    let (second, count) = (lies(&mut shown), places("place/", shown.cx).len());
    let choose = |at: usize, shown: &mut Shown| {
        let chosen = shown.cx.update(|_, cx| crate::chat::choose_place(at, cx));
        settle(shown.cx);
        chosen
    };
    assert!(choose(1, &mut shown));
    assert_eq!(shown.next().1, r"C:\Projects\garden-planner");
    assert_eq!(lies(&mut shown), second, "it stays where it was");
    assert!(choose(0, &mut shown));
    assert_eq!(shown.next().1, r"C:\Projects\atlas");
    // After the folders come No folder, and Browse, which has no place of its own.
    assert!(choose(count - 2, &mut shown));
    assert_eq!(shown.next().1, "");
    assert!(!choose(count - 1, &mut shown));
}

/// A way that is longer than its dialog is wide.
#[gpui_kit::test]
fn a_long_way_to_a_folder_is_told_whole(cx: &mut TestAppContext) {
    let mut shown = browse(cx);
    shown.app.answers("list_folders", |asked| {
        Ok(json!({ "path": asked["path"], "entries": [] }))
    });
    let mut path = String::from("C:");
    let mut ways = Vec::new();
    for name in ["a-folder-with-a-name", "one-with-another"].repeat(4) {
        path = format!(r"{path}\{name}");
        ways.push(format!("folders/crumb/{path}"));
    }
    keys("ctrl-l", shown.cx);
    shown.cx.simulate_input(&path);
    settle(shown.cx);
    click("folders/jump", shown.cx);
    let at: Vec<_> = ways
        .iter()
        .map(|way| shown.place(way).unwrap_or_else(|| panic!("no {way}")))
        .collect();
    for two in at.windows(2) {
        assert!(two[0].right() < two[1].left(), "{two:?}");
    }
    // Its end is in sight, before the places, and the way up stays.
    let (first, last) = (at[0], at[at.len() - 1]);
    let places = shown.place("folders/places").unwrap();
    let up = shown.place("folders/parent").unwrap();
    assert!(last.right() <= places.left(), "{last:?} {places:?}");
    assert!(last.left() > up.right(), "{last:?} {up:?}");
    assert!(first.left() < up.left(), "it is longer than there is room");
}

/// As one opens a folder in the system's own windows: one within it stands under the pointer by the second press.
#[gpui_kit::test]
fn a_folder_pressed_twice_is_opened_once(cx: &mut TestAppContext) {
    let mut shown = browse(cx);
    keys("alt-up alt-up", shown.cx);
    let position = shown.place(&row(r"C:\Projects")).unwrap().center();
    let (button, modifiers) = (gpui_kit::MouseButton::Left, gpui_kit::Modifiers::default());
    for click_count in [1, 2] {
        shown.cx.simulate_event(gpui_kit::MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        });
        shown.cx.simulate_event(gpui_kit::MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        });
        settle(shown.cx);
        let inside = shown.place(&row(r"C:\Projects\archive"));
        assert!(inside.is_some_and(|inside| inside.contains(&position)));
    }
    let last = shown.app.asked("list_folders").pop().unwrap();
    assert_eq!(last["path"], r"C:\Projects");
}

#[gpui_kit::test]
fn the_folder_dialog_goes_by_the_keyboard(cx: &mut TestAppContext) {
    let mut shown = browse(cx);
    let asked = |shown: &Shown| shown.app.asked("list_folders").last().unwrap()["path"].clone();
    assert_eq!(
        asked(&shown),
        r"C:\Projects\atlas",
        "it opens at the folder chosen"
    );
    // Alt and Up go to the folder above, from anywhere.
    keys("alt-up", shown.cx);
    assert!(shown.place(&row(r"C:\Projects\archive")).is_some());
    keys("down down enter", shown.cx);
    assert_eq!(asked(&shown), r"C:\Projects\atlas");
    keys("alt-up down down down down enter", shown.cx);
    assert_eq!(asked(&shown), r"C:\Projects\tools", "the last stays");
    keys("alt-up down end home up", shown.cx);
    assert!(
        shown.cx.update(|window, _| typing(window)),
        "back in the filter"
    );
    // What is typed narrows the list, and Enter opens the first of it.
    shown.cx.simulate_input("too");
    settle(shown.cx);
    assert!(shown.place(&row(r"C:\Projects\archive")).is_none());
    keys("enter", shown.cx);
    assert_eq!(asked(&shown), r"C:\Projects\tools");
    // Backspace in the list goes up, and Escape first empties the filter.
    keys("alt-up down backspace", shown.cx);
    assert_eq!(asked(&shown), r"C:\");
    shown.cx.simulate_input("us");
    settle(shown.cx);
    keys("escape", shown.cx);
    assert!(shown.place(&row(r"C:\Projects")).is_some());
    // The path itself can be typed over.
    keys("ctrl-l", shown.cx);
    shown.cx.simulate_input(r"C:\Projects\tools");
    settle(shown.cx);
    keys("enter", shown.cx);
    assert_eq!(asked(&shown), r"C:\Projects\tools");
    click("folders/use", shown.cx);
    assert!(shown.place("folders").is_none());
    assert_eq!(shown.next().1, r"C:\Projects\tools");
}

#[gpui_kit::test]
fn the_folder_dialog_opens_a_pasted_path_and_says_what_fails(cx: &mut TestAppContext) {
    let mut shown = browse(cx);
    shown.cx.simulate_input(r"~\Desktop");
    settle(shown.cx);
    assert!(
        shown.place("folders/jump").is_some(),
        "the home folder is known"
    );
    choose_all(shown.cx);
    shown.cx.simulate_input(r"C:\Projects");
    settle(shown.cx);
    click("folders/jump", shown.cx);
    assert!(shown.place(&row(r"C:\Projects\atlas")).is_some());
    // The way back leads to any folder on it.
    click(r"folders/crumb/C:\", shown.cx);
    assert!(shown.place(&row(r"C:\Users")).is_some());
    // A drive that is not there says so, and the rest goes on.
    click("folders/places", shown.cx);
    click(r"menu/D:\", shown.cx);
    assert!(shown.place("folders/error").is_some());
    click("folders/use", shown.cx);
    assert!(shown.place("folders").is_some(), "there is nothing to use");
    click("folders/places", shown.cx);
    click("menu/Home", shown.cx);
    assert!(shown.place("folders/error").is_none());
    assert!(shown.place(&row(r"C:\Users\dev\Desktop")).is_some());
    keys("escape", shown.cx);
    assert!(shown.place("folders").is_none());
    assert_eq!(shown.next().1, r"C:\Projects\atlas", "nothing was chosen");
}

/// What Settings asks for goes to it, and the dialog stays while that fails.
#[gpui_kit::test]
fn a_folder_asked_for_elsewhere_shows_why_it_could_not_be_taken(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    shown.app.answers("list_folders", folders);
    let environments = shown.model().workspace.read_with(shown.cx, |workspace, _| {
        workspace.settings().fleet.environments.clone()
    });
    let taken = Rc::new(RefCell::new(Vec::new()));
    let took = taken.clone();
    let ask = FolderAsk {
        environments,
        from: None,
        choose: Rc::new(move |location, _| {
            took.borrow_mut().push(location.path.to_string());
            Task::ready(match took.borrow().len() {
                1 => Err("The folder is on a drive with no room.".into()),
                _ => Ok(()),
            })
        }),
    };
    shown
        .cx
        .update(|window, cx| ask_for_folder(ask, window, cx));
    settle(shown.cx);
    click("folders/use", shown.cx);
    assert!(shown.place("folders/error").is_some());
    click("folders/use", shown.cx);
    assert!(shown.place("folders").is_none());
    assert_eq!(*taken.borrow(), [r"C:\Users\dev", r"C:\Users\dev"]);
}

/// Opens Choose a folder, which goes up to the projects, and closes it: they show at once the next time.
fn browsed(cx: &mut TestAppContext) -> Shown<'_> {
    let shown = browse(cx);
    keys("alt-up", shown.cx);
    click(&row(r"C:\Projects\atlas"), shown.cx);
    keys("alt-up escape", shown.cx);
    shown
}

/// `C:\Projects` as it is by now.
fn projects(names: &[&str]) -> Value {
    let entry = |name: &&str| json!({ "name": name, "path": format!(r"C:\Projects\{name}") });
    let entries: Vec<Value> = names.iter().map(entry).collect();
    json!({ "path": r"C:\Projects", "parent": r"C:\", "entries": entries, "places": [] })
}

/// Folders that come while somebody goes through the list do not take the place of the one they are at.
#[gpui_kit::test]
fn the_keyboard_stays_at_its_folder_as_the_list_is_read_anew(cx: &mut TestAppContext) {
    let mut shown = browsed(cx);
    click("place/browse", shown.cx);
    shown.app.holds("list_folders");
    keys("alt-up", shown.cx);
    let atlas = row(r"C:\Projects\atlas");
    let stood = shown.place(&atlas).expect("as it was listed last");
    keys("down down", shown.cx);
    let now = projects(&["a-new-project", "archive", "atlas", "tools"]);
    shown.app.release("list_folders", Ok(now));
    settle(shown.cx);
    assert!(shown.place(&row(r"C:\Projects\a-new-project")).is_some());
    assert_eq!(shown.place(&atlas), Some(stood), "nothing moves under it");
    keys("enter", shown.cx);
    let last = shown.app.asked("list_folders").pop().unwrap();
    assert_eq!(last["path"], r"C:\Projects\atlas");
}

/// What the folder one went on from comes to is nothing to the one that shows.
#[gpui_kit::test]
fn a_folder_left_says_nothing_of_the_one_that_shows(cx: &mut TestAppContext) {
    let mut shown = browsed(cx);
    click("place/browse", shown.cx);
    shown.app.holds("list_folders");
    keys("alt-up", shown.cx);
    click(&row(r"C:\Projects\tools"), shown.cx);
    shown
        .app
        .release("list_folders", Err("Delayed error".into()));
    settle(shown.cx);
    assert!(shown.place("folders/error").is_none());
    let vim = json!({ "name": "vim", "path": r"C:\Projects\tools\vim" });
    let tools = json!({ "path": r"C:\Projects\tools", "parent": r"C:\Projects",
        "entries": [vim], "places": [] });
    shown.app.release("list_folders", Ok(tools));
    settle(shown.cx);
    assert!(shown.place("folders/error").is_none());
    assert!(shown.place(&row(r"C:\Projects\tools\vim")).is_some());
}

/// One can write in it from the moment it opens.
#[gpui_kit::test]
fn what_is_typed_before_the_folders_are_there_finds_among_them(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    shown.app.holds("list_folders");
    click("place/browse", shown.cx);
    shown.cx.simulate_input("sprout");
    settle(shown.cx);
    shown
        .app
        .release("list_folders", Ok(projects(&["other", "sprout"])));
    settle(shown.cx);
    assert!(shown.place(&row(r"C:\Projects\sprout")).is_some());
    assert!(shown.place(&row(r"C:\Projects\other")).is_none());
    // It was written of this folder: in the next one nothing is.
    keys("enter", shown.cx);
    let sprout = json!({ "path": r"C:\Projects\sprout", "parent": r"C:\Projects",
        "entries": [{ "name": "src", "path": r"C:\Projects\sprout\src" }], "places": [] });
    shown.app.release("list_folders", Ok(sprout));
    settle(shown.cx);
    assert!(shown.place(&row(r"C:\Projects\sprout\src")).is_some());
}

/// The path that the folders were asked for last.
fn asks(shown: &Shown) -> Value {
    shown.app.asked("list_folders").pop().unwrap()["path"].clone()
}

/// One that is listed from before and is gone by now.
#[gpui_kit::test]
fn a_folder_that_is_gone_is_not_used(cx: &mut TestAppContext) {
    let mut shown = browsed(cx);
    let before = shown.next().1;
    click("place/browse", shown.cx);
    shown.app.holds("list_folders");
    keys("alt-up", shown.cx);
    assert!(shown.place(&row(r"C:\Projects\tools")).is_some());
    shown
        .app
        .release("list_folders", Err("No such folder".into()));
    settle(shown.cx);
    assert!(shown.place("folders/error").is_some());
    click("folders/use", shown.cx);
    assert!(shown.place("folders").is_some(), "it is not there");
    assert_eq!(shown.next().1, before);
}

/// It shows at once as it was listed last. Used before its computer answers, it is taken once that says it is there.
fn is_used_once_it_is_there(answer: Result<Value, String>, cx: &mut TestAppContext) {
    let (mut shown, is_there) = (browsed(cx), answer.is_ok());
    click("place/browse", shown.cx);
    shown.app.holds("list_folders");
    keys("alt-up", shown.cx);
    click("folders/use", shown.cx);
    assert!(shown.place("folders").is_some(), "it is asked for still");
    assert_eq!(shown.next().1, r"C:\Projects\atlas");
    shown.app.release("list_folders", answer);
    settle(shown.cx);
    assert_eq!(shown.place("folders").is_none(), is_there);
    let (there, was) = (r"C:\Projects", r"C:\Projects\atlas");
    assert_eq!(shown.next().1, if is_there { there } else { was });
}

#[gpui_kit::test]
fn a_folder_used_before_it_was_read_anew_is_taken_once_it_is_there(cx: &mut TestAppContext) {
    is_used_once_it_is_there(Ok(projects(&["atlas"])), cx);
}

#[gpui_kit::test]
fn a_folder_used_before_it_was_read_anew_is_not_taken_once_it_is_gone(cx: &mut TestAppContext) {
    is_used_once_it_is_there(Err("No such folder".into()), cx);
}

/// Folders that go while somebody goes through the list take nothing from the one they are at either.
#[gpui_kit::test]
fn the_keyboard_stays_at_its_folder_as_others_go(cx: &mut TestAppContext) {
    let mut shown = browsed(cx);
    click("place/browse", shown.cx);
    shown.app.holds("list_folders");
    keys("alt-up down down", shown.cx);
    shown
        .app
        .release("list_folders", Ok(projects(&["atlas", "tools"])));
    settle(shown.cx);
    assert!(shown.place(&row(r"C:\Projects\archive")).is_none());
    keys("enter", shown.cx);
    assert_eq!(asks(&shown), r"C:\Projects\atlas");
}

/// What is typed right after a folder was opened is of that one, and so is Enter: it waits for it. Answers what is asked
/// for once the folder turns out to hold `name`, and its user wrote `on` meanwhile.
fn enters_before_it_is_there(name: &str, on: &str, cx: &mut TestAppContext) -> Value {
    let shown = browsed(cx);
    click("place/browse", shown.cx);
    keys("alt-up", shown.cx);
    shown.app.holds("list_folders");
    click(&row(r"C:\Projects\tools"), shown.cx);
    shown.cx.simulate_input("atlas");
    settle(shown.cx);
    keys("enter", shown.cx);
    let none = "none of the folder before";
    assert_eq!(asks(&shown), r"C:\Projects\tools", "{none}");
    shown.cx.simulate_input(on);
    settle(shown.cx);
    let entry = json!({ "name": name, "path": format!(r"C:\Projects\tools\{name}") });
    let tools = json!({ "path": r"C:\Projects\tools", "parent": r"C:\Projects",
        "entries": [entry], "places": [] });
    shown.app.release("list_folders", Ok(tools));
    settle(shown.cx);
    asks(&shown)
}

#[gpui_kit::test]
fn enter_waits_for_the_folder_that_was_opened(cx: &mut TestAppContext) {
    let asked = enters_before_it_is_there("atlas-maps", "", cx);
    assert_eq!(asked, r"C:\Projects\tools\atlas-maps");
}

#[gpui_kit::test]
fn enter_goes_nowhere_where_the_folder_has_none_by_that_name(cx: &mut TestAppContext) {
    let asked = enters_before_it_is_there("vim", "", cx);
    assert_eq!(asked, r"C:\Projects\tools");
}

#[gpui_kit::test]
fn enter_waits_no_more_once_its_user_writes_on(cx: &mut TestAppContext) {
    let asked = enters_before_it_is_there("atlas-maps", "-m", cx);
    assert_eq!(asked, r"C:\Projects\tools");
}
