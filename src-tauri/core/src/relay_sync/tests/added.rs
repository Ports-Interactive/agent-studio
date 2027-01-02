//! What a running reply adds beside its chat (chat_additions.rs) goes to the relay and to other computers as
//! what is saved in the chat does, and comes back from there where this computer lost it.
use super::*;
use crate::{protocol::RunEvent, reply_record::Records};

/// A computer in sync with a relay, in whose chat a reply runs.
async fn replying() -> (Relay, Computer) {
    let relay = Relay::start().await;
    let messages = vec![
        message(ASK, "user", "Do it", "complete"),
        message(REPLY, "assistant", "", "running"),
    ];
    let desktop = Computer::new(&relay, &[chat(CHAT, "Plan", messages)]).await;
    desktop.sync_all().await;
    (relay, desktop)
}
/// The reply says this now and thinks so much, and the app saves it.
async fn says(app: &App, text: &str, thoughts: usize) {
    let run = reply_of(app)["runId"].as_str().unwrap().to_owned();
    let records = app.state::<Records>();
    let record = match records.holds(CHAT) {
        true => records.record(&run).unwrap(),
        false => records.open(app, CHAT, &run),
    };
    for n in 0..thoughts {
        record.event(&RunEvent::Reasoning {
            id: format!("r{n}"),
            revision: 1,
            text: format!("Thought {n}"),
            truncated: false,
        });
    }
    record.event(&RunEvent::Text { text: text.into() });
    record.save().await;
}
fn reply_of(app: &App) -> Value {
    saved_chat(app, CHAT).unwrap()["messages"][1].clone()
}
fn additions(app: &App) -> std::path::PathBuf {
    let root = app.path().app_local_data_dir().unwrap();
    root.join("chat-additions")
}
/// What a reply said and how often it thought.
fn said(reply: &Value) -> (String, usize) {
    let blocks = list_of(reply.get("blocks")).iter();
    let thoughts = blocks.filter(|block| block["type"] == "reasoning");
    (json::message_text(reply), thoughts.count())
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_running_reply_adds_goes_to_every_computer() {
    let (relay, desktop) = replying().await;
    let laptop = Computer::new(&relay, &[]).await;
    laptop.sync_all().await;
    let own = || {
        let root = desktop.app.path().app_local_data_dir().unwrap();
        let Found::Listed(listed) = WORKSPACE.read(&root).unwrap() else {
            panic!("a listed workspace");
        };
        listed.chats[0].file().to_owned()
    };
    let file = own();
    for (text, thoughts) in [("Wor", 1), ("Working", 2), ("Working on it", 5)] {
        says(&desktop.app, text, thoughts).await;
        desktop.sync_all().await;
        laptop.sync_all().await;
        let expected = (text.to_owned(), thoughts);
        let there = relay.chat(CHAT).unwrap()["messages"][1].clone();
        assert_eq!(said(&there), expected);
        assert_eq!(said(&reply_of(&laptop.app)), expected);
    }
    assert_eq!(own(), file, "its chat was written no more");
    // The app is gone and starts again: it knows that the relay has all of it.
    let patches = relay.held.lock().unwrap().patches;
    let again = started_again(&desktop.app, &relay).await;
    let outcome = poll(&again, false).await.unwrap();
    assert!(outcome.changed.is_empty());
    assert_eq!(relay.held.lock().unwrap().patches, patches);
    assert_eq!(said(&reply_of(&again)), ("Working on it".into(), 5));
}

/// A virus scanner takes what was added, and the chat reads as it was before the reply. That undoes on no
/// device what the reply had said and done: this computer gets it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_was_lost_here_comes_back_from_the_relay() {
    let (relay, desktop) = replying().await;
    says(&desktop.app, "Working on it", 3).await;
    desktop.sync_all().await;
    std::fs::remove_dir_all(additions(&desktop.app)).unwrap();
    assert_eq!(said(&reply_of(&desktop.app)), (String::new(), 0));
    let again = started_again(&desktop.app, &relay).await;
    // As it starts it ends the reply that nobody runs any more, and its user gives the chat another name.
    let mut now = saved_chat(&again, CHAT).unwrap();
    let stop = crate::cut_off::Stop::now(crate::cut_off::By::App);
    stop.ends(now["messages"][1].as_object_mut().unwrap(), None);
    now["title"] = "Renamed".into();
    ask(
        &again,
        index_of(&again),
        &[json!({"id": CHAT, "whole": now})],
    )
    .unwrap();
    for _ in 0..5 {
        poll(&again, true).await.unwrap();
    }
    for chat in [relay.chat(CHAT).unwrap(), saved_chat(&again, CHAT).unwrap()] {
        let reply = &chat["messages"][1];
        assert_eq!(said(reply), ("Working on it".into(), 3));
        assert_eq!(reply["status"], "cancelled");
        assert_eq!(reply["cutOff"]["by"], "app");
        assert_eq!(chat["title"], "Renamed");
    }
}
