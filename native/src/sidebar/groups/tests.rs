use super::*;
use serde_json::json;

fn fleet() -> Fleet {
    serde_json::from_value(json!({
        "computers": [
            { "id": "pc", "name": "Desktop" },
            { "id": "lap", "name": "Laptop" },
        ],
        "environments": [
            { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
            { "id": "wsl", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl",
                "distribution": "Ubuntu", "discoveredOn": "win" },
            { "id": "linux", "computerId": "lap", "name": "Linux", "platform": "linux" },
        ],
        "accounts": [],
        "connections": [],
    }))
    .unwrap()
}

fn at(computer: &str, environment: &str, path: &str) -> Location {
    Location {
        computer_id: computer.to_owned().into(),
        environment_id: environment.to_owned().into(),
        path: path.to_owned().into(),
        ..Location::default()
    }
}

fn project() -> Location {
    at("pc", "wsl", "/home/test/project")
}

fn chat(id: &str, location: Location) -> Entry {
    Entry {
        id: id.to_owned().into(),
        location: Some(location),
        ..Entry::default()
    }
}

fn away(entry: Entry) -> Entry {
    Entry {
        archived: true,
        ..entry
    }
}

fn pin(id: &str, at: &str) -> Pin {
    Pin {
        conversation_id: id.to_owned().into(),
        at: at.to_owned().into(),
    }
}

struct Given {
    fleet: Fleet,
    sessions: Vec<AppSession>,
    snoozed: Vec<SharedString>,
    pins: Vec<Pin>,
    order: Order,
    now: Millis,
}

fn given() -> Given {
    Given {
        fleet: fleet(),
        sessions: Vec::new(),
        snoozed: Vec::new(),
        pins: Vec::new(),
        order: Order::default(),
        now: format::parse("2026-09-25T15:00:00Z").unwrap(),
    }
}

impl Given {
    /// Groups them, each chat begun after the one before it, by which their folders stand.
    fn group(&self, chats: &[Entry], drafts: &[Draft]) -> Groups {
        let began = chats.iter().zip(0..);
        let began = began.map(|(chat, at)| (chat.location.clone(), at));
        let order = Order {
            came: came(began, drafts, &FolderIcons::default()),
            ..self.order.clone()
        };
        let by = By {
            fleet: &self.fleet,
            sessions: &self.sessions,
            snoozed: &self.snoozed,
            pins: &self.pins,
            order: &order,
            now: self.now,
        };
        group(chats, drafts, &by)
    }
}

/// Places given by hand, in this order.
fn ranks(ids: &[&str]) -> Ranks {
    let ranks = super::super::order::ranks_between(None, None, ids.len());
    let ids = ids.iter().map(|id| SharedString::from((*id).to_owned()));
    ids.zip(ranks.into_iter().map(SharedString::from)).collect()
}

fn names(sections: &[Section]) -> Vec<(String, Vec<Vec<String>>)> {
    let folders = |section: &Section| {
        let folders = section.folders.iter().map(|folder| {
            let name = [folder.name.to_string()].into_iter();
            name.chain(folder.chats.iter().map(ToString::to_string))
                .collect()
        });
        folders.collect()
    };
    sections
        .iter()
        .map(|section| (section.name.to_string(), folders(section)))
        .collect()
}

fn listing(name: &str, folders: &[&[&str]]) -> (String, Vec<Vec<String>>) {
    let folders = folders
        .iter()
        .map(|folder| folder.iter().map(ToString::to_string).collect());
    (name.to_owned(), folders.collect())
}

#[test]
fn folders_stand_as_they_were_first_used() {
    let folder = |name: &str| at("pc", "wsl", &format!("/home/test/{name}"));
    let icon = json!({ "environmentId": "wsl", "path": "/home/test/late", "icon": "rocket",
        "chosenAt": "1970-01-01T00:00:00.050Z" });
    let icons = FolderIcons::new(&[serde_json::from_value(icon).unwrap()]);
    let stand = |chats: &[(&Location, Millis)], drafts: &[(&Location, Millis)]| {
        let began = chats
            .iter()
            .map(|(at, began)| (Some((*at).clone()), *began));
        let draft = |(at, created): &(&Location, Millis)| Draft {
            location: Some((*at).clone()),
            created: *created,
            ..Draft::default()
        };
        let drafts: Vec<Draft> = drafts.iter().map(draft).collect();
        let order = Order {
            came: came(began, &drafts, &icons),
            ..Order::default()
        };
        let mut ids: Vec<SharedString> = order.came.keys().cloned().collect();
        order.settle(&mut ids, |id| id);
        let name = |id: SharedString| match folder_name(id.rsplit_once("wsl/").unwrap().1) {
            "" => "Standalone".to_owned(),
            name => name.to_owned(),
        };
        ids.into_iter().map(name).collect::<Vec<_>>()
    };
    let [early, late, new, alone] = ["early", "late", "new", ""].map(|name| match name {
        "" => at("pc", "wsl", ""),
        name => folder(name),
    });
    // Whichever chat was used or begun last, and however many there are: the first one tells.
    let used = [
        (&alone, 5),
        (&late, 60),
        (&early, 10),
        (&late, 900),
        (&early, 800),
    ];
    assert_eq!(stand(&used, &[]), ["early", "late", "Standalone"]);
    let again = [&used[..], &[(&early, 1000), (&late, 1001), (&alone, 1002)]].concat();
    assert_eq!(stand(&again, &[]), ["early", "late", "Standalone"]);
    // A new one comes last of the projects, also with no more than a draft, and stays there as
    // that is sent. Drafts elsewhere change nothing.
    let last = ["early", "late", "new", "Standalone"];
    assert_eq!(stand(&[&used[..], &[(&new, 950)]].concat(), &[]), last);
    assert_eq!(stand(&used, &[(&new, 1), (&late, 2), (&alone, 3)]), last);
    // Its icon says when a folder was first used once that chat is deleted.
    let without = [(&late, 900), (&new, 100), (&early, 10)];
    assert_eq!(stand(&without, &[]), ["early", "late", "new"]);
    assert_eq!(stand(&[(&new, 100)], &[(&late, 900)]), ["late", "new"]);
}

#[test]
fn drafts_come_first_in_their_folder_and_folders_of_their_own_last() {
    let chats = [
        chat("chat", project()),
        away(chat("away", project())),
        Entry {
            id: "nowhere".into(),
            ..Entry::default()
        },
    ];
    let draft = |id: &str, location: Option<Location>| Draft {
        id: id.to_owned().into(),
        location,
        ..Draft::default()
    };
    let drafts = [
        draft("same folder", Some(project())),
        draft("no folder", Some(at("pc", "win", ""))),
    ];
    let groups = given().group(&chats, &drafts);
    let sections: Vec<_> = groups
        .active
        .sections
        .iter()
        .map(|section| {
            let folder = &section.folders[0];
            (
                section.name.as_ref(),
                folder.name.as_ref(),
                folder.drafts.len(),
                folder.chats.len(),
            )
        })
        .collect();
    assert_eq!(
        sections,
        [
            ("WSL · Ubuntu", "project", 1, 1),
            ("Unavailable computer", "Standalone", 0, 1),
            ("Desktop", "Standalone", 1, 0),
        ]
    );
    // They are no chats: nothing counts them, and they never join History.
    assert_eq!((groups.active.count, groups.history.count), (2, 1));
    assert!(groups.history.sections[0].folders[0].drafts.is_empty());
    assert_eq!(
        groups.active.sections[0].folders[0].detail,
        "WSL · Ubuntu · /home/test/project"
    );
    assert_eq!(
        groups.active.sections[2].folders[0].detail,
        "Windows · Standalone chats without a project folder"
    );
    assert_eq!(
        groups.holding("same folder").unwrap().1.name,
        "WSL · Ubuntu"
    );
    assert_eq!(groups.holding("away").unwrap().0, "history");
}

#[test]
fn history_goes_by_the_session_each_chat_was_last_used_in() {
    format::set_locale("en-US");
    let used = |id: &str, time: &str, location: Location| Entry {
        used: Some(format::parse(time).unwrap()),
        ..away(chat(id, location))
    };
    let session = |id: &str, environment: &str, at: &str| AppSession {
        id: id.to_owned().into(),
        environment_id: environment.to_owned().into(),
        started_at: at.to_owned().into(),
    };
    let chats = [
        used(
            "laptop",
            "2026-09-25T14:30:00Z",
            at("lap", "linux", "/srv/app"),
        ),
        used("late project", "2026-09-24T19:30:00Z", project()),
        used("late question", "2026-09-24T19:00:00Z", at("pc", "win", "")),
        used("morning", "2026-09-24T13:30:00Z", project()),
        used("legacy", "2026-09-20T14:00:00Z", project()),
        away(chat("timeless", project())),
    ];
    let mut given = given();
    given.sessions = vec![
        session("away", "linux", "2026-09-25T14:00:00Z"),
        session("evening", "win", "2026-09-24T18:00:00Z"),
        session("morning", "win", "2026-09-24T13:00:00Z"),
    ];
    let history = given.group(&chats, &[]).history;
    let label = |time: &str| sessions::label(format::parse(time).unwrap(), given.now);
    let clock = |time: &str| format::time(format::parse(time).unwrap(), Look::FullDateTime);
    assert_eq!(
        names(&history.sections),
        [
            listing(
                &format!("{} · Laptop", label("2026-09-25T14:00:00Z")),
                &[&["app", "laptop"]]
            ),
            listing(
                &format!("{} · Desktop", label("2026-09-24T18:00:00Z")),
                &[
                    &["project", "late project"],
                    &["Standalone", "late question"]
                ]
            ),
            listing(
                &format!("{} · Desktop", label("2026-09-24T13:00:00Z")),
                &[&["project", "morning"]]
            ),
            // Chats last used before the first recorded start are listed by day.
            listing("Sunday", &[&["project", "legacy"]]),
            listing("Earlier", &[&["project", "timeless"]]),
        ]
    );
    // Folders name their computer only in sessions with chats of several.
    let computers: Vec<usize> = history.sections.iter().map(|s| s.computers).collect();
    assert_eq!(computers, [1, 2, 1, 1, 1]);
    assert_eq!(
        history.sections[2].detail,
        format!(
            "App session started {} on Desktop",
            clock("2026-09-24T13:00:00Z")
        )
    );
    assert!(
        history.sections[3]
            .detail
            .ends_with(", before app sessions were recorded")
    );
    // With starts of one computer only, headings name no computer.
    given.sessions.remove(0);
    let alone = given.group(&chats[1..], &[]).history;
    assert_eq!(alone.sections[0].name, label("2026-09-24T18:00:00Z"));
}

#[test]
fn a_chat_leaving_active_gives_way_to_the_one_below_it_in_its_folder() {
    let other = at("pc", "wsl", "/home/test/other");
    let chats = [
        chat("first", project()),
        away(chat("archived", project())),
        chat("second", project()),
        chat("other project", other),
        chat("standalone", at("pc", "win", "")),
    ];
    let groups = given().group(&chats, &[]);
    let next = |id: &str| groups.next_active(id).map(ToString::to_string);
    assert_eq!(next("first").as_deref(), Some("second"));
    assert_eq!(next("second").as_deref(), Some("first"));
    for last in ["other project", "standalone", "archived", "unknown"] {
        assert_eq!(next(last), None, "{last}");
    }
}

#[test]
fn pinned_chats_lead_their_tab() {
    let other = at("pc", "wsl", "/home/test/other");
    let chats = [
        chat("first", project()),
        chat("pinned first", project()),
        chat("second", project()),
        chat("pinned other", other.clone()),
        chat("pinned second", project()),
        away(chat("pinned history", project())),
        away(chat("history", project())),
    ];
    let mut given = given();
    given.pins = vec![
        pin("pinned first", "2026-11-01T09:00:00.000Z"),
        pin("pinned other", "2026-11-01T10:00:00.000Z"),
        pin("pinned second", "2026-11-01T08:00:00.000Z"),
        pin("pinned history", "2026-11-01T11:00:00.000Z"),
        // One whose chat has not arrived here yet lists nothing.
        pin("elsewhere", "2026-11-01T12:00:00.000Z"),
    ];
    let groups = given.group(&chats, &[]);
    let pinned: Vec<_> = groups
        .active
        .pinned
        .iter()
        .map(|chat| (chat.id.to_string(), chat.folder.to_string()))
        .collect();
    assert_eq!(
        pinned,
        [
            ("pinned other".into(), other.key()),
            ("pinned first".into(), project().key()),
            ("pinned second".into(), project().key()),
        ]
    );
    assert_eq!(
        names(&groups.active.sections),
        [listing("WSL · Ubuntu", &[&["project", "first", "second"]])]
    );
    assert_eq!(groups.history.pinned[0].id, "pinned history");
    // The tabs still count every chat they hold.
    assert_eq!((groups.active.count, groups.history.count), (5, 2));
    let next = |id: &str| groups.next_active(id).map(ToString::to_string);
    assert_eq!(next("pinned first").as_deref(), Some("pinned second"));
    assert_eq!(next("pinned second").as_deref(), Some("first"));
    assert_eq!(next("first").as_deref(), Some("second"));
    assert_eq!(next("second").as_deref(), Some("first"));
    assert_eq!(next("pinned other"), None);
    assert_eq!(next("pinned history"), None);
}

#[test]
fn snoozed_chats_lead_history_whatever_else_they_are() {
    let chats = [
        chat("in use", project()),
        away(chat("first", project())),
        away(chat("pinned", project())),
        away(chat("last", at("pc", "win", ""))),
        away(chat("other", project())),
        away(chat("pinned too", project())),
    ];
    let mut given = given();
    given.pins = vec![
        pin("pinned", "2026-11-01T09:00:00.000Z"),
        pin("pinned too", "2026-11-01T10:00:00.000Z"),
    ];
    // One whose chat is in use again, or has not arrived here yet, is none of them.
    let snoozed = ["last", "in use", "pinned", "elsewhere", "first"];
    given.snoozed = snoozed.map(SharedString::from).to_vec();
    let Groups { active, history } = given.group(&chats, &[]);
    assert_eq!(history.snoozed, [vec!["pinned", "first"], vec!["last"]]);
    // Each stands there alone.
    let pinned: Vec<_> = history.pinned.iter().map(|chat| &*chat.id).collect();
    assert_eq!(pinned, ["pinned too"]);
    let of_history = names(&history.sections);
    assert_eq!(of_history.len(), 1);
    assert_eq!(of_history[0].1, [["project", "other"]]);
    assert_eq!((active.count, history.count), (1, 5));
    assert!(active.snoozed.is_empty());
    assert_eq!(
        names(&active.sections),
        [listing("WSL · Ubuntu", &[&["project", "in use"]])]
    );
    // What a search leaves of them stands as they do.
    let history = given.group(&chats[1..3], &[]).history;
    assert_eq!(history.snoozed, [["pinned", "first"]]);
    assert!(history.pinned.is_empty() && history.sections.is_empty());
}

#[test]
fn snoozed_chats_stand_by_project_as_the_folders_do() {
    let folder = |name: &str| at("pc", "wsl", &format!("/home/test/{name}"));
    // Each folder came to be with its first chat, and the chats of none follow whatever they did.
    let chats = [
        away(chat("own", at("pc", "win", ""))),
        away(chat("a1", folder("a"))),
        away(chat("b1", folder("b"))),
        away(chat("a2", folder("a"))),
        away(chat("own too", at("pc", "win", ""))),
        away(chat("b2", folder("b"))),
    ];
    let mut given = given();
    let snoozed = ["own", "b2", "a2", "own too", "b1", "a1"];
    given.snoozed = snoozed.map(SharedString::from).to_vec();
    let history = given.group(&chats, &[]).history;
    // In each the one snoozed last is first.
    let [a, b, own] = [["a2", "a1"], ["b2", "b1"], ["own", "own too"]];
    assert_eq!(history.snoozed, [a, b, own]);
    let begins = ["a2", "a1", "own", "elsewhere"].map(|id| history.begins(id));
    assert_eq!(begins, [Some(0), None, Some(2), None]);
    assert!(history.is_snoozed("a1") && history.leads("a1"));
    // A folder their user placed takes its chats along here as well.
    given.order.folders = ranks(&[&folder("b").key()]);
    let history = given.group(&chats, &[]).history;
    assert_eq!(history.snoozed, [b, a, own]);
}

#[test]
fn what_was_moved_stays_where_it_was_put() {
    let folder = |name: &str| at("pc", "wsl", &format!("/home/test/{name}"));
    let mut chats = vec![
        chat("a", project()),
        chat("b", project()),
        chat("c", project()),
        chat("other chat", folder("other")),
        chat("standalone", at("pc", "win", "")),
        chat("pinned one", project()),
        chat("pinned two", project()),
        away(chat("history a", project())),
        away(chat("history b", project())),
        away(chat("history other", folder("other"))),
    ];
    let drafts = [Draft {
        id: "draft".into(),
        location: Some(folder("drafts")),
        ..Draft::default()
    }];
    let mut given = given();
    given.pins = vec![
        pin("pinned one", "2026-11-01T09:00:00.000Z"),
        pin("pinned two", "2026-11-01T10:00:00.000Z"),
    ];
    let before = given.group(&chats, &drafts);
    assert_eq!(
        names(&before.active.sections),
        [
            listing(
                "WSL · Ubuntu",
                &[
                    &["project", "a", "b", "c"],
                    &["other", "other chat"],
                    &["drafts"]
                ]
            ),
            listing("Desktop", &[&["Standalone", "standalone"]]),
        ]
    );
    given.order = Order {
        chats: ranks(&["c", "a", "b", "history b", "history a"]),
        pinned: ranks(&["pinned one", "pinned two"]),
        folders: ranks(&[&folder("other").key(), &project().key()]),
        ..Order::default()
    };
    let after = given.group(&chats, &drafts);
    let pinned: Vec<_> = after.active.pinned.iter().map(|chat| &*chat.id).collect();
    assert_eq!(pinned, ["pinned one", "pinned two"]);
    // A folder never placed follows those that were.
    assert_eq!(
        names(&after.active.sections),
        [
            listing(
                "WSL · Ubuntu",
                &[
                    &["other", "other chat"],
                    &["project", "c", "a", "b"],
                    &["drafts"]
                ]
            ),
            listing("Desktop", &[&["Standalone", "standalone"]]),
        ]
    );
    assert_eq!(
        names(&after.history.sections)[0].1,
        listing(
            "",
            &[
                &["other", "history other"],
                &["project", "history b", "history a"]
            ]
        )
        .1
    );
    let next = |id: &str| after.next_active(id).map(ToString::to_string);
    assert_eq!(next("c").as_deref(), Some("a"));
    assert_eq!(next("b").as_deref(), Some("a"));
    assert_eq!(next("pinned two").as_deref(), Some("c"));
    // Placed, the draft's folder keeps its place too, and a chat never placed comes first.
    given.order.folders = ranks(&[
        &folder("drafts").key(),
        &folder("other").key(),
        &project().key(),
    ]);
    chats.insert(0, chat("new", project()));
    let placed = given.group(&chats, &drafts);
    assert_eq!(
        names(&placed.active.sections)[0],
        listing(
            "WSL · Ubuntu",
            &[
                &["drafts"],
                &["other", "other chat"],
                &["project", "new", "c", "a", "b"]
            ]
        )
    );
}
