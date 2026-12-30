//! A restart that waits for the chats, over the app with no window and replies on a stage.
use super::*;
use crate::{
    protocol::RunEvent,
    providers::questions,
    relay_sync::json::message_text,
    reply_record::tests::Full,
    sends::tests::{chat, id, Played, Theater, CHAT, OTHER},
};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

const THIRD: &str = "a0000000-0000-4000-8000-00000000000c";

fn step(app: &App, chat: &str) -> Option<Step> {
    shown(app)?.chats.get(chat).copied()
}

/// The restart on its way, as whoever is shown it names it.
fn number(app: &App) -> u64 {
    shown(app).map_or(0, |shown| shown.number)
}
async fn now(app: &App, forced: bool) -> Result<bool, String> {
    super::now(app, number(app), forced).await
}
fn cancel(app: &App) -> bool {
    super::cancel(app, number(app))
}
/// Its user waits no longer for these chats, as they see them.
fn skip(app: &App, chats: &[String]) {
    let mut saw = sees(app);
    saw.retain(|chat, _| chats.contains(chat));
    super::skip(app, number(app), &saw);
}
fn sees(app: &App) -> BTreeMap<String, Saw> {
    let shown = shown(app).unwrap();
    let chats = shown.chats.into_iter().map(|(chat, step)| {
        let run = shown.runs[&chat].clone();
        (chat, Saw { run, step })
    });
    chats.collect()
}

/// The app with a broker that no CLI speaks to: each reply of the stage reads what it is told as the
/// test says.
fn theater() -> (Theater, Arc<Broker>) {
    let theater = Theater::open();
    let broker = Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    theater.app.manage(broker.clone());
    theater.save(
        &[chat(CHAT, &[]), chat(OTHER, &[]), chat(THIRD, &[])],
        |_| {},
    );
    (theater, broker)
}

/// A reply of `chat` that runs, `told` whether its agent can be.
async fn replies(theater: &mut Theater, broker: &Broker, chat: &str, told: bool) -> Played {
    let playing = theater.sends(chat, "Go").await;
    runs(broker, &playing, chat, told);
    playing
}

/// The CLI of a reply runs.
fn runs(broker: &Broker, playing: &Played, chat: &str, told: bool) {
    let run = &playing.request.run_id;
    broker.run_started(run, chat);
    if told {
        broker.attach(run, chat, None);
    }
}

/// A reply completes, whose CLI ends its turn first.
fn completes(broker: &Broker, playing: Played) {
    broker.run_ended(&playing.request.run_id);
    playing.completes();
}

