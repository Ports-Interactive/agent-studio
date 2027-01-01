//! Sending, queuing, steering and stopping (tests/queue.spec.ts, steering.spec.ts,
//! composer-stop.spec.ts, codex-goals.spec.ts and persistent-mode.spec.ts).
use super::*;
use crate::{composer, history, model::replies::Sends, testing::reads};
use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, point};

/// A chat whose reply runs.
fn running(id: &str, settings: Value) -> Value {
    chat(id, "Runs", settings, json!({ "status": "running" }))
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

/// Presses the button that sends, the second time of two as a double click's second press is.
fn press_send(stand: &mut Stand, clicks: usize) {
    let at = place("send", stand.cx).expect("the button").center();
    stand.cx.simulate_mouse_move(at, None, Modifiers::default());
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    stand.cx.simulate_event(MouseDownEvent {
        button,
        position: at,
        modifiers,
        click_count: clicks,
        first_mouse: false,
    });
    stand.cx.simulate_event(MouseUpEvent {
        button,
        position: at,
        modifiers,
        click_count: clicks,
    });
    stand.cx.run_until_parked();
}

#[gpui_kit::test]
fn a_new_chat_s_first_message_makes_the_chat(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    assert_eq!(stand.button(), ("Send", false));
    stand.fill("Fix the login redirect");
    assert_eq!(stand.button(), ("Send", true));
    stand.press("enter");
    let chat = chat_of(stand.place());
    assert_eq!(stand.text(), "");
    let sent = stand.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["conversationId"], *chat);
    assert_eq!(stand.last_text(), "Fix the login redirect");
    // It is named beside its reply, and it left the new chats.
    let kept = stand.app.chat(&chat).unwrap();
    assert_eq!(kept["title"], "A title");
    assert_eq!(kept["titleStatus"], "generated");
    assert_eq!(kept["location"]["path"], "C:\\Projects\\studio");
    assert_eq!(kept["settings"]["connectionId"], CODEX);
    assert!(stand.scratches().is_empty());
    assert_eq!(stand.saved(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_screen_s_page_begins_a_chat_and_sends_its_text(cx: &mut TestAppContext) {
    let idle = chat(ONE, "Idle", codex(), json!({}));
    let mut stand = open_page(workspace(vec![idle]), at(ONE), cx);
    stand.fill("A draft stays");
    stand.cx.update(|_, cx| {
        cx.defer(|cx| {
            composer::new_chat(Start::default(), cx);
            composer::insert("Sum up the week", cx);
            composer::send(cx);
        });
    });
    settle(stand.cx);
    let begun = chat_of(stand.place());
    assert_ne!(&*begun, ONE);
    let sent = stand.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["conversationId"], *begun);
    assert_eq!(stand.last_text(), "Sum up the week");
    assert_eq!(stand.text(), "");
    stand.chat(ONE);
    assert_eq!(stand.text(), "A draft stays");
}

#[gpui_kit::test]
fn an_account_that_cannot_answer_takes_nothing_and_says_why(cx: &mut TestAppContext) {
    let mut workspace = workspace(vec![]);
    workspace["accounts"]["statuses"][CODEX]["auth"] = "login".into();
    let mut stand = open(workspace, Place::NewChat, cx);
    assert!(stand.shows("setup-hint"));
    stand.fill("Hello");
    assert_eq!(stand.button(), ("Send", false));
    stand.press("enter");
    assert_eq!((stand.sent().len(), stand.text()), (0, "Hello".into()));
}

#[gpui_kit::test]
fn messages_typed_during_a_reply_wait_for_it_in_order(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, codex())]), at(ONE), cx);
    stand.fill("Follow-up while running");
    assert_eq!(stand.button(), ("Send", true));
    stand.click("send");
    assert_eq!(stand.text(), "");
    stand.fill("Second follow-up");
    stand.press("enter");
    let waiting = ["Follow-up while running", "Second follow-up"];
    assert_eq!(stand.queued(), waiting);
    assert!(stand.shows("queued"));
    assert!(stand.sent().is_empty(), "the app sends them");
    // The reply that ran is stopped: the app holds what waits, and it comes back by itself.
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.change_settings(|raw| raw["queuedMessages"][1]["held"] = true.into(), cx);
        });
    });
    settle(stand.cx);
    assert_eq!(stand.text(), "Second follow-up");
    assert_eq!(stand.queued(), waiting[..1]);
}

/// A chat reaches the computer that sends its messages apart from them, so each brings along what its
/// writer saw chosen, and when.
#[gpui_kit::test]
fn a_message_waits_with_what_its_writer_saw_chosen(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, codex())]), at(ONE), cx);
    stand.fill("As it was");
    stand.press("enter");
    stand.chooses(|settings| settings.model = "astra".into());
    stand.fill("With another model");
    stand.press("enter");
    stand.chooses(|settings| settings.model = "".into());
    let goes = |of: &Value| {
        let model = of["settings"]["model"].as_str().unwrap().to_owned();
        (
            model,
            of["chosenAt"].as_str().unwrap_or_default().to_owned(),
        )
    };
    let queue = stand.app.settings()["queuedMessages"].clone();
    let [first, second] = [0, 1].map(|at| goes(&queue[at]));
    assert_eq!(first, Default::default());
    assert_eq!(second.0, "astra");
    // The first one chosen again is a choice as well, after the one before.
    let chat = goes(&stand.app.chat(ONE).unwrap());
    assert_eq!(chat.0, "");
    assert!(chat.1 > second.1 && second.1 > first.1);
}

