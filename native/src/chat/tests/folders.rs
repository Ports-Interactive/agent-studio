//! Choose a folder, from the toolbar and from elsewhere.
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

/// Opens Choose a folder from the Folder picker of a new chat.
fn browse(cx: &mut TestAppContext) -> Shown<'_> {
    let shown = open(pictured(), Place::NewChat, cx);
    shown.app.answers("list_folders", folders);
    click("folder", shown.cx);
    click("folder/options/browse", shown.cx);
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
    keys("down", shown.cx);
    assert_eq!(focused(shown.cx).unwrap(), row(r"C:\Projects\archive"));
    keys("down down down", shown.cx);
    assert_eq!(
        focused(shown.cx).unwrap(),
        row(r"C:\Projects\tools"),
        "the last stays"
    );
    keys("home up", shown.cx);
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
    assert!(shown.place("folders/path").is_none());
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
    // A drive that is not there says so, and the rest goes on.
    click(r"folders/place/D:\", shown.cx);
    assert!(shown.place("folders/error").is_some());
    click("folders/use", shown.cx);
    assert!(shown.place("folders").is_some(), "there is nothing to use");
    click("folders/home", shown.cx);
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
        computer: "Desktop".into(),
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