async fn until(what: &str, is: impl Fn() -> bool) {
    for _ in 0..1_000 {
        if is() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}

async fn at(app: &App, chat: &str, is: Step) {
    until(&format!("{chat} at {is:?}"), || step(app, chat) == Some(is)).await;
}

fn last(theater: &Theater, chat: &str) -> Value {
    theater.messages(chat).pop().unwrap()
}

#[tokio::test]
async fn each_chat_hears_of_the_restart_saves_and_waits_for_its_user_after_it() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    let two = replies(&mut theater, &broker, OTHER, true).await;
    let deaf = replies(&mut theater, &broker, THIRD, false).await;
    begin(&app).await.unwrap();
    // Asked for twice, it is one restart.
    begin(&app).await.unwrap();
    assert_eq!(step(&app, CHAT), Some(Step::Works));
    assert_eq!(step(&app, THIRD), Some(Step::Deaf));
    let heard = broker.deliver(CHAT).unwrap();
    assert!(heard.starts_with("Agent Studio: The computer restarts as soon as"));
    assert_eq!(broker.deliver(CHAT), None, "told once");
    at(&app, CHAT, Step::Saves).await;
    one.says("Two tests are left.");
    one.completes();
    at(&app, CHAT, Step::Saved).await;
    // Only once it is in its file.
    assert_eq!(last(&theater, CHAT)["status"], "complete");
    // The second had nothing left to do, and heard of nothing.
    two.completes();
    at(&app, OTHER, Step::Ended).await;
    // Its user waits for the third no longer.
    assert!(!step(&app, THIRD).unwrap().is_ready());
    skip(&app, &[THIRD.into(), CHAT.into()]);
    assert_eq!(step(&app, THIRD), Some(Step::Skipped));
    assert_eq!(step(&app, CHAT), Some(Step::Saved));
    // Only what an agent ended for the restart waits to go on.
    assert_eq!(last(&theater, CHAT)[cut_off::MARK]["saved"], true);
    assert!(last(&theater, OTHER).get(cut_off::MARK).is_none());
    // A test's app records it, and says that the computer did not restart.
    assert_eq!(now(&app, true).await, Err(REFUSED.into()));
    let recorded = theater.data.path().join(DRY_RUN);
    assert!(std::fs::read_to_string(recorded)
        .unwrap()
        .parse::<u64>()
        .is_ok());
    drop(deaf);
    let cut = last(&theater, THIRD);
    assert_eq!(cut[cut_off::MARK]["by"], "computer");
    assert_eq!(cut[cut_off::MARK]["asked"], true);
    assert!(cut[cut_off::MARK].get("saved").is_none());
    assert_eq!(shown(&app), None);
    assert!(!sends::paused(&app));
    // What saved waits as after a restart: nothing goes on by itself.
    tokio::time::sleep(LOOK * 6).await;
    assert!(theater.stage.try_recv().is_err());
    let asked = json!([{"chat": CHAT, "reply": last(&theater, CHAT)["id"]}]);
    let went = after_stop::go_on(&app, serde_json::from_value(asked).unwrap()).await;
    assert_eq!(went, []);
    // Its agent hears that the computer runs on, and its chat says no more than that either.
    let went = theater.next().await;
    let line = &theater.messages(CHAT)[2][cut_off::MESSAGE];
    assert_eq!(*line, json!({"by": "none"}));
    let told = went.texts().last().unwrap().to_string();
    assert!(
        told.contains("a restart of the computer that did not come"),
        "{told}"
    );
    went.completes();
}

#[tokio::test]
async fn called_off_the_chats_that_had_saved_go_on() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    let two = replies(&mut theater, &broker, OTHER, true).await;
    let three = replies(&mut theater, &broker, THIRD, true).await;
    begin(&app).await.unwrap();
    // What other devices ask of the computer is still answered.
    assert!(!sends::paused(&app));
    assert!(broker.deliver(CHAT).is_some() && broker.deliver(OTHER).is_some());
    one.completes();
    at(&app, CHAT, Step::Saved).await;
    cancel(&app);
    assert_eq!(shown(&app), None);
    // The one that had ended is sent on.
    let went = theater.next().await;
    assert_eq!(went.request.conversation_id.as_deref(), Some(CHAT));
    let messages = theater.messages(CHAT);
    assert_eq!(messages[2][cut_off::MESSAGE], json!({"by": "none"}));
    assert!(message_text(&messages[2]).starts_with("The restart was called off"));
    // The one that was about to end hears so, and the third never hears of any restart.
    let told = broker.deliver(OTHER).unwrap();
    assert!(told.contains("called off"), "{told}");
    assert_eq!(broker.deliver(THIRD), None);
    // Their replies end as any does from now on.
    for (playing, chat) in [(two, OTHER), (three, THIRD)] {
        playing.completes();
        until("it ended", || last(&theater, chat)["status"] == "complete").await;
        assert!(last(&theater, chat).get(cut_off::MARK).is_none());
    }
    went.completes();
    until("nobody is waited for", || {
        let restart = app.state::<Restart>();
        let state = restart.lock();
        state.closing.is_empty() && !state.watched
    })
    .await;
    assert!(theater.stage.try_recv().is_err());
}

#[tokio::test]
async fn one_that_ends_its_reply_before_it_hears_that_the_computer_stays_goes_on_too() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    broker.deliver(CHAT).unwrap();
    cancel(&app);
    // Its last words were on their way.
    one.completes();
    let went = theater.next().await;
    let messages = theater.messages(CHAT);
    assert_eq!(messages[1][cut_off::MARK]["saved"], true);
    assert_eq!(messages[2][cut_off::MESSAGE], json!({"by": "none"}));
    went.completes();
    // Once, whoever looks.
    tokio::time::sleep(LOOK * 6).await;
    assert!(theater.stage.try_recv().is_err());
}