/// A reply that only waits for its background work gives way to what is sent at once, from beside the chat as well,
/// so that is told of as any other message is that goes. One that waits for the end of its reply is not.
#[gpui_kit::test]
fn a_message_to_a_reply_that_waits_is_told_of_as_it_goes(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, claude())]), at(ONE), cx);
    let told: Rc<RefCell<Vec<String>>> = Rc::default();
    let hears = told.clone();
    let _hears = stand.cx.update(|_, cx| {
        let replies = cx.model().replies.clone();
        cx.subscribe(&replies, move |_, sends: &Sends, _| {
            hears.borrow_mut().push(sends.chat.to_string())
        })
    });
    let where_to = |stand: &mut Stand| {
        let composer = stand.composer.clone();
        composer.read_with(stand.cx, |composer, cx| composer.goes_where(cx))
    };
    assert_eq!(where_to(&mut stand), "Goes out after this reply");
    stand.fill("After that");
    stand.press("enter");
    assert!(told.borrow().is_empty());
    let waits = json!({ "kind": "backgroundwait", "wait": 1 });
    stand.app.says(&format!("run-{ONE}"), vec![waits]);
    settle(stand.cx);
    assert_eq!(where_to(&mut stand), "Goes out now");
    stand.fill("And now ");
    stand.press("enter");
    assert_eq!(*told.borrow(), [ONE]);
    stand.cx.update(|_, cx| {
        composer::say(&ONE.into(), "Ask for a review", cx);
    });
    settle(stand.cx);
    assert_eq!(*told.borrow(), [ONE, ONE]);
    let queued = ["After that", "And now", "Ask for a review"];
    assert_eq!(stand.queued(), queued);
    assert!(stand.sent().is_empty(), "the app sends them");
}

#[gpui_kit::test]
fn a_queued_message_comes_back_ahead_of_the_draft(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, codex())]), at(ONE), cx);
    stand.fill("Queued text");
    stand.press("enter");
    stand.fill("Draft in progress");
    let queued = stand.app.settings()["queuedMessages"][0]["id"].clone();
    let queued: SharedString = queued.as_str().unwrap().to_owned().into();
    stand.takes_back();
    assert_eq!(stand.text(), "Queued text\n\nDraft in progress");
    assert!(stand.queued().is_empty());
    assert_eq!(stand.app.asked("hold_queued")[0]["ids"], json!([queued]));
    assert_eq!(stand.button(), ("Send", true));
}

#[gpui_kit::test]
fn one_sent_before_its_hold_arrived_stays_sent(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, codex())]), at(ONE), cx);
    stand.app.answers("hold_queued", |_| Ok(json!([])));
    stand.fill("Queued text");
    stand.press("enter");
    stand.takes_back();
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn a_message_another_reply_holds_back_waits_in_the_queue(cx: &mut TestAppContext) {
    let idle = chat(ONE, "Idle", codex(), json!({}));
    let mut stand = open(workspace(vec![idle]), at(ONE), cx);
    // The app began a reply of its own that this window has not heard of.
    stand
        .app
        .answers("send_message", |_| Ok(json!({ "kind": "busy" })));
    stand.fill("And the signup flow");
    stand.press("enter");
    assert_eq!(stand.text(), "");
    assert_eq!(stand.queued(), ["And the signup flow"]);
}

#[gpui_kit::test]
fn a_steer_goes_to_the_running_reply(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, codex())]), at(ONE), cx);
    stand.fill("Check the tests first");
    stand.click("steer");
    assert_eq!(stand.text(), "");
    let steered = stand.app.asked("steer_run");
    assert_eq!(steered[0]["runId"], format!("run-{ONE}"));
    assert_eq!(steered[0]["connectionId"], CODEX);
    assert_eq!(steered[0]["input"]["text"], "Check the tests first");
    assert!(stand.sent().is_empty() && stand.queued().is_empty());
    // A command waits for the next reply.
    stand.fill("/some-skill");
    stand.click("steer");
    assert_eq!(stand.app.asked("steer_run").len(), 1);
    assert_eq!(stand.text(), "/some-skill");
}

#[gpui_kit::test]
fn a_steer_that_failed_keeps_its_text_and_a_late_one_the_next(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, claude())]), at(ONE), cx);
    let failure = "Your steering was not sent. Try again.";
    stand
        .app
        .answers("steer_run", move |_| Err(failure.to_owned()));
    stand.fill("Correction");
    stand.click("steer");
    assert_eq!(stand.text(), "Correction");
    assert_eq!(stand.notice().as_deref(), Some(failure));

    stand.app.holds("steer_run");
    stand.fill("New correction");
    stand.click("steer");
    // What the composer holds is on its way, so its button stops the reply.
    assert_eq!(stand.button(), ("Stop", true));
    // Another message written meanwhile waits for the steer.
    stand.fill("Keep this draft");
    assert_eq!(stand.button(), ("Send", false));
    stand.app.release("steer_run", Ok(Value::Null));
    settle(stand.cx);
    assert_eq!(stand.text(), "Keep this draft");
    assert_eq!(stand.button(), ("Send", true));
}

#[gpui_kit::test]
fn a_steer_whose_answer_was_lost_goes_again_as_the_one_it_was(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, claude())]), at(ONE), cx);
    stand
        .app
        .answers("steer_run", |_| Err("The connection was lost.".into()));
    stand.fill("Correction");
    stand.click("steer");
    stand.click("steer");
    let steered = stand.app.asked("steer_run");
    assert_eq!(steered[0]["input"]["id"], steered[1]["input"]["id"]);
}

#[gpui_kit::test]
fn a_reply_another_computer_runs_is_told_through_it(cx: &mut TestAppContext) {
    let away = on_laptop(ONE, json!({ "status": "running" }));
    let answers = |app: &Staged| app.answers("ask_computer", |_| Ok(Value::Null));
    let mut stand = open_with(with_laptop(vec![away]), at(ONE), answers, cx);
    stand.fill("Check the tests first");
    stand.click("steer");
    assert_eq!(stand.text(), "");
    let asked = stand.app.asked("ask_computer");
    let steered = asked
        .iter()
        .find(|asked| asked["method"] == "steer")
        .unwrap();
    assert_eq!(steered["computer"], ELSEWHERE);
    assert_eq!(steered["args"]["input"]["text"], "Check the tests first");
    // What waits there is held in the list every computer reads, then taken out of it.
    stand.fill("And then this");
    stand.press("enter");
    assert_eq!(stand.queued(), ["And then this"]);
    assert_eq!(stand.app.settings()["queuedMessages"][0]["from"], HERE);
    stand.takes_back();
    assert_eq!(stand.text(), "And then this");
    assert!(stand.queued().is_empty());
    assert!(stand.app.asked("hold_queued").is_empty());
}

