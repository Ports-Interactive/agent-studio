//! The drafts of a window over an app a test plays, whose saved file and relay it holds.
use super::*;
use crate::model::{Model, Place as At, Provider, Start, staged::Staged};
use gpui_kit::TestAppContext;
use std::sync::{Arc, Mutex};

const CHAT: &str = "00000000-0000-4000-8000-000000000001";
const OTHER: &str = "00000000-0000-4000-8000-000000000002";
const SCRATCH: &str = "00000000-0000-4000-8000-000000000003";

type Disk = Arc<Mutex<Value>>;

fn chat(id: &str) -> Value {
    json!({ "id": id, "title": "A chat", "messages": [],
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "" } })
}

/// A window whose drafts are saved in `disk`.
fn stage(disk: &Disk, cx: &mut TestAppContext) -> (Staged, Entity<Drafts>) {
    stage_over(disk, Value::Null, cx)
}

/// As `stage`, over a relay that gives these `answers`.
fn stage_over(disk: &Disk, answers: Value, cx: &mut TestAppContext) -> (Staged, Entity<Drafts>) {
    let workspace = json!({ "version": 3, "conversations": [chat(CHAT), chat(OTHER)],
        "answers": answers });
    let (staged, drafts) = cx.update(|cx| {
        let staged = Model::stage(workspace, 0, cx);
        let (read, written) = (disk.clone(), disk.clone());
        staged.answers("load_drafts", move |_| Ok(read.lock().unwrap().clone()));
        staged.answers("save_drafts", move |asked| {
            *written.lock().unwrap() = asked["drafts"].clone();
            Ok(Value::Null)
        });
        // Another test's app is another's.
        if cx.has_global::<Shown>() {
            cx.remove_global::<Shown>();
        }
        (staged, Drafts::of(cx))
    });
    cx.run_until_parked();
    (staged, drafts)
}

fn write(drafts: &Entity<Drafts>, key: &Key, text: &str, cx: &mut TestAppContext) {
    let content = Content {
        text: text.to_owned().into(),
        ..Content::default()
    };
    drafts.update(cx, |drafts, cx| drafts.keep(key, content, cx));
}

fn text(drafts: &Entity<Drafts>, key: &Key, cx: &mut TestAppContext) -> String {
    drafts.read_with(cx, |drafts, _| drafts.content(key).text.to_string())
}

fn pass(ms: u64, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn saved_texts(disk: &Disk) -> Vec<String> {
    let file = disk.lock().unwrap();
    let drafts = file["drafts"].as_array().into_iter().flatten();
    let mut texts: Vec<String> = drafts
        .map(|draft| draft["text"].as_str().unwrap().to_owned())
        .collect();
    texts.sort();
    texts
}

#[gpui_kit::test]
fn a_draft_is_saved_as_it_is_typed_and_comes_back(cx: &mut TestAppContext) {
    let disk = Disk::default();
    let (staged, drafts) = stage(&disk, cx);
    let (one, two) = (Key::chat(CHAT), Key::chat(OTHER));
    write(&drafts, &one, "Unsent", cx);
    pass(299, cx);
    assert!(staged.asked("save_drafts").is_empty());
    write(&drafts, &one, "Unsent reply", cx);
    write(&drafts, &two, "Another", cx);
    pass(1, cx);
    assert_eq!(saved_texts(&disk), ["Another", "Unsent reply"]);
    assert_eq!(staged.asked("save_drafts").len(), 1);
    // As it was is nothing to save.
    write(&drafts, &one, "Unsent reply", cx);
    pass(1000, cx);
    assert_eq!(staged.asked("save_drafts").len(), 1);
    // What another window saved meanwhile stays.
    let theirs = format!("chat:{SCRATCH}");
    disk.lock().unwrap()["drafts"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "key": theirs, "text": "Elsewhere", "updatedAt": 5 }));
    drafts.update(cx, |drafts, cx| drafts.forget(&two, cx));
    pass(300, cx);
    assert_eq!(saved_texts(&disk), ["Elsewhere", "Unsent reply"]);
    let (_, again) = stage(&disk, cx);
    assert_eq!(text(&again, &one, cx), "Unsent reply");
    assert_eq!(text(&again, &two, cx), "");
}

