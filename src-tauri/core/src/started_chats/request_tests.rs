//! Each thing an agent asks of a chat stands by itself: whatever else that chat is asked and by whom, and whatever
//! their users take back, it comes to whom it is for, or to nobody. On the stage of any_chat_tests.rs.
use super::{
    any_chat_tests::{
        adds_a_third, answer, asked_as_it_replied, asked_of, asks, begins, broker, heard, last_run,
        looks, next, nothing, number, own, reply, stands_so, two, Agent, THIRD,
    },
    once_tests::{goes_on_apart, has_used},
    *,
};
use crate::{
    sends::tests::{answered, room, said, Played, Stage, Theater, ACCOUNT, CHAT, OTHER},
    usage::UsageState,
};

fn ask(chat: &str, words: &str) -> Value {
    json!({"chat": chat, "message": words, "answer_goes": "here"})
}
/// The agent that plays a reply.
fn of(theater: &Theater, playing: &Played) -> Agent {
    let chat = playing.request.conversation_id.as_deref().unwrap();
    Agent::of(&theater.app, chat, &playing.request.run_id)
}
/// Has an agent start a chat, whose first reply runs.
async fn starts(theater: &mut Theater, agent: &mut Agent) -> (String, Played) {
    let review = json!({"title": "Review of the diff", "message": "Review it."});
    agent.told("chat_start", review).await;
    let playing = theater.next().await;
    let id = playing.request.conversation_id.clone().unwrap();
    (id, playing)
}
/// A reply says this and ends.
async fn answers(theater: &Theater, playing: Played, words: &str) {
    let chat = playing.request.conversation_id.clone().unwrap();
    playing.says(words);
    playing.completes();
    theater.ends(&chat, "complete").await;
}
/// What the message says that a chat was asked or goes on with last.
fn last_asked(theater: &Theater, chat: &str) -> Value {
    let messages = theater.messages(chat);
    messages.into_iter().rfind(asks_it).unwrap()
}
fn asks_it(message: &Value) -> bool {
    message["role"] == "user"
}

// ---- Whom it is for ----------------------------------------------------------------------------------

#[tokio::test]
async fn a_chat_and_one_it_started_may_ask_each_other_in_turn() {
    let mut theater = Theater::open();
    let mut starter = two(&theater, false);
    let (review, playing) = starts(&mut theater, &mut starter).await;
    let first = last_asked(&theater, &review)["id"].clone();
    // It asks its starter as part of its work, which asks it back for that.
    let mut agent = of(&theater, &playing);
    agent.told("chat_message", ask(CHAT, "Which diff?")).await;
    let asked = next(&mut theater, CHAT).await;
    answers(&theater, playing, "I asked which.").await;
    let question = last_asked(&theater, CHAT);
    assert_eq!(
        (&question[ANSWER_TO], &question[NEEDED_FOR]),
        (&json!(review), &first)
    );
    let mut starter = of(&theater, &asked);
    let back = ask(&review, "Which do you see?");
    starter.told("chat_message", back).await;
    let back = next(&mut theater, &review).await;
    answers(&theater, asked, "I asked back.").await;
    // Each waits for what the other has yet to say, and nobody for himself.
    nothing(&mut theater).await;
    answers(&theater, back, "That of 2.0.").await;
    let goes_on = next(&mut theater, CHAT).await;
    let came = last_asked(&theater, CHAT);
    assert_eq!(
        (&came[ANSWER_TO], &came[GOES_ON_WITH]),
        (&json!(review), &question["id"])
    );
    answers(&theater, goes_on, "Review that one.").await;
    let goes_on = next(&mut theater, &review).await;
    let came = last_asked(&theater, &review);
    assert_eq!(
        (&came[ANSWER_TO], &came[GOES_ON_WITH]),
        (&json!(CHAT), &first)
    );
    answers(&theater, goes_on, "Two bugs.").await;
    let told = next(&mut theater, CHAT).await;
    let words = told.texts().last().unwrap().to_string();
    assert!(
        words.ends_with("Its reply:\n\nI asked which.\n\nTwo bugs."),
        "{words}"
    );
    assert!(last_asked(&theater, CHAT).get(ANSWER_TO).is_none());
    answers(&theater, told, "Two bugs are left.").await;
    heard(&theater).await;
    nothing(&mut theater).await;
}