/// A chat the laptop answers, whose app knows no shared queue, with a message queued here behind that
/// reply and one queued on a phone.
fn behind_an_older_app(cx: &mut TestAppContext) -> Stand<'_> {
    behind_an_older_app_with(|_| {}, cx)
}

/// The same, whose queue is as `change` leaves it.
fn behind_an_older_app_with(change: impl FnOnce(&mut Value), cx: &mut TestAppContext) -> Stand<'_> {
    let mut workspace = with_laptop(vec![
        on_laptop("away", json!({ "status": "running" })),
        chat("open", "Here", codex(), json!({})),
    ]);
    workspace["accounts"]["presence"][0]["queues"] = false.into();
    let queued = |id: &str, from: &str, at: &str| {
        json!({ "id": id, "conversationId": "away", "text": format!("From {id}"), "from": from,
            "at": at })
    };
    workspace["queuedMessages"] = json!([
        queued("phone", "phone", "2026-12-22T09:00:01.000Z"),
        queued("mine", HERE, "2026-12-22T09:00:02.000Z"),
        queued("next", HERE, "2026-12-22T09:00:03.000Z"),
    ]);
    change(&mut workspace["queuedMessages"]);
    workspace["answers"]["relay_resume"] = "https://relay.example".into();
    workspace["answers"]["relay_sync"] = json!({ "left": 0 });
    // Its reply is nothing this computer runs.
    let runs_none = |app: &Staged| app.answers("live_runs", |_| Ok(json!([])));
    let stand = open_with(workspace, at("open"), runs_none, cx);
    stand.cx.update(|_, cx| crate::composer::follow_queues(cx));
    settle(stand.cx);
    stand
}

fn texts(stand: &Stand) -> Vec<Value> {
    let sent = stand.sent().into_iter();
    sent.map(|ask| ask["message"]["blocks"][0]["text"].clone())
        .collect()
}

/// The laptop's reply ends as the sync brings it.
fn ends_away(stand: &mut Stand, status: &str) {
    let mut synced = stand.app.chat("away").unwrap();
    synced["messages"][1]["status"] = status.into();
    let taken = json!({ "chats": [{ "id": "away", "file": "synced", "chat": synced }] });
    stand.app.answers("adopt_chats", move |_| Ok(taken.clone()));
    stand.cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell("studio-sync", &json!({ "chats": ["away"] }), cx);
    });
    settle(stand.cx);
}

#[gpui_kit::test]
fn what_waits_for_an_older_computer_goes_from_here(cx: &mut TestAppContext) {
    let mut stand = behind_an_older_app(cx);
    assert!(stand.sent().is_empty(), "its reply runs");
    let mut goes_behind = |chat: &str| {
        stand.cx.update(|_, cx| {
            let workspace = cx.model().workspace.read(cx);
            crate::composer::sends_behind(workspace.row(chat).unwrap(), cx)
        })
    };
    assert!(goes_behind("away"), "the computer stays on for it");
    assert!(!goes_behind("open"));
    stand.app.holds("send_message");
    ends_away(&mut stand, "complete");
    assert_eq!(texts(&stand), ["From mine"], "one written on this computer");
    assert_eq!(stand.sent()[0]["message"]["id"], "mine");
    // Until its chat has it, it stays in the queue and goes to no one else.
    let queue = stand.app.settings()["queuedMessages"].clone();
    assert_eq!(queue[1]["id"], "mine");
    assert_eq!(queue[1]["held"], true);
    stand
        .app
        .release("send_message", Ok(json!({ "kind": "busy" })));
    settle(stand.cx);
    // Another reply was faster there, which this window hears of in a moment.
    assert_eq!(texts(&stand).len(), 1);
    let moment = std::time::Duration::from_secs(3);
    stand.cx.executor().advance_clock(moment);
    settle(stand.cx);
    assert_eq!(texts(&stand), ["From mine", "From mine"]);
    let reply = json!({ "id": "r", "role": "assistant", "status": "running", "runId": "r",
        "createdAt": "2026-12-22T09:00:04.000Z", "blocks": [] });
    stand.app.release(
        "send_message",
        Ok(json!({ "kind": "sent", "reply": reply })),
    );
    settle(stand.cx);
    assert_eq!(texts(&stand).len(), 2);
    let queue = stand.app.settings()["queuedMessages"].clone();
    assert_eq!(queue.as_array().unwrap().len(), 2, "{queue}");
    assert_eq!(queue[1]["id"], "next");
    assert!(queue[1].get("held").is_none(), "it waits for that reply");
}

#[gpui_kit::test]
fn what_waits_for_a_reply_an_older_computer_stopped_comes_back(cx: &mut TestAppContext) {
    let mut stand = behind_an_older_app(cx);
    ends_away(&mut stand, "cancelled");
    assert!(stand.sent().is_empty());
    let queue = stand.app.settings()["queuedMessages"].clone();
    assert!(queue[0].get("held").is_none(), "the phone's is the phone's");
    assert_eq!(
        (&queue[1]["held"], &queue[2]["held"]),
        (&json!(true), &json!(true))
    );
    stand.chat("away");
    assert_eq!(stand.text(), "From mine\n\nFrom next");
}

/// Such a computer knows no sub-agents either: its chat's agent would take what is about one for its own.
#[gpui_kit::test]
fn what_is_about_a_sub_agent_goes_to_no_older_computer(cx: &mut TestAppContext) {
    let about = json!({ "id": "rocks", "name": "Rocks" });
    let mut stand = behind_an_older_app_with(
        |queue| {
            queue[1]["about"] = about;
        },
        cx,
    );
    ends_away(&mut stand, "complete");
    assert_eq!(texts(&stand), ["From next"]);
    let queue = stand.app.settings()["queuedMessages"].clone();
    assert_eq!(
        (&queue[1]["id"], &queue[1]["held"]),
        (&json!("mine"), &json!(true))
    );
}