#[gpui_kit::test]
fn a_new_chat_comes_back_where_it_was(cx: &mut TestAppContext) {
    let disk = Disk::default();
    let (_, drafts) = stage(&disk, cx);
    let model = cx.update(|cx| cx.model().clone());
    let id = model.next.update(cx, |next, cx| {
        next.start(Start::default(), cx);
        next.scratch().unwrap().id.clone()
    });
    let key = Key::scratch(&id);
    write(&drafts, &key, "\nFirst idea\nwith its details", cx);
    let scratch = |cx: &mut TestAppContext| {
        let model = cx.update(|cx| cx.model().clone());
        model
            .next
            .read_with(cx, |next, _| next.scratches().first().cloned())
    };
    let named = scratch(cx).unwrap();
    assert_eq!((&*named.title, named.filled), ("First idea", true));
    pass(300, cx);
    // Another agent chosen for it is saved with it.
    model.next.update(cx, |next, cx| {
        let change = |scratch: &mut Scratch| scratch.settings.provider = Provider::Claude;
        next.change_scratch(&id, change, cx);
    });
    pass(300, cx);
    let provider = disk.lock().unwrap()["drafts"][0]["scratch"]["settings"]["provider"].clone();
    assert_eq!(provider, "claude");
    let (_, again) = stage(&disk, cx);
    let back = scratch(cx).unwrap();
    assert_eq!((&back.id, &*back.title), (&id, "First idea"));
    assert_eq!(back.settings.provider, Provider::Claude);
    let last = again.read_with(cx, |drafts, cx| drafts.last_scratch(cx));
    assert_eq!(last, Some(id.clone()));
    // Discarded, it goes from everywhere.
    again.update(cx, |drafts, cx| drafts.drop_scratch(&id, cx));
    pass(300, cx);
    assert!(scratch(cx).is_none() && saved_texts(&disk).is_empty());
}

#[gpui_kit::test]
fn a_save_that_fails_is_told_once_and_goes_with_the_next(cx: &mut TestAppContext) {
    let disk = Disk::default();
    let (staged, drafts) = stage(&disk, cx);
    let key = Key::chat(CHAT);
    staged.answers("save_drafts", |_| Err("The disk is full.".into()));
    write(&drafts, &key, "Kept in the window", cx);
    pass(300, cx);
    let model = cx.update(|cx| cx.model().clone());
    let notice = |cx: &mut TestAppContext| {
        model
            .nav
            .read_with(cx, |nav, _| nav.notice().map(ToString::to_string))
    };
    let told = "Unsent drafts could not be saved on this device. The disk is full.";
    assert_eq!(notice(cx).as_deref(), Some(told));
    model.nav.update(cx, |nav, cx| nav.dismiss(cx));
    write(&drafts, &Key::chat(OTHER), "Another", cx);
    pass(300, cx);
    assert_eq!(notice(cx), None);
    let written = disk.clone();
    staged.answers("save_drafts", move |asked| {
        *written.lock().unwrap() = asked["drafts"].clone();
        Ok(Value::Null)
    });
    write(&drafts, &key, "Kept in the window, still", cx);
    pass(300, cx);
    assert_eq!(saved_texts(&disk), ["Another", "Kept in the window, still"]);
}

#[gpui_kit::test]
fn a_draft_that_is_saved_says_nothing_of_another_that_is_not(cx: &mut TestAppContext) {
    let disk = Disk::default();
    let (_, drafts) = stage(&disk, cx);
    let (one, two) = (Key::chat(CHAT), Key::chat(OTHER));
    write(&drafts, &one, "With a picture", cx);
    pass(300, cx);
    let unsaved = |cx: &mut TestAppContext| drafts.read_with(cx, |drafts, _| drafts.unsaved());
    assert_eq!(unsaved(cx), None);
    // Its picture could not be kept, while the save that followed went.
    let ends = |kept: Result<(), String>, key: &Key, cx: &mut TestAppContext| {
        let named = vec![(key.clone(), 1)];
        drafts.update(cx, |drafts, cx| drafts.kept(0, kept, named, cx));
    };
    ends(Err("The disk is full.".into()), &one, cx);
    ends(Ok(()), &two, cx);
    let why = "Unsent drafts could not be saved on this device. The disk is full.";
    assert_eq!(unsaved(cx).as_deref(), Some(why));
    // It goes with the next one.
    write(&drafts, &two, "Another", cx);
    pass(300, cx);
    assert_eq!(unsaved(cx), None);
    // What was written later in the same draft failed, which the picture kept since says nothing of.
    let ends = |kept: Result<(), String>, at: Millis, cx: &mut TestAppContext| {
        let named = vec![(one.clone(), at)];
        drafts.update(cx, |drafts, cx| drafts.kept(0, kept, named, cx));
    };
    ends(Err("The disk is full.".into()), 20, cx);
    ends(Ok(()), 10, cx);
    assert_eq!(unsaved(cx).as_deref(), Some(why));
    ends(Ok(()), 20, cx);
    assert_eq!(unsaved(cx), None);
}