#[tokio::test]
async fn what_its_starter_answers_a_chat_is_for_whom_that_one_asked_it() {
    let mut theater = Theater::open();
    let mut starter = two(&theater, true);
    let (review, playing) = starts(&mut theater, &mut starter).await;
    answers(&theater, playing, "Two bugs.").await;
    starter.told("chat_wait", json!({})).await;
    stands_so(&theater, CHAT, |own| {
        reply(own)["status"] = "complete".into()
    });
    // Its own user has it ask the chat that started it.
    let theirs = theater.sends(&review, "Which color?").await;
    let wish = last_asked(&theater, &review)["id"].clone();
    let mut agent = of(&theater, &theirs);
    agent.told("chat_message", ask(CHAT, "Which color?")).await;
    let asked = next(&mut theater, CHAT).await;
    answers(&theater, theirs, "I asked.").await;
    answers(&theater, asked, "Blue.").await;
    let goes_on = next(&mut theater, &review).await;
    let came = last_asked(&theater, &review);
    assert_eq!(
        (&came["senders"][0]["chatId"], &came[GOES_ON_WITH]),
        (&json!(CHAT), &wish)
    );
    assert_eq!(works_for(&theater.chat(&review), &came), None);
    answers(&theater, goes_on, "It is blue.").await;
    // That is the user's there, and no news of its starter's.
    nothing(&mut theater).await;
    heard(&theater).await;
}

#[tokio::test]
async fn each_message_names_the_chats_through_whose_agents_it_came() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    let through = |theater: &Theater, chat: &str| last_asked(theater, chat)[ASKED_THROUGH].clone();
    // What it writes there is for the user, and that one's agent has others do more for it.
    first.told("chat_message", asks("there")).await;
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(through(&theater, OTHER), json!([CHAT]));
    let wish = last_asked(&theater, OTHER)["id"].clone();
    let mut second = of(&theater, &playing);
    let (review, reviews) = starts(&mut theater, &mut second).await;
    assert_eq!(through(&theater, &review), json!([OTHER, CHAT]));
    second.told("chat_message", ask(THIRD, "Which one?")).await;
    let third = next(&mut theater, THIRD).await;
    assert_eq!(through(&theater, THIRD), json!([OTHER, CHAT]));
    answers(&theater, playing, "I asked both.").await;
    answers(&theater, reviews, "Two bugs.").await;
    let goes_on = next(&mut theater, OTHER).await;
    let came = last_asked(&theater, OTHER);
    assert_eq!(
        (&came[ASKED_THROUGH], &came[GOES_ON_WITH]),
        (&json!([CHAT]), &wish)
    );
    third.stops();
    theater.ends(THIRD, "cancelled").await;
    goes_on.completes();
    theater.ends(OTHER, "complete").await;
    // What a chat has done for its own user came through nobody.
    let theirs = theater.sends(OTHER, "And now?").await;
    let mut second = of(&theater, &theirs);
    second.told("chat_message", ask(THIRD, "Which now?")).await;
    let third = next(&mut theater, THIRD).await;
    assert_eq!(through(&theater, THIRD), json!([OTHER]));
    answers(&theater, theirs, "I asked.").await;
    answers(&theater, third, "The red one.").await;
    next(&mut theater, OTHER).await.completes();
    assert_eq!(through(&theater, OTHER), json!([]));
    // A step of a workflow names that one.
    theater.ends(OTHER, "complete").await;
    let (app, workflow) = (theater.app.clone(), uuid::Uuid::new_v4().to_string());
    let named = workflow.clone();
    let sent = crate::panics::spawn_blocking_tokio(move || {
        supervisor::host(&app).send(OTHER, "Report.", Some(&named))
    });
    sent.await.unwrap().unwrap();
    next(&mut theater, OTHER).await.completes();
    assert_eq!(through(&theater, OTHER), json!([workflow]));
}