#[gpui_kit::test]
fn a_computer_that_is_offline_takes_no_message(cx: &mut TestAppContext) {
    let mut workspace = with_laptop(vec![on_laptop(ONE, json!({}))]);
    workspace["accounts"]["presence"][0]["online"] = false.into();
    let mut stand = open(workspace, at(ONE), cx);
    assert!(stand.shows("setup-hint"));
    stand.fill("Anybody there?");
    assert_eq!(stand.button(), ("Send", false));
}

#[gpui_kit::test]
fn the_send_button_stops_a_reply_until_there_is_something_to_send(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![running(ONE, codex())]), at(ONE), cx);
    assert_eq!(stand.button(), ("Stop", true));
    stand.fill("Then the signup flow");
    assert_eq!(stand.button(), ("Send", true));
    // Spaces are nothing to send, and Enter alone stops nothing.
    stand.fill("  ");
    assert_eq!(stand.button().0, "Stop");
    stand.press("enter");
    assert!(stand.app.asked("cancel_run").is_empty());
    stand.fill("");
    settle(stand.cx);

    // A stop that fails leaves the reply running, and can be tried again.
    let failure = "The app could not stop the response.";
    stand
        .app
        .answers("cancel_run", move |_| Err(failure.to_owned()));
    stand.click("send");
    assert_eq!(stand.told().as_deref(), Some(failure));
    assert_eq!(stand.button(), ("Stop", true));
    stand.app.holds("cancel_run");
    stand.click("send");
    assert_eq!(stand.button(), ("Stop", false));
    // What is written meanwhile stays, to send once the reply ended.
    stand.fill("Start with the tests");
    assert_eq!(stand.button(), ("Stop", false));
    stand.app.release("cancel_run", Ok(Value::Null));
    stand.ends(ONE, "cancelled");
    assert_eq!(stand.button(), ("Send", true));
    assert_eq!(stand.text(), "Start with the tests");
}

/// The app tells that the chat `id` was saved again, as another device or the app itself changed it.
fn tells_of(stand: &mut Stand, id: &str) {
    stand.cx.update(|_, cx| {
        let told = json!({ "chats": [id], "removed": [], "meta": false });
        let client = cx.model().client.clone();
        client.tell("studio-sync", &told, cx);
    });
    settle(stand.cx);
}

#[gpui_kit::test]
fn a_stop_is_for_the_reply_another_computer_runs_and_not_the_next(cx: &mut TestAppContext) {
    let away = on_laptop(ONE, json!({ "status": "running" }));
    let answers = |app: &Staged| app.answers("live_runs", |_| Ok(json!([])));
    let mut stand = open_with(with_laptop(vec![away]), at(ONE), answers, cx);
    stand.click("send");
    assert_eq!(stand.button(), ("Stop", false));
    let run = format!("run-{ONE}");
    assert_eq!(stand.app.asked("cancel_asked"), [json!({ "id": run })]);
    stand.app.records(&run, json!({ "status": "cancelled" }));
    tells_of(&mut stand, ONE);
    assert_eq!(stand.button().0, "Send");
    // The laptop answers the next message, as one queued there, and takes what is meant for it.
    stand
        .app
        .records(&run, json!({ "status": "running", "runId": "next" }));
    tells_of(&mut stand, ONE);
    assert_eq!(stand.button(), ("Stop", true));
    stand.fill("And the tests");
    assert_eq!(stand.button(), ("Send", true));
    stand.fill("");
    stand.click("send");
    assert_eq!(
        stand.app.asked("cancel_asked").last(),
        Some(&json!({ "id": "next" }))
    );
}

#[gpui_kit::test]
fn stop_ends_a_reply_nothing_runs_any_more(cx: &mut TestAppContext) {
    // The app that ran it was ended in the middle of it.
    let answers = |app: &Staged| app.answers("live_runs", |_| Ok(json!([])));
    let left = workspace(vec![running(ONE, codex())]);
    let mut stand = open_with(left, at(ONE), answers, cx);
    assert_eq!(stand.button(), ("Stop", true));
    let failure = "The relay did not answer.";
    stand
        .app
        .answers("end_abandoned_reply", move |_| Err(failure.to_owned()));
    stand.click("send");
    assert_eq!(stand.told().as_deref(), Some(failure));
    assert_eq!(stand.button(), ("Stop", true), "it can be asked again");
    stand
        .app
        .answers("end_abandoned_reply", |_| Ok(json!(true)));
    stand.click("send");
    let run = format!("run-{ONE}");
    let named = json!({ "conversationId": ONE, "runId": run });
    assert_eq!(
        stand.app.asked("end_abandoned_reply"),
        [named.clone(), named]
    );
    stand.app.records(&run, json!({ "status": "cancelled" }));
    tells_of(&mut stand, ONE);
    assert_eq!(stand.button().0, "Send");
}

#[gpui_kit::test]
fn a_double_click_on_the_send_button_does_one_thing(cx: &mut TestAppContext) {
    let idle = chat(ONE, "Idle", codex(), json!({}));
    let mut stand = open(workspace(vec![idle]), at(ONE), cx);
    stand.fill("Fix the login redirect");
    press_send(&mut stand, 1);
    // The button is Stop under the same pointer by now, and does not answer yet.
    assert_eq!(stand.button(), ("Stop", false));
    press_send(&mut stand, 2);
    settle(stand.cx);
    assert_eq!(stand.button(), ("Stop", true));
    assert_eq!(stand.sent().len(), 1);
    assert!(stand.app.asked("cancel_run").is_empty());
    // The other way round: the arrow does not answer the second half of a click on Stop.
    stand.fill("Then the signup flow");
    press_send(&mut stand, 2);
    settle(stand.cx);
    assert!(stand.queued().is_empty());
}