#[tokio::test]
async fn one_that_its_user_stopped_or_that_failed_stays_as_it_is() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let stopped = replies(&mut theater, &broker, CHAT, true).await;
    let failed = replies(&mut theater, &broker, OTHER, true).await;
    begin(&app).await.unwrap();
    assert!(broker.deliver(CHAT).is_some() && broker.deliver(OTHER).is_some());
    let runs = app.state::<Runs>();
    runs.0.lock().unwrap()[&stopped.request.run_id]
        .cancel
        .cancel();
    failed.fails("Provider overloaded");
    at(&app, CHAT, Step::Ended).await;
    at(&app, OTHER, Step::Ended).await;
    cancel(&app);
    tokio::time::sleep(LOOK * 6).await;
    assert!(theater.stage.try_recv().is_err(), "a chat went on");
    for chat in [CHAT, OTHER] {
        assert_eq!(theater.messages(chat).len(), 2);
        assert!(last(&theater, chat).get(cut_off::MARK).is_none());
    }
}

/// What an agent asks, which it goes on `beside` or waits for.
fn asks(status: &str, revision: u64, beside: bool) -> RunEvent {
    let asked = json!([{"id": "q", "header": "", "question": "Which color?", "multiSelect": false, "options": []}]);
    RunEvent::Question {
        question: questions::Request {
            id: "e0000000-0000-4000-8000-00000000000a".into(),
            revision,
            status: status.into(),
            questions: serde_json::from_value(asked).unwrap(),
            plan_approval: None,
            nonblocking: beside,
            asked_at: None,
            response: None,
        },
        draft: None,
    }
}

#[tokio::test]
async fn what_an_agent_asked_beside_its_work_stays_its_users_as_it_saves() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    one.reports(asks("pending", 1, true));
    begin(&app).await.unwrap();
    // It works on without the answer, and is waited for.
    assert_eq!(step(&app, CHAT), Some(Step::Works));
    broker.deliver(CHAT).unwrap();
    // Its CLI withdraws the question as the turn ends.
    one.reports(asks("cancelled", 3, true));
    one.completes();
    at(&app, CHAT, Step::Saved).await;
    let ended = last(&theater, CHAT);
    assert_eq!(ended["questions"][0]["status"], "pending");
    // Called off, the chat still waits for the answer.
    cancel(&app);
    tokio::time::sleep(LOOK * 6).await;
    assert!(theater.stage.try_recv().is_err(), "it went on without");
    let answer = json!({"requestId": ended["questions"][0]["id"],
        "answers": [{"id": "q", "values": ["Lime"]}]});
    let asked = json!([{"chat": CHAT, "reply": ended["id"], "answer": answer}]);
    let went = after_stop::go_on(&app, serde_json::from_value(asked).unwrap()).await;
    assert_eq!(went, []);
    let went = theater.next().await;
    let told = went.texts().last().unwrap().to_string();
    assert!(told.contains("Their answer: Lime"), "{told}");
    went.completes();
}

/// As where a Monitor's report had its CLI begin a turn after its agent had saved, whose reply heard of
/// nothing and leaves the chat waiting all the same (`reply_record::left_before`).
#[tokio::test]
async fn called_off_a_chat_goes_on_that_waits_by_a_reply_which_heard_of_nothing() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    let run = one.request.run_id.clone();
    begin(&app).await.unwrap();
    broker.deliver(CHAT);
    one.completes();
    at(&app, CHAT, Step::Saved).await;
    broker.forget_restart(&run);
    assert!(cancel(&app));
    let went = theater.next().await;
    assert!(went.texts().last().unwrap().contains("called off"));
    went.completes();
}

#[tokio::test]
async fn one_that_works_beside_a_command_that_hangs_is_waited_for() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    let run = one.request.run_id.clone();
    crate::powershell::hangs_from_now(&broker, CHAT);
    begin(&app).await.unwrap();
    // It left that in the background, and hears of the restart with its next call.
    assert_eq!(step(&app, CHAT), Some(Step::Works));
    // While it waits for the one that began with it, it hears of nothing.
    let (began, ended) = crate::reservations::tests::command("own", "powershell -File test.ps1");
    broker.tool(&run, &began);
    at(&app, CHAT, Step::Hangs).await;
    broker.tool(&run, &ended);
    at(&app, CHAT, Step::Works).await;
    broker.deliver(CHAT).unwrap();
    completes(&broker, one);
    at(&app, CHAT, Step::Saved).await;
    assert!(cancel(&app));
    theater.next().await.completes();
}