#[tokio::test]
async fn a_reply_says_itself_what_it_answers_until_its_chat_has_that() {
    for replies in [false, true] {
        says_itself_what_it_answers(replies).await;
    }
}
/// Whether the chat it asks `replies` or rests.
async fn says_itself_what_it_answers(replies: bool) {
    let mut theater = Theater::open();
    two(&theater, false);
    let mut drawing = answered("I draw.");
    if replies {
        drawing["status"] = "running".into();
    }
    adds_a_third(&theater, &[said("Draw it"), drawing]);
    stands_so(&theater, OTHER, |own| own["archived"] = false.into());
    // Another computer has this one run a reply to what the first chat's agent asked there, of which the chat has
    // yet to come here.
    let mut asked = said("Did it fail there too?");
    asked["senders"] = json!([{"chatId": CHAT, "name": "Fix the scrollbar"}]);
    asked[ANSWER_TO] = CHAT.into();
    asked[NEEDED_FOR] = theater.messages(CHAT)[0]["id"].clone();
    asked[ASKED_THROUGH] = json!([CHAT]);
    let its = answered("I ask the icon's chat.");
    let run = text(&its, "runId").unwrap();
    let request = json!({
        "runId": run, "conversationId": OTHER, "messages": [],
        "agent": {"provider": "claude", "model": "", "instructions": ""},
        "answers": without_words(&json!({}), &asked),
    });
    super::begins(&theater.app, &serde_json::from_value(request).unwrap());
    let mut second = Agent::of(&theater.app, OTHER, run);
    let its_run = last_run(&theater, THIRD);
    let runs = [(run, OTHER), (&*its_run, THIRD)];
    let broker = replies.then(|| broker(&theater, &runs));
    second.told("chat_message", ask(THIRD, "Which one?")).await;
    if let Some(broker) = broker {
        let asked = number(&broker.deliver(THIRD).unwrap());
        broker.run_ended(run);
        let mut third = Agent::of(&theater.app, THIRD, &its_run);
        let blue = answer(OTHER, "The blue one.", asked);
        third.told("chat_message", blue).await;
    } else {
        let third = next(&mut theater, THIRD).await;
        let wrote = last_asked(&theater, THIRD);
        assert_eq!(
            (&wrote[NEEDED_FOR], &wrote[ASKED_THROUGH]),
            (&asked["id"], &json!([OTHER, CHAT]))
        );
        answers(&theater, third, "The blue one.").await;
    }
    // What came of that goes on once the chat has what it is for.
    nothing(&mut theater).await;
    let coming = |theater: &Theater| lock(&theater.app.state::<StartedChats>().coming).len();
    assert_eq!(coming(&theater), 1);
    stands_so(&theater, OTHER, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([asked.clone(), its.clone()]);
    });
    let goes_on = next(&mut theater, OTHER).await;
    let came = last_asked(&theater, OTHER);
    assert_eq!(
        (&came[ANSWER_TO], &came[GOES_ON_WITH]),
        (&json!(CHAT), &asked["id"])
    );
    let is_there = |theater: &Theater| coming(theater) == 0;
    theater.until("let go of it", is_there).await;
    answers(&theater, goes_on, "It is the blue one.").await;
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(words.ends_with("It is the blue one."), "{words}");
    woken.completes();
}

/// A limit that was read a while ago refuses no chat that has room by now, one its agent starts or started.
#[tokio::test]
async fn a_chat_its_agent_starts_goes_by_what_its_account_has_left_now() {
    let mut theater = Theater::open();
    let mut starter = two(&theater, true);
    has_used(&theater, 100.0, 10.0);
    let (review, playing) = starts(&mut theater, &mut starter).await;
    answers(&theater, playing, "Two bugs.").await;
    has_used(&theater, 100.0, 10.0);
    let more = json!({"chat": review, "message": "And on 2.0?"});
    starter.told("chat_message", more.clone()).await;
    let playing = next(&mut theater, &review).await;
    answers(&theater, playing, "One more.").await;
    has_used(&theater, 10.0, 100.0);
    let said = starter.refused("chat_message", more.clone()).await;
    assert!(said.contains("is at its usage limit until"), "{said}");
    // One whose CLI does not answer is asked once, and goes by what was read before.
    has_used(&theater, 10.0, 10.0);
    let stage = theater.app.state::<Stage>();
    stage.usage.lock().unwrap().take();
    let asked = || stage.asked.load(std::sync::atomic::Ordering::SeqCst);
    let before = asked();
    starter.told("chat_message", more).await;
    assert_eq!(asked(), before + 1);
    next(&mut theater, &review).await.stops();
}

/// The account a chat would start on may be at its limit by now, which nobody knew before it was asked.
#[tokio::test]
async fn a_chat_its_agent_starts_takes_the_next_account_where_the_first_is_full() {
    const SECOND: &str = "b0000000-0000-4000-8000-00000000000c";
    let mut theater = Theater::open();
    let mut starter = two(&theater, true);
    let chats = theater.saved()["conversations"].as_array().unwrap().clone();
    let computer = theater.computer.clone();
    theater.save(&chats, |index| {
        let own = "d0000000-0000-4000-8000-00000000000c";
        let account = json!({"id": own, "name": "Home", "provider": "claude", "purpose": "personal"});
        let place = json!({"id": SECOND, "environmentId": computer, "accountId": own, "profile": "isolated"});
        let fleet = &mut index["fleet"];
        fleet["accounts"].as_array_mut().unwrap().push(account);
        fleet["connections"].as_array_mut().unwrap().push(place);
    });
    let sends = theater.app.state::<crate::sends::Sends>();
    sends.accounts.found("claude", Some(SECOND), true);
    sends.accounts.seen(SECOND, true, "ready");
    has_used(&theater, 10.0, 100.0);
    let usage = theater.app.state::<UsageState>();
    usage.read_as(SECOND, "", room(12.0));
    let (_, playing) = starts(&mut theater, &mut starter).await;
    let id = playing.request.conversation_id.clone().unwrap();
    assert_eq!(theater.chat(&id)["settings"]["connectionId"], SECOND);
    playing.stops();
}