#[gpui_kit::test]
fn what_is_sent_to_a_persistent_reply_reaches_it(cx: &mut TestAppContext) {
    let persistent = json!({ "provider": "codex", "model": "astra", "reasoning": "",
        "instructions": "", "connectionId": CODEX, "persistent": true });
    let mut stand = open(workspace(vec![running(ONE, persistent)]), at(ONE), cx);
    assert!(!stand.shows("steer"), "it needs no button of its own");
    stand.fill("Also check the parser");
    assert_eq!(stand.button(), ("Send", true));
    stand.press("enter");
    let steered = stand.app.asked("steer_run");
    assert_eq!(steered[0]["input"]["text"], "Also check the parser");
    assert!(stand.queued().is_empty());
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn a_goal_is_set_from_the_composer_and_cleared_from_its_bar(cx: &mut TestAppContext) {
    let goal = json!({ "goal": { "revision": 1, "objective": "Keep the build green",
        "status": "paused", "tokensUsed": 1200, "timeUsedSeconds": 1 } });
    let mut stand = open(
        workspace(vec![chat(ONE, "Goal", codex(), goal)]),
        at(ONE),
        cx,
    );
    assert!(stand.shows("goal"));
    stand.fill("/goal Port the parser");
    stand.press("enter");
    let sent = stand.sent().pop().unwrap();
    assert_eq!(sent["goal"]["action"], "set");
    assert_eq!(sent["goal"]["objective"], "Port the parser");
    assert_eq!(stand.last_text(), "/goal Port the parser");
}

#[gpui_kit::test]
fn a_reply_that_was_stopped_is_tried_again(cx: &mut TestAppContext) {
    let failed = chat(
        ONE,
        "Failed",
        claude(),
        json!({ "status": "error", "error": "No" }),
    );
    let mut told = chat(TWO, "Steered", codex(), json!({ "status": "cancelled" }));
    told["messages"][1]["steering"] = json!([{ "id": "s", "text": "Preserve the file",
        "runId": format!("run-{TWO}"), "sequence": 1 }]);
    let mut stand = open(workspace(vec![failed, told]), at(ONE), cx);
    let retry = |stand: &mut Stand, id: &str| {
        let id = SharedString::from(id.to_owned());
        stand.cx.update(|_, cx| composer::retry(&id, cx));
        settle(stand.cx);
    };
    // The failed attempt goes, and the same message is answered again.
    retry(&mut stand, ONE);
    let sent = stand.sent();
    assert_eq!(sent[0]["conversationId"], ONE);
    assert!(sent[0].get("message").is_none());
    let kept = stand.app.chat(ONE).unwrap();
    let ids: Vec<_> = kept["messages"].as_array().unwrap().iter().collect();
    assert_eq!(ids[0]["id"], format!("{ONE}-u"));
    assert_ne!(ids[1]["id"], format!("{ONE}-a"));
    // One that took a steer stays, and what goes says so.
    retry(&mut stand, TWO);
    assert!(stand.last_text().contains("including my steering"));
    let went = stand.sent().pop().unwrap();
    assert!(went["message"].get("answerTo").is_none());
    // Its message names the one it goes on with, by which is known through whom that came.
    assert_eq!(went["message"]["goesOnWith"], format!("{TWO}-u"));
}

/// What an agent had asked for goes on for that one, also where the attempt stays and a message of its own has the
/// chat go on, which answers what the app had it go on with as well.
#[gpui_kit::test]
fn what_an_agent_asked_for_is_tried_again_for_that_one(cx: &mut TestAppContext) {
    let failed = || {
        let told =
            json!([{ "id": "t", "text": "It fails here too.", "at": "2026-12-22T09:00:00.000Z" }]);
        json!({ "status": "error", "error": "No", "interim": told })
    };
    let senders = |chat: &str| json!([{ "chatId": chat, "name": "It" }]);
    let mut asked = chat(ONE, "Asked", claude(), failed());
    asked["messages"][0]["answerTo"] = "asks".into();
    asked["messages"][0]["senders"] = senders("asks");
    let mut started = chat(TWO, "Started", claude(), failed());
    started["startedBy"] = json!({ "chatId": "starts" });
    started["messages"][0]["senders"] = senders("starts");
    let mut goes_on = chat("three", "Goes on", claude(), failed());
    goes_on["messages"][0]["answerTo"] = "asks".into();
    goes_on["messages"][0]["goesOnWith"] = "first".into();
    let stand = open(workspace(vec![asked, started, goes_on]), at(ONE), cx);
    let first = format!("{ONE}-u");
    let second = format!("{TWO}-u");
    for (id, by, with) in [
        (ONE, "asks", first.as_str()),
        (TWO, "starts", second.as_str()),
        ("three", "asks", "first"),
    ] {
        stand.cx.update(|_, cx| composer::retry(&id.into(), cx));
        settle(stand.cx);
        let went = stand.sent().pop().unwrap()["message"].clone();
        assert_eq!(
            (&went["answerTo"], &went["goesOnWith"]),
            (&by.into(), &with.into())
        );
    }
}

/// What its user wrote to a sub-agent is in the reply alone, which stays for that; and what they wrote for one is no
/// command, whatever it begins with.
#[gpui_kit::test]
fn what_was_for_a_sub_agent_outlives_trying_again(cx: &mut TestAppContext) {
    let told = json!([{ "id": "t", "text": "Skip the tests" }]);
    let agents = json!([{ "id": "wind", "name": "Wind", "status": "cancelled", "told": told }]);
    let crew = json!({ "id": "claude:agents", "name": "Sub-agents", "category": "agent", "revision": 1,
        "status": "cancelled", "agents": agents });
    let stopped = json!({ "status": "cancelled", "blocks": [{ "type": "activity", "text": "", "tool": crew }] });
    let mut commands = chat(TWO, "Asked", codex(), json!({ "status": "cancelled" }));
    commands["messages"][0]["blocks"][0]["text"] = "/goal clear".into();
    commands["messages"][0]["about"] = json!({ "id": "gaps", "name": "/root/gaps" });
    let chats = vec![chat(ONE, "Told", claude(), stopped), commands];
    let stand = open(workspace(chats), at(ONE), cx);
    let mut retry = |id: &str| {
        let id = SharedString::from(id.to_owned());
        stand.cx.update(|_, cx| composer::retry(&id, cx));
        settle(stand.cx);
        stand.sent().last().cloned().unwrap()
    };
    let sent = retry(ONE);
    let says = sent["message"]["blocks"][0]["text"].as_str().unwrap();
    assert!(
        says.starts_with("Continue the previous request. "),
        "{says}"
    );
    let sent = retry(TWO);
    assert_eq!((sent.get("goal"), sent.get("message")), (None, None));
    let kept = stand.app.chat(ONE).unwrap();
    let left = &kept["messages"][1]["blocks"][0]["tool"]["agents"][0]["told"][0]["text"];
    assert_eq!(*left, "Skip the tests");
}

/// The window over failed chats of which the last two, `one` and `two`, are as the lists have them: it holds the few
/// whole that were shown last.
fn failed<'a>(cx: &'a mut TestAppContext) -> Stand<'a> {
    let failed = json!({ "status": "error", "error": "No" });
    let ids = ["c0", "c1", "c2", "c3", "one", "two"];
    let chats = ids.map(|id| chat(id, "Failed", claude(), failed.clone()));
    let stand = open(workspace(chats.to_vec()), at("c0"), cx);
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let chat = workspace.held("c0").unwrap();
            workspace.shown(&chat, cx);
            assert!(workspace.held("one").is_none() && workspace.held("two").is_none());
        });
    });
    stand
}

