//! Chats with long work and large pages, which a relay keeps in pieces: what changes in one goes over, and
//! nothing that the relay has. Whatever happens on both sides, they end as they would if each went whole,
//! which the last test plays through at random. After a change to what a sync sends or reads run many of it:
//! `RANDOM_SYNCS=300 cargo test --manifest-path src-tauri/Cargo.toml -p agent-studio-core random_edits`.
use super::random::Chances;
use super::*;

fn letters(count: usize, from: usize) -> String {
    let all = "abcdefghijklmnopqrstuvwxyz".repeat(count / 26 + 2);
    all[from % 26..][..count].to_owned()
}
/// A call a reply made, with so much said in it.
fn call(n: usize, size: usize, status: &str) -> Value {
    json!({"type": "activity", "text": "Ran a command", "order": n, "tool": {
        "id": format!("call-{n}"), "revision": if status == "running" { 1 } else { 2 }, "category": "tool",
        "name": "Bash", "status": status, "command": letters(size, n), "facts": [], "sources": [],
        "agents": [],
    }})
}
fn page(revision: u64, size: usize) -> Value {
    json!({
        "id": "page", "revision": revision, "title": "A page", "language": "html",
        "source": letters(size, revision as usize),
    })
}
/// A chat whose reply made these calls.
fn long(blocks: Vec<Value>, status: &str) -> Value {
    let mut reply = message(REPLY, "assistant", "", status);
    reply["runId"] = RUN.into();
    reply["blocks"] = blocks.into();
    chat(
        CHAT,
        "A long one",
        vec![message(ASK, "user", "Go", "complete"), reply],
    )
}
fn calls(count: usize, size: usize) -> Vec<Value> {
    (0..count).map(|n| call(n, size, "complete")).collect()
}
fn blocks(chat: &mut Value) -> &mut Vec<Value> {
    chat["messages"][1]["blocks"].as_array_mut().unwrap()
}
/// The bytes of the uploads since this was last asked.
fn uploaded(relay: &Relay) -> usize {
    std::mem::take(&mut relay.held.lock().unwrap().uploaded)
}
/// The relay is another version from now on, with the data as it was: one that knows of pieces, or not.
fn other_version(relay: &Relay, before_pieces: bool) {
    let mut held = relay.held.lock().unwrap();
    for id in held.chats.keys().cloned().collect::<Vec<_>>() {
        let whole = held.whole(&id).unwrap();
        held.chats.get_mut(&id).unwrap().1 = whole;
    }
    held.pieces = pieces::Pieces::default();
    held.before_pieces = before_pieces;
}
/// The files of a chat on this computer go.
fn loses_file(computer: &Computer, id: &str) {
    let root = computer.app.path().app_local_data_dir().unwrap();
    for file in std::fs::read_dir(root.join("chats")).unwrap().flatten() {
        if file.file_name().to_str().unwrap().starts_with(id) {
            std::fs::remove_file(file.path()).unwrap();
        }
    }
}
/// The bytes a folder of this computer's holds.
fn bytes_in(computer: &Computer, folder: &str) -> u64 {
    let root = computer.app.path().app_local_data_dir().unwrap();
    let files = std::fs::read_dir(root.join(folder)).unwrap().flatten();
    files.map(|file| file.metadata().unwrap().len()).sum()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_in_a_long_chat_sends_what_changed_alone() {
    let relay = Relay::start().await;
    if relay.held.lock().unwrap().before_pieces {
        return;
    }
    let mut mine = long(calls(200, 5_000), "running");
    mine["messages"][1]["artifacts"] = json!([page(1, 3_000_000)]);
    let desktop = Computer::new(&relay, std::slice::from_ref(&mine)).await;
    let laptop = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    assert!(uploaded(&relay) > 4_000_000);
    laptop.sync_all().await;
    assert_eq!(laptop.chat(CHAT).unwrap(), mine);
    assert_eq!(relay.chat(CHAT).unwrap(), mine);
    // Another name.
    mine["title"] = "Renamed".into();
    desktop.change(std::slice::from_ref(&mine));
    desktop.sync_all().await;
    assert!(uploaded(&relay) < 50_000);
    // The reply goes on, call by call, and one it began long ago ends.
    for n in 200..260 {
        blocks(&mut mine).push(call(n, 5_000, "running"));
        desktop.change(std::slice::from_ref(&mine));
        desktop.sync().await;
        assert!(uploaded(&relay) < 200_000, "call {n}");
    }
    blocks(&mut mine)[7] = call(7, 5_100, "complete");
    desktop.change(std::slice::from_ref(&mine));
    desktop.sync().await;
    let sent = uploaded(&relay);
    assert!(sent < 200_000, "{sent}");
    // And it ends.
    mine["messages"][1]["status"] = "complete".into();
    blocks(&mut mine).push(json!({"type": "markdown", "text": "Done."}));
    desktop.change(std::slice::from_ref(&mine));
    desktop.sync().await;
    assert!(uploaded(&relay) < 200_000);
    relay.held.lock().unwrap().pieces_asked = 0;
    laptop.sync_all().await;
    assert_eq!(laptop.chat(CHAT).unwrap(), mine);
    assert_eq!(relay.chat(CHAT).unwrap(), mine);
    assert_eq!(relay.held.lock().unwrap().pieces_asked, 1);
    // The checkpoints hold the names alone, and a start finds that nothing is left to do. How far a reply
    // is goes into them later, and any other change at once.
    mine["title"] = "Done".into();
    desktop.change(std::slice::from_ref(&mine));
    desktop.sync().await;
    laptop.sync_all().await;
    uploaded(&relay);
    for computer in [&desktop, &laptop] {
        assert!(bytes_in(computer, "sync-chats") < 50_000);
        let again = started_again(&computer.app, &relay).await;
        relay.held.lock().unwrap().asked.clear();
        let outcome = poll(&again, true).await.unwrap();
        assert!(outcome.changed.is_empty() && outcome.left == 0);
        assert!(relay.held.lock().unwrap().asked.is_empty());
    }
    assert!(uploaded(&relay) == 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_and_its_fork_send_and_load_no_more_than_they_need() {
    let relay = Relay::start().await;
    if relay.held.lock().unwrap().before_pieces {
        return;
    }
    let mut mine = long(calls(100, 5_000), "complete");
    mine["messages"][1]["artifacts"] = json!([page(1, 1_000_000)]);
    let mut fork = mine.clone();
    fork["id"] = "a0000000-0000-4000-8000-000000000002".into();
    fork["title"] = "A fork".into();
    for n in [0, 1] {
        fork["messages"][n]["id"] = format!("b0000000-0000-4000-8000-0000000000{n}2").into();
    }
    let size = mine.to_string().len();
    // What both of them name goes once.
    let desktop = Computer::new(&relay, &[mine.clone(), fork.clone()]).await;
    let laptop = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    let sent = uploaded(&relay);
    assert!(sent < size + 50_000, "{sent} of {size}");
    assert_eq!(relay.chat(fork["id"].as_str().unwrap()).unwrap(), fork);
    // What is more than one poll takes in comes once as well.
    relay.held.lock().unwrap().broken = true;
    assert!(poll(&laptop.app, true).await.is_err());
    relay.held.lock().unwrap().broken = false;
    laptop.takes_uploads_of(300_000).await;
    laptop.sync_all().await;
    assert_eq!(laptop.saved().len(), 2);
    assert_eq!(relay.held.lock().unwrap().pieces_asked, 1);
    // Another page in place of the one there, by the computer that made both, asks for nothing of it.
    relay.held.lock().unwrap().pieces_asked = 0;
    for revision in 2..5 {
        fork["messages"][1]["artifacts"] = json!([page(revision, 2_000)]);
        desktop.change(&[mine.clone(), fork.clone()]);
        desktop.sync_all().await;
        assert!(uploaded(&relay) < 10_000);
    }
    assert_eq!(relay.held.lock().unwrap().pieces_asked, 0);
    assert_eq!(relay.chat(fork["id"].as_str().unwrap()).unwrap(), fork);
    laptop.sync_all().await;
    // One that is deleted here as it is there goes, without a look at what it held.
    relay.held.lock().unwrap().pieces_asked = 0;
    desktop.change(std::slice::from_ref(&fork));
    desktop.sync_all().await;
    assert_eq!(relay.held.lock().unwrap().removed, [CHAT]);
    assert_eq!(relay.held.lock().unwrap().pieces_asked, 0);
    laptop.sync_all().await;
    assert_eq!(laptop.saved(), [fork]);
    assert_eq!(relay.held.lock().unwrap().pieces_asked, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_sync_takes_the_pieces_in_parts() {
    let relay = Relay::start().await;
    let mut chats = numbered(6);
    for (n, chat) in chats.iter_mut().enumerate() {
        chat["messages"] = long(calls(10, 10_000 + n), "complete")["messages"].clone();
        for message in chat["messages"].as_array_mut().unwrap() {
            message["id"] = uuid::Uuid::new_v4().to_string().into();
        }
        relay.publish(chat.clone());
    }
    relay.held.lock().unwrap().pieces_at_once = Some(1);
    let laptop = Computer::new(&relay, &[]).await;
    // Its first poll makes the poller.
    relay.held.lock().unwrap().broken = true;
    assert!(poll(&laptop.app, true).await.is_err());
    relay.held.lock().unwrap().broken = false;
    laptop.takes_uploads_of(250_000).await;
    let left = laptop.sync().await.left;
    let before = relay.held.lock().unwrap().before_pieces;
    assert!(before || left > 0 && left < 6, "{left}");
    laptop.sync_all().await;
    let mut saved = laptop.saved();
    saved.sort_by_key(|chat| chat["id"].as_str().unwrap().to_owned());
    chats.sort_by_key(|chat| chat["id"].as_str().unwrap().to_owned());
    assert_eq!(saved, chats);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checkpoint_from_before_pieces_goes_on_and_gets_small() {
    let relay = Relay::start().await;
    relay.held.lock().unwrap().before_pieces = true;
    let mut mine = long(calls(100, 5_000), "complete");
    let others: Vec<Value> = (2..70)
        .map(|n| {
            let mut chat = mine.clone();
            chat["id"] = format!("a0000000-0000-4000-8000-{n:012}").into();
            blocks(&mut chat).truncate(3);
            chat
        })
        .collect();
    let desktop = Computer::new(&relay, &[&[mine.clone()], &others[..]].concat()).await;
    desktop.sync_all().await;
    assert!(bytes_in(&desktop, "sync-chats") > 1_000_000);
    // The relay gets a new version, which cuts what it has.
    {
        let mut held = relay.held.lock().unwrap();
        held.before_pieces = false;
        for id in held.chats.keys().cloned().collect::<Vec<_>>() {
            let (revision, chat) = held.chats.remove(&id).unwrap();
            let named = pieces::cut(chat, &[], &mut held.pieces);
            held.chats.insert(id, (revision, named));
        }
        held.asked.clear();
        held.sent.clear();
    }
    let again = started_again(&desktop.app, &relay).await;
    uploaded(&relay);
    for _ in 0..4 {
        poll(&again, false).await.unwrap();
    }
    assert!(bytes_in(&desktop, "sync-chats") < 300_000);
    // Nothing of it was read or sent again, and a change goes as small as any.
    {
        let held = relay.held.lock().unwrap();
        assert!(held.asked.is_empty() && held.sent.is_empty() && held.uploaded == 0);
    }
    mine["title"] = "Renamed".into();
    saves(
        &again,
        index_of(&again),
        &[&[mine.clone()], &others[..]].concat(),
    );
    poll(&again, true).await.unwrap();
    assert!(uploaded(&relay) < 20_000);
    assert_eq!(relay.chat(CHAT).unwrap(), mine);
    assert_eq!(relay.held.lock().unwrap().sent, [CHAT]);
    // An older version takes the checkpoint for none: it is of a version it does not know.
    let root = again.path().app_local_data_dir().unwrap();
    let list = std::fs::read_to_string(root.join("sync-state.json")).unwrap();
    assert!(list.starts_with(r#"{"version":5,"#));
}

/// The checkpoint's list with a change made to it.
fn relisted(computer: &Computer, change: impl FnOnce(&mut Value)) {
    let root = computer.app.path().app_local_data_dir().unwrap();
    let path = root.join("sync-state.json");
    let mut list: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    change(&mut list);
    let version = list.as_object_mut().unwrap().remove("version").unwrap();
    let rest = list.to_string();
    std::fs::write(&path, format!(r#"{{"version":{version},{}"#, &rest[1..])).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_reads_neither_copy_of_a_chat_that_did_not_change() {
    let relay = Relay::start().await;
    let mine = long(calls(100, 5_000), "complete");
    let desktop = Computer::new(&relay, std::slice::from_ref(&mine)).await;
    desktop.sync_all().await;
    let root = desktop.app.path().app_local_data_dir().unwrap();
    let marks = |computer: &Computer| {
        let mut agreed = Value::Null;
        relisted(computer, |list| agreed = list["rest"]["agreed"].clone());
        agreed
    };
    let agreed = marks(&desktop);
    assert!(agreed[CHAT].is_array(), "{agreed}");
    let nothing_moves = async |relay: &Relay| {
        relay.held.lock().unwrap().sent.clear();
        let again = started_again(&desktop.app, relay).await;
        poll(&again, false).await.unwrap();
        poll(&again, false).await.unwrap();
        let held = relay.held.lock().unwrap();
        assert!(held.asked.is_empty() && held.sent.is_empty());
    };
    nothing_moves(&relay).await;
    // A checkpoint that says nothing of the files is compared with them, and says it from then on.
    relisted(&desktop, |list| {
        list["rest"].as_object_mut().unwrap().remove("agreed");
    });
    nothing_moves(&relay).await;
    assert_eq!(marks(&desktop), agreed);
    // One that says it needs no copy to tell: the sync would begin anew without it.
    for file in std::fs::read_dir(root.join("sync-chats"))
        .unwrap()
        .flatten()
    {
        std::fs::remove_file(file.path()).unwrap();
    }
    nothing_moves(&relay).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_that_cut_its_copy_otherwise_gets_what_it_lacks() {
    let relay = Relay::start().await;
    if relay.held.lock().unwrap().before_pieces {
        return;
    }
    let mut mine = long(calls(100, 5_000), "complete");
    let desktop = Computer::new(&relay, std::slice::from_ref(&mine)).await;
    desktop.sync_all().await;
    // It lost them, or has the chat as it came from before pieces.
    relay.held.lock().unwrap().pieces = pieces::Pieces::default();
    mine["title"] = "Renamed".into();
    desktop.change(std::slice::from_ref(&mine));
    desktop.sync().await;
    assert_eq!(relay.chat(CHAT).unwrap(), mine);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_with_a_lost_piece_waits_and_others_go_on() {
    let relay = Relay::start().await;
    if relay.held.lock().unwrap().before_pieces {
        return;
    }
    let mut mine = long(calls(100, 5_000), "complete");
    let mut fork = mine.clone();
    fork["id"] = "a0000000-0000-4000-8000-000000000002".into();
    fork["title"] = "A fork".into();
    for n in [0, 1] {
        fork["messages"][n]["id"] = format!("b0000000-0000-4000-8000-0000000000{n}2").into();
    }
    let desktop = Computer::new(&relay, &[mine.clone(), fork.clone()]).await;
    desktop.sync_all().await;
    let laptop = Computer::new(&relay, &[]).await;
    relay.held.lock().unwrap().pieces = pieces::Pieces::default();
    let other = chat("a0000000-0000-4000-8000-000000000009", "Another", vec![]);
    relay.publish(other.clone());
    // It says so for as long as that lasts, whatever else goes on, and neither is taken for deleted here.
    for n in 0..3 {
        let outcome = laptop.sync().await;
        assert_eq!(laptop.saved(), std::slice::from_ref(&other));
        let says =
            "The relay has lost a part of “A fork”, “A long one”, which waits for a computer";
        assert!(outcome.notice.starts_with(says), "{n}: {}", outcome.notice);
        relay.held.lock().unwrap().revision += n % 2;
    }
    assert!(relay.held.lock().unwrap().removed.is_empty());
    // The computer that has all of them changes something in the one, which brings back the other as well.
    mine["title"] = "Renamed".into();
    desktop.change(&[mine.clone(), fork.clone(), other.clone()]);
    desktop.sync_all().await;
    assert_eq!(relay.held.lock().unwrap().sent.last().unwrap(), CHAT);
    laptop.sync_all().await;
    assert_eq!(laptop.chat(CHAT).unwrap(), mine);
    assert_eq!(laptop.chat(fork["id"].as_str().unwrap()).unwrap(), fork);
    assert_eq!(laptop.sync().await.notice, "");
    // Somebody puts them back on the relay, where nothing moves with that.
    let server = Computer::new(&relay, &[]).await;
    let kept = std::mem::take(&mut relay.held.lock().unwrap().pieces);
    assert!(server.sync().await.notice.contains("has lost a part of"));
    assert!(server.sync().await.notice.contains("has lost a part of"));
    relay.held.lock().unwrap().pieces = kept;
    server.sync_all().await;
    assert_eq!(server.chat(CHAT).unwrap(), mine);
    assert_eq!(server.sync().await.notice, "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_whose_file_is_gone_comes_back_from_the_relay() {
    let relay = Relay::start().await;
    let mine = long(calls(100, 5_000), "complete");
    let other = chat("a0000000-0000-4000-8000-000000000009", "Another", vec![]);
    let desktop = Computer::new(&relay, &[mine.clone(), other.clone()]).await;
    desktop.sync_all().await;
    loses_file(&desktop, CHAT);
    // Its window opens, and then the sync goes on, or an app that starts.
    crate::with_workspace(&desktop.app, workspace_file::open).unwrap();
    desktop.sync_all().await;
    desktop.sync_all().await;
    assert!(relay.held.lock().unwrap().removed.is_empty());
    assert_eq!(relay.chat(CHAT).unwrap(), mine);
    assert_eq!(desktop.chat(CHAT).unwrap(), mine);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_whose_file_is_gone_holds_up_no_sync_where_no_window_opens() {
    let relay = Relay::start().await;
    let mut mine = long(calls(100, 5_000), "complete");
    let other = chat("a0000000-0000-4000-8000-000000000009", "Another", vec![]);
    let server = Computer::new(&relay, &[mine.clone(), other.clone()]).await;
    server.sync_all().await;
    loses_file(&server, CHAT);
    // Another device changes that chat and adds one.
    mine["title"] = "Renamed".into();
    let new = chat("a0000000-0000-4000-8000-000000000003", "New", vec![]);
    relay.publish(mine.clone());
    relay.publish(new.clone());
    let all = async |app: &App| {
        while poll(app, true).await.unwrap().left > 0 {}
        for chat in [&mine, &other, &new] {
            let id = chat["id"].as_str().unwrap();
            assert_eq!(server.chat(id).as_ref(), Some(chat));
        }
        assert!(relay.held.lock().unwrap().removed.is_empty());
    };
    // The app that runs finds it with that change, and one that starts also where nobody changed anything.
    all(&server.app).await;
    loses_file(&server, CHAT);
    let again = started_again(&server.app, &relay).await;
    relay.held.lock().unwrap().sent.clear();
    all(&again).await;
    assert!(relay.held.lock().unwrap().sent.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_file_of_a_chat_undoes_nothing() {
    let relay = Relay::start().await;
    let first = long(calls(3, 5_000), "complete");
    let mut later = first.clone();
    let id = |n| format!("b0000000-0000-4000-8000-00000000000{n}");
    let more = [(3, "user"), (4, "assistant")];
    let more = more.map(|(n, role)| message(&id(n), role, "More", "complete"));
    later["messages"].as_array_mut().unwrap().extend(more);
    let laptop = Computer::new(&relay, &[]).await;
    for case in ["it runs on", "it starts", "its window opens"] {
        let desktop = Computer::new(&relay, std::slice::from_ref(&first)).await;
        let folder = desktop
            .app
            .path()
            .app_local_data_dir()
            .unwrap()
            .join("chats");
        let file = || {
            let files = std::fs::read_dir(&folder).unwrap().flatten();
            let number = |file: &std::path::PathBuf| -> u64 {
                let name = file.file_name().unwrap().to_str().unwrap();
                name.split('.').nth(1).unwrap().parse().unwrap()
            };
            files.map(|file| file.path()).max_by_key(number).unwrap()
        };
        desktop.sync_all().await;
        let held = file();
        let text = std::fs::read(&held).unwrap();
        desktop.change(std::slice::from_ref(&later));
        desktop.sync_all().await;
        laptop.sync_all().await;
        // A program had held the first file, so that no save could remove it, and then the last one is lost, with
        // a change that nobody had yet.
        let mut named = later.clone();
        named["title"] = format!("Renamed as {case}").into();
        desktop.change(std::slice::from_ref(&named));
        loses_file(&desktop, CHAT);
        std::fs::write(&held, &text).unwrap();
        let app = match case {
            "it runs on" => desktop.app.clone(),
            _ => started_again(&desktop.app, &relay).await,
        };
        if case == "its window opens" {
            crate::with_workspace(&app, workspace_file::open).unwrap();
        }
        while poll(&app, true).await.unwrap().left > 0 {}
        laptop.sync_all().await;
        for computer in [&desktop, &laptop] {
            assert_eq!(computer.chat(CHAT).as_ref(), Some(&later), "{case}");
        }
        assert_eq!(relay.chat(CHAT).as_ref(), Some(&later));
        // One that it had saved since both agreed is this computer's, as far as it goes.
        let held = file();
        let mut ours = later.clone();
        ours["title"] = format!("Ours as {case}").into();
        saves(&app, index_of(&app), std::slice::from_ref(&ours));
        let newer = std::fs::read(file()).unwrap();
        let name = file();
        ours["archived"] = true.into();
        saves(&app, index_of(&app), std::slice::from_ref(&ours));
        loses_file(&desktop, CHAT);
        assert_ne!(name, held);
        std::fs::write(&name, &newer).unwrap();
        while poll(&app, true).await.unwrap().left > 0 {}
        laptop.sync_all().await;
        ours.as_object_mut().unwrap().remove("archived");
        assert_eq!(laptop.chat(CHAT).as_ref(), Some(&ours));
        relay.publish(first.clone());
        laptop.sync_all().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_that_forgets_of_pieces_gets_whole_chats_again() {
    let relay = Relay::start().await;
    if relay.held.lock().unwrap().before_pieces {
        return;
    }
    let of = |n: usize, status: &str| {
        let mut chat = long(calls(100, 5_000), status);
        chat["id"] = format!("a0000000-0000-4000-8000-{n:012}").into();
        for at in [0, 1] {
            chat["messages"][at]["id"] =
                format!("b0000000-0000-4000-8000-0000000{n}000{at}").into();
        }
        chat
    };
    // One that is renamed here, one that is deleted there, one that is deleted here, one whose reply goes on
    // here in the middle, and one whose reply does so there.
    let mut chats: Vec<Value> = (1..6).map(|n| of(n, "running")).collect();
    let desktop = Computer::new(&relay, &chats).await;
    let laptop = Computer::new(&relay, &[]).await;
    desktop.sync_all().await;
    laptop.sync_all().await;
    // The version before is back on the server, with the data from before.
    other_version(&relay, true);
    relay.forget(chats[1]["id"].as_str().unwrap());
    chats[0]["title"] = "Renamed".into();
    blocks(&mut chats[3])[7] = call(7, 5_100, "complete");
    blocks(&mut chats[4])[9] = call(9, 5_200, "complete");
    relay.publish(chats[4].clone());
    let mut here = [
        chats[0].clone(),
        chats[1].clone(),
        chats[3].clone(),
        of(5, "running"),
    ];
    desktop.change(&here);
    desktop.sync_all().await;
    laptop.sync_all().await;
    here[3] = chats[4].clone();
    let now = [&here[0], &here[2], &here[3]];
    for computer in [&desktop, &laptop] {
        let saved = computer.saved();
        assert_eq!(
            saved.len(),
            3,
            "nothing came back, and nothing is there twice"
        );
        for chat in now {
            assert_eq!(
                computer.chat(chat["id"].as_str().unwrap()).as_ref(),
                Some(chat)
            );
        }
    }
    for chat in now {
        assert_eq!(
            relay.chat(chat["id"].as_str().unwrap()).as_ref(),
            Some(chat)
        );
    }
    // So it is once the newer version is there again.
    other_version(&relay, false);
    relay.held.lock().unwrap().sent.clear();
    for computer in [&desktop, &laptop] {
        computer.sync_all().await;
        assert_eq!(computer.saved().len(), 3);
    }
    here[0]["title"] = "Renamed again".into();
    desktop.change(&[here[0].clone(), here[2].clone(), here[3].clone()]);
    desktop.sync_all().await;
    laptop.sync_all().await;
    assert_eq!(laptop.chat(CHAT).as_ref(), Some(&here[0]));
    assert_eq!(relay.held.lock().unwrap().sent, [CHAT]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_chat_stays_deleted_however_the_relay_names_it() {
    let relay = Relay::start().await;
    if relay.held.lock().unwrap().before_pieces {
        return;
    }
    // One reply that is done, and one that goes on elsewhere as the chat is deleted here.
    let mut mine = long(calls(100, 5_000), "complete");
    let mut reply = message(
        "b0000000-0000-4000-8000-000000000004",
        "assistant",
        "",
        "running",
    );
    reply["runId"] = "c0000000-0000-4000-8000-000000000002".into();
    reply["blocks"] = calls(1, 5_000).into();
    let asked = message(
        "b0000000-0000-4000-8000-000000000003",
        "user",
        "And then?",
        "complete",
    );
    mine["messages"]
        .as_array_mut()
        .unwrap()
        .extend([asked, reply]);
    let desktop = Computer::new(&relay, std::slice::from_ref(&mine)).await;
    desktop.sync_all().await;
    // The relay has it whole by then, as after a version that knew of no pieces.
    other_version(&relay, true);
    relay.held.lock().unwrap().before_pieces = false;
    let goes_on = mine["messages"][3]["blocks"].as_array_mut().unwrap();
    goes_on.push(call(1, 400, "complete"));
    {
        let mut held = relay.held.lock().unwrap();
        held.revision += 1;
        let revision = held.revision;
        held.chats.insert(CHAT.into(), (revision, mine));
    }
    desktop.change(&[]);
    desktop.sync_all().await;
    assert!(relay.chat(CHAT).is_none() && desktop.saved().is_empty());
}

/// A relay of one kind, and two computers that sync through it.
struct Place {
    relay: Relay,
    apps: Vec<App>,
    _computers: Vec<Computer>,
}

impl Place {
    async fn new(before_pieces: bool, chats: &[Value]) -> Self {
        let relay = Relay::start().await;
        relay.held.lock().unwrap().before_pieces = before_pieces;
        let computers = vec![
            Computer::new(&relay, chats).await,
            Computer::new(&relay, &[]).await,
        ];
        let apps = computers.iter().map(|one| one.app.clone()).collect();
        let place = Self {
            relay,
            apps,
            _computers: computers,
        };
        for n in [0, 1] {
            place.sync(n).await;
        }
        place
    }
    async fn sync(&self, computer: usize) {
        for _ in 0..20 {
            let outcome = poll(&self.apps[computer], true).await.unwrap();
            assert_eq!(outcome.notice, "");
            if outcome.left == 0 {
                return;
            }
        }
        panic!("the sync did not finish");
    }
    fn saved(&self, computer: usize) -> Vec<Value> {
        let saved = crate::with_workspace(&self.apps[computer], workspace_file::read_whole);
        let saved = saved.unwrap().unwrap();
        list_of(saved.get("conversations")).to_vec()
    }
    /// Every chat each of them has, whole: conflict copies without their ids, which are new each time.
    fn all(&self) -> [Vec<String>; 3] {
        let there: Vec<Value> = {
            let held = self.relay.held.lock().unwrap();
            held.chats
                .keys()
                .map(|id| held.whole(id).unwrap())
                .collect()
        };
        [self.saved(0), self.saved(1), there].map(|chats| {
            let named = chats.into_iter().map(|mut chat| {
                if chat["title"].as_str().unwrap().ends_with("(conflict copy)") {
                    chat["id"] = Value::Null;
                }
                crate::canonical::Sorted(&chat)
                    .serialize(serde_json::value::Serializer)
                    .unwrap()
                    .to_string()
            });
            let mut named: Vec<String> = named.collect();
            named.sort();
            named
        })
    }
}

/// Something that happens to a chat, and what to call it.
fn changed(chances: &mut Chances, chat: &mut Value, moment: usize) -> &'static str {
    let size = |chances: &mut Chances| [20, 400, 3_000, 30_000, 70_000][chances.below(5)];
    chat["updatedAt"] = format!("2027-01-01T12:{:02}:{:02}.000Z", moment / 60, moment % 60).into();
    let last = chat["messages"].as_array().unwrap().len() - 1;
    let running = chat["messages"][last]["status"] == "running";
    let of = size(chances);
    match chances.below(12) {
        0 => {
            chat["title"] = format!("Title {moment}").into();
            "a new name"
        }
        1 => {
            let archived = chat["archived"] == true;
            chat["archived"] = (!archived).into();
            "moved to History or back"
        }
        2 if last > 1 => {
            // A rewind takes its last turn out.
            let messages = chat["messages"].as_array_mut().unwrap();
            let removed = messages.split_off(last - 1);
            let revision = chat["historyRevision"].as_u64().unwrap_or(0) + 1;
            chat["historyRevision"] = revision.into();
            chat["rewind"] = json!({"removed": removed, "createdAt": "2027-01-01T12:00:00.000Z"});
            "a rewind"
        }
        3 if !running => {
            let id = |n: usize| format!("b0000000-0000-4000-8000-{:012}", moment * 10 + n);
            let mut reply = message(&id(1), "assistant", "", "running");
            reply["runId"] = id(2).into();
            reply["blocks"] = json!([]);
            let messages = chat["messages"].as_array_mut().unwrap();
            messages.extend([message(&id(0), "user", "And then?", "complete"), reply]);
            chat.as_object_mut().unwrap().remove("rewind");
            "another message"
        }
        4 if running => {
            chat["messages"][last]["status"] = "complete".into();
            let said = json!({"type": "markdown", "text": letters(of, moment)});
            chat["messages"][last]["blocks"]
                .as_array_mut()
                .unwrap()
                .push(said);
            "its reply ends"
        }
        5 => {
            let pages = list_of(chat["messages"][last].get("artifacts"));
            let revision = pages
                .first()
                .map_or(1, |page| page["revision"].as_u64().unwrap() + 1);
            chat["messages"][last]["artifacts"] = json!([page(revision, of)]);
            "a page"
        }
        6 => {
            let held = chat["messages"][last].get("fileChanges").cloned();
            let mut changes = held.unwrap_or(json!({"revision": 0, "edits": []}));
            changes["revision"] = (changes["revision"].as_u64().unwrap() + 1).into();
            let edits = changes["edits"].as_array_mut().unwrap();
            let edit = json!({"path": letters(of, moment), "kind": "modified"});
            edits.push(json!({"id": format!("edit-{moment}"), "files": [edit]}));
            chat["messages"][last]["fileChanges"] = changes;
            "an edit"
        }
        7 => {
            let blocks = chat["messages"][last]["blocks"].as_array_mut().unwrap();
            let calls = (0..blocks.len()).filter(|n| blocks[*n]["type"] == "activity");
            let calls: Vec<usize> = calls.collect();
            if calls.is_empty() {
                return "nothing";
            }
            let at = calls[chances.below(calls.len())];
            let revision = blocks[at]["tool"]["revision"].as_u64().unwrap() + 1;
            blocks[at]["tool"]["command"] = letters(of, moment).into();
            blocks[at]["tool"]["revision"] = revision.into();
            "an earlier call tells more"
        }
        _ => {
            let blocks = chat["messages"][last]["blocks"].as_array_mut().unwrap();
            for _ in 0..1 + chances.below(4) {
                let mut one = call(0, size(chances), "complete");
                one["tool"]["id"] = format!("call-{moment}-{}", blocks.len()).into();
                one["order"] = blocks.len().into();
                blocks.push(one);
            }
            "more calls"
        }
    }
}

/// Deletes a chat, and leaves the others as they are.
fn deletes(app: &App, id: &str) {
    crate::with_workspace(app, |root, held| {
        let mut saved = workspace_file::read_whole(root, held)?.unwrap();
        let chats = saved["conversations"].as_array_mut().unwrap();
        chats.retain(|chat| chat["id"] != *id);
        workspace_file::save_whole(root, held, saved)
    })
    .unwrap();
    app.state::<Sync>().mark(id);
}

#[tokio::test(flavor = "multi_thread")]
async fn random_edits_end_as_they_would_with_whole_chats() {
    let named = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let (runs, from) = (
        named("RANDOM_SYNCS").unwrap_or(4),
        named("RANDOM_FROM").unwrap_or(1),
    );
    let (mut copies, mut bytes) = (0, [0; 3]);
    for seed in from..from + runs {
        let mut chances = Chances(seed);
        let mut chats = [
            long(calls(3, 30_000), "running"),
            long(calls(40, 2_500), "complete"),
            long(calls(2, 70_000), "running"),
        ];
        for (at, chat) in chats.iter_mut().enumerate().skip(1) {
            chat["id"] = format!("a0000000-0000-4000-8000-00000000000{}", at + 1).into();
            for n in [0, 1] {
                chat["messages"][n]["id"] =
                    format!("b0000000-0000-4000-8000-0000000000{n}{}", at + 1).into();
            }
        }
        // One whose relay knows of no pieces, one whose does, and one whose relay is now this, now that.
        let mut places = [
            Place::new(true, &chats).await,
            Place::new(false, &chats).await,
            Place::new(false, &chats).await,
        ];
        let mut before_pieces = false;
        let mut story: Vec<String> = Vec::new();
        let alike = |places: &[Place; 3], story: &[String]| {
            let [whole, cut, now_this] = [0, 1, 2].map(|n| places[n].all());
            for (place, others) in [("in pieces", &cut), ("now this, now that", &now_this)] {
                for n in 0..3 {
                    let shapes =
                        |chats: &[String]| chats.iter().map(|c| shape(c)).collect::<Vec<_>>();
                    assert!(
                        whole[n] == others[n],
                        "seed {seed}, {place}, side {n}\n{}\n{:?}\n{:?}",
                        story.join("\n"),
                        shapes(&whole[n]),
                        shapes(&others[n]),
                    );
                }
            }
            cut
        };
        for moment in 0..40 {
            let computer = chances.below(3);
            match chances.below(18) {
                0 => {
                    before_pieces = !before_pieces;
                    other_version(&places[2].relay, before_pieces);
                    story.push("another relay, now and then".into());
                }
                1 => {
                    let id = format!(
                        "a0000000-0000-4000-8000-00000000000{}",
                        chances.below(3) + 1
                    );
                    for place in &places {
                        match place.apps.get(computer) {
                            Some(app) => deletes(app, &id),
                            None => place.relay.forget(&id),
                        }
                    }
                    story.push(format!("{computer}: deletes {id}"));
                }
                // It changes here, on the other computer, or on a device that sends whole chats.
                2..=11 => {
                    let saved = places[0].saved(0);
                    let Some(of) = saved.get(chances.below(saved.len().max(1))) else {
                        continue;
                    };
                    if of["title"].as_str().unwrap().ends_with("(conflict copy)") {
                        continue;
                    }
                    let id = of["id"].as_str().unwrap().to_owned();
                    let mut what = "nothing, since it is not there";
                    let mut made: Option<Value> = None;
                    for place in &places {
                        let chat = if computer < 2 {
                            let mut saved = place.saved(computer).into_iter();
                            saved.find(|chat| chat["id"] == *id)
                        } else {
                            place.relay.chat(&id)
                        };
                        let Some(mut chat) = chat else {
                            continue;
                        };
                        // The same to all of them, which have it alike.
                        let chat = made.get_or_insert_with(|| {
                            what = changed(&mut chances, &mut chat, moment + 1);
                            chat
                        });
                        if computer < 2 {
                            let change = json!({"id": chat["id"], "whole": chat});
                            let app = &place.apps[computer];
                            ask(app, index_of(app), &[change]).unwrap();
                        } else {
                            place.relay.publish(chat.clone());
                        }
                    }
                    story.push(format!("{computer}: {what} in {id}"));
                }
                12..=15 => {
                    for place in &places {
                        place.sync(computer % 2).await;
                    }
                    story.push(format!("{}: SYNC", computer % 2));
                    alike(&places, &story);
                }
                _ => {
                    for place in &mut places {
                        let n = computer % 2;
                        place.apps[n] = started_again(&place.apps[n], &place.relay).await;
                    }
                    story.push(format!("{}: starts again", computer % 2));
                }
            }
        }
        for place in &places {
            for n in [0, 1, 0, 1] {
                place.sync(n).await;
            }
        }
        let cut = alike(&places, &story);
        let one = cut[0] == cut[1] && cut[1] == cut[2];
        assert!(one, "seed {seed}\n{}", story.join("\n"));
        copies += cut[0]
            .iter()
            .filter(|chat| chat.contains("(conflict copy)"))
            .count();
        for (n, place) in places.iter().enumerate() {
            bytes[n] += uploaded(&place.relay);
        }
    }
    eprintln!("{runs} runs with {copies} conflict copies; {bytes:?} bytes whole, in pieces, now this, now that");
    assert!(bytes[1] * 2 < bytes[0], "{bytes:?}");
}

/// What a chat is, in a few words.
fn shape(chat: &str) -> String {
    let chat: Value = serde_json::from_str(chat).unwrap();
    let messages = list_of(chat.get("messages")).iter().map(|message| {
        let blocks = list_of(message.get("blocks"));
        let size = |block: &Value| block.to_string().len();
        let sizes: Vec<usize> = blocks.iter().map(size).collect();
        format!("{}{sizes:?}", message["status"])
    });
    format!(
        "{} {}",
        chat["title"],
        messages.collect::<Vec<_>>().join(" ")
    )
}