#[tokio::test]
async fn what_a_started_chat_answers_another_agent_its_starter_reads_nothing_of() {
    let mut theater = Theater::open();
    let mut starter = two(&theater, true);
    let mut drawing = answered("I draw.");
    drawing["status"] = "running".into();
    adds_a_third(&theater, &[said("Draw it"), drawing]);
    let (review, playing) = starts(&mut theater, &mut starter).await;
    answers(&theater, playing, "Two bugs.").await;
    let read = starter.told("chat_wait", json!({})).await;
    assert!(read.ends_with("Two bugs."), "{read}");
    let mut other = Agent::of(&theater.app, THIRD, &last_run(&theater, THIRD));
    let theirs = ask(&review, "Which files did you read?");
    other.told("chat_message", theirs).await;
    let playing = next(&mut theater, &review).await;
    answers(&theater, playing, "Only a.ts.").await;
    looks(&theater).await;
    let said = starter.refused("chat_wait", json!({})).await;
    assert!(said.contains("you have heard from each"), "{said}");
    let read = starter.told("chat_read", json!({"chat": review})).await;
    assert!(
        read.contains("which you started,") && read.ends_with("Its reply:\n\nTwo bugs."),
        "{read}"
    );
    let read = other.told("chat_wait", json!({})).await;
    assert!(
        read.contains("which you wrote to,") && read.ends_with("Its reply:\n\nOnly a.ts."),
        "{read}"
    );
}

#[tokio::test]
async fn two_things_asked_of_one_chat_for_different_ends_come_back_apart() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let mut second = of(&theater, &playing);
    second.told("chat_message", ask(THIRD, "Which one?")).await;
    let third = next(&mut theater, THIRD).await;
    answers(&theater, playing, "I asked the icon's chat.").await;
    // Its user has it do something else before that one answered, for which it asks the same chat.
    let theirs = theater.sends(OTHER, "And the door?").await;
    answers(&theater, third, "The blue one.").await;
    let mut second = of(&theater, &theirs);
    second
        .told("chat_message", ask(THIRD, "Which color?"))
        .await;
    let third = next(&mut theater, THIRD).await;
    answers(&theater, third, "Green.").await;
    theirs.completes();
    goes_on_apart(&mut theater).await;
}

#[tokio::test]
async fn what_the_user_wants_of_a_chat_is_no_part_of_what_that_answers_an_agent() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    let mut drawing = answered("I draw.");
    drawing["status"] = "running".into();
    adds_a_third(&theater, &[said("Draw it"), drawing]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let runs = [playing.request.run_id.clone(), last_run(&theater, THIRD)];
    let broker = broker(&theater, &[(&runs[0], OTHER), (&runs[1], THIRD)]);
    let mut third = Agent::of(&theater.app, THIRD, &runs[1]);
    let wish = json!({"chat": OTHER, "message": "Go on with the icon.", "answer_goes": "there"});
    let said = third.told("chat_message", wish).await;
    assert!(
        said.ends_with(
            "answers another chat's agent now, and goes on with this once that reply has ended."
        ),
        "{said}"
    );
    // Nor does a look hand it over.
    nothing(&mut theater).await;
    assert!(broker.deliver(OTHER).is_none());
    playing.says("Yes.");
    broker.run_ended(&runs[0]);
    playing.completes();
    let mut went = [theater.next().await, theater.next().await];
    went.sort_by_key(|own| own.request.conversation_id.clone());
    let [woken, goes_on] = went;
    assert_eq!(goes_on.request.conversation_id.as_deref(), Some(OTHER));
    assert_eq!(goes_on.texts().last(), Some(&"Go on with the icon."));
    let wished = last_asked(&theater, OTHER);
    assert!(wished.get(ANSWER_TO).is_none());
    assert_eq!(wished["senders"][0]["chatId"], THIRD);
    let words = woken.texts().last().unwrap().to_string();
    assert!(words.ends_with("Its reply:\n\nYes."), "{words}");
    // That one asks for nothing more of the user's, which its answer goes to.
    answers(&theater, goes_on, "The icon is blue.").await;
    answers(&theater, woken, "It failed.").await;
    nothing(&mut theater).await;
    heard(&theater).await;
}