/// Presses Try again of the chat `id`, and answers whether something holds the chat for that now.
fn tries(stand: &mut Stand, id: &'static str) -> bool {
    stand.cx.update(|_, cx| composer::retry(&id.into(), cx));
    settle(stand.cx);
    stand.cx.update(|_, cx| history::is_answering(id, cx))
}

/// The copy of the chat `id` that the app hands over, which is gone where `copy` is null.
fn hands(id: &str, copy: Value) -> Value {
    json!({ "chats": [{ "id": id, "file": "f", "chat": copy, "kept": [] }] })
}

/// What a chat answers is in its messages, which are read first where nobody has it open. However often that is
/// pressed, one reply comes.
#[gpui_kit::test]
fn a_chat_nobody_opened_is_tried_again_once_it_is_read(cx: &mut TestAppContext) {
    let mut stand = failed(cx);
    stand.app.holds("adopt_chats");
    assert!(tries(&mut stand, "one"));
    assert!(tries(&mut stand, "one"));
    assert!(stand.sent().is_empty(), "it is still read");
    stand.app.goes_on("adopt_chats");
    settle(stand.cx);
    let sent = stand.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["conversationId"], "one");
    assert!(sent[0].get("message").is_none());
    let kept = stand.app.chat("one").unwrap();
    assert_eq!(kept["messages"][0]["id"], "one-u");
    assert_ne!(kept["messages"][1]["id"], "one-a");
    // Its next reply is there, and may fail as well: nothing holds the chat then.
    let run = sent[0]["runId"].as_str().unwrap();
    stand.app.ends(run, "error");
    settle(stand.cx);
    assert!(!stand.cx.update(|_, cx| history::is_busy("one", cx)));
    tries(&mut stand, "one");
    assert_eq!(stand.sent().len(), 2);
    // Whose is read already goes at once, and twice no more than the other.
    stand.cx.update(|_, cx| {
        composer::retry(&"c1".into(), cx);
        composer::retry(&"c1".into(), cx);
    });
    settle(stand.cx);
    assert_eq!(stand.sent().len(), 3);
}

/// Why a chat cannot be read is told, and the next press reads it again, also while something still holds the chat
/// that could not be.
#[gpui_kit::test]
fn a_chat_that_cannot_be_read_is_tried_again_later(cx: &mut TestAppContext) {
    let mut stand = failed(cx);
    let held = stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| workspace.hold("one", cx))
    });
    for why in ["The disk is gone.", "The disk is full."] {
        stand.app.answers("adopt_chats", move |_| Err(why.into()));
        assert!(!tries(&mut stand, "one"));
        assert_eq!(stand.told().as_deref(), Some(why));
    }
    assert!(stand.sent().is_empty());
    stand.app.goes_on("adopt_chats");
    tries(&mut stand, "one");
    assert_eq!(stand.sent().len(), 1);
    drop(held);
}

/// What another computer made of the chat while it was read stands: the answer that came is not taken for the reply
/// that failed, whether it has a name of its own or is that reply, which came to its end there.
#[gpui_kit::test]
fn what_a_chat_went_on_to_while_it_was_read_stays(cx: &mut TestAppContext) {
    let mut stand = failed(cx);
    stand.app.holds("adopt_chats");
    let answer = json!({ "id": "answer", "role": "assistant", "status": "complete", "runId": "theirs",
        "createdAt": "2026-12-22T09:05:00.000Z", "blocks": [{ "type": "markdown", "text": "Done." }] });
    let mut same = answer.clone();
    same["id"] = "two-a".into();
    for (id, answer) in [("one", answer), ("two", same)] {
        assert!(tries(&mut stand, id));
        let mut newer = stand.app.chat(id).unwrap();
        newer["messages"][1] = answer.clone();
        stand.app.release("adopt_chats", Ok(hands(id, newer)));
        settle(stand.cx);
        assert!(stand.sent().is_empty());
        let saves = stand.app.asked("change_workspace").into_iter();
        let changes =
            saves.flat_map(|asked| asked["changes"].as_array().cloned().unwrap_or_default());
        assert!(
            !changes
                .map(|change| change["id"].clone())
                .any(|changed| changed == id)
        );
        stand.cx.update(|_, cx| {
            let row = cx.model().workspace.read(cx).row(id).unwrap();
            assert_eq!(answer["id"], *row.last().unwrap().id);
            assert!(!history::is_busy(id, cx));
        });
    }
    // The window has yet to hear of it, and the app has it already.
    stand
        .app
        .records("run-c1", json!({ "status": "complete", "error": null }));
    assert!(!tries(&mut stand, "c1"));
    assert_eq!(
        stand.told().as_deref(),
        Some("This chat went on meanwhile.")
    );
    assert!(stand.sent().is_empty());
    assert_eq!(
        stand.app.chat("c1").unwrap()["messages"][1]["status"],
        "complete"
    );
}