#[tokio::test]
async fn a_reply_that_begins_meanwhile_is_told_once_its_cli_runs() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    // Its CLI has yet to start.
    let other = theater.sends(OTHER, "Go").await;
    begin(&app).await.unwrap();
    assert_eq!(step(&app, OTHER), Some(Step::Works));
    broker.deliver(CHAT);
    completes(&broker, one);
    at(&app, CHAT, Step::Saved).await;
    runs(&broker, &other, OTHER, true);
    until("the other is told", || broker.deliver(OTHER).is_some()).await;
    at(&app, OTHER, Step::Saves).await;
    // What the reply before it saved says nothing of the next.
    let again = replies(&mut theater, &broker, CHAT, true).await;
    at(&app, CHAT, Step::Works).await;
    until("the next is told", || broker.deliver(CHAT).is_some()).await;
    at(&app, CHAT, Step::Saves).await;
    // Nor does that its user left it behind.
    skip(&app, &[CHAT.into()]);
    assert_eq!(step(&app, CHAT), Some(Step::Skipped));
    completes(&broker, again);
    at(&app, CHAT, Step::Saved).await;
    let third = replies(&mut theater, &broker, CHAT, true).await;
    at(&app, CHAT, Step::Works).await;
    cancel(&app);
    third.completes();
    other.completes();
}

#[tokio::test]
async fn what_the_disk_did_not_take_holds_the_restart_back() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    app.manage(Full::default());
    let one = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    broker.deliver(CHAT);
    app.state::<Full>().0.store(true, Ordering::SeqCst);
    one.says("Two tests are left.");
    one.completes();
    at(&app, CHAT, Step::Unsaved).await;
    assert_eq!(now(&app, false).await, Ok(false));
    app.state::<Full>().0.store(false, Ordering::SeqCst);
    at(&app, CHAT, Step::Saved).await;
    let saved = last(&theater, CHAT);
    assert_eq!(message_text(&saved), "Two tests are left.");
    assert_eq!(saved[cut_off::MARK]["saved"], true);
    cancel(&app);
    theater.next().await.completes();
}

/// The app over a disk that takes no reply's end while it is `full`.
fn filled(app: &App) -> impl Fn(bool) + use<> {
    app.manage(Full::default());
    let app = app.clone();
    move |full| app.state::<Full>().0.store(full, Ordering::SeqCst)
}

#[tokio::test]
async fn what_the_disk_does_not_take_as_the_computer_restarts_is_not_lost_with_it() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let full = filled(&app);
    let recorded = theater.data.path().join(DRY_RUN);
    let one = replies(&mut theater, &broker, CHAT, true).await;
    one.says("Two tests are left.");
    one.reports(asks("pending", 1, false));
    begin(&app).await.unwrap();
    // It waits for its user, so nothing waits for it.
    at(&app, CHAT, Step::Asks).await;
    full(true);
    assert_eq!(now(&app, false).await, Err(LOST.into()));
    assert!(!recorded.exists());
    let shows = shown(&app).unwrap();
    assert_eq!((shows.now, shows.chats[CHAT]), (false, Step::Unsaved));
    assert!(!sends::paused(&app));
    // Nor does it come by itself then.
    assert_eq!(now(&app, false).await, Ok(false));
    full(false);
    at(&app, CHAT, Step::Ended).await;
    let cut = last(&theater, CHAT);
    assert_eq!(message_text(&cut), "Two tests are left.");
    assert_eq!(cut["questions"][0]["status"], "pending");
    assert_eq!(cut[cut_off::MARK]["by"], "computer");
    assert_eq!(now(&app, false).await, Err(REFUSED.into()));
    assert!(recorded.exists());
}

