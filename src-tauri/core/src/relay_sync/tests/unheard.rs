//! What a computer does where it does not know of an upload the relay took: its answer was lost, or
//! the app ended after it. Everything it changed once more since passed for changed on both sides then:
//! a message that was sent went out again, one that was taken back went out after all, a chat was
//! doubled, and a computer that got its name twice ended the sync for good.
use super::*;

const OTHERS: &str = "f0000000-0000-4000-8000-000000000003";

impl Computer {
    /// The relay takes what this computer sends next, which hears nothing of it.
    async fn sends_unheard(&self, relay: &Relay) {
        relay.held.lock().unwrap().loses_answer = true;
        assert!(poll(&self.app, true).await.is_err());
        assert!(!relay.held.lock().unwrap().loses_answer);
    }
    /// The relay takes what this computer sends next, whose app ends before it hears of it and starts again.
    async fn ends_as_it_sends(&self, relay: &Relay) -> App {
        relay.held.lock().unwrap().ends_sender = true;
        assert!(relay.polled(&self.app, true).await.is_none());
        started_again(&self.app, relay).await
    }
}

/// A computer in sync with a relay, and its chats.
async fn in_sync() -> (Relay, Computer, Vec<Value>) {
    let relay = Relay::start().await;
    let chats = numbered(2);
    let desktop = Computer::new(&relay, &chats).await;
    desktop.sync_all().await;
    (relay, desktop, chats)
}
fn with(chat: &Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut chat = chat.clone();
    change(&mut chat);
    chat
}
fn id_of(chat: &Value) -> &str {
    chat["id"].as_str().unwrap()
}
/// The titles and models of all chats there.
fn told(relay: &Relay) -> Vec<(String, String)> {
    let held = relay.held.lock().unwrap();
    let chats = held.chats.values().map(|(_, chat)| {
        let model = chat["settings"]["model"].as_str().unwrap();
        (chat["title"].as_str().unwrap().into(), model.into())
    });
    chats.collect()
}
/// The computer that runs the chat sends its queued message: the chat gets it, and a reply.
fn sends_there(relay: &Relay, chat: &Value) {
    let queue = relay.queued();
    relay.publish(with(chat, |chat| {
        chat["messages"] = json!([
            message(queue[0]["id"].as_str().unwrap(), "user", "Next", "complete"),
            message(REPLY, "assistant", "Working on it", "running"),
        ]);
    }));
    relay.queues(json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_or_taken_back_since_does_not_come_back() {
    let (relay, desktop, chats) = in_sync().await;
    desktop.queues(&chats, queue(id_of(&chats[0])));
    desktop.sends_unheard(&relay).await;
    assert_eq!(relay.queued().len(), 1);
    // Another device takes it into its own composer.
    relay.queues(json!([]));
    desktop.sync_all().await;
    desktop.sync().await;
    assert_eq!(relay.queued().len(), 0);
    assert_eq!(queued(desktop.index().get("queuedMessages")), 0);
    // Its own user does so, before the next sync.
    desktop.queues(&chats, queue(id_of(&chats[0])));
    desktop.sends_unheard(&relay).await;
    assert_eq!(relay.queued().len(), 1);
    desktop.queues(&chats, json!([]));
    desktop.sync_all().await;
    desktop.sync().await;
    assert_eq!(relay.queued().len(), 0);
    assert_eq!(queued(desktop.index().get("queuedMessages")), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_changed_once_more_stays_one() {
    let (relay, desktop, mut chats) = in_sync().await;
    // Its name, and its model.
    chats[0] = chat_titled(&chats[0], "One");
    desktop.change(&chats);
    desktop.sends_unheard(&relay).await;
    chats[0] = chat_titled(&chats[0], "Two");
    desktop.change(&chats);
    desktop.sync_all().await;
    chats[1] = with(&chats[1], |chat| {
        chat["settings"]["model"] = "sonnet".into()
    });
    desktop.change(&chats);
    desktop.sends_unheard(&relay).await;
    chats[1] = with(&chats[1], |chat| chat["settings"]["model"] = "haiku".into());
    desktop.change(&chats);
    desktop.sync_all().await;
    let there = |told: &[(String, String)]| {
        told.iter()
            .map(|(a, b)| format!("{a}: {b}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(there(&told(&relay)), ["Two: opus", "Chat 2: haiku"]);
    assert_eq!(desktop.saved().len(), 2);
    // A new one that then gets its title.
    chats.push(chat(
        "a0000000-0000-4000-8000-0000000000ff",
        "New",
        Vec::new(),
    ));
    desktop.change(&chats);
    desktop.sends_unheard(&relay).await;
    chats[2] = chat_titled(&chats[2], "New, named");
    desktop.change(&chats);
    desktop.sync_all().await;
    assert_eq!(there(&told(&relay))[2..], ["New, named: opus"]);
    assert_eq!(desktop.saved().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_came_from_another_device_with_that_sync_stays() {
    let (relay, desktop, mut chats) = in_sync().await;
    chats[0] = replied(&chats[0], "running");
    desktop.change(&chats);
    desktop.sync_all().await;
    // The reply ends elsewhere and the phone changes a setting, as this computer names the chat and
    // queues a message: one upload carries all of it, and is lost to its sender.
    let answered = replied(&chats[0], "complete");
    relay.publish(answered.clone());
    relay
        .held
        .lock()
        .unwrap()
        .set("claudeInstructions", "Be brief.".into());
    chats[0] = chat_titled(&chats[0], "Named here");
    desktop.queues(&chats, queue(id_of(&chats[1])));
    desktop.sends_unheard(&relay).await;
    let both = chat_titled(&answered, "Named here");
    assert_eq!(relay.chat(id_of(&both)), Some(both.clone()));
    for _ in 0..3 {
        desktop.sync_all().await;
        assert_eq!(desktop.chat(id_of(&both)), Some(both.clone()));
        assert_eq!(relay.chat(id_of(&both)), Some(both.clone()));
        assert_eq!(desktop.index()["claudeInstructions"], "Be brief.");
        assert_eq!(
            relay.held.lock().unwrap().meta["claudeInstructions"],
            "Be brief."
        );
        assert_eq!(relay.queued().len(), 1);
    }
    assert_eq!((told(&relay).len(), desktop.saved().len()), (2, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_that_arrives_late_is_known_as_well() {
    let (relay, desktop, mut chats) = in_sync().await;
    // The network holds an upload back. Its sender hears nothing of it, and asks whether it came: no.
    chats[0] = chat_titled(&chats[0], "One");
    desktop.change(&chats);
    relay.held.lock().unwrap().holds_back = Some(1);
    assert!(poll(&desktop.app, true).await.is_err());
    chats[0] = chat_titled(&chats[0], "Two");
    chats[1] = chat_titled(&chats[1], "Another");
    desktop.change(&chats);
    // It comes just ahead of the next, which the relay refuses for it.
    let _ = poll(&desktop.app, true).await;
    desktop.sync_all().await;
    desktop.sync_all().await;
    let titles: Vec<String> = told(&relay).into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, ["Two", "Another"]);
    assert_eq!(desktop.saved().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_named_once_more_does_not_end_the_sync() {
    let (relay, desktop, chats) = in_sync().await;
    let named = |name: &str| {
        let mut index = desktop.index();
        index["fleet"]["computers"] = json!([{"id": OTHERS, "name": name}]);
        desktop.saves(index, &chats);
    };
    named("Laptop");
    desktop.sync_all().await;
    named("Work");
    desktop.sends_unheard(&relay).await;
    named("Home");
    desktop.sync_all().await;
    let there = relay.held.lock().unwrap().meta["fleet"]["computers"].clone();
    assert_eq!(there, json!([{"id": OTHERS, "name": "Home"}]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_its_chat_holds_was_sent_also_for_an_app_that_ended_since() {
    // By a relay that says nothing of uploads as well, and where the app ended before it could ask.
    for older in [false, true] {
        let (relay, desktop, chats) = in_sync().await;
        relay.held.lock().unwrap().forgets_uploads = older;
        desktop.queues(&chats, queue(id_of(&chats[0])));
        desktop.sends_unheard(&relay).await;
        sends_there(&relay, &chats[0]);
        let app = match older {
            true => desktop.app.clone(),
            false => started_again(&desktop.app, &relay).await,
        };
        let patches = relay.held.lock().unwrap().patches;
        sync_until_done(&app).await;
        assert_eq!(relay.queued().len(), 0);
        assert_eq!(queued(index_of(&app).get("queuedMessages")), 0);
        // One that carries nothing, to be sure that the first can't come any more.
        let more = relay.held.lock().unwrap().patches - patches;
        assert_eq!(more, usize::from(older));
        assert_eq!(told(&relay).len(), 2);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_ends_without_a_word_of_an_upload_hears_of_it_as_it_starts() {
    let (relay, desktop, mut chats) = in_sync().await;
    chats[0] = with(&chats[0], |chat| {
        chat["settings"]["model"] = "sonnet".into()
    });
    desktop.queues(&chats, queue(id_of(&chats[1])));
    desktop.sends_unheard(&relay).await;
    assert_eq!(
        (told(&relay)[0].1.as_str(), relay.queued().len()),
        ("sonnet", 1)
    );
    // The connection stays away until the app ends. The phone goes on with another model meanwhile, and
    // takes the message back.
    let phone = with(&chats[0], |chat| chat["settings"]["model"] = "haiku".into());
    relay.publish(phone);
    relay.queues(json!([]));
    let restarted = started_again(&desktop.app, &relay).await;
    sync_until_done(&restarted).await;
    assert_eq!((told(&relay).len(), relay.queued().len()), (2, 0));
    let chat = saved_chat(&restarted, id_of(&chats[0])).unwrap();
    assert_eq!(chat["settings"]["model"], "haiku");
}

/// However long uploads fail while the relay can be read, the checkpoint holds the last one alone, and the
/// same again is not written once more.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_that_fails_again_and_again_is_kept_once() {
    let (relay, desktop, mut chats) = in_sync().await;
    let root = desktop.app.path().app_local_data_dir().unwrap();
    let kept = || {
        let Ok(Found::Listed(listed)) = CHECKPOINT.read(&root) else {
            panic!("no checkpoint");
        };
        list_of(listed.rest.get("sent")).to_vec()
    };
    let fails = |after: usize, status: u16| {
        let mut held = relay.held.lock().unwrap();
        (held.fails_after, held.fails_with) = (Some(after), Some(status));
    };
    // By the relay, or by what stands before it, which leaves it open whether it took the upload.
    for status in [400, 502] {
        for time in 0..4 {
            chats[0] = chat_titled(&chats[0], &format!("{status} {time}"));
            desktop.change(&chats);
            // Where it is open whether the last one came, one that carries nothing goes first.
            fails(usize::from(status == 502 && time > 0), status);
            assert!(poll(&desktop.app, true).await.is_err());
            let sent = kept();
            assert_eq!(sent.len(), 1, "{sent:?}");
            let text = sent[0]["chats"][0][1].as_str().unwrap();
            assert!(text.contains(&format!("{status} {time}")));
            // The same again, or nothing else as long as that is open.
            fails(0, status);
            assert!(poll(&desktop.app, true).await.is_err());
            assert_eq!(kept(), sent);
        }
        desktop.sync_all().await;
        assert_eq!(told(&relay)[0].0, format!("{status} 3"));
        assert!(kept().is_empty());
    }
}

/// Another device rewinds the message that was sent and writes another, after which its chat no longer says
/// that it went.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_ends_as_it_sends_knows_that_it_came() {
    let (relay, desktop, mut chats) = in_sync().await;
    chats[1] = with(&chats[1], |chat| {
        chat["settings"]["model"] = "sonnet".into()
    });
    desktop.queues(&chats, queue(id_of(&chats[0])));
    let restarted = desktop.ends_as_it_sends(&relay).await;
    assert_eq!(
        (told(&relay)[1].1.as_str(), relay.queued().len()),
        ("sonnet", 1)
    );
    relay.queues(json!([]));
    relay.publish(with(&chats[0], |chat| {
        chat["messages"] = json!([message(ASK, "user", "Other steps", "complete")]);
    }));
    relay.publish(with(&chats[1], |chat| {
        chat["settings"]["model"] = "haiku".into()
    }));
    sync_until_done(&restarted).await;
    assert_eq!((told(&relay).len(), relay.queued().len()), (2, 0));
    assert_eq!(queued(index_of(&restarted).get("queuedMessages")), 0);
    let chat = saved_chat(&restarted, id_of(&chats[1])).unwrap();
    assert_eq!(chat["settings"]["model"], "haiku");
}

/// The app ends in the first sync of all, where no checkpoint stands yet.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_ends_in_its_first_sync_knows_that_it_came() {
    let relay = Relay::start().await;
    let chats = numbered(2);
    for chat in &chats {
        relay.publish(chat.clone());
    }
    let desktop = Computer::new(&relay, &chats).await;
    desktop.queues(&chats, queue(id_of(&chats[0])));
    let restarted = desktop.ends_as_it_sends(&relay).await;
    assert_eq!(relay.queued().len(), 1);
    relay.queues(json!([]));
    for _ in 0..3 {
        sync_until_done(&restarted).await;
    }
    let here = queued(index_of(&restarted).get("queuedMessages"));
    assert_eq!((relay.queued().len(), here), (0, 0));
    assert_eq!(told(&relay).len(), 2);
}

/// Another device writes first, so the relay refuses the message, and the app ends as that goes again.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_ends_as_it_sends_again_knows_that_it_came() {
    let (relay, desktop, chats) = in_sync().await;
    relay.publish(chat_titled(&chats[1], "Named there"));
    desktop.queues(&chats, queue(id_of(&chats[0])));
    relay.held.lock().unwrap().race = true;
    desktop.sync().await;
    assert_eq!(relay.queued().len(), 0);
    let restarted = desktop.ends_as_it_sends(&relay).await;
    assert_eq!(relay.queued().len(), 1);
    relay.queues(json!([]));
    for _ in 0..3 {
        sync_until_done(&restarted).await;
    }
    let here = queued(index_of(&restarted).get("queuedMessages"));
    assert_eq!((relay.queued().len(), here), (0, 0));
}

/// The checkpoint holds what the relay took by the time the next upload goes, whose sender ends as well.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_ends_as_it_sends_the_next_knows_what_came_before() {
    let (relay, desktop, mut chats) = in_sync().await;
    chats[0] = chat_titled(&chats[0], "One");
    desktop.change(&chats);
    desktop.sends_unheard(&relay).await;
    chats[1] = chat_titled(&chats[1], "Another");
    desktop.change(&chats);
    let restarted = desktop.ends_as_it_sends(&relay).await;
    chats[0] = chat_titled(&chats[0], "Two");
    saves(&restarted, index_of(&restarted), &chats);
    sync_until_done(&restarted).await;
    let titles: Vec<String> = told(&relay).into_iter().map(|(title, _)| title).collect();
    assert_eq!(titles, ["Two", "Another"]);
}

/// The network holds an upload back while its user takes the message in it back, and this computer syncs so
/// often meanwhile. From the first of these on the relay refuses it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_taken_back_does_not_go_however_late_its_upload_comes() {
    for polls in [0, 1, 2, 5] {
        for restarts in [false, true] {
            let (relay, desktop, chats) = in_sync().await;
            desktop.queues(&chats, queue(id_of(&chats[0])));
            {
                let mut held = relay.held.lock().unwrap();
                (held.holds_back, held.keeps_back) = (Some(1), true);
            }
            assert!(poll(&desktop.app, true).await.is_err());
            desktop.queues(&chats, json!([]));
            for _ in 0..polls {
                desktop.sync().await;
            }
            let app = match restarts {
                true => started_again(&desktop.app, &relay).await,
                false => desktop.app.clone(),
            };
            relay.brings_what_was_held_back();
            assert_eq!(relay.queued().len(), usize::from(polls == 0));
            for _ in 0..3 {
                sync_until_done(&app).await;
            }
            let here = queued(index_of(&app).get("queuedMessages"));
            assert_eq!((relay.queued().len(), here), (0, 0), "after {polls} polls");
            // Nothing is left to settle for an app that starts again.
            let revision = relay.held.lock().unwrap().revision;
            let again = started_again(&app, &relay).await;
            sync_until_done(&again).await;
            assert_eq!(relay.held.lock().unwrap().revision, revision);
        }
    }
}

/// The disk refuses what came with a sync, after the relay took what that sent.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_relay_took_stays_so_though_this_computer_could_not_save_what_came() {
    let (relay, desktop, chats) = in_sync().await;
    relay
        .held
        .lock()
        .unwrap()
        .set("claudeInstructions", "Be brief.".into());
    desktop.queues(&chats, queue(id_of(&chats[0])));
    let root = desktop.app.path().app_local_data_dir().unwrap();
    let (file, kept) = (root.join("workspace.json"), root.join("kept.json"));
    let (place, aside) = (file.clone(), kept.clone());
    let writes = Box::new(move |_: &mut Held| {
        std::fs::rename(&place, aside).unwrap();
        std::fs::create_dir_all(place.join("in the way")).unwrap();
    });
    relay.held.lock().unwrap().meanwhile = Some(("/v1/state/patch", writes));
    assert!(poll(&desktop.app, true).await.is_err());
    std::fs::remove_dir_all(&file).unwrap();
    std::fs::rename(kept, &file).unwrap();
    assert_eq!(relay.queued().len(), 1);
    // The message is taken back elsewhere, and the setting comes all the same.
    relay.queues(json!([]));
    desktop.sync_all().await;
    desktop.sync().await;
    assert_eq!(relay.queued().len(), 0);
    let index = desktop.index();
    assert_eq!(queued(index.get("queuedMessages")), 0);
    assert_eq!(index["claudeInstructions"], "Be brief.");
    let there = relay.held.lock().unwrap().meta["claudeInstructions"].clone();
    assert_eq!(there, "Be brief.");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_ends_right_after_a_sync_knows_what_the_relay_took() {
    let (relay, desktop, mut chats) = in_sync().await;
    // One sync alone: where chats go on all the time, none finds the relay at rest for a while.
    chats[0]["settings"]["model"] = "sonnet".into();
    desktop.queues(&chats, queue(id_of(&chats[1])));
    desktop.sync().await;
    assert_eq!(
        (told(&relay)[0].1.as_str(), relay.queued().len()),
        ("sonnet", 1)
    );
    // It ends, and its user goes on from the phone: with another model, and without the message.
    chats[0]["settings"]["model"] = "haiku".into();
    relay.publish(chats[0].clone());
    relay.queues(json!([]));
    let restarted = started_again(&desktop.app, &relay).await;
    sync_until_done(&restarted).await;
    assert_eq!(told(&relay).len(), 2);
    let model = saved_chat(&restarted, id_of(&chats[0])).unwrap()["settings"]["model"].clone();
    assert_eq!(model, "haiku");
    assert_eq!(relay.queued().len(), 0);
}