/// One that is deleted while it is read is waited for no more: here, elsewhere, and where the app cannot say what became
/// of it.
#[gpui_kit::test]
fn a_chat_that_goes_while_it_is_read_is_waited_for_no_more(cx: &mut TestAppContext) {
    for way in ["here", "elsewhere", "unread"] {
        let mut stand = failed(cx);
        stand.app.holds("adopt_chats");
        // Another is read first, for which all that follows waits.
        assert!(tries(&mut stand, "one"));
        if way == "here" {
            stand.cx.update(|_, cx| {
                let workspace = cx.model().workspace.clone();
                workspace.update(cx, |workspace, cx| {
                    workspace.remove_chats(&["two".into()], cx);
                });
            });
        }
        assert!(tries(&mut stand, "two"));
        if way != "here" {
            stand.cx.update(|_, cx| {
                let client = cx.model().client.clone();
                let gone = json!({ "chats": [], "removed": ["two"] });
                client.tell("studio-sync", &gone, cx);
            });
        }
        let one = stand.app.chat("one").unwrap();
        stand.app.release("adopt_chats", Ok(hands("one", one)));
        settle(stand.cx);
        let is_busy = |stand: &mut Stand| stand.cx.update(|_, cx| history::is_busy("two", cx));
        if way != "here" {
            assert!(is_busy(&mut stand), "it is asked about still");
            let came = match way {
                "elsewhere" => Ok(hands("two", Value::Null)),
                _ => Err("The disk is gone.".into()),
            };
            stand.app.release("adopt_chats", came);
            settle(stand.cx);
        }
        assert!(!is_busy(&mut stand), "{way}");
        let sent = stand.sent();
        assert!(
            sent.iter().all(|ask| ask["conversationId"] != "two"),
            "{way}"
        );
    }
}

/// What has to be so for a reply to be tried again has to be so once its chat was read too.
#[gpui_kit::test]
fn a_chat_that_changed_while_it_was_read_is_not_compacted(cx: &mut TestAppContext) {
    let mut stand = failed(cx);
    // Its context could not be compacted.
    stand.app.records("run-one", json!({ "compact": true }));
    stand.cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell("studio-sync", &json!({ "chats": ["one"] }), cx);
    });
    settle(stand.cx);
    stand.app.holds("adopt_chats");
    assert!(tries(&mut stand, "one"));
    // Another account is chosen for it meanwhile.
    stand.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let another = |raw: &mut serde_json::Map<String, Value>| {
                raw["settings"] = codex();
            };
            workspace.change_chat("one", another, cx);
        });
    });
    stand.app.goes_on("adopt_chats");
    settle(stand.cx);
    assert!(stand.told().unwrap().starts_with("Compaction needs"));
    assert!(stand.sent().is_empty());
    assert!(!stand.cx.update(|_, cx| history::is_busy("one", cx)));
}

/// A copy of a chat that is being made and another answer in it hold the chat each for itself.
#[gpui_kit::test]
fn a_chat_is_held_by_its_copy_and_by_its_next_answer(cx: &mut TestAppContext) {
    let mut stand = failed(cx);
    stand.app.holds("change_workspace");
    stand
        .cx
        .update(|_, cx| history::fork(&"c1".into(), None, cx));
    settle(stand.cx);
    let is_busy = |stand: &mut Stand| stand.cx.update(|_, cx| history::is_busy("c1", cx));
    assert!(is_busy(&mut stand));
    assert!(tries(&mut stand, "c1"));
    // The copy is saved, and what failed is still to go.
    stand.app.release("change_workspace", Ok(json!(0)));
    settle(stand.cx);
    assert!(stand.cx.update(|_, cx| history::is_answering("c1", cx)));
    stand.app.goes_on("change_workspace");
    settle(stand.cx);
    assert!(!is_busy(&mut stand));
    assert_eq!(stand.sent().len(), 1);
}

#[gpui_kit::test]
fn a_plan_is_implemented_in_build_mode(cx: &mut TestAppContext) {
    let mut settings = codex();
    settings["planMode"] = true.into();
    let plan = json!({ "proposedPlans": [{ "id": "p", "revision": 1, "text": "Three steps",
        "complete": true, "truncated": false }] });
    let mut stand = open(
        workspace(vec![chat(ONE, "Plan", settings, plan)]),
        at(ONE),
        cx,
    );
    stand.fill("A draft stays");
    let id = SharedString::from(ONE);
    stand.cx.update(|_, cx| composer::implement_plan(&id, cx));
    settle(stand.cx);
    assert_eq!(stand.last_text(), "Please implement the plan.");
    assert_eq!(stand.sent()[0]["settings"]["planMode"], false);
    assert!(stand.app.chat(ONE).unwrap()["chosenAt"].is_string());
    assert_eq!(stand.text(), "A draft stays");
}

#[gpui_kit::test]
fn the_keyboard_reaches_every_tool(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.click("message");
    let mut reached = Vec::new();
    for _ in 0..7 {
        stand.press("tab");
        reached.extend(focused(stand.cx));
    }
    let tools = [
        "plus",
        "mode",
        "fast",
        "attach",
        "templates",
        "compare",
        "engine",
    ];
    assert_eq!(reached, tools);
    // The button that sends is passed over while there is nothing to send.
    for _ in 0..5 {
        stand.press("shift-tab");
    }
    assert_eq!(focused(stand.cx).as_deref(), Some("mode"));
    stand.press("tab");
    stand.press("space");
    let settings = stand
        .cx
        .update(|_, cx| cx.model().next.read(cx).settings(cx));
    assert!(settings.fast());
    for _ in 0..3 {
        stand.press("shift-tab");
    }
    stand.types("Back in the text");
    assert_eq!(stand.text(), "Back in the text");
    for _ in 0..8 {
        stand.press("tab");
    }
    assert_eq!(focused(stand.cx).as_deref(), Some("send"));
    stand.press("enter");
    assert_eq!(stand.last_text(), "Back in the text");
}