#[tokio::test]
async fn its_user_may_have_the_computer_restart_all_the_same() {
    // Told once, they say so again, or wait for that chat no longer.
    for skips in [false, true] {
        let (mut theater, broker) = theater();
        let app = theater.app.clone();
        let full = filled(&app);
        let recorded = theater.data.path().join(DRY_RUN);
        let one = replies(&mut theater, &broker, CHAT, false).await;
        begin(&app).await.unwrap();
        // One that is cut off can go on from there, which says nothing of what no file has.
        skip(&app, &[CHAT.into()]);
        full(true);
        assert_eq!(now(&app, true).await, Err(LOST.into()));
        assert_eq!(step(&app, CHAT), Some(Step::Unsaved));
        assert!(!recorded.exists());
        if skips {
            skip(&app, &[CHAT.into()]);
            assert_eq!(step(&app, CHAT), Some(Step::Skipped));
            tokio::time::sleep(LOOK * 3).await;
            assert_eq!(step(&app, CHAT), Some(Step::Skipped));
        }
        // Another reply that could not be saved either is told of as well.
        let two = replies(&mut theater, &broker, OTHER, false).await;
        assert_eq!(now(&app, true).await, Err(LOST.into()));
        assert_eq!(step(&app, OTHER), Some(Step::Unsaved));
        assert!(!recorded.exists());
        assert_eq!(now(&app, true).await, Err(REFUSED.into()));
        assert!(recorded.exists());
        drop((one, two));
    }
}

#[tokio::test]
async fn one_whose_end_is_yet_to_be_saved_as_it_is_called_off_goes_on_once_it_is() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let full = filled(&app);
    let one = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    broker.deliver(CHAT);
    full(true);
    completes(&broker, one);
    at(&app, CHAT, Step::Unsaved).await;
    assert!(cancel(&app));
    tokio::time::sleep(LOOK * 6).await;
    assert!(theater.stage.try_recv().is_err(), "it went on without");
    full(false);
    let went = theater.next().await;
    let messages = theater.messages(CHAT);
    assert_eq!(messages[1][cut_off::MARK]["saved"], true);
    assert_eq!(messages[2][cut_off::MESSAGE], json!({"by": "none"}));
    went.completes();
}

#[tokio::test]
async fn what_was_said_of_one_restart_is_said_of_no_other() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let recorded = theater.data.path().join(DRY_RUN);
    let one = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    let first = number(&app);
    assert!(cancel(&app));
    begin(&app).await.unwrap();
    let second = number(&app);
    assert_ne!(first, second);
    // What was pressed for the first is late, as after a slow save.
    assert_eq!(super::now(&app, first, true).await, Ok(false));
    assert!(!super::cancel(&app, first));
    super::skip(&app, first, &sees(&app));
    assert_eq!(step(&app, CHAT), Some(Step::Works));
    // Nor of the reply that came before the one it waits for.
    let mut saw = sees(&app);
    saw.get_mut(CHAT).unwrap().run = "before".into();
    super::skip(&app, second, &saw);
    assert_eq!(step(&app, CHAT), Some(Step::Works));
    assert!(!recorded.exists() && number(&app) == second);
    assert!(cancel(&app));
    one.completes();
}

#[tokio::test]
async fn whoever_waits_no_longer_for_one_that_works_loses_nothing_it_cannot_save() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let full = filled(&app);
    let one = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    full(true);
    completes(&broker, one);
    at(&app, CHAT, Step::Unsaved).await;
    // They saw it work as they pressed.
    let mut saw = sees(&app);
    saw.get_mut(CHAT).unwrap().step = Step::Works;
    super::skip(&app, number(&app), &saw);
    tokio::time::sleep(LOOK * 3).await;
    assert_eq!(step(&app, CHAT), Some(Step::Unsaved));
    super::skip(&app, number(&app), &sees(&app));
    assert_eq!(step(&app, CHAT), Some(Step::Skipped));
    full(false);
    cancel(&app);
}

#[tokio::test]
async fn one_that_comes_by_itself_goes_by_how_the_chats_stand_then() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let recorded = theater.data.path().join(DRY_RUN);
    let one = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    broker.deliver(CHAT);
    completes(&broker, one);
    at(&app, CHAT, Step::Saved).await;
    // Its user wrote on as it counted down.
    let again = theater.sends(CHAT, "One more thing").await;
    assert_eq!(now(&app, false).await, Ok(false));
    assert!(!recorded.exists() && !shown(&app).unwrap().now);
    // It goes on waiting, and comes once that is over as well.
    runs(&broker, &again, CHAT, true);
    until("it is told", || broker.deliver(CHAT).is_some()).await;
    completes(&broker, again);
    at(&app, CHAT, Step::Saved).await;
    assert_eq!(now(&app, false).await, Err(REFUSED.into()));
    assert!(recorded.exists());
}

