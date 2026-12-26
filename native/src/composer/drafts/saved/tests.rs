use super::*;
use crate::model::Provider;

const PC: &str = "22222222-2222-4222-8222-222222222222";
const WIN: &str = "11111111-1111-4111-8111-111111111111";

fn image(name: &str) -> Attached {
    Attached {
        id: new_id(),
        name: name.to_owned().into(),
        media_type: "image/png".into(),
        hash: "a".repeat(64).into(),
        bytes: 8,
    }
}

fn file() -> Mention {
    Mention {
        kind: "file".into(),
        name: "src/app.ts".into(),
        path: r"C:\Projects\studio\src\app.ts".into(),
        token: "@src/app.ts".into(),
    }
}

fn draft(text: &str, updated_at: Millis) -> Draft {
    let content = Content {
        text: text.to_owned().into(),
        ..Content::default()
    };
    Draft {
        content,
        updated_at,
    }
}

fn saved(key: &str, text: &str, updated_at: Millis) -> Saved {
    Saved::of(&Key::read(key).unwrap(), &draft(text, updated_at), None).unwrap()
}

fn place() -> Place {
    Place {
        computer: PC.into(),
        location: Some(Location {
            computer_id: PC.into(),
            environment_id: WIN.into(),
            path: r"C:\Projects\studio".into(),
            ..Location::default()
        }),
        settings: Some(ChatSettings {
            provider: Provider::Claude,
            model: "claude-opus-5-5".into(),
            reasoning: "high".into(),
            instructions: "Answer briefly.".into(),
            connection_id: Some("55555555-5555-4555-8555-555555555555".into()),
            ..ChatSettings::default()
        }),
        created_at: 5,
        ..Place::default()
    }
}

#[test]
fn a_new_chat_is_named_by_its_first_line() {
    let titled = |text: &str, images: Vec<Attached>| {
        let text = text.to_owned().into();
        let content = Content {
            text,
            images,
            ..Content::default()
        };
        (content.is_empty(), content.title().to_string())
    };
    assert_eq!(titled("", vec![]), (true, String::new()));
    assert_eq!(titled(" ", vec![]), (false, String::new()));
    let line = "\n  Plan the release  \nThen ship it";
    assert_eq!(titled(line, vec![]).1, "Plan the release");
    assert_eq!(titled(&"x".repeat(200), vec![]).1.len(), 120);
    assert_eq!(titled(" \n", vec![image("a")]).1, "Image conversation");
    // As JavaScript cuts it, but never within a letter.
    assert_eq!(first("ab😀c", 3), "ab");
    assert_eq!(first("ab😀c", 4), "ab😀");
}

#[test]
fn a_draft_is_saved_with_what_it_still_names() {
    let picture = image("screen.png");
    let gone = Mention {
        token: "@gone.ts".into(),
        name: "gone.ts".into(),
        ..file()
    };
    let mut value = draft("Review @src/app.ts and $old-app", 1000);
    value.content = Content {
        images: vec![picture.clone()],
        mentions: vec![file(), gone],
        stale: vec!["$old-app".into(), "$old-app".into(), "@removed.ts".into()],
        scope: "scope".into(),
        ..value.content
    };
    let key = Key::chat("a");
    let written = Saved::of(&key, &value, None).unwrap().write();
    assert_eq!(
        written,
        json!({
            "key": "chat:a", "text": "Review @src/app.ts and $old-app",
            "images": [picture], "mentions": [file()], "staleMentions": ["$old-app"],
            "mentionScope": "scope", "updatedAt": 1000,
        })
    );
    // Where mentions were chosen says nothing without one.
    let mut plain = draft("Plain", 1000);
    plain.content.scope = "scope".into();
    assert_eq!(
        Saved::of(&key, &plain, Some(place())).unwrap().write(),
        json!({ "key": "chat:a", "text": "Plain", "updatedAt": 1000 }),
        "nor does a chat's draft record a place"
    );
    assert!(Saved::of(&key, &draft("", 1), None).is_none());
    let long = Saved::of(&key, &draft(&"x".repeat(500_000), 1), None);
    assert_eq!(long.unwrap().draft.content.text.len(), 500_000);
    // A new chat's records its computer, folder and settings.
    let id = new_id();
    let new = Saved::of(&Key::scratch(&id), &draft("Idea", 1000), Some(place()));
    assert_eq!(
        new.unwrap().write()["scratch"],
        json!({
            "computerId": PC, "createdAt": 5,
            "location": { "computerId": PC, "environmentId": WIN, "path": r"C:\Projects\studio" },
            "settings": { "provider": "claude", "model": "claude-opus-5-5", "reasoning": "high",
                "instructions": "Answer briefly.",
                "connectionId": "55555555-5555-4555-8555-555555555555" },
        })
    );
}