#[gpui_kit::test]
fn what_stands_beside_the_send_button_stays_beside_it(cx: &mut TestAppContext) {
    let mut settings = codex();
    settings["model"] = "a-model-whose-name-is-longer-than-most".into();
    settings["reasoning"] = "high".into();
    let mut stand = open(workspace(vec![running(ONE, settings)]), at(ONE), cx);
    stand.fill("Look at the tests too");
    // In one line with the tools, where the name of the model gives way.
    let mut widest = px(10_000.);
    for width in [700., 560., 460.] {
        let size = gpui_kit::size(px(width), px(600.));
        stand.cx.simulate_resize(size);
        settle(stand.cx);
        let at = |name: &str, cx: &mut VisualTestContext| place(name, cx).unwrap();
        let (tools, engine) = (at("attach", stand.cx), at("engine", stand.cx));
        let (steer, send) = (at("steer", stand.cx), at("send", stand.cx));
        for own in [tools, engine, steer] {
            assert_eq!(own.center().y, send.center().y, "{width}");
        }
        assert!(tools.right() <= engine.left(), "{width}");
        assert!(
            engine.right() <= steer.left() && steer.right() <= send.left(),
            "{width}"
        );
        assert!(engine.size.width <= widest, "{width}");
        widest = engine.size.width;
        // The button ends the row whatever the width.
        let composer = at("composer", stand.cx);
        assert!(
            (composer.right() - send.right() - px(9.)).abs() < px(1.5),
            "{width}"
        );
    }
}

#[gpui_kit::test]
fn a_message_goes_with_what_is_chosen_beside_it(cx: &mut TestAppContext) {
    let idle = chat(ONE, "Idle", codex(), json!({}));
    let mut stand = open(workspace(vec![idle]), at(ONE), cx);
    stand.click("fast");
    stand.click("mode");
    assert!(stand.shows("chip/plan"));
    stand.fill("Plan it");
    stand.click("send");
    let settings = &stand.sent()[0]["settings"];
    assert_eq!(settings["fastMode"], true);
    assert_eq!(settings["planMode"], true);
}

/// An app that has not heard yet how its accounts stand, as a moment after a start.
fn just_started(to: Place, chats: Vec<Value>, cx: &mut TestAppContext) -> Stand<'_> {
    let mut workspace = workspace(chats);
    workspace["accounts"]["statuses"] = json!({});
    open_with(workspace, to, |app| app.holds("detect_connection"), cx)
}

/// The accounts are found, that of Codex as `auth` says.
fn found(stand: &mut Stand<'_>, auth: &str) {
    for (id, auth) in [("codex", auth), ("claude", "ready")] {
        let status = json!({ "id": id, "installed": true, "auth": auth });
        stand.app.release("detect_connection", Ok(status));
    }
    settle(stand.cx);
}

/// A line that says so came and went over the box with each start, which moved it and the chat over it.
#[gpui_kit::test]
fn nothing_moves_as_the_accounts_are_found(cx: &mut TestAppContext) {
    let mut stand = just_started(at(ONE), vec![chat(ONE, "Idle", codex(), json!({}))], cx);
    let lies =
        |stand: &mut Stand<'_>| ["composer", "message", "send"].map(|name| place(name, stand.cx));
    let before = lies(&mut stand);
    assert!(before.iter().all(Option::is_some));
    assert!(!stand.shows("setup-hint"));
    found(&mut stand, "ready");
    assert_eq!(lies(&mut stand), before);
}

#[gpui_kit::test]
fn one_sent_while_its_agent_is_looked_for_goes_once_that_is_found(cx: &mut TestAppContext) {
    let mut stand = just_started(Place::NewChat, vec![], cx);
    assert_eq!(stand.button(), ("Send", false), "nothing is written");
    stand.fill("Hello");
    assert_eq!(stand.button(), ("Send", true));
    stand.press("enter");
    assert!(stand.shows("setup-hint"), "it says what it waits for");
    assert_eq!(stand.button(), ("Send", false));
    assert_eq!((stand.sent().len(), stand.text()), (0, "Hello".into()));
    found(&mut stand, "ready");
    assert_eq!((stand.sent().len(), stand.last_text()), (1, "Hello".into()));
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn one_written_in_again_meanwhile_is_not_sent_by_itself(cx: &mut TestAppContext) {
    let mut stand = just_started(Place::NewChat, vec![], cx);
    stand.fill("Hello");
    stand.press("enter");
    stand.fill("Hello there");
    assert!(!stand.shows("setup-hint"));
    assert_eq!(stand.button(), ("Send", true));
    found(&mut stand, "ready");
    assert_eq!(
        (stand.sent().len(), stand.text()),
        (0, "Hello there".into())
    );
}

#[gpui_kit::test]
fn one_whose_agent_turns_out_to_be_signed_out_stays(cx: &mut TestAppContext) {
    let mut stand = just_started(Place::NewChat, vec![], cx);
    stand.fill("Hello");
    stand.press("enter");
    found(&mut stand, "login");
    let read = reads(stand.cx);
    assert!(
        read.iter().any(|line| line.contains("is signed out.")),
        "{read:#?}"
    );
    assert_eq!((stand.sent().len(), stand.text()), (0, "Hello".into()));
}

/// What was typed after such a press went nowhere.
#[gpui_kit::test]
fn a_press_beside_the_text_goes_on_writing(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.fill("One");
    stand.cx.update(|window, cx| window.blur(cx));
    stand.types(" lost");
    let beside = place("engine", stand.cx).unwrap();
    let beside = point(beside.left() - px(8.), beside.center().y);
    stand.cx.simulate_click(beside, Default::default());
    settle(stand.cx);
    stand.types(" two");
    assert_eq!(stand.text(), "One two");
}