#[tokio::test]
async fn with_nobody_at_work_it_is_ready_at_once_and_every_interface_hears_so() {
    let (theater, _) = theater();
    let app = &theater.app;
    assert_eq!(now(app, true).await, Ok(false));
    assert!(!cancel(app), "there was none");
    assert!(!theater.data.path().join(DRY_RUN).exists());
    assert!(theater.heard(crate::computer::EVENT).is_empty());
    begin(app).await.unwrap();
    let heard = theater.heard(crate::computer::EVENT);
    let ready = json!({"chats": {}, "now": false, "number": 1, "runs": {}});
    assert_eq!(heard.last().unwrap()["restart"], ready);
    assert!(cancel(app));
    let heard = theater.heard(crate::computer::EVENT);
    assert!(heard.last().unwrap().get("restart").is_none());
}

#[tokio::test]
async fn what_was_queued_waits_until_the_restart_came_or_was_called_off() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    // It ends by itself, having heard of nothing.
    completes(&broker, one);
    at(&app, CHAT, Step::Ended).await;
    theater.queues(CHAT, "Next").await;
    theater.nothing().await;
    cancel(&app);
    theater.looks().await;
    let next = theater.next().await;
    assert_eq!(next.texts().last(), Some(&"Next"));
    next.completes();
}

#[tokio::test]
async fn another_restart_takes_in_who_still_ended_its_reply_for_the_last() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let one = replies(&mut theater, &broker, CHAT, true).await;
    let two = replies(&mut theater, &broker, OTHER, true).await;
    begin(&app).await.unwrap();
    assert!(broker.deliver(CHAT).is_some() && broker.deliver(OTHER).is_some());
    cancel(&app);
    // One hears that the computer stays on before its user changes their mind.
    assert!(broker.deliver(OTHER).is_some());
    begin(&app).await.unwrap();
    assert_eq!(step(&app, CHAT), Some(Step::Saves));
    assert_eq!(step(&app, OTHER), Some(Step::Works));
    one.completes();
    at(&app, CHAT, Step::Saved).await;
    let told = broker.deliver(OTHER).unwrap();
    assert!(told.contains("The computer restarts") && !told.contains("called off"));
    two.completes();
    at(&app, OTHER, Step::Saved).await;
    assert!(theater.stage.try_recv().is_err(), "one went on by itself");
    cancel(&app);
    for _ in 0..2 {
        theater.next().await.completes();
    }
}

#[tokio::test]
async fn no_test_restarts_the_computer() {
    let (theater, _) = theater();
    assert!(is_dry(&theater.app));
    // Whatever its app says of itself.
    theater.app.manage(Restarts);
    assert!(is_dry(&theater.app));
    assert_eq!(opens_again(&theater.app, true), Ok(()));
}