#[tokio::test]
async fn what_the_user_wants_of_a_chat_waits_for_each_of_its_answers_to_agents() {
    let mut theater = Theater::open();
    two(&theater, false);
    let running = |words: &str| {
        let mut reply = answered(words);
        reply["status"] = "running".into();
        reply
    };
    adds_a_third(&theater, &[said("Draw it"), running("I draw.")]);
    let is_asked = |own: &mut Value| {
        let mut asked = said("Did it fail there too?");
        asked["senders"] = json!([{"chatId": CHAT, "name": "Fix the scrollbar"}]);
        asked[ANSWER_TO] = CHAT.into();
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([asked, running("I look.")]);
    };
    stands_so(&theater, OTHER, is_asked);
    looks(&theater).await;
    let (third, first) = (last_run(&theater, THIRD), last_run(&theater, OTHER));
    let broker = broker(&theater, &[(&third, THIRD), (&first, OTHER)]);
    let mut agent = Agent::of(&theater.app, THIRD, &third);
    let wish = json!({"chat": OTHER, "message": "Go on with the icon.", "answer_goes": "there"});
    agent.told("chat_message", wish).await;
    // It is asked once more as that answer ends, before anybody looked.
    let second = {
        let chats = theater.app.state::<StartedChats>();
        let _one = lock(&chats.one);
        stands_so(&theater, OTHER, |own| {
            reply(own)["status"] = "complete".into();
            is_asked(own);
        });
        let second = last_run(&theater, OTHER);
        broker.run_ended(&first);
        broker.run_started(&second, OTHER);
        second
    };
    // The one that asked hears of the first, which is none of the user's.
    let woken = next(&mut theater, CHAT).await;
    answers(&theater, woken, "And once more?").await;
    nothing(&mut theater).await;
    assert!(broker.deliver(OTHER).is_none());
    broker.run_ended(&second);
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "complete".into()
    });
    let mut went = [theater.next().await, theater.next().await];
    went.sort_by_key(|own| own.request.conversation_id.clone());
    let [woken, goes_on] = went;
    assert_eq!(goes_on.texts().last(), Some(&"Go on with the icon."));
    woken.completes();
    goes_on.completes();
}

#[tokio::test]
async fn whoever_waits_for_a_chat_waits_until_that_goes_on_no_more() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let mut second = of(&theater, &playing);
    second.told("chat_message", ask(THIRD, "Which one?")).await;
    let third = next(&mut theater, THIRD).await;
    answers(&theater, playing, "I asked the icon's chat.").await;
    // The third reads there that this one waits for it, for which it would wait in vain.
    let mut agent = of(&theater, &third);
    let read = agent.told("chat_read", json!({"chat": OTHER})).await;
    assert!(
        read.contains("goes on once other chats answered what its agent asked them."),
        "{read}"
    );
    let said = agent.refused("chat_wait", json!({"chats": [OTHER]})).await;
    assert!(
        said.contains("goes on with your final answer once this reply ends"),
        "{said}"
    );
    third.stops();
    theater.ends(THIRD, "cancelled").await;
}

#[tokio::test]
async fn one_an_agent_started_waits_for_that_in_vain_as_it_works_for_its_own_user() {
    let mut theater = Theater::open();
    let mut starter = two(&theater, true);
    let (review, playing) = starts(&mut theater, &mut starter).await;
    answers(&theater, playing, "Two bugs.").await;
    // Its user goes on there before its starter heard of that, whose reply ends.
    let theirs = theater.sends(&review, "And now?").await;
    stands_so(&theater, CHAT, |own| {
        reply(own)["status"] = "complete".into()
    });
    nothing(&mut theater).await;
    let mut agent = of(&theater, &theirs);
    let said = agent.refused("chat_wait", json!({"chats": [CHAT]})).await;
    assert!(
        said.contains("goes on with your final answer once this reply ends"),
        "{said}"
    );
    theirs.says("None is left.");
    theirs.completes();
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(
        words.contains("Two bugs.") && words.ends_with("None is left."),
        "{words}"
    );
    woken.completes();
}