#[test]
fn what_cannot_be_read_never_takes_the_text_with_it() {
    let [one, two] = ["one.png", "two.png"].map(image);
    let of = |file: Value| File::read(&file, 1000);
    let bad = json!({ "id": one.id, "name": "x", "mediaType": "image/png",
        "hash": "../one", "bytes": 8 });
    let mut later = place().write();
    later["settings"] = json!({ "provider": "future" });
    let read = of(json!({ "version": 1, "drafts": [
        { "key": "chat:a", "text": "Older", "updatedAt": 1 },
        { "key": "chat:a", "text": "Newer", "updatedAt": 5, "images": [bad, two] },
        { "key": "chat:a", "text": "Stale copy", "updatedAt": 3 },
        { "key": "chat:b", "text": "Kept", "mentions": [{ "kind": "file" }], "updatedAt": 2 },
        { "key": "chat:c", "text": "", "updatedAt": 2 },
        { "key": "chat:d", "text": "", "images": [{}], "updatedAt": 2 },
        { "key": "unknown:d", "text": "Wrong key", "updatedAt": 2 },
        "not a draft",
        { "key": "scratch:e", "text": "Kept", "scratch": later, "updatedAt": 2 },
        { "key": "scratch:f", "text": "Kept", "scratch": { "computerId": 5 }, "updatedAt": 2 },
    ] }));
    let mut keys: Vec<_> = read.drafts.keys().map(Key::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["chat:a", "chat:b", "scratch:e", "scratch:f"]);
    let held = |key: &str| read.drafts[&Key::read(key).unwrap()].clone();
    assert_eq!(held("chat:a").draft.content.text, "Newer");
    assert_eq!(held("chat:a").draft.content.images, [two]);
    assert_eq!(held("chat:b"), saved("chat:b", "Kept", 2));
    let placed = Place {
        settings: None,
        ..place()
    };
    assert_eq!(held("scratch:e").place, Some(placed));
    assert_eq!(held("scratch:f").place, None);
    assert_eq!(of(Value::Null), File::default());
    let later = json!({ "version": 2, "drafts": [saved("chat:a", "x", 1).write()] });
    assert!(of(later).drafts.is_empty());
}

#[test]
fn a_saved_draft_reads_back_as_it_was() {
    let mut value = draft("Look at @src/app.ts", 900);
    value.content.images = vec![image("one.png")];
    value.content.mentions = vec![file()];
    value.content.scope = "scope".into();
    let id = new_id();
    let whole = Place {
        branch: Some("main".into()),
        worktree: Some(false),
        last_branch: Some(LastBranch {
            branch: "2.0".into(),
            on: Some("develop".into()),
        }),
        flow: Some(Flow {
            mission: true,
            id: Some(new_id()),
        }),
        ..place()
    };
    let mut one = Saved::of(&Key::scratch(&id), &value, Some(whole)).unwrap();
    one.shared = Some(800);
    one.shared_images = vec![new_id()];
    assert_eq!(Saved::read(&one.write()), Some(one.clone()));
    assert!(one.draft.content.is_same(&value.content));
    let new = one.scratch().unwrap();
    assert_eq!(
        (&*new.id, &*new.title, new.filled),
        (&*id, "Look at @src/app.ts", true)
    );
    assert_eq!(Place::of(&new), one.place.unwrap());
}

/// As 1.x's page saves and reads it (`savedScratchSchema`).
#[test]
fn a_draft_keeps_the_branch_it_began_with() {
    let id = new_id();
    let key = Key::scratch(&id);
    let begun = |on: Option<&str>| Place {
        last_branch: Some(LastBranch {
            branch: "2.0".into(),
            on: on.map(|on| on.to_owned().into()),
        }),
        ..place()
    };
    for (on, last) in [
        (None, json!({ "branch": "2.0" })),
        (Some("develop"), json!({ "branch": "2.0", "on": "develop" })),
    ] {
        let written = Saved::of(&key, &draft("Ship it", 1), Some(begun(on)));
        let written = written.unwrap().write();
        assert_eq!(written["scratch"]["lastBranch"], last);
        // It is no choice of the chat's own.
        assert!(written["scratch"].get("branch").is_none());
        assert_eq!(Saved::read(&written).unwrap().place, Some(begun(on)));
    }
    // One that cannot be read takes nothing else of the draft with it.
    let plain = Saved::of(&key, &draft("Ship it", 1), Some(place())).unwrap();
    for later in [json!("2.0"), json!({ "branch": "" }), json!({ "later": 1 })] {
        let mut written = plain.write();
        written["scratch"]["lastBranch"] = later;
        assert_eq!(Saved::read(&written), Some(plain.clone()));
    }
}

