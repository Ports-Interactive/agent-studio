//! A server with no window (docs/RUST-MIGRATION.md, ticket 8): what its start changes in the chats
//! it saved before anything runs, the computer a new server registers, and a reply nothing runs that
//! it ends, through a relay that answers as relay/server.ts does. A stage stands in the place of the
//! agents' CLIs (sends/tests.rs).
use super::{abandoned, restarted::Saved, serve, NoWindow};
use crate::{
    relay_sync::{
        chats::INTERRUPTED,
        tests::{Relay as TestRelay, TOKEN},
    },
    sends::tests::{chat, id, said, settings, Theater, ACCOUNT, CHAT, ELSEWHERE, OTHER},
    workflows::chat::ABANDONED,
    App,
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const PENDING: &str = "a0000000-0000-4000-8000-00000000000c";
const OLD: &str = "a0000000-0000-4000-8000-00000000000d";
const GONE: &str = "a0000000-0000-4000-8000-00000000000e";
const PHONE: &str = "e0000000-0000-4000-8000-00000000000a";

/// A reply that reads as running, on the account `connection`.
fn running(connection: &str) -> Value {
    let mut settings = settings();
    settings["connectionId"] = connection.into();
    json!({
        "id": id(), "role": "assistant", "status": "running", "runId": id(),
        "createdAt": "2026-12-20T14:00:00.000Z", "settings": settings, "blocks": [],
        "backgroundWait": 1766239201000_u64,
    })
}

/// The app of a server with no window, on its own data folder, with a stage in the CLIs' place.
fn server() -> Theater {
    let theater = Theater::open();
    theater.app.manage(NoWindow);
    theater
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < until, "never {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn its_start_ends_what_its_last_stop_left_before_anything_runs() {
    let theater = server();
    let mut pending = chat(PENDING, &[said("Name me")]);
    pending["titleStatus"] = "pending".into();
    let mut old = chat(OLD, &[said("From long ago")]);
    old.as_object_mut().unwrap().remove("location");
    theater.save(
        &[
            chat(CHAT, &[said("Here"), running(ACCOUNT)]),
            chat(OTHER, &[said("There"), running(ELSEWHERE)]),
            pending,
            old,
        ],
        |_| {},
    );
    // What a chat deleted while this computer was away held, and what an open one holds.
    let data = theater.app.path().app_local_data_dir().unwrap();
    for chat in [GONE, CHAT] {
        std::fs::create_dir_all(crate::leases::folder(&data, chat)).unwrap();
    }
    let installation = crate::profiles::installation(&theater.app).unwrap();
    serve::settle(&theater.app, &installation).await;
    // The reply this computer ran ends as interrupted; the other computer's runs on there.
    let here = theater.messages(CHAT)[1].clone();
    assert_eq!(here["status"], "cancelled");
    assert_eq!(here["error"], INTERRUPTED);
    assert!(here.get("backgroundWait").is_none());
    assert_eq!(theater.messages(OTHER)[1]["status"], "running");
    assert_eq!(theater.chat(PENDING)["titleStatus"], "fallback");
    // A chat that named no folder works on its account's computer, this one.
    assert_eq!(
        theater.chat(OLD)["location"],
        json!({"computerId": "d0000000-0000-4000-8000-00000000000b", "environmentId": theater.computer, "path": ""})
    );
    until("the deleted chat's lease went", || {
        !crate::leases::folder(&data, GONE).exists()
    })
    .await;
    assert!(crate::leases::folder(&data, CHAT).exists());
    // A second start finds nothing left to change.
    let before = theater.saved();
    serve::settle(&theater.app, &installation).await;
    assert_eq!(theater.saved(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_server_registers_itself_in_a_workspace_of_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let app = App::headless(folder.path());
    crate::manage_states(&app);
    app.manage(NoWindow);
    let installation = crate::profiles::installation(&app).unwrap();
    serve::settle(&app, &installation).await;
    let fleet = crate::saved::fleet(folder.path(), "missing", "unreadable").unwrap();
    let environments = fleet["environments"].as_array().unwrap();
    assert_eq!(environments.len(), 1);
    assert_eq!(environments[0]["id"], installation.id.as_str());
    assert_eq!(
        environments[0]["computerId"],
        installation.computer_id.as_str()
    );
    assert_eq!(environments[0]["platform"], installation.platform.as_str());
    assert_eq!(
        fleet["computers"],
        json!([{"id": installation.computer_id, "name": installation.name}])
    );
    // Nothing was read but what it saved itself: nothing is let go of.
    let saved: Saved = super::restarted::settle(&app, fleet.clone(), fleet, installation.id)
        .await
        .unwrap();
    assert!(saved.complete && saved.ids.is_empty());
}

/// Whether Stop on the reply `run` of a chat ended it, as an interface asks.
async fn stop(app: &App, chat: &str, run: &Value) -> Result<Value, String> {
    let interface = crate::api::connect(app, std::sync::Arc::new(|_, _| Ok(())));
    let asked = json!({"conversationId": chat, "runId": run});
    let call = crate::api::Call::json("end_abandoned_reply", asked);
    interface.call(call).await?.value()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_at_once_a_reply_nothing_runs() {
    let mut theater = server();
    let (left, asked, elsewhere) = (running(ACCOUNT), running(ACCOUNT), running(ELSEWHERE));
    let runs = [&left, &asked, &elsewhere].map(|reply| reply["runId"].clone());
    let chats = [CHAT, OTHER, PENDING];
    let replies = [left, asked, elsewhere];
    let made = chats.iter().zip(replies);
    let made: Vec<Value> = made
        .map(|(id, reply)| chat(id, &[said("Go"), reply]))
        .collect();
    theater.save(&made, |_| {});
    // With no relay nobody else can have asked for it.
    assert_eq!(stop(&theater.app, CHAT, &runs[0]).await, Ok(true.into()));
    let ended = theater.messages(CHAT)[1].clone();
    assert_eq!(
        (&ended["status"], &ended["error"]),
        (&"cancelled".into(), &ABANDONED.into())
    );
    assert!(ended.get("backgroundWait").is_none());
    assert_eq!(stop(&theater.app, CHAT, &runs[0]).await, Ok(false.into()));
    // One another computer runs is not this one's to end.
    assert_eq!(
        stop(&theater.app, PENDING, &runs[2]).await,
        Ok(false.into())
    );

    // One whose request waits on the relay for this computer stays, and so does it while the relay
    // cannot be asked, which is told.
    let relay = TestRelay::start().await;
    let app = &theater.app;
    let pairs = app.state::<crate::relay::Relay>();
    pairs
        .pair_unsaved(&relay.url, TOKEN, &theater.computer)
        .await
        .unwrap();
    let run = runs[1].as_str().unwrap().to_owned();
    let job = json!({
        "id": run, "source": PHONE, "target": theater.computer, "method": "run",
        "args": {"conversationId": OTHER}, "status": "queued", "events": [], "cancel": false,
    });
    relay.held.lock().unwrap().jobs.insert(run, job);
    assert_eq!(stop(app, OTHER, &runs[1]).await, Ok(false.into()));
    relay.held.lock().unwrap().jobs.clear();
    relay.held.lock().unwrap().down = true;
    assert!(stop(app, OTHER, &runs[1]).await.is_err());
    assert_eq!(theater.messages(OTHER)[1]["status"], "running");
    relay.held.lock().unwrap().down = false;
    assert_eq!(stop(app, OTHER, &runs[1]).await, Ok(true.into()));

    // One that runs here ends as its CLI does.
    let sent = crate::sends::by_app(&theater.app, CHAT, said("Go on"), None).await;
    let played = theater.next().await;
    let run = Value::from(played.request.run_id.clone());
    assert_eq!(stop(&theater.app, CHAT, &run).await, Ok(false.into()));
    assert_eq!(theater.messages(CHAT)[3]["id"], sent.unwrap());
    assert_eq!(theater.messages(CHAT)[3]["status"], "running");
}

#[tokio::test(flavor = "multi_thread")]
async fn ends_a_reply_nothing_runs_once_the_relay_holds_no_request_for_it() {
    let relay = TestRelay::start().await;
    let theater = server();
    theater.save(&[], |_| {});
    relay.keep_fleet(theater.index()["fleet"].clone());
    let app = &theater.app;
    app.state::<crate::relay::Relay>()
        .pair_unsaved(&relay.url, TOKEN, &theater.computer)
        .await
        .unwrap();
    crate::relay_sync::poll(app, false).await.unwrap();
    crate::relay_sync::keep_synced(app);
    abandoned::keep_ending(app, theater.computer.clone());
    // A phone's copy of a chat whose reply here never ended, one whose request still waits on the
    // relay for this computer, and one that runs on another computer.
    let left = running(ACCOUNT);
    let asked = running(ACCOUNT);
    let elsewhere = running(ELSEWHERE);
    let run = asked["runId"].as_str().unwrap().to_owned();
    let job = json!({
        "id": run, "source": PHONE, "target": theater.computer, "method": "run",
        "args": {"conversationId": OTHER}, "status": "queued", "events": [], "cancel": false,
    });
    relay.held.lock().unwrap().jobs.insert(run, job);
    let third = "a0000000-0000-4000-8000-00000000000f";
    relay.publish(chat(CHAT, &[said("Left"), left]));
    relay.publish(chat(OTHER, &[said("Asked"), asked]));
    relay.publish(chat(third, &[said("Elsewhere"), elsewhere]));
    until("the left reply ended and reached the relay", || {
        relay
            .chat(CHAT)
            .is_some_and(|chat| chat["messages"][1]["error"] == ABANDONED)
    })
    .await;
    let ended = theater.messages(CHAT)[1].clone();
    assert_eq!(ended["status"], "cancelled");
    assert!(ended.get("backgroundWait").is_none());
    // The others stay as they are, look after look.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(theater.messages(OTHER)[1]["status"], "running");
    assert_eq!(theater.messages(third)[1]["status"], "running");
    // Once its request is gone too, the reply that waited ends as well.
    relay.held.lock().unwrap().jobs.clear();
    until("the asked reply ended", || {
        theater.messages(OTHER)[1]["error"] == ABANDONED
    })
    .await;
    assert_eq!(theater.messages(third)[1]["status"], "running");
}