#[test]
fn a_chat_that_waits_for_its_user_or_for_powershell_is_waited_for_no_longer() {
    let app = App::headless(tempfile::tempdir().unwrap().path());
    app.manage(Sends::default());
    let mut going = Going {
        chats: BTreeMap::new(),
        now: false,
        number: 1,
        warned: false,
        told_of_loss: HashSet::new(),
        lost: HashSet::new(),
        _waits: sends::queues_wait(&app),
    };
    let set = |own: &[&str]| -> HashSet<String> { own.iter().map(|own| own.to_string()).collect() };
    let runs = |chats: &[&str]| -> HashMap<String, String> {
        let chats = chats.iter();
        chats
            .map(|chat| (chat.to_string(), format!("run-{chat}")))
            .collect()
    };
    let all = ["asks", "hangs", "works", "deaf"];
    let mut seen = Seen {
        replies: runs(&all),
        deaf: set(&["deaf"]),
        asks: set(&["asks"]),
        hangs: set(&["hangs"]),
        ..Seen::default()
    };
    going.take(&seen);
    let steps = |going: &Going| all.map(|chat| going.chats[chat].step);
    use Step::*;
    assert_eq!(steps(&going), [Asks, Hangs, Works, Deaf]);
    assert!(!going.is_ready());
    // Answered, and once PowerShell starts again, they work on and are waited for.
    (seen.asks, seen.hangs) = Default::default();
    seen.heard = set(&["run-asks"]);
    going.take(&seen);
    assert_eq!(steps(&going), [Saves, Works, Works, Deaf]);
    // One that ended is ready once it is saved, whatever was thought of it before.
    seen.replies = runs(&["hangs"]);
    seen.hangs = set(&["hangs"]);
    going.take(&seen);
    assert_eq!(steps(&going), [Saves, Hangs, Saves, Saves]);
    seen.became = HashMap::from([
        ("run-asks".into(), Became::Saved),
        ("run-works".into(), Became::Ended),
        ("run-deaf".into(), Became::Unsaved),
    ]);
    going.take(&seen);
    assert_eq!(steps(&going), [Saved, Hangs, Ended, Unsaved]);
    // One its user does not wait for is as well, but for what is in no file, unless they know of that.
    going.chats.get_mut("deaf").unwrap().step = Skipped;
    going.take(&seen);
    assert_eq!(going.chats["deaf"].step, Unsaved);
    going.lost.insert("run-deaf".into());
    going.take(&seen);
    assert_eq!(going.chats["deaf"].step, Skipped);
    seen.became.insert("run-deaf".into(), Became::Ended);
    going.take(&seen);
    assert_eq!(steps(&going), [Saved, Hangs, Ended, Ended]);
    assert!(going.is_ready());
    // Another reply that began a moment ago is not, and one whose command got going no more.
    seen.replies = runs(&["hangs", "new"]);
    going.take(&seen);
    assert_eq!(going.chats["new"].step, Works);
    assert!(!going.is_ready());
    going.chats.remove("new");
    seen.replies = runs(&["hangs"]);
    seen.hangs.clear();
    going.take(&seen);
    assert!(!going.is_ready());
    // It is waited for as itself, though its chat had been left behind.
    going.chats.get_mut("hangs").unwrap().step = Skipped;
    seen.replies = HashMap::from([("hangs".to_owned(), "later".to_owned())]);
    going.take(&seen);
    assert_eq!(going.chats["hangs"].step, Works);
    assert_eq!(going.chats["hangs"].run, "later");
    assert!(!going.chats["hangs"].told);
}

#[tokio::test]
async fn a_message_to_a_reply_that_only_waits_goes_to_the_agent_that_heard() {
    let (mut theater, broker) = theater();
    let app = theater.app.clone();
    let waits = replies(&mut theater, &broker, CHAT, true).await;
    begin(&app).await.unwrap();
    broker.deliver(CHAT);
    // Its user's message takes the process over, and that reply ends after it began.
    let next = id();
    let cancel = tokio_util::sync::CancellationToken::new();
    let run = crate::runner::Run::new(Some(CHAT), cancel);
    app.state::<Runs>()
        .0
        .lock()
        .unwrap()
        .insert(next.clone(), run);
    broker.run_started(&next, CHAT);
    broker.attach(&next, CHAT, None);
    until("it is the later", || {
        let restart = app.state::<Restart>();
        let state = restart.lock();
        state.going.as_ref().unwrap().chats[CHAT].run == next
    })
    .await;
    at(&app, CHAT, Step::Saves).await;
    assert_eq!(broker.deliver(CHAT), None, "it knows");
    assert!(ends_for_it(&app, &next));
    completes(&broker, waits);
    cancel_and_settle(&app, &broker, &next).await;
}

/// The restart is called off, of which the agent of `run` hears before its reply ends.
async fn cancel_and_settle(app: &App, broker: &Broker, run: &str) {
    cancel(app);
    assert!(broker.deliver(CHAT).unwrap().contains("called off"));
    assert!(!ends_for_it(app, run));
    until("nobody is waited for", || {
        let restart = app.state::<Restart>();
        let state = restart.lock();
        state.closing.is_empty() && !state.watched
    })
    .await;
}

#[test]
fn a_chat_with_two_replies_goes_by_the_later() {
    let runs = Runs::default();
    let add = |run: &str| {
        let cancel = tokio_util::sync::CancellationToken::new();
        let own = crate::runner::Run::new(Some(CHAT), cancel);
        runs.0.lock().unwrap().insert(run.into(), own);
    };
    let waits = id();
    add(&waits);
    assert_eq!(runs.replying()[CHAT], waits);
    // As a message takes over one that only waits.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(1));
        let next = id();
        add(&next);
        assert_eq!(runs.replying()[CHAT], next);
    }
}