#[tokio::test]
async fn a_chat_put_away_as_it_waits_is_told_of_as_it_stands_and_then_of_the_rest() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let mut second = of(&theater, &playing);
    second.told("chat_message", ask(THIRD, "Which one?")).await;
    let third = next(&mut theater, THIRD).await;
    answers(&theater, playing, "I asked the icon's chat.").await;
    nothing(&mut theater).await;
    stands_so(&theater, OTHER, |own| own["archived"] = true.into());
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(
        words.ends_with("goes on once other chats answered what its agent asked them. What it wrote so far:\n\nI asked the icon's chat."),
        "{words}"
    );
    answers(&theater, woken, "I wait for it.").await;
    answers(&theater, third, "The blue one.").await;
    nothing(&mut theater).await;
    stands_so(&theater, OTHER, |own| own["archived"] = false.into());
    let goes_on = next(&mut theater, OTHER).await;
    answers(&theater, goes_on, "It is blue.").await;
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(words.ends_with("Its reply:\n\nIt is blue."), "{words}");
    woken.completes();
}

#[tokio::test]
async fn a_reply_says_which_chats_it_waits_for_until_they_answered() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let mut second = of(&theater, &playing);
    second.told("chat_message", ask(THIRD, "Which one?")).await;
    let third = next(&mut theater, THIRD).await;
    let (review, reviews) = starts(&mut theater, &mut second).await;
    let awaits = |theater: &Theater| {
        let awaits = theater.messages(OTHER)[3]["awaits"].clone();
        let mut chats: Vec<String> = serde_json::from_value(awaits["chats"].clone()).ok()?;
        chats.sort();
        Some((awaits["revision"].as_u64()?, chats))
    };
    assert_eq!(awaits(&theater), None);
    // It names none, and the computers that run the others read for whom it waits all the same.
    second.waits_for(&theater, json!({})).await;
    let mut both = vec![THIRD.to_owned(), review.clone()];
    both.sort();
    let waits_for = |theater: &Theater, chats: &[String]| {
        awaits(theater).is_some_and(|(_, waits)| waits == chats)
    };
    theater
        .until("said so", |theater| waits_for(theater, &both))
        .await;
    let (first, _) = awaits(&theater).unwrap();
    // One that brought what it waits for is none of them, whatever that does after it.
    answers(&theater, third, "The blue one.").await;
    let left = [review];
    theater
        .until("waited for the other", |theater| waits_for(theater, &left))
        .await;
    let theirs = theater.sends(THIRD, "And now?").await;
    looks(&theater).await;
    assert!(waits_for(&theater, &left));
    second.waits();
    answers(&theater, reviews, "Two bugs.").await;
    let (said, error) = second.hears().await;
    assert!(
        !error && said.contains("The blue one.") && said.contains("Two bugs."),
        "{said}"
    );
    theater
        .until("waited for none", |theater| waits_for(theater, &[]))
        .await;
    assert!(awaits(&theater).unwrap().0 > first);
    theirs.completes();
    playing.completes();
    theater.ends(OTHER, "complete").await;
    assert_eq!(theater.messages(OTHER)[3].get("awaits"), None);
}

// ---- What their users take back ------------------------------------------------------------------------

/// The user of a chat goes back to before its message `at`, which they may undo until they write there.
fn goes_back(own: &mut Value, at: usize) {
    let removed = own["messages"].as_array_mut().unwrap().split_off(at);
    own["rewind"] = json!({"removed": removed, "createdAt": "2026-12-20T15:00:00.000Z"});
}
fn undoes(own: &mut Value) {
    let removed = own["rewind"]["removed"].take();
    let messages = own["messages"].as_array_mut().unwrap();
    messages.extend(removed.as_array().unwrap().clone());
    own.as_object_mut().unwrap().remove("rewind");
}
/// They write there after they went back.
fn writes_anew(own: &mut Value) {
    own.as_object_mut().unwrap().remove("rewind");
    let messages = own["messages"].as_array_mut().unwrap();
    messages.extend([said("Do this instead"), answered("Done.")]);
}

#[tokio::test]
async fn what_an_agent_asked_for_a_message_its_user_took_back_nobody_needs() {
    for undone in [true, false] {
        let mut theater = Theater::open();
        let mut agent = two(&theater, false);
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        stands_so(&theater, CHAT, |own| goes_back(own, 0));
        answers(&theater, playing, "Yes.").await;
        nothing(&mut theater).await;
        assert!(!asked_of(&theater).is_empty(), "they may undo that");
        match undone {
            true => stands_so(&theater, CHAT, undoes),
            false => stands_so(&theater, CHAT, writes_anew),
        }
        if undone {
            let woken = next(&mut theater, CHAT).await;
            assert!(woken.texts().last().unwrap().ends_with("Yes."));
            woken.completes();
            continue;
        }
        nothing(&mut theater).await;
        assert!(asked_of(&theater).is_empty());
        assert_eq!(theater.messages(CHAT).len(), 2);
    }
}

