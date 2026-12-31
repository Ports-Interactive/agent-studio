//! Images attached to what is written: from files, a drop and the clipboard, sent, and taken off.
use super::{super::images::Source, *};
use crate::composer::images::tests::png;
use agent_studio_core::chat_images::hash;
use gpui_kit::{ClipboardItem, Image, ImageFormat};
use std::path::PathBuf;
use tempfile::TempDir;

/// A folder with image files of their own colours, and one that is none.
fn files() -> (TempDir, Vec<PathBuf>) {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: Vec<u8>| {
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let paths = vec![
        write("one.png", png(4, 4, 40)),
        write("two.png", png(4, 4, 90)),
        write("notes.png", b"no image".to_vec()),
    ];
    (folder, paths)
}

/// An app that keeps the images given it, whichever of them comes first.
fn keeps(app: &Staged) {
    app.answers("store_chat_image", |given| Ok(given.clone()));
    app.answers("read_chat_image", |_| Err("Gone.".into()));
}

fn attach(stand: &mut Stand, paths: &[PathBuf]) {
    let sources = paths.iter().cloned().map(Source::File).collect();
    stand
        .composer
        .update(stand.cx, |composer, cx| composer.attach(sources, cx));
    settle(stand.cx);
}

fn names(stand: &mut Stand) -> Vec<String> {
    stand.composer.read_with(stand.cx, |composer, _| {
        let images = composer.content.images.iter();
        images.map(|image| image.name.to_string()).collect()
    })
}

#[gpui_kit::test]
fn an_attached_image_goes_with_the_message(cx: &mut TestAppContext) {
    let images = [png(4, 4, 40), png(4, 4, 90)];
    let (_folder, paths) = files();
    let mut stand = open_with(workspace(vec![]), Place::NewChat, keeps, cx);
    attach(&mut stand, &paths[..2]);
    assert_eq!(names(&mut stand), ["one.png", "two.png"]);
    assert!(stand.shows("attached"));
    // An image alone is something to send, and a draft its new chat is known by.
    assert_eq!(stand.button(), ("Send", true));
    assert_eq!(stand.scratches(), ["Image conversation"]);
    stand.click("send");
    let sent = &stand.sent()[0]["message"]["images"];
    assert_eq!(sent[0]["name"], "one.png");
    assert_eq!(sent[1]["hash"], hash(&images[1]));
    let chat = chat_of(stand.place());
    let kept = stand.app.chat(&chat).unwrap();
    assert_eq!(kept["title"], "A title");
    assert_eq!(names(&mut stand), Vec::<String>::new());
}

#[gpui_kit::test]
fn one_that_cannot_be_read_says_so_and_the_others_stay(cx: &mut TestAppContext) {
    let (_folder, paths) = files();
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    attach(&mut stand, &paths);
    assert_eq!(names(&mut stand), ["one.png", "two.png"]);
    let said = "notes.png: this file is not a valid image.";
    assert_eq!(stand.notice().as_deref(), Some(said));
    let one = stand.composer.read_with(stand.cx, |composer, _| {
        composer.content.images[0].id.clone()
    });
    stand
        .composer
        .update(stand.cx, |composer, cx| composer.detach(&one, cx));
    settle(stand.cx);
    assert_eq!(names(&mut stand), ["two.png"]);
    assert_eq!(stand.notice(), None);
}

#[gpui_kit::test]
fn an_image_that_could_not_be_kept_holds_its_message_back(cx: &mut TestAppContext) {
    let (_folder, paths) = files();
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand
        .app
        .answers("store_chat_image", |_| Err("The disk is full.".into()));
    attach(&mut stand, &paths[..1]);
    stand.fill("With a picture");
    stand.press("enter");
    let said = stand.notice().unwrap();
    assert_eq!(
        said,
        "The images could not be kept: one.png: The disk is full."
    );
    assert!(stand.sent().is_empty());
    assert_eq!(names(&mut stand), ["one.png"]);
    assert_eq!(stand.text(), "With a picture");
}

#[gpui_kit::test]
fn what_a_message_names_stays_with_its_account_as_its_images_are_kept(cx: &mut TestAppContext) {
    const SPARE: &str = "00000000-0000-4000-8000-000000000124";
    let (_folder, paths) = files();
    let runs = chat(ONE, "Runs", codex(), json!({ "status": "running" }));
    let mut all = workspace(vec![runs]);
    let fleet = &mut all["fleet"];
    let mut add = |list: &str, item: Value| fleet[list].as_array_mut().unwrap().push(item);
    let account = json!({ "id": "spare", "name": "Spare", "provider": "codex", "purpose": "work" });
    add("accounts", account);
    let connection =
        json!({ "id": SPARE, "environmentId": HERE, "accountId": "spare", "profile": "isolated" });
    add("connections", connection);
    let status = json!({ "id": "codex", "installed": true, "auth": "ready" });
    all["accounts"]["statuses"][SPARE] = status;
    let mut stand = open_with(all, Place::Chat(ONE.into()), keeps, cx);
    stand.app.holds("store_chat_image");
    attach(&mut stand, &paths[..1]);
    stand.click("message");
    stand.types("See @src");
    stand.press("tab");
    stand.press("enter");
    assert!(stand.queued().is_empty(), "its image is not kept yet");
    // Its user goes on with the other account meanwhile.
    stand.chooses(|settings| settings.connection_id = Some(SPARE.into()));
    stand.app.lets_go("store_chat_image");
    settle(stand.cx);
    let queued = stand.app.settings()["queuedMessages"][0].clone();
    assert_eq!(queued["mentions"].as_array().unwrap().len(), 1);
    assert_eq!(queued["mentionConnectionId"], CODEX);
    assert_eq!(queued["settings"]["connectionId"], CODEX);
    let chat = stand.app.chat(ONE).unwrap();
    assert_eq!(chat["settings"]["connectionId"], SPARE);
    assert!(chat["chosenAt"].is_string() && queued.get("chosenAt").is_none());
}

#[gpui_kit::test]
fn images_for_another_computer_go_to_the_relay_first(cx: &mut TestAppContext) {
    let (_folder, paths) = files();
    let answers = |app: &Staged| {
        keeps(app);
        app.answers("ask_computer", |_| Ok(Value::Null));
        app.answers("upload_chat_images", |asked| Ok(asked["hashes"].clone()));
    };
    let away = on_laptop(ONE, json!({ "status": "running" }));
    let place = Place::Chat(ONE.into());
    let mut stand = open_with(with_laptop(vec![away]), place, answers, cx);
    attach(&mut stand, &paths[..1]);
    // The relay lacks them all the same: the message stays.
    stand.click("send");
    let said = stand.notice().unwrap();
    assert!(
        said.contains("The relay did not take the images."),
        "{said}"
    );
    assert!(stand.queued().is_empty());
    stand.app.answers("upload_chat_images", |_| Ok(json!([])));
    stand.click("send");
    assert_eq!(names(&mut stand), Vec::<String>::new());
    let queued = &stand.app.settings()["queuedMessages"][0];
    assert_eq!(queued["images"][0]["hash"], hash(&png(4, 4, 40)));
}

#[gpui_kit::test]
fn an_image_read_for_a_chat_that_was_left_is_not_another_s(cx: &mut TestAppContext) {
    let (_folder, paths) = files();
    let chats = vec![
        chat(ONE, "First", codex(), json!({})),
        chat(TWO, "Second", codex(), json!({})),
    ];
    let mut stand = open(workspace(chats), Place::Chat(ONE.into()), cx);
    let sources = vec![Source::File(paths[0].clone())];
    stand
        .composer
        .update(stand.cx, |composer, cx| composer.attach(sources, cx));
    stand.chat(TWO);
    assert_eq!(names(&mut stand), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_copied_image_is_attached_and_copied_text_goes_in_as_it_is(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    let paste = if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    };
    stand.click("message");
    let image = Image::from_bytes(ImageFormat::Png, png(3, 3, 70));
    stand
        .cx
        .write_to_clipboard(ClipboardItem::new_image(&image));
    stand.press(paste);
    assert_eq!(names(&mut stand).len(), 1);
    stand
        .cx
        .write_to_clipboard(ClipboardItem::new_string("Two\nlines".into()));
    stand.press(paste);
    assert_eq!(stand.text(), "Two\nlines");
    assert_eq!(names(&mut stand).len(), 1);
}

#[gpui_kit::test]
fn dropped_files_are_attached_and_the_field_has_the_keyboard(cx: &mut TestAppContext) {
    let (_folder, paths) = files();
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    let dropped = paths[..2].to_vec();
    stand.composer.update_in(stand.cx, |composer, window, cx| {
        assert_eq!(composer.takes_files(cx), "Drop images here");
        composer.drop_files(dropped, window, cx);
        assert_eq!(composer.takes_files(cx), "Reads the images…");
    });
    settle(stand.cx);
    assert_eq!(names(&mut stand), ["one.png", "two.png"]);
    stand.types("Here");
    assert_eq!(stand.text(), "Here");
}

#[gpui_kit::test]
fn files_are_chosen_from_a_dialog(cx: &mut TestAppContext) {
    let (_folder, paths) = files();
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("attach");
    assert!(stand.cx.did_prompt_for_paths());
    let chosen = paths[..1].to_vec();
    stand
        .cx
        .simulate_path_prompt_response(move |_| Some(chosen));
    settle(stand.cx);
    assert_eq!(names(&mut stand), ["one.png"]);
}

/// The pictures of the user's chats can be sent again, and the files of this computer are a press away.
#[gpui_kit::test]
fn pictures_of_other_chats_are_attached_again(cx: &mut TestAppContext) {
    let picture = |name: &str| {
        json!({ "id": name, "name": name, "mediaType": "image/png", "hash": hash(name.as_bytes()),
            "bytes": 4 })
    };
    let mut sent = chat(ONE, "Pictures", codex(), json!({}));
    sent["messages"][0]["images"] = json!([picture("bay.png"), picture("pier.png")]);
    let mut stand = open_with(workspace(vec![sent]), Place::NewChat, keeps, cx);
    stand.click("attach");
    let tiles = crate::testing::places("images/", stand.cx).into_iter();
    let tiles: Vec<String> = tiles.map(|(name, _)| name).collect();
    // Beside the pictures are the files and the button that adds what was chosen.
    let tiles = tiles
        .iter()
        .filter(|name| !["images/files", "images/add", "images/close"].contains(&name.as_str()));
    let tiles: Vec<&String> = tiles.collect();
    assert_eq!(tiles.len(), 2, "{tiles:?}");
    for tile in tiles {
        stand.click(tile);
    }
    stand.click("images/add");
    assert!(!stand.shows("images/add"));
    let mut own = names(&mut stand);
    own.sort();
    assert_eq!(own, ["bay.png", "pier.png"]);
    stand.types("These two");
    assert_eq!(stand.text(), "These two");
}