#[test]
fn earlier_releases_drafts_become_new_chats_in_place() {
    let folder = |rest: &str| saved(&format!("folder:{rest}"), "Earlier idea", 7).scratch();
    let new = folder(&format!("{PC}/{WIN}/{WIN}/C:\\Projects\\studio")).unwrap();
    assert_eq!(new.location, place().location);
    assert_eq!((&*new.computer, new.created_at), (PC, 7));
    assert!(is_id(&new.id));
    let wsl = "33333333-3333-4333-8333-333333333333";
    let place = folder(&format!("{PC}/{WIN}/{wsl}//home/test/studio")).unwrap();
    let place = place.location.unwrap();
    assert_eq!(place.execution_environment_id.as_deref(), Some(WIN));
    assert_eq!(
        (&*place.environment_id, &*place.path),
        (wsl, "/home/test/studio")
    );
    let standalone = folder(&format!("{PC}/{WIN}/{WIN}/")).unwrap();
    assert_eq!(standalone.location.unwrap().path, "");
    assert!(folder("not/a/location").is_none());
    let computer = saved(&format!("computer:{PC}"), "Earlier idea", 7).scratch();
    assert_eq!(computer.unwrap().computer, PC);
    assert!(saved("chat:a", "A reply", 9).scratch().is_none());
    assert!(saved("scratch:not-an-id", "Idea", 9).scratch().is_none());
    // Without its saved place it still keeps its text.
    let alone = saved(&format!("scratch:{WIN}"), "Idea", 9)
        .scratch()
        .unwrap();
    assert_eq!((&*alone.title, alone.created_at), ("Idea", 9));
}

fn file_of(drafts: Vec<Saved>, cleared: Vec<Cleared>) -> File {
    File {
        drafts: drafts
            .into_iter()
            .map(|saved| (saved.key.clone(), saved))
            .collect(),
        cleared: cleared
            .into_iter()
            .map(|gone| (gone.key.clone(), gone))
            .collect(),
    }
}

fn changes(changes: Vec<(&str, Millis, Option<Saved>)>) -> BTreeMap<Key, Change> {
    let change = |(key, at, draft): (&str, Millis, Option<Saved>)| {
        let change = Change {
            at,
            draft,
            shared: None,
        };
        (Key::read(key).unwrap(), change)
    };
    changes.into_iter().map(change).collect()
}

#[test]
fn changes_never_replace_what_was_saved_later_elsewhere() {
    let mut file = file_of(
        vec![
            saved("chat:other", "Typed in another window", 50),
            saved("chat:sent", "Sent from here", 10),
            saved("chat:edited-later", "Newer elsewhere", 90),
            saved("chat:cleared-later", "Retyped elsewhere", 91),
        ],
        Vec::new(),
    );
    file.apply(&changes(vec![
        ("chat:new", 60, Some(saved("chat:new", "New here", 60))),
        ("chat:sent", 70, None),
        (
            "chat:edited-later",
            80,
            Some(saved("chat:edited-later", "Older", 80)),
        ),
        ("chat:cleared-later", 80, None),
    ]));
    let written = file.write(100);
    let texts = written["drafts"].as_array().unwrap().iter();
    let texts: Vec<_> = texts.map(|draft| draft["text"].as_str().unwrap()).collect();
    let newest_first = ["Retyped elsewhere", "Newer elsewhere", "New here"];
    assert_eq!(texts[..3], newest_first);
    assert_eq!(texts[3], "Typed in another window");
    assert_eq!(written["version"], 1);
    assert!(
        written.get("cleared").is_none(),
        "nobody else knows chat:sent"
    );
}

#[test]
fn a_cleared_draft_is_remembered_for_a_month() {
    let now = 100 * 86_400_000;
    let [a, b, c, d] = [(); 4].map(|()| format!("chat:{}", new_id()));
    let gone = |key: &str, updated_at, shared| Cleared {
        key: Key::read(key).unwrap(),
        updated_at,
        shared,
    };
    let old = [
        gone(&c, now - CLEARED_KEPT - 1, None),
        gone(&d, now - 9, Some(now - 9)),
    ];
    let mut file = file_of(vec![saved(&a, "Sent from here", 10)], old.to_vec());
    let mut changed = changes(vec![
        (&a, now - 5, None),
        (&b, now - 4, None),
        // Earlier releases' new-chat drafts are no one else's.
        ("folder:desktop/a", now - 3, None),
    ]);
    changed.get_mut(&Key::read(&a).unwrap()).unwrap().shared = Some(10);
    file.apply(&changed);
    let written = file.write(now);
    assert_eq!(
        written,
        json!({ "version": 1, "drafts": [], "cleared": [
            { "key": b, "updatedAt": now - 4 },
            { "key": a, "updatedAt": now - 5, "shared": 10 },
            { "key": d, "updatedAt": now - 9, "shared": now - 9 },
        ] })
    );
    assert_eq!(File::read(&written, now).cleared.len(), 3);
    let later = File::read(&written, now + CLEARED_KEPT - 8);
    assert!(!later.cleared.contains_key(&Key::read(&d).unwrap()));
    // A change older than the clearing does not bring the draft back; a later one does.
    let mut kept = file_of(Vec::new(), vec![gone(&a, now - 5, None)]);
    kept.apply(&changes(vec![(
        &a,
        now - 6,
        Some(saved(&a, "Old", now - 6)),
    )]));
    assert!(kept.drafts.is_empty());
    kept.apply(&changes(vec![(
        &a,
        now - 1,
        Some(saved(&a, "Again", now - 1)),
    )]));
    assert!(kept.cleared.is_empty() && kept.drafts.len() == 1);
}