#[tokio::test]
async fn an_answer_its_user_brings_back_was_told_already() {
    // Whether they had gone back to before it as the app began.
    for went_back in [false, true] {
        brings_back(went_back).await;
    }
}
async fn brings_back(went_back: bool) {
    let mut theater = Theater::open();
    let mut asked = said("Did it fail there too?");
    asked["senders"] = json!([{"chatId": CHAT, "name": "Fix the scrollbar"}]);
    asked[ANSWER_TO] = CHAT.into();
    let messages = [
        said("Move them"),
        answered("Moved."),
        asked,
        answered("Yes."),
    ];
    let chats = [
        own(
            &theater,
            CHAT,
            "Fix the scrollbar",
            &[said("Fix it"), answered("I asked.")],
        ),
        own(&theater, OTHER, "Move the updates", &messages),
    ];
    theater.save(&chats, |_| {});
    if went_back {
        stands_so(&theater, OTHER, |own| goes_back(own, 2));
    }
    begins(&theater);
    looks(&theater).await;
    if !went_back {
        stands_so(&theater, OTHER, |own| goes_back(own, 2));
        looks(&theater).await;
    }
    stands_so(&theater, OTHER, undoes);
    nothing(&mut theater).await;
    assert!(asked_of(&theater).is_empty());
}

#[tokio::test]
async fn an_answer_whose_question_the_user_took_back_is_none() {
    for undone in [true, false] {
        let mut theater = Theater::open();
        let mut agent = two(&theater, true);
        let run = last_run(&theater, CHAT);
        let broker = broker(&theater, &[(&run, CHAT)]);
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        answers(&theater, playing, "Yes.").await;
        stands_so(&theater, OTHER, |own| goes_back(own, 2));
        looks(&theater).await;
        assert!(broker.deliver(CHAT).is_none(), "they may undo that");
        match undone {
            true => stands_so(&theater, OTHER, undoes),
            false => stands_so(&theater, OTHER, writes_anew),
        }
        if undone {
            let read = agent.told("chat_wait", json!({})).await;
            assert!(read.ends_with("Its reply:\n\nYes."), "{read}");
            continue;
        }
        looks(&theater).await;
        heard(&theater).await;
        looks(&theater).await;
        let told = broker.deliver(CHAT).unwrap();
        assert!(
            told.contains("The user took the chat \"Move the updates\" (id ")
                && told.contains("back to before your message"),
            "{told}"
        );
    }
}

#[tokio::test]
async fn a_question_that_came_to_a_reply_its_user_took_back_is_asked_no_more() {
    for undone in [true, false] {
        let mut theater = Theater::open();
        let (_, broker, _) = asked_as_it_replied(&theater);
        {
            // Nobody looks at what that reply left before they went back.
            let chats = theater.app.state::<StartedChats>();
            let _one = lock(&chats.one);
            broker.run_ended(&last_run(&theater, OTHER));
            stands_so(&theater, OTHER, |own| {
                reply(own)["status"] = "complete".into();
                goes_back(own, 0);
            });
        }
        nothing(&mut theater).await;
        assert_eq!(broker.unread().len(), 1, "they may undo that");
        if undone {
            stands_so(&theater, OTHER, undoes);
            let playing = next(&mut theater, OTHER).await;
            assert_eq!(playing.texts().last(), Some(&"Did it fail there too?"));
            playing.completes();
            continue;
        }
        stands_so(&theater, OTHER, writes_anew);
        nothing(&mut theater).await;
        broker.run_started("later", CHAT);
        looks(&theater).await;
        let told = broker.deliver(CHAT).unwrap();
        assert!(
            told.contains("The user took the chat \"Move the updates\" (id ")
                && told.contains("back to before it answered your message"),
            "{told}"
        );
    }
}