#[gpui_kit::test]
fn a_draft_another_device_writes_shows_here(cx: &mut TestAppContext) {
    let disk = Disk::default();
    let store = |revision: u64| {
        json!({ "left": 0, "probe": { "draftImages": 1, "images": 1,
            "drafts": { "id": "store", "revision": revision } } })
    };
    let relay = json!({ "relay_resume": "https://relay.example",
        "relay_sync": { "left": 0, "probe": {} } });
    let (staged, drafts) = stage_over(&disk, relay, cx);
    let model = cx.update(|cx| cx.model().clone());
    let key = Key::chat(CHAT);
    write(&drafts, &key, "Typed here", cx);
    drafts.update(cx, |drafts, _| drafts.show(key.clone(), "scope".into()));
    let told = Rc::new(std::cell::Cell::new(0));
    let count = told.clone();
    let _hears = cx.update(|cx| {
        cx.subscribe(&drafts, move |_, told, _| {
            count.set(count.get() + i32::from(*told == Told::Changed));
        })
    });
    staged.answers("relay_sync", move |_| Ok(store(1)));
    let place = json!({ "computerId": "pc", "createdAt": 7 });
    let theirs = json!([
        { "key": key.as_str(), "text": "Typed on the phone", "updatedAt": 5 },
        { "key": format!("scratch:{SCRATCH}"), "text": "An idea", "updatedAt": 6, "scratch": place },
    ]);
    staged.answers("relay_request", move |asked| {
        let body = match asked["path"].as_str().unwrap() {
            "v1/drafts/read" => json!({ "id": "store", "revision": 1, "drafts": theirs }),
            _ => json!({ "id": "store", "revision": 2, "drafts": asked["body"]["drafts"] }),
        };
        Ok(json!({ "status": 200, "body": body }))
    });
    pass(2500, cx);
    assert_eq!(text(&drafts, &key, cx), "Typed on the phone\n\nTyped here");
    assert_eq!(told.get(), 1);
    let scratches = model
        .next
        .read_with(cx, |next, _| next.scratches().to_vec());
    assert_eq!(scratches.len(), 1);
    assert_eq!(
        (&*scratches[0].title, scratches[0].created_at),
        ("An idea", 7)
    );
    // Both together go back to the others.
    pass(1000, cx);
    let sent = staged.asked("relay_request").pop().unwrap();
    assert_eq!(sent["path"], "v1/drafts/write");
    assert_eq!(sent["body"]["since"], 1);
    let draft = &sent["body"]["drafts"][0];
    assert_eq!(draft["text"], "Typed on the phone\n\nTyped here");
    assert_eq!(draft["base"], 5);
    // What the store is known to hold is saved, for the next start to go on from.
    pass(300, cx);
    let file = disk.lock().unwrap().clone();
    let mine = file["drafts"].as_array().unwrap().iter();
    let mine = mine.clone().find(|draft| draft["key"] == key.as_str());
    let mine = mine.unwrap();
    assert_eq!(mine["shared"], mine["updatedAt"]);
}

#[gpui_kit::test]
fn a_deleted_chat_takes_its_draft_with_it(cx: &mut TestAppContext) {
    let disk = Disk::default();
    let (_, drafts) = stage(&disk, cx);
    let model = cx.update(|cx| cx.model().clone());
    for id in [CHAT, OTHER] {
        write(&drafts, &Key::chat(id), id, cx);
    }
    // The one that is open keeps what is being typed.
    let go = At::Chat(OTHER.into());
    model.nav.update(cx, |nav, cx| nav.go(go, cx));
    model.workspace.update(cx, |workspace, cx| {
        workspace.remove_chats(&[CHAT.into(), OTHER.into()], cx);
    });
    pass(300, cx);
    assert_eq!(saved_texts(&disk), [OTHER]);
}