#[test]
fn what_the_relay_sends_is_read_and_stamped_after() {
    let chat = format!("chat:{}", new_id());
    let new = format!("scratch:{}", new_id());
    let read = Entry::read_all(&json!([
        { "key": chat, "text": "Typed on the phone", "updatedAt": 5, "later": "dropped" },
        { "key": new, "text": "Idea", "scratch": place().write(), "updatedAt": 6 },
        { "key": chat, "updatedAt": 7, "cleared": true, "text": "dropped" },
        { "key": "chat:a", "text": "Not a chat of a workspace", "updatedAt": 8 },
        { "key": chat, "text": "", "updatedAt": 9 },
        { "key": chat, "updatedAt": -1, "cleared": true },
        null,
    ]));
    assert_eq!(read.len(), 3);
    assert_eq!(read[0], Entry::of(saved(&chat, "Typed on the phone", 5)));
    assert_eq!(read[1].said.as_ref().unwrap().place, Some(place()));
    assert_eq!(read[2], Entry::cleared(Key::read(&chat).unwrap(), 7));
    assert!(Entry::read_all(&json!({})).is_empty());
    assert_eq!(known_at(None, None), -1);
    assert_eq!(known_at(Some(5), Some(9)), 9);
    assert_eq!(next_stamp(-1, 100), 100);
    assert_eq!(
        next_stamp(500, 100),
        501,
        "a clock that is behind writes after"
    );
}

#[test]
fn none_of_a_drafts_images_is_told_from_no_word_of_them() {
    let chat = format!("chat:{}", new_id());
    let new = format!("scratch:{}", new_id());
    let images = vec![image("a.png"), image("b.png")];
    let with = |entry: Entry, images| Entry { images, ..entry };
    let alone = with(
        Entry {
            key: Key::read(&new).unwrap(),
            updated_at: 8,
            said: Some(Said {
                place: Some(place()),
                ..Said::default()
            }),
            images: None,
        },
        Some(images.clone()),
    );
    let key = Key::read(&chat).unwrap();
    for entry in [
        with(Entry::of(saved(&chat, "Look", 5)), Some(images.clone())),
        with(Entry::of(saved(&chat, "Look", 6)), Some(Vec::new())),
        with(Entry::cleared(key.clone(), 7), Some(Vec::new())),
        alone.clone(),
        Entry::of(saved(&chat, "Look", 9)),
        Entry::cleared(key, 10),
    ] {
        assert_eq!(Entry::read(&entry.write()), Some(entry));
    }
    // One of images alone is cleared to an app that knows of none.
    let written = alone.write();
    assert_eq!(written["cleared"], true);
    assert!(written.get("text").is_none() && written["scratch"].is_object());
    let mut odd = with(Entry::of(saved(&chat, "Look", 5)), Some(images)).write();
    odd["images"][0]["mediaType"] = "image/later".into();
    let read = Entry::read(&odd).unwrap();
    assert_eq!(read.images.as_ref().map(Vec::len), Some(1));
    assert_eq!(read.text(), "Look");
}

#[test]
fn drafts_compare_by_what_they_say() {
    let [one, two, three] = ["1", "2", "3"].map(image);
    let content = Content {
        text: "Text".into(),
        images: vec![one.clone(), two],
        mentions: vec![file()],
        stale: Vec::new(),
        scope: "scope".into(),
    };
    assert!(content.is_same(&content.clone()));
    let other = |change: fn(&mut Content)| {
        let mut other = content.clone();
        change(&mut other);
        other
    };
    assert!(!content.is_same(&other(|content| content.text = "changed".into())));
    assert!(!content.is_same(&other(|content| content.mentions.clear())));
    assert!(!content.is_same(&other(|content| content.scope = "elsewhere".into())));
    let pictures = Content {
        images: vec![one, three],
        ..content.clone()
    };
    assert!(!content.is_same(&pictures));
    let plain = other(|content| content.mentions.clear());
    let elsewhere = Content {
        scope: "".into(),
        ..plain.clone()
    };
    assert!(plain.is_same(&elsewhere));
}