#[tokio::test]
async fn a_reply_that_is_tried_again_goes_on_for_whom_it_worked() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    for (words, last) in [("First.", false), ("Overloaded", true)] {
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        if last {
            playing.fails(words);
            theater.ends(OTHER, "error").await;
        } else {
            answers(&theater, playing, words).await;
        }
        let woken = next(&mut theater, CHAT).await;
        assert!(woken.texts().last().unwrap().contains(words));
        woken.completes();
        theater.ends(CHAT, "complete").await;
    }
    // Its user tries again: the reply that failed goes, and an older one is the chat's last for a moment.
    stands_so(&theater, OTHER, |own| {
        own["messages"].as_array_mut().unwrap().pop();
    });
    nothing(&mut theater).await;
    let playing = theater.retries(OTHER).await;
    answers(&theater, playing, "It did.").await;
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(words.ends_with("Its reply:\n\nIt did."), "{words}");
    woken.completes();
}

/// A chat goes on with what an agent was told of, and its user takes that back: what the agent reads of it then is
/// what it was told.
#[tokio::test]
async fn an_agent_reads_again_what_it_was_told_where_nothing_came_of_more() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("Half of it.");
    playing.fails("You've hit your limit");
    theater.ends(OTHER, "error").await;
    let first = agent.told("chat_wait", json!({})).await;
    assert!(first.ends_with("Half of it."), "{first}");
    stands_so(&theater, OTHER, |own| {
        let mut goes = said("Continue where you left off.");
        goes["sentBy"] = "limit".into();
        let mut later = answered("The rest.");
        later["status"] = "running".into();
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([goes, later]);
    });
    looks(&theater).await;
    assert!(!asked_of(&theater).is_empty(), "it hears of the rest");
    stands_so(&theater, OTHER, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.truncate(messages.len() - 2);
    });
    let read = agent.told("chat_read", json!({"chat": OTHER})).await;
    assert_eq!(read, first);
}

// ---- As any other chat -------------------------------------------------------------------------------------

#[tokio::test]
async fn a_chat_its_agent_started_goes_on_as_any_other_does() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    stands_so(&theater, OTHER, |own| {
        own["startedBy"] = json!({"chatId": CHAT});
        own["archived"] = false.into();
    });
    let plans =
        |plans: bool| move |own: &mut Value| reply(own)["settings"]["planMode"] = plans.into();
    let mut more = json!({"chat": OTHER, "message": "And on 2.0?"});
    stands_so(&theater, CHAT, plans(true));
    let said = agent.refused("chat_message", more.clone()).await;
    assert!(said.contains("Plan mode"), "{said}");
    stands_so(&theater, CHAT, plans(false));
    // What its user queued there goes first.
    let sends = theater.app.state::<crate::sends::Sends>();
    sends.accounts.found("claude", Some(ACCOUNT), false);
    theater.queues(OTHER, "First this").await;
    let said = agent.refused("chat_message", more.clone()).await;
    assert!(said.contains("which goes first"), "{said}");
    stands_so(&theater, OTHER, |_| {});
    let sends = theater.app.state::<crate::sends::Sends>();
    sends.accounts.seen(ACCOUNT, true, "ready");
    // It goes on with the model its agent chose, from then on.
    more["model"] = "claude-haiku-5-5".into();
    agent.told("chat_message", more).await;
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(playing.request.agent.model, "claude-haiku-5-5");
    let saved = theater.chat(OTHER);
    assert_eq!(saved["settings"]["model"], "claude-haiku-5-5");
    // That was chosen just now, so it holds against what another device chose for the chat before.
    assert!(text(&saved, "chosenAt").is_some_and(|at| at > "2026-12-20T15"));
    assert_eq!(
        saved["messages"][2][NEEDED_FOR],
        theater.messages(CHAT)[0]["id"]
    );
    playing.stops();
    theater.ends(OTHER, "cancelled").await;
}

#[tokio::test]
async fn what_an_account_has_left_is_asked_unless_it_was_a_moment_ago() {
    for (ago, goes) in [(5, true), (60, false)] {
        let mut theater = Theater::open();
        let mut agent = two(&theater, true);
        let mut known = room(10.0);
        known.checked_at = crate::usage::now() - ago;
        let usage = theater.app.state::<UsageState>();
        usage.read_as(ACCOUNT, "", known);
        // Another chat used all of it since.
        *theater.app.state::<Stage>().usage.lock().unwrap() = Some(room(100.0));
        if !goes {
            let said = agent.refused("chat_message", asks("here")).await;
            assert!(said.contains("at its usage limit until 20"), "{said}");
            nothing(&mut theater).await;
            continue;
        }
        agent.told("chat_message", asks("here")).await;
        let asked = theater.app.state::<Stage>().usage.lock().unwrap().is_none();
        assert!(!asked, "one that asked just now asks for all");
        next(&mut theater, OTHER).await.stops();
    }
}
