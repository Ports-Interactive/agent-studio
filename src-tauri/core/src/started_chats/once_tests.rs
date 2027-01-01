//! What an agent needs of another chat comes back to it once, for whom it needed that, or it hears why not:
//! whatever its user, the other chat's or another computer does meanwhile. On the stage of any_chat_tests.rs.
use super::{
    any_chat_tests::{
        adds_a_third, answer, asked_as_it_replied, asked_of, asks, begins, broker, heard, last_run,
        looks, next, nothing, number, own, reply, stands_so, two, two_unwatched, Agent, THIRD,
    },
    follow::wake,
    *,
};
use crate::sends::tests::{
    answered, room, said, Played, Stage, Theater, ACCOUNT, CHAT, ELSEWHERE, OTHER, SERVER,
};

/// The first chat's running reply, whose agent asked the second, at rest, and the third for something.
async fn asked_two(theater: &mut Theater) -> (Agent, [Played; 2]) {
    let mut agent = two(theater, true);
    adds_a_third(theater, &[said("Draw it"), answered("Drawn.")]);
    agent.told("chat_message", asks("here")).await;
    let second = next(theater, OTHER).await;
    let ask = json!({"chat": THIRD, "message": "Which one?", "answer_goes": "here"});
    agent.told("chat_message", ask).await;
    let third = next(theater, THIRD).await;
    (agent, [second, third])
}

/// The same message, or reply, as written now.
fn now(mut message: Value) -> Value {
    let now = crate::diagnostics::now_ms() as i64;
    message["createdAt"] = crate::workflows::js::iso(now).into();
    message
}

/// Takes a chat out of the saved ones, as its user deletes it.
fn deletes(theater: &Theater, chat: &str) {
    let mut chats = theater.saved()["conversations"].as_array().unwrap().clone();
    chats.retain(|own| own["id"] != chat);
    theater.save(&chats, |_| {});
}
fn ends_so(theater: &Theater, chat: &str, status: &str) {
    stands_so(theater, chat, |own| reply(own)["status"] = status.into());
}

// ---- One that a workflow alone sends on ------------------------------------------------------------

#[tokio::test]
async fn an_answer_starts_no_chat_of_a_workflow() {
    let mut theater = Theater::open();
    let (mut agent, broker, asked) = asked_as_it_replied(&theater);
    theater.app.state::<Workflows>().owns_for_a_test(CHAT);
    let said = agent
        .told("chat_message", answer(CHAT, "Yes.", asked))
        .await;
    assert!(
        said.contains(
            "belongs to a workflow, which alone has it go on. It reads your message once"
        ),
        "{said}"
    );
    nothing(&mut theater).await;
    assert_eq!(theater.messages(CHAT).len(), 2);
    // The workflow has it go on with its next step, which reads it.
    broker.run_started("step", CHAT);
    looks(&theater).await;
    assert!(broker.deliver(CHAT).unwrap().contains("Yes."));
}

#[tokio::test]
async fn a_workflow_s_agent_hears_that_it_must_wait_for_its_answer() {
    let theater = Theater::open();
    let mut agent = two(&theater, true);
    ends_so(&theater, OTHER, "running");
    let run = last_run(&theater, CHAT);
    broker(
        &theater,
        &[(&run, CHAT), (&last_run(&theater, OTHER), OTHER)],
    );
    theater.app.state::<Workflows>().owns_for_a_test(CHAT);
    let said = agent.told("chat_message", asks("here")).await;
    assert!(
        said.ends_with("Nothing tells you of its answer once your reply has ended: call chat_wait for it first."),
        "{said}"
    );
}

// ---- Waits that would never end --------------------------------------------------------------------

#[tokio::test]
async fn two_that_wait_for_each_other_at_once_do_not_both_wait_on() {
    let theater = Theater::open();
    let mut one = two(&theater, true);
    ends_so(&theater, OTHER, "running");
    let mut other = Agent::of(&theater.app, OTHER, &last_run(&theater, OTHER));
    // Neither call saw the other's wait as it came.
    one.asks("chat_wait", json!({"chats": [OTHER]}));
    other.asks("chat_wait", json!({"chats": [CHAT]}));
    let told = tokio::select! { told = one.hears() => told, told = other.hears() => told };
    assert!(
        told.1
            && told
                .0
                .contains("waits for this chat with chat_wait, so neither reply would end"),
        "{told:?}"
    );
    looks(&theater).await;
    let waits = lock(&theater.app.state::<StartedChats>().waits).len();
    assert_eq!(waits, 1, "the other one still waits");
}

#[tokio::test]
async fn a_wait_ends_that_waits_for_its_own_agent_s_answer() {
    let mut theater = Theater::open();
    let mut first = two(&theater, true);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    // The second asks it back as it replies, and ends its reply.
    let runs = [
        (last_run(&theater, CHAT), CHAT),
        (playing.request.run_id.clone(), OTHER),
    ];
    let broker = broker(
        &theater,
        &runs.each_ref().map(|(run, chat)| (&**run, *chat)),
    );
    let mut second = Agent::of(&theater.app, OTHER, &playing.request.run_id);
    let back = json!({"chat": CHAT, "message": "Which one?", "answer_goes": "here"});
    second.told("chat_message", back).await;
    let asked = number(&broker.deliver(CHAT).unwrap());
    playing.says("I asked you which one.");
    broker.run_ended(&playing.request.run_id.clone());
    playing.completes();
    theater.ends(OTHER, "complete").await;
    // Waiting for it now would be waiting for itself.
    for chats in [json!({}), json!({"chats": [OTHER]})] {
        let said = first.refused("chat_wait", chats).await;
        assert!(
            said.contains(&format!(
                "waits for your answer to its message {asked}, so this wait would never end."
            )),
            "{said}"
        );
    }
    first
        .told("chat_message", answer(OTHER, "The blue one.", asked))
        .await;
    let goes_on = next(&mut theater, OTHER).await;
    assert_eq!(goes_on.texts().last(), Some(&"The blue one."));
    // It goes on for the one that had asked it, which now waits for that.
    let came = theater.messages(OTHER);
    assert_eq!(came[came.len() - 2][ANSWER_TO], CHAT);
    first.waits_for(&theater, json!({})).await;
    looks(&theater).await;
    first.waits();
    goes_on.says("It failed there too.");
    goes_on.completes();
    let (said, error) = first.hears().await;
    assert!(
        !error && said.ends_with("I asked you which one.\n\nIt failed there too."),
        "{said}"
    );
}

/// Has a chat run on the other computer, whose reply waits for these in chat_wait, as that one says there.
fn waits_elsewhere(theater: &Theater, chat: &str, chats: &[&str]) {
    stands_so(theater, chat, |own| {
        own["settings"]["connectionId"] = ELSEWHERE.into();
        let reply = reply(own);
        reply["status"] = "running".into();
        reply["settings"]["connectionId"] = ELSEWHERE.into();
        reply["awaits"] = json!({"revision": 1, "chats": chats});
    });
}

#[tokio::test]
async fn a_wait_ends_for_a_chat_that_another_computer_has_wait_for_its_own() {
    let theater = Theater::open();
    let mut agent = two(&theater, true);
    waits_elsewhere(&theater, OTHER, &[CHAT]);
    let said = agent.refused("chat_wait", json!({"chats": [OTHER]})).await;
    assert!(
        said.contains("so neither reply would end. End yours: it reads your final answer then"),
        "{said}"
    );
    // One that waits for something else there is waited for, until it turns out to wait for this.
    waits_elsewhere(&theater, OTHER, &[THIRD]);
    agent.waits_for(&theater, json!({"chats": [OTHER]})).await;
    looks(&theater).await;
    agent.waits();
    waits_elsewhere(&theater, OTHER, &[CHAT]);
    let ((said, error), ()) = tokio::join!(agent.hears(), looks(&theater));
    assert!(error && said.contains("End yours"), "{said}");
    // Each that it waits for counts.
    waits_elsewhere(&theater, OTHER, &[THIRD, CHAT]);
    let said = agent.refused("chat_wait", json!({"chats": [OTHER]})).await;
    assert!(said.contains("End yours"), "{said}");
}

#[tokio::test]
async fn no_wait_ends_over_a_chat_that_cannot_be_read_just_now() {
    let mut theater = Theater::open();
    let mut first = two(&theater, true);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    ends_so(&theater, OTHER, "running");
    let mut second = Agent::of(&theater.app, OTHER, &last_run(&theater, OTHER));
    let ask = json!({"chat": THIRD, "message": "Which one?", "answer_goes": "here"});
    second.told("chat_message", ask).await;
    let playing = next(&mut theater, THIRD).await;
    let mut third = Agent::of(&theater.app, THIRD, &playing.request.run_id);
    // The third works for the second, which replies and waits for nobody.
    first.waits_for(&theater, json!({"chats": [OTHER]})).await;
    third.waits_for(&theater, json!({"chats": [CHAT]})).await;
    let shows = changes_unread(&theater, OTHER, |_| {});
    looks(&theater).await;
    first.waits();
    third.waits();
    shows();
    looks(&theater).await;
    first.waits();
    third.waits();
    playing.stops();
}

#[tokio::test]
async fn a_chat_that_cannot_be_read_just_now_is_not_said_to_be_gone() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    // Its name stands for no other chat meanwhile that has the same, which its own id still names.
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    stands_so(&theater, THIRD, |own| {
        own["title"] = "Move the updates".into()
    });
    let ask =
        |chat: &str| json!({"chat": chat, "message": "Did it fail too?", "answer_goes": "here"});
    let named = agent.refused("chat_message", ask("Move the updates")).await;
    assert!(named.starts_with("Several chats"), "{named}");
    let shows = changes_unread(&theater, OTHER, |_| {});
    for wanted in [OTHER, "Move the updates"] {
        let said = agent.refused("chat_message", ask(wanted)).await;
        assert!(
            said.contains("cannot be read right now. Try again in a moment, or"),
            "{said}"
        );
    }
    agent.told("chat_message", ask(THIRD)).await;
    let third = next(&mut theater, THIRD).await;
    shows();
    third.stops();
    theater.ends(THIRD, "cancelled").await;
    stands_so(&theater, THIRD, |own| own["title"] = "Draw the icon".into());
    let ask = json!({"chat": "Nobody", "message": "Did it fail there too?", "answer_goes": "here"});
    let said = agent.refused("chat_message", ask).await;
    assert!(
        said.starts_with("The user has no chat called \"Nobody\"."),
        "{said}"
    );
    // Nor is the chat whose agent asks.
    let shows = changes_unread(&theater, CHAT, |_| {});
    let said = agent.refused("chat_message", asks("here")).await;
    assert!(said.contains("Call this again."), "{said}");
    shows();
    agent.told("chat_message", asks("here")).await;
    next(&mut theater, OTHER).await.stops();
}

#[tokio::test]
async fn what_an_agent_asked_is_noted_though_its_chat_cannot_be_read_just_now() {
    let theater = Theater::open();
    two(&theater, true);
    let shows = changes_unread(&theater, CHAT, |_| {});
    let app = theater.app.clone();
    let noted = crate::panics::spawn_blocking_tokio(move || {
        let request = Request {
            chat: OTHER.into(),
            message: "m".into(),
        };
        let (chats, by) = (app.state::<StartedChats>(), Asker::named(CHAT, "u"));
        let studio = supervisor::host(&app);
        chats.owe(&studio, request.clone(), by, false, "run".into());
        let noted = lock(&chats.unheard).contains_key(&request);
        noted
    });
    assert!(noted.await.unwrap());
    shows();
}

// ---- Several looks at once ---------------------------------------------------------------------------

/// Another look goes on with what it had found left before the last ones.
async fn sees_to_again(theater: &mut Theater, left: Vec<Arc<crate::reservations::Unread>>) {
    assert_eq!(left.len(), 1);
    let app = theater.app.clone();
    let seen = crate::panics::spawn_blocking_tokio(move || {
        let (studio, broker) = (supervisor::host(&app), rest::broker(&app).unwrap());
        for unread in &left {
            rest::sees_to(&app, &studio, &broker, unread);
        }
    });
    seen.await.unwrap();
    nothing(theater).await;
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn what_one_look_saw_to_no_other_does_again() {
    // An answer nobody needs any more is none for the chat's own user either.
    let mut theater = Theater::open();
    let (mut third, asked) = asked_in_turn_as_it_replied(&mut theater).await;
    let broker = rest::broker(&theater.app).unwrap();
    let left = {
        let chats = theater.app.state::<StartedChats>();
        let _one = lock(&chats.one);
        deletes(&theater, CHAT);
        third
            .told("chat_message", answer(OTHER, "The blue one.", asked))
            .await;
        broker.unread()
    };
    nothing(&mut theater).await;
    assert!(broker.unread().is_empty());
    sees_to_again(&mut theater, left).await;

    // A question is asked once.
    let mut theater = Theater::open();
    let (_, broker, _) = asked_as_it_replied(&theater);
    ends_so(&theater, OTHER, "complete");
    let left = {
        let chats = theater.app.state::<StartedChats>();
        let _one = lock(&chats.one);
        broker.run_ended(&last_run(&theater, OTHER));
        broker.unread()
    };
    let playing = next(&mut theater, OTHER).await;
    playing.says("Yes.");
    playing.completes();
    next(&mut theater, CHAT).await.completes();
    theater.ends(CHAT, "complete").await;
    sees_to_again(&mut theater, left).await;
}

#[tokio::test]
async fn a_look_tells_of_a_chat_as_it_found_it() {
    let theater = Theater::open();
    two(&theater, false);
    let app = theater.app.clone();
    let looked = crate::panics::spawn_blocking_tokio(move || {
        let (studio, chats) = (supervisor::host(&app), app.state::<StartedChats>());
        let look = Look::now(&app, &studio, &chats);
        let found = look.light(OTHER).unwrap();
        ends_so(&theater, OTHER, "error");
        assert_eq!(look.light(OTHER).unwrap(), found);
        let next = Look::now(&app, &studio, &chats);
        assert_ne!(next.light(OTHER).unwrap(), found);
    });
    looked.await.unwrap();
}

// ---- What its user does meanwhile -------------------------------------------------------------------

#[tokio::test]
async fn a_chat_that_changed_as_its_answer_came_goes_on_only_as_it_is_then() {
    let away = |own: &mut Value| own["archived"] = true.into();
    let rewound = |own: &mut Value| own["rewind"] = json!({"removed": [], "at": 1});
    let stopped = |own: &mut Value| reply(own)["status"] = "cancelled".into();
    type Change<'a> = &'a dyn Fn(&mut Value);
    let changes: [(&str, Change); 3] = [
        ("put away", &away),
        ("rewound", &rewound),
        ("stopped", &stopped),
    ];
    for (what, change) in changes {
        let mut theater = Theater::open();
        let mut agent = two(&theater, false);
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        // Whoever looked found it at rest, and it changes before that one has it go on.
        stands_so(&theater, CHAT, change);
        let before = theater.chat(CHAT);
        playing.says("Yes.");
        playing.completes();
        theater.ends(OTHER, "complete").await;
        let app = theater.app.clone();
        let woken = crate::panics::spawn_blocking_tokio(move || {
            let studio = supervisor::host(&app);
            wake(&app, &app.state::<StartedChats>(), &studio, CHAT);
        });
        woken.await.unwrap();
        nothing(&mut theater).await;
        assert_eq!(theater.chat(CHAT), before, "{what}");
        assert!(!asked_of(&theater).is_empty(), "{what}: it is told later");
    }
}

/// What an agent stopped itself it knows of, and nobody tells it.
#[tokio::test]
async fn a_chat_that_its_own_agent_stopped_is_no_news_to_it() {
    let mut theater = Theater::open();
    let mut agent = two_unwatched(&theater, true);
    let review = json!({"title": "Review of the diff", "message": "Review it."});
    agent.told("chat_start", review).await;
    let playing = theater.next().await;
    let id = playing.request.conversation_id.clone().unwrap();
    // Before anything looked at that chat, and after.
    for playing in [Some(playing), None] {
        let playing = match playing {
            Some(playing) => playing,
            None => {
                let more = json!({"chat": id, "message": "And on 2.0?"});
                agent.told("chat_message", more).await;
                next(&mut theater, &id).await
            }
        };
        agent.told("chat_stop", json!({"chat": id})).await;
        theater.ends(&id, "cancelled").await;
        drop(playing);
        nothing(&mut theater).await;
        let chats = theater.app.state::<StartedChats>();
        assert!(lock(&chats.unheard).is_empty());
    }
}

#[tokio::test]
async fn a_chat_that_was_deleted_as_soon_as_it_was_started_is_waited_for_no_more() {
    let mut theater = Theater::open();
    let mut agent = two_unwatched(&theater, true);
    let review = json!({"title": "Review of the diff", "message": "Review it."});
    agent.told("chat_start", review).await;
    let playing = theater.next().await;
    let id = playing.request.conversation_id.clone().unwrap();
    // Nobody looked at the chats since.
    deletes(&theater, &id);
    let said = agent.told("chat_wait", json!({})).await;
    assert!(
        said.contains("\"Review of the diff\"") && said.contains("was deleted"),
        "{said}"
    );
    playing.stops();
}

#[tokio::test]
async fn what_a_deleted_chat_owed_is_told_with_what_else_comes() {
    let mut theater = Theater::open();
    let (mut agent, [second, third]) = asked_two(&mut theater).await;
    let broker = broker(&theater, &[(&last_run(&theater, CHAT), CHAT)]);
    // One that waits for both hears of each.
    agent
        .waits_for(&theater, json!({"chats": [OTHER, THIRD]}))
        .await;
    second.stops();
    theater.ends(OTHER, "cancelled").await;
    third.says("The blue one.");
    looks(&theater).await;
    agent.waits();
    deletes(&theater, OTHER);
    third.completes();
    let (said, error) = agent.hears().await;
    assert!(
        !error
            && said.contains("The chat \"Move the updates\" (id ")
            && said.contains(" was deleted, so nothing more comes of it.")
            && said.ends_with("Its reply:\n\nThe blue one."),
        "{said}"
    );
    looks(&theater).await;
    heard(&theater).await;
    assert!(broker.deliver(CHAT).is_none());
}

#[tokio::test]
async fn an_agent_at_rest_hears_with_its_next_reply_that_a_chat_was_deleted() {
    let mut theater = Theater::open();
    let (_, [second, third]) = asked_two(&mut theater).await;
    let run = last_run(&theater, CHAT);
    let broker = broker(&theater, &[]);
    ends_so(&theater, CHAT, "complete");
    deletes(&theater, OTHER);
    second.stops();
    // Nobody goes on over what a user did, but over the other's answer.
    nothing(&mut theater).await;
    third.says("The blue one.");
    third.completes();
    let woken = next(&mut theater, CHAT).await;
    assert!(woken.texts().last().unwrap().ends_with("The blue one."));
    broker.run_started(&woken.request.run_id, CHAT);
    looks(&theater).await;
    let read = broker.deliver(CHAT).unwrap();
    assert!(
        read.starts_with("Agent Studio: The chat \"Move the updates\" (id ")
            && read.contains("was deleted")
            && !read.contains(&run),
        "{read}"
    );
    woken.completes();
}

/// Has a chat's file be gone, as while another program holds it, and tells where it is meanwhile.
fn hides(theater: &Theater, chat: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = theater.app.path().app_local_data_dir().unwrap();
    let crate::chat_files::Found::Listed(listed) =
        crate::chat_files::WORKSPACE.read(&root).unwrap()
    else {
        panic!("the chats are listed");
    };
    let mut entries = listed.chats.iter();
    let entry = entries.find(|entry| entry.id == chat).unwrap();
    let file = crate::chat_files::WORKSPACE.path(&root, entry);
    let aside = file.with_extension("aside");
    std::fs::rename(&file, &aside).unwrap();
    (file, aside)
}

/// Has a chat change while nobody can read it, as while another program holds its file, until what this returns
/// is called.
fn changes_unread(theater: &Theater, chat: &str, change: impl Fn(&mut Value)) -> impl FnOnce() {
    use crate::chat_files::{replace, Entry, Found, WORKSPACE};
    let mut own = theater.chat(chat);
    change(&mut own);
    let own = own.to_string();
    let changed = crate::with_workspace(&theater.app, |root, _| {
        let Found::Listed(listed) = WORKSPACE.read(root).unwrap() else {
            panic!("the chats are listed");
        };
        let was = listed.chats.iter().find(|entry| entry.id == chat).unwrap();
        let now = Entry {
            id: chat.into(),
            file: format!("{chat}.999999.json"),
            bytes: own.len() as u64,
        };
        let entry = |entry: &Entry| serde_json::to_string(entry).unwrap();
        let place = root.join("workspace.json");
        let list = std::fs::read_to_string(&place).unwrap();
        let changed = list.replace(&entry(was), &entry(&now));
        assert_ne!(changed, list);
        let file = WORKSPACE.path(root, &now);
        let aside = file.with_extension("aside");
        std::fs::write(&aside, &own).unwrap();
        let made = tempfile::NamedTempFile::new_in(root).unwrap();
        std::fs::write(made.path(), changed).unwrap();
        replace(made, &place).unwrap();
        Ok((aside, file))
    });
    let (aside, file) = changed.unwrap();
    move || std::fs::rename(aside, file).unwrap()
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn a_chat_that_cannot_be_read_just_now_is_no_deleted_one() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    agent.waits_for(&theater, json!({"chats": [OTHER]})).await;
    looks(&theater).await;
    agent.waits();
    let chats = theater.app.state::<StartedChats>();
    let (file, aside) = {
        // Nobody looks at it between its end and that.
        let _one = lock(&chats.one);
        playing.says("Yes.");
        playing.completes();
        theater.ends(OTHER, "complete").await;
        hides(&theater, OTHER)
    };
    looks(&theater).await;
    agent.waits();
    std::fs::rename(aside, file).unwrap();
    let (said, error) = agent.hears().await;
    assert!(!error && said.ends_with("Its reply:\n\nYes."), "{said}");
}

#[tokio::test]
async fn an_answer_reaches_its_asker_though_the_chat_that_wrote_it_is_gone() {
    let mut theater = Theater::open();
    let (mut agent, _broker, asked) = asked_as_it_replied(&theater);
    stands_so(&theater, CHAT, |own| own["archived"] = true.into());
    agent
        .told("chat_message", answer(CHAT, "Yes.", asked))
        .await;
    deletes(&theater, OTHER);
    nothing(&mut theater).await;
    stands_so(&theater, CHAT, |own| own["archived"] = false.into());
    let playing = next(&mut theater, CHAT).await;
    assert_eq!(playing.texts().last(), Some(&"Yes."));
    assert_eq!(
        theater.messages(CHAT)[2]["senders"],
        json!([{"chatId": OTHER, "name": "Move the updates"}])
    );
    playing.completes();
}

#[tokio::test]
async fn a_question_to_a_chat_deleted_since_comes_to_nothing_and_says_so() {
    let mut theater = Theater::open();
    let (_, broker, _) = asked_as_it_replied(&theater);
    looks(&theater).await;
    broker.run_ended(&last_run(&theater, OTHER));
    deletes(&theater, OTHER);
    nothing(&mut theater).await;
    broker.run_started("later", CHAT);
    looks(&theater).await;
    let told = broker.deliver(CHAT).unwrap();
    assert!(
        told.contains("\"Move the updates\" (id ")
            && told.contains("was deleted before it answered your message."),
        "{told}"
    );
}

/// The same where nothing had looked at that chat before it was asked.
#[tokio::test]
async fn a_chat_that_was_here_as_it_was_asked_is_known_to_be_deleted() {
    let theater = Theater::open();
    let mut agent = two_unwatched(&theater, true);
    ends_so(&theater, OTHER, "running");
    let runs = [last_run(&theater, CHAT), last_run(&theater, OTHER)];
    let broker = broker(&theater, &[(&runs[0], CHAT), (&runs[1], OTHER)]);
    agent.told("chat_message", asks("here")).await;
    broker.deliver(OTHER).unwrap();
    broker.run_ended(&runs[1]);
    deletes(&theater, OTHER);
    for _ in 0..2 {
        looks(&theater).await;
    }
    let told = broker.deliver(CHAT).unwrap();
    assert!(
        told.contains("was deleted before it answered your message."),
        "{told}"
    );
}

// ---- For whom it was asked ----------------------------------------------------------------------------

/// The first chat, which asked the second, whose agent asked the third as part of that, and ended its reply.
async fn asked_in_turn(theater: &mut Theater) -> Played {
    let mut first = two(theater, false);
    adds_a_third(theater, &[said("Draw it"), answered("Drawn.")]);
    first.told("chat_message", asks("here")).await;
    let playing = next(theater, OTHER).await;
    let mut second = Agent::of(&theater.app, OTHER, &playing.request.run_id);
    let ask = json!({"chat": THIRD, "message": "Which one?", "answer_goes": "here"});
    second.told("chat_message", ask).await;
    let third = next(theater, THIRD).await;
    playing.says("I asked the icon's chat.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    third
}

#[tokio::test]
async fn work_for_a_chat_that_was_put_away_waits_until_that_is_back_and_is_no_news_of_its_own() {
    let mut theater = Theater::open();
    let third = asked_in_turn(&mut theater).await;
    stands_so(&theater, CHAT, |own| own["archived"] = true.into());
    third.says("The blue one.");
    third.completes();
    theater.ends(THIRD, "complete").await;
    nothing(&mut theater).await;
    assert_eq!(theater.messages(OTHER).len(), 4);
    stands_so(&theater, CHAT, |own| own["archived"] = false.into());
    let goes_on = next(&mut theater, OTHER).await;
    let came = theater.messages(OTHER);
    assert_eq!(came[came.len() - 2][ANSWER_TO], CHAT);
    goes_on.says("It failed there too.");
    goes_on.completes();
    let woken = next(&mut theater, CHAT).await;
    assert!(woken
        .texts()
        .last()
        .unwrap()
        .ends_with("It failed there too."));
    woken.completes();
}

#[tokio::test]
async fn a_question_of_a_chat_that_was_put_away_waits_until_that_is_back() {
    let mut theater = Theater::open();
    let (_, broker, _) = asked_as_it_replied(&theater);
    let reads = |theater: &Theater| {
        let stage = theater.app.state::<Stage>();
        let was_read = stage.usage.lock().unwrap().is_none();
        was_read
    };
    *theater.app.state::<Stage>().usage.lock().unwrap() = Some(room(10.0));
    stands_so(&theater, CHAT, |own| own["archived"] = true.into());
    broker.run_ended(&last_run(&theater, OTHER));
    ends_so(&theater, OTHER, "complete");
    nothing(&mut theater).await;
    // Nor is its account asked what it has left before that may be needed.
    assert!(!reads(&theater));
    stands_so(&theater, CHAT, |own| own["archived"] = false.into());
    let playing = next(&mut theater, OTHER).await;
    assert!(reads(&theater));
    assert_eq!(playing.texts().last(), Some(&"Did it fail there too?"));
    playing.completes();
}

#[tokio::test]
async fn work_for_a_chat_that_was_deleted_ends_with_it() {
    let mut theater = Theater::open();
    let third = asked_in_turn(&mut theater).await;
    deletes(&theater, CHAT);
    third.says("The blue one.");
    third.completes();
    theater.ends(THIRD, "complete").await;
    nothing(&mut theater).await;
    assert_eq!(theater.messages(OTHER).len(), 4, "nobody needs it any more");
    assert!(asked_of(&theater).is_empty());
}

#[tokio::test]
async fn what_a_chat_asks_one_that_replies_for_another_goes_on_for_that_one() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    let mut drawing = answered("I draw.");
    drawing["status"] = "running".into();
    adds_a_third(&theater, &[said("Draw it"), drawing]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let runs = [
        (playing.request.run_id.clone(), OTHER),
        (last_run(&theater, THIRD), THIRD),
    ];
    let broker = broker(
        &theater,
        &runs.each_ref().map(|(run, chat)| (&**run, *chat)),
    );
    let mut second = Agent::of(&theater.app, OTHER, &runs[0].0);
    let mut third = Agent::of(&theater.app, THIRD, &runs[1].0);
    let ask = json!({"chat": THIRD, "message": "Which one?", "answer_goes": "here"});
    second.told("chat_message", ask).await;
    let asked = number(&broker.deliver(THIRD).unwrap());
    playing.says("I asked the icon's chat.");
    broker.run_ended(&runs[0].0);
    playing.completes();
    theater.ends(OTHER, "complete").await;
    // It has not finished, and its user has it do something else meanwhile.
    nothing(&mut theater).await;
    let theirs = theater.sends(OTHER, "And now?").await;
    broker.run_started(&theirs.request.run_id, OTHER);
    let said = third
        .told("chat_message", answer(OTHER, "The blue one.", asked))
        .await;
    assert!(said.contains("is replying to something else"), "{said}");
    nothing(&mut theater).await;
    assert!(
        broker.deliver(OTHER).is_none(),
        "this reply has no use for it"
    );
    // Nor does it wait for that, or read of it there.
    let mut meanwhile = Agent::of(&theater.app, OTHER, &theirs.request.run_id);
    let said = meanwhile.refused("chat_wait", json!({})).await;
    assert!(
        said.contains("is for something else than you work on in this reply"),
        "{said}"
    );
    let read = meanwhile.told("chat_read", json!({"chat": THIRD})).await;
    assert!(
        read.contains("is still working.") && !read.contains("The blue one."),
        "{read}"
    );
    broker.run_ended(&theirs.request.run_id);
    theirs.says("Nothing new.");
    theirs.completes();
    let goes_on = next(&mut theater, OTHER).await;
    assert_eq!(goes_on.texts().last(), Some(&"The blue one."));
    goes_on.says("The blue one failed there too.");
    goes_on.completes();
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(
        said.ends_with("Its reply:\n\nI asked the icon's chat.\n\nThe blue one failed there too."),
        "{said}"
    );
    woken.completes();
    theater.ends(CHAT, "complete").await;
    nothing(&mut theater).await;
}

#[tokio::test]
async fn what_is_for_other_work_a_wait_neither_waits_for_nor_takes() {
    let mut theater = Theater::open();
    let third = asked_in_turn(&mut theater).await;
    let theirs = theater.sends(OTHER, "And now?").await;
    let mut meanwhile = Agent::of(&theater.app, OTHER, &theirs.request.run_id);
    let said = meanwhile.refused("chat_wait", json!({})).await;
    assert!(
        said.contains("is for something else than you work on in this reply"),
        "{said}"
    );
    // By its name it waits for that chat as for any other, and hears how it stands then.
    let named = json!({"chats": [THIRD]});
    meanwhile.waits_for(&theater, named).await;
    third.says("The blue one.");
    third.completes();
    let (said, error) = meanwhile.hears().await;
    assert!(
        !error && said.contains("has finished. Its reply:\n\nThe blue one."),
        "{said}"
    );
    theirs.says("Nothing new.");
    theirs.completes();
    // The one it was for has it all the same.
    let goes_on = next(&mut theater, OTHER).await;
    let came = theater.messages(OTHER);
    assert_eq!(came[came.len() - 2][ANSWER_TO], CHAT);
    goes_on.says("It is the blue one.");
    goes_on.completes();
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(said.ends_with("It is the blue one."), "{said}");
    woken.completes();
}

#[tokio::test]
async fn one_that_works_on_something_else_a_wait_for_all_leaves_out() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let mut second = Agent::of(&theater.app, OTHER, &playing.request.run_id);
    let review = json!({"title": "Review of the diff", "message": "Review it."});
    second.told("chat_start", review).await;
    let reviews = theater.next().await;
    playing.completes();
    theater.ends(OTHER, "complete").await;
    // Its own user has it start another one, for which alone that reply waits.
    let theirs = theater.sends(OTHER, "And now?").await;
    let mut second = Agent::of(&theater.app, OTHER, &theirs.request.run_id);
    let said = second.refused("chat_wait", json!({})).await;
    assert!(
        said.contains("is for something else than you work on in this reply"),
        "{said}"
    );
    let draws = json!({"title": "Drawing", "message": "Draw it."});
    second.told("chat_start", draws).await;
    let drawing = theater.next().await;
    second.waits_for(&theater, json!({})).await;
    drawing.says("Drawn.");
    drawing.completes();
    let (said, error) = second.hears().await;
    assert!(
        !error && said.ends_with("Drawn.") && !said.contains("Review"),
        "{said}"
    );
    reviews.stops();
    theirs.completes();
}

/// The second chat, whose agent asked the third, which replies, as part of what the first needs, and ended its
/// reply: the third one's agent and the number of what it was asked.
async fn asked_in_turn_as_it_replied(theater: &mut Theater) -> (Agent, u64) {
    let mut first = two(theater, false);
    let mut drawing = answered("I draw.");
    drawing["status"] = "running".into();
    adds_a_third(theater, &[said("Draw it"), drawing]);
    first.told("chat_message", asks("here")).await;
    let playing = next(theater, OTHER).await;
    let runs = [
        (playing.request.run_id.clone(), OTHER),
        (last_run(theater, THIRD), THIRD),
    ];
    let broker = broker(theater, &runs.each_ref().map(|(run, chat)| (&**run, *chat)));
    let mut second = Agent::of(&theater.app, OTHER, &runs[0].0);
    let ask = json!({"chat": THIRD, "message": "Which one?", "answer_goes": "here"});
    second.told("chat_message", ask).await;
    let asked = number(&broker.deliver(THIRD).unwrap());
    broker.run_ended(&runs[0].0);
    playing.completes();
    theater.ends(OTHER, "complete").await;
    (Agent::of(&theater.app, THIRD, &runs[1].0), asked)
}

#[tokio::test]
async fn what_is_written_back_for_a_chat_waits_for_that_and_goes_with_it() {
    let mut theater = Theater::open();
    let (mut third, asked) = asked_in_turn_as_it_replied(&mut theater).await;
    stands_so(&theater, CHAT, |own| own["archived"] = true.into());
    third
        .told("chat_message", answer(OTHER, "The blue one.", asked))
        .await;
    nothing(&mut theater).await;
    // It is back, which nobody knows until it can be read.
    let shows = changes_unread(&theater, CHAT, |own| own["archived"] = false.into());
    nothing(&mut theater).await;
    shows();
    let goes_on = next(&mut theater, OTHER).await;
    assert_eq!(goes_on.texts().last(), Some(&"The blue one."));
    goes_on.stops();

    let mut theater = Theater::open();
    let (mut third, asked) = asked_in_turn_as_it_replied(&mut theater).await;
    deletes(&theater, CHAT);
    third
        .told("chat_message", answer(OTHER, "The blue one.", asked))
        .await;
    nothing(&mut theater).await;
    assert!(asked_of(&theater).is_empty(), "nobody needs it any more");
}

#[tokio::test]
async fn what_is_written_back_once_more_is_for_the_same_work() {
    let mut theater = Theater::open();
    let (mut third, asked) = asked_in_turn_as_it_replied(&mut theater).await;
    for words in ["The blue one.", "No, the green one."] {
        third
            .told("chat_message", answer(OTHER, words, asked))
            .await;
        let goes_on = next(&mut theater, OTHER).await;
        assert_eq!(goes_on.texts().last(), Some(&words));
        let came = theater.messages(OTHER);
        assert_eq!(came[came.len() - 2][ANSWER_TO], CHAT);
        goes_on.says(words);
        goes_on.completes();
        let woken = next(&mut theater, CHAT).await;
        assert!(woken.texts().last().unwrap().ends_with(words));
        woken.completes();
        theater.ends(CHAT, "complete").await;
    }
}

#[tokio::test]
async fn what_an_agent_needs_for_its_user_and_for_another_goes_on_apart() {
    let mut theater = Theater::open();
    let third = asked_in_turn(&mut theater).await;
    let fourth = "a0000000-0000-4000-8000-00000000000d";
    let mut chats = theater.saved()["conversations"].as_array().unwrap().clone();
    let messages = [said("Paint it"), answered("Painted.")];
    chats.push(own(&theater, fourth, "Paint the door", &messages));
    theater.save(&chats, |_| {});
    // Its user has it do something, for which it asks another.
    let theirs = theater.sends(OTHER, "And the door?").await;
    let mut second = Agent::of(&theater.app, OTHER, &theirs.request.run_id);
    let ask = json!({"chat": fourth, "message": "Which color?", "answer_goes": "here"});
    second.told("chat_message", ask).await;
    let painting = next(&mut theater, fourth).await;
    for (playing, chat, words) in [
        (third, THIRD, "The blue one."),
        (painting, fourth, "Green."),
    ] {
        playing.says(words);
        playing.completes();
        theater.ends(chat, "complete").await;
    }
    theirs.completes();
    goes_on_apart(&mut theater).await;
}
/// The second chat goes on with what came for the first one, and by itself with what came for its own user.
pub(super) async fn goes_on_apart(theater: &mut Theater) {
    let mut told = Vec::new();
    while told.len() < 2 {
        let goes_on = theater.next().await;
        // The first goes on too, once what it needs is there.
        if goes_on.request.conversation_id.as_deref() == Some(CHAT) {
            goes_on.completes();
            continue;
        }
        let said = goes_on.texts().last().unwrap().to_string();
        let came = theater.messages(OTHER);
        let came = &came[came.len() - 2];
        assert_eq!(came["senders"].as_array().unwrap().len(), 1);
        told.push((
            text(came, ANSWER_TO).map(str::to_owned),
            said.ends_with("The blue one."),
            said.ends_with("Green."),
        ));
        goes_on.completes();
    }
    told.sort();
    assert_eq!(
        told,
        [(None, false, true), (Some(CHAT.into()), true, false)]
    );
}

#[tokio::test]
async fn an_answer_that_a_limit_held_up_is_still_for_whom_it_was_asked() {
    let mut theater = Theater::open();
    let third = asked_in_turn(&mut theater).await;
    // The third stops at its limit, which the second hears, and tells the first of.
    let run = third.request.run_id.clone();
    third.fails("You've hit your limit");
    theater.ends(THIRD, "error").await;
    let goes_on = next(&mut theater, OTHER).await;
    goes_on.says("The icon's chat is at its limit.");
    goes_on.completes();
    let woken = next(&mut theater, CHAT).await;
    assert!(woken.texts().last().unwrap().ends_with("is at its limit."));
    woken.completes();
    theater.ends(CHAT, "complete").await;
    heard(&theater).await;
    // It goes on after that, and what it answers is still part of what the first needs.
    let mut later = answered("The blue one.");
    later["status"] = "running".into();
    let mut goes = said("Continue where you left off.");
    goes["sentBy"] = "limit".into();
    stands_so(&theater, THIRD, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([goes.clone(), later.clone()]);
    });
    looks(&theater).await;
    ends_so(&theater, THIRD, "complete");
    let goes_on = next(&mut theater, OTHER).await;
    let came = theater.messages(OTHER);
    assert_eq!(came[came.len() - 2][ANSWER_TO], CHAT);
    assert_ne!(run, last_run(&theater, THIRD));
    goes_on.says("It is blue.");
    goes_on.completes();
    let woken = next(&mut theater, CHAT).await;
    assert!(woken.texts().last().unwrap().ends_with("It is blue."));
    woken.completes();
}

/// A reply that failed is taken out of its chat as that has it tried again, and what came before it was told with it.
#[tokio::test]
async fn what_is_tried_again_tells_no_more_than_what_came_of_that() {
    let mut theater = Theater::open();
    let third = asked_in_turn(&mut theater).await;
    third.says("The blue one.");
    third.completes();
    next(&mut theater, OTHER).await.fails("Overloaded");
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(
        words.contains("failed: Overloaded") && words.ends_with("I asked the icon's chat."),
        "{words}"
    );
    woken.completes();
    theater.ends(CHAT, "complete").await;
    stands_so(&theater, OTHER, |own| {
        own["messages"].as_array_mut().unwrap().pop();
    });
    nothing(&mut theater).await;
    let again = theater.retries(OTHER).await;
    again.says("It is the blue one.");
    again.completes();
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(
        words.ends_with("Its reply:\n\nIt is the blue one.")
            && !words.contains("I asked the icon's chat."),
        "{words}"
    );
    woken.completes();
}

#[tokio::test]
async fn an_answer_goes_back_the_whole_way_though_each_was_told_how_it_stood() {
    let mut theater = Theater::open();
    two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    let zeroth = "a0000000-0000-4000-8000-00000000000d";
    let mut chats = theater.saved()["conversations"].as_array().unwrap().clone();
    let asker = [said("Paint it"), answered("I ask.")];
    let run = text(&asker[1], "runId").unwrap().to_owned();
    chats.push(own(&theater, zeroth, "Paint the door", &asker));
    theater.save(&chats, |_| {});
    // One asks the first, that the second, and that the third, each to answer the one before.
    let ask = |chat: &str| json!({"chat": chat, "message": "Which?", "answer_goes": "here"});
    let mut agent = Agent::of(&theater.app, zeroth, &run);
    agent.told("chat_message", ask(CHAT)).await;
    let mut chain = vec![next(&mut theater, CHAT).await];
    for to in [OTHER, THIRD] {
        let playing = chain.last().unwrap();
        let chat = playing.request.conversation_id.clone().unwrap();
        let mut agent = Agent::of(&theater.app, &chat, &playing.request.run_id);
        agent.told("chat_message", ask(to)).await;
        chain.push(next(&mut theater, to).await);
    }
    // The last stops at its limit, of which each hears in its turn.
    chain.pop().unwrap().fails("You've hit your limit");
    for playing in chain {
        playing.completes();
    }
    let up = [OTHER, CHAT, zeroth];
    for chat in up {
        let playing = next(&mut theater, chat).await;
        playing.says("It is at its limit.");
        playing.completes();
        theater.ends(chat, "complete").await;
    }
    heard(&theater).await;
    // Once it went on after that, its answer goes the whole way.
    let mut goes = said("Continue where you left off.");
    goes["sentBy"] = "limit".into();
    stands_so(&theater, THIRD, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([goes.clone(), answered("The blue one.")]);
    });
    for (chat, answers) in [(OTHER, Some(CHAT)), (CHAT, Some(zeroth)), (zeroth, None)] {
        let playing = next(&mut theater, chat).await;
        let came = theater.messages(chat);
        let came = &came[came.len() - 2];
        assert_eq!(text(came, ANSWER_TO), answers);
        // Of what it had heard before nothing comes again.
        let words = playing.texts().last().unwrap().to_string();
        assert!(
            words.ends_with("has finished. Its reply:\n\nThe blue one."),
            "{words}"
        );
        playing.says("The blue one.");
        playing.completes();
    }
}

#[tokio::test]
async fn an_agent_that_reads_an_answer_for_other_work_hears_it_there_too() {
    let mut theater = Theater::open();
    let third = asked_in_turn(&mut theater).await;
    third.says("The blue one.");
    // Its user's own reply reads the third's, whose answer the first one's work still needs.
    let theirs = theater.sends(OTHER, "And now?").await;
    third.completes();
    theater.ends(THIRD, "complete").await;
    let mut meanwhile = Agent::of(&theater.app, OTHER, &theirs.request.run_id);
    for (tool, asked) in [
        ("chat_read", json!({"chat": THIRD})),
        ("chat_read", json!({"chat": THIRD, "count": 1})),
        ("chat_wait", json!({"chats": [THIRD]})),
    ] {
        let read = meanwhile.told(tool, asked).await;
        assert!(read.ends_with("The blue one."), "{read}");
    }
    theirs.completes();
    let goes_on = next(&mut theater, OTHER).await;
    assert!(goes_on.texts().last().unwrap().ends_with("The blue one."));
    goes_on.completes();
}

// ---- Several at once ----------------------------------------------------------------------------------

#[tokio::test]
async fn a_wait_and_a_read_never_tell_the_same_twice() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    for _ in 0..5 {
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        playing.says("Yes.");
        playing.completes();
        theater.ends(OTHER, "complete").await;
        agent.asks("chat_wait", json!({"chats": [OTHER]}));
        agent.asks("chat_read", json!({"chat": OTHER}));
        let both = [agent.hears().await.0, agent.hears().await.0];
        // Each reads how that chat stands, and one of them that it answers what was asked.
        let answers = both
            .iter()
            .filter(|said| said.contains("which you wrote to"));
        assert_eq!(answers.count(), 1, "{both:?}");
        heard(&theater).await;
    }
}

#[tokio::test]
async fn a_wait_goes_on_for_a_question_that_is_open_beside_an_older_answer() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("First.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    // Its user has it reply, and the agent asks it more meanwhile.
    let theirs = theater.sends(OTHER, "And now?").await;
    let runs = [
        (last_run(&theater, CHAT), CHAT),
        (last_run(&theater, OTHER), OTHER),
    ];
    let broker = broker(
        &theater,
        &runs.each_ref().map(|(run, chat)| (&**run, *chat)),
    );
    agent.told("chat_message", asks("here")).await;
    broker.deliver(OTHER).unwrap();
    agent.waits_for(&theater, json!({})).await;
    looks(&theater).await;
    agent.waits();
    broker.run_ended(&runs[1].0);
    theirs.completes();
    let playing = next(&mut theater, OTHER).await;
    looks(&theater).await;
    agent.waits();
    playing.says("Second.");
    playing.completes();
    let (said, error) = agent.hears().await;
    assert!(
        !error && said.contains("Its reply:\n\nFirst.") && said.contains("Its reply:\n\nSecond."),
        "{said}"
    );
}

#[tokio::test]
async fn a_chat_an_agent_started_is_waited_for_while_its_user_has_it_do_more() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    let asked = json!({"title": "Review of the diff", "message": "Review it."});
    agent.told("chat_start", asked).await;
    let review = theater.next().await;
    let id = review.request.conversation_id.clone().unwrap();
    review.says("Two bugs.");
    review.completes();
    theater.ends(&id, "complete").await;
    let theirs = theater.sends(&id, "And now?").await;
    agent.waits_for(&theater, json!({})).await;
    looks(&theater).await;
    agent.waits();
    theirs.says("None is left.");
    theirs.completes();
    let (said, error) = agent.hears().await;
    assert!(
        !error
            && said.contains("Its reply:\n\nTwo bugs.\n\nThe user then wrote there:\n\nAnd now?")
            && said.ends_with("None is left."),
        "{said}"
    );
}

#[tokio::test]
async fn a_compaction_shown_alone_is_no_answer() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("Yes.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    stands_so(&theater, OTHER, |own| {
        let mut compacts = said("/compact");
        compacts["idleCompact"] = true.into();
        let mut compacted = answered("");
        compacted["idleCompact"] = true.into();
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([compacts, compacted]);
    });
    let last = json!({"chat": OTHER, "count": 1});
    let said = agent.told("chat_read", last).await;
    assert!(!said.contains("Yes."), "{said}");
    assert!(!asked_of(&theater).is_empty(), "its answer was not read");
    let said = agent
        .told("chat_read", json!({"chat": OTHER, "count": 3}))
        .await;
    assert!(said.contains("Yes."), "{said}");
    heard(&theater).await;
}

// ---- Names, plans and limits --------------------------------------------------------------------------

#[tokio::test]
async fn a_name_stands_for_the_same_chat_whatever_that_does() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    // One it started and one that replies are both called so.
    let mut running = answered("I review.");
    running["status"] = "running".into();
    adds_a_third(&theater, &[said("Review it"), running]);
    for chat in [OTHER, THIRD] {
        stands_so(&theater, chat, |own| own["title"] = "Review".into());
    }
    stands_so(&theater, OTHER, |own| {
        own["startedBy"] = json!({"chatId": CHAT});
        own["archived"] = false.into();
    });
    broker(&theater, &[(&last_run(&theater, THIRD), THIRD)]);
    let said = agent.told("chat_read", json!({"chat": "Review"})).await;
    assert!(said.contains(OTHER), "{said}");
    let said = agent
        .told(
            "chat_message",
            json!({"chat": "Review", "message": "And this"}),
        )
        .await;
    assert!(said.contains("works on it now"), "{said}");
    next(&mut theater, OTHER).await.completes();
    theater.ends(OTHER, "complete").await;
    // Two of the user's that have the name are told apart, also where one of them replies.
    stands_so(&theater, OTHER, |own| {
        own.as_object_mut().unwrap().remove("startedBy");
    });
    let ask = json!({"chat": "Review", "message": "Go on", "answer_goes": "there"});
    let said = agent.refused("chat_message", ask).await;
    assert!(
        said.starts_with("Several chats of the user's are called"),
        "{said}"
    );
    // An id is that of one chat, also where one the agent started is called so.
    for called in [OTHER, &OTHER[..8]] {
        stands_so(&theater, THIRD, |own| {
            own["startedBy"] = json!({"chatId": CHAT});
            own["title"] = called.into();
        });
        let (read, error) = agent.calls("chat_read", json!({"chat": called})).await;
        match called == OTHER {
            true => assert!(read.contains(&format!("(id {OTHER})")), "{read}"),
            false => assert!(error && read.starts_with("Several chats"), "{read}"),
        }
    }
    // It stops those it started, and no other.
    let said = agent.refused("chat_stop", json!({"chat": OTHER})).await;
    assert!(
        said.starts_with("You did not start \"Review\", so only the user stops it. You started \""),
        "{said}"
    );
}

#[tokio::test]
async fn a_name_may_be_that_of_a_chat_nobody_could_read_yet() {
    let mut theater = Theater::open();
    let mut running = answered("I ask the other chat.");
    running["status"] = "running".into();
    let run = text(&running, "runId").unwrap().to_owned();
    let moves = [said("Move them"), answered("Moved.")];
    let chats = [
        own(
            &theater,
            CHAT,
            "Fix the scrollbar",
            &[said("Fix it"), running],
        ),
        own(&theater, OTHER, "Move the updates", &moves),
        own(&theater, THIRD, "Move the updates", &moves),
    ];
    theater.save(&chats, |_| {});
    // The app begins as another program holds the file of one.
    let (file, aside) = hides(&theater, THIRD);
    begins(&theater);
    let mut agent = Agent::of(&theater.app, CHAT, &run);
    let said = agent.refused("chat_message", asks("there")).await;
    assert!(
        said.contains("another one may be called \"Move the updates\" as well")
            && said.contains(&format!("(id {})", &OTHER[..8])),
        "{said}"
    );
    let named = json!({"chat": OTHER, "message": "Go on", "answer_goes": "there"});
    agent.told("chat_message", named).await;
    next(&mut theater, OTHER).await.stops();
    std::fs::rename(aside, file).unwrap();
    let said = agent.refused("chat_message", asks("there")).await;
    assert!(said.starts_with("Several chats of the user's"), "{said}");
}

#[tokio::test]
async fn a_chat_an_agent_started_reads_what_it_writes_while_it_replies() {
    let theater = Theater::open();
    let mut agent = two(&theater, true);
    ends_so(&theater, OTHER, "running");
    stands_so(&theater, OTHER, |own| {
        own["startedBy"] = json!({"chatId": CHAT});
    });
    let broker = broker(&theater, &[(&last_run(&theater, OTHER), OTHER)]);
    let mut more = json!({"chat": OTHER, "message": "And on 2.0?"});
    let said = agent.told("chat_message", more.clone()).await;
    assert!(said.contains("reads it with its next tool call."), "{said}");
    assert!(broker.deliver(OTHER).unwrap().contains("And on 2.0?"));
    // Its account and model change what it goes on with, not what it does now.
    more["model"] = "haiku".into();
    let said = agent.refused("chat_message", more).await;
    assert!(said.contains("once its reply has ended"), "{said}");
}

#[tokio::test]
async fn an_agent_of_a_workflow_reads_what_it_is_written_while_it_replies() {
    let theater = Theater::open();
    let mut agent = two(&theater, true);
    ends_so(&theater, OTHER, "running");
    theater.app.state::<Workflows>().owns_for_a_test(OTHER);
    let run = last_run(&theater, OTHER);
    let broker = broker(&theater, &[(&run, OTHER)]);
    let said = agent.told("chat_message", asks("nowhere")).await;
    assert!(said.contains("reads it with its next tool call."), "{said}");
    assert!(broker.deliver(OTHER).is_some());
    // It is waited for where it was asked something, and hears no more once it ended.
    agent.refused("chat_wait", json!({"chats": [OTHER]})).await;
    agent.told("chat_message", asks("here")).await;
    agent.waits_for(&theater, json!({"chats": [OTHER]})).await;
    looks(&theater).await;
    agent.waits();
    broker.run_ended(&run);
    ends_so(&theater, OTHER, "complete");
    let said = agent.refused("chat_message", asks("nowhere")).await;
    assert!(said.contains("belongs to a workflow"), "{said}");
}

#[tokio::test]
async fn whether_an_agent_plans_is_told_by_the_reply_that_wrote() {
    for (plans, again) in [(true, false), (true, true), (false, false)] {
        let mut theater = Theater::open();
        let mut agent = two(&theater, true);
        stands_so(&theater, CHAT, |own| {
            reply(own)["settings"]["planMode"] = plans.into();
        });
        ends_so(&theater, OTHER, "running");
        let runs = [last_run(&theater, CHAT), last_run(&theater, OTHER)];
        let broker = broker(&theater, &[(&runs[0], CHAT), (&runs[1], OTHER)]);
        agent.told("chat_message", asks("here")).await;
        // Its user has the chat's next reply do the other.
        stands_so(&theater, CHAT, |own| {
            reply(own)["status"] = "complete".into();
            own["settings"]["planMode"] = (!plans).into();
            // Or tries that one again so, which takes it out of the chat.
            if again {
                *reply(own) = answered("I go on.");
            }
        });
        broker.run_ended(&runs[0]);
        broker.run_ended(&runs[1]);
        ends_so(&theater, OTHER, "complete");
        if plans {
            let told = next(&mut theater, CHAT).await;
            let said = told.texts().last().unwrap().to_string();
            assert!(
                said.contains(
                    "and this chat was in Plan mode as it wrote that, so it does not go on"
                ),
                "{said}"
            );
            told.completes();
        } else {
            next(&mut theater, OTHER).await.completes();
        }
    }
}

#[tokio::test]
async fn what_an_account_has_left_is_asked_before_a_chat_starts_on_it() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    *theater.app.state::<Stage>().usage.lock().unwrap() = Some(room(100.0));
    let said = agent.refused("chat_message", asks("there")).await;
    assert!(
        said.contains("the account Work, which is at its usage limit until 20"),
        "{said}"
    );
    nothing(&mut theater).await;
}

/// What an account has left was read just now, and is not asked before its chats go on.
fn has_room(theater: &Theater) {
    let mut read = room(3.0);
    // It counts for as long as a full computer takes with the test.
    read.checked_at += 600;
    let usage = theater.app.state::<crate::usage::UsageState>();
    usage.read_as(ACCOUNT, "", read);
}
/// What was read of an account's use a minute and a half ago, and what its CLI tells of that now.
pub(super) fn has_used(theater: &Theater, was: f64, is: f64) {
    let mut read = room(was);
    read.checked_at -= 91;
    let usage = theater.app.state::<crate::usage::UsageState>();
    usage.read_as(ACCOUNT, "", read);
    lock(&theater.app.state::<StartedChats>().asked_for_use).clear();
    *theater.app.state::<Stage>().usage.lock().unwrap() = Some(room(is));
}

#[tokio::test]
async fn an_answer_has_a_chat_go_on_by_what_its_account_has_left_now() {
    // A limit may have come since that was read, or gone. The third is read elsewhere, just as one looks whether it has
    // to be asked.
    let reads = [
        (99.0, 100.0, false),
        (99.0, 10.0, false),
        (99.0, 100.0, true),
        (100.0, 10.0, false),
    ];
    for (was, is, meanwhile) in reads {
        // Whether the chat it asked rested, or replied and then wrote back.
        for replies in [false, true] {
            let mut theater = Theater::open();
            let uses = |theater: &Theater| {
                has_used(theater, was, is);
                let stage = theater.app.state::<Stage>();
                if meanwhile {
                    let told = stage.usage.lock().unwrap().take();
                    *stage.meanwhile.lock().unwrap() = told;
                }
            };
            if replies {
                let (mut agent, _, asked) = asked_as_it_replied(&theater);
                uses(&theater);
                let yes = answer(CHAT, "Yes.", asked);
                agent.told("chat_message", yes).await;
            } else {
                let mut agent = two(&theater, false);
                agent.told("chat_message", asks("here")).await;
                let playing = next(&mut theater, OTHER).await;
                uses(&theater);
                playing.says("Yes.");
                playing.completes();
            }
            if is < 100.0 {
                let woken = next(&mut theater, CHAT).await;
                assert!(woken.texts().last().unwrap().ends_with("Yes."));
                woken.completes();
            } else {
                let stage = theater.app.state::<Stage>();
                let was_read = |_: &Theater| {
                    let both = [&stage.usage, &stage.meanwhile];
                    both.iter().all(|told| told.lock().unwrap().is_none())
                };
                theater.until("read it", was_read).await;
                nothing(&mut theater).await;
                assert_eq!(theater.messages(CHAT).len(), 2);
            }
        }
    }
}

/// An account at its limit is asked once as something waits for a chat of it, and not at each look after that.
#[tokio::test]
async fn an_account_at_its_limit_is_not_asked_again_and_again() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    has_used(&theater, 100.0, 100.0);
    let asked = || {
        let stage = theater.app.state::<Stage>();
        stage.asked.load(std::sync::atomic::Ordering::SeqCst)
    };
    let before = asked();
    playing.says("Yes.");
    playing.completes();
    theater.until("asked", |_| asked() > before).await;
    let chats = theater.app.state::<StartedChats>();
    let is_told = |_: &Theater| {
        let asked = lock(&chats.asked_for_use);
        asked.values().all(Option::is_some)
    };
    theater.until("told", is_told).await;
    // That was a minute ago by now.
    let usage = theater.app.state::<crate::usage::UsageState>();
    let mut read = room(100.0);
    read.checked_at -= 65;
    usage.read_as(ACCOUNT, "", read);
    let ago = Instant::now().checked_sub(std::time::Duration::from_secs(60));
    lock(&chats.asked_for_use).insert(ACCOUNT.into(), ago);
    for _ in 0..3 {
        looks(&theater).await;
    }
    assert_eq!(asked(), before + 1);
    assert_eq!(theater.messages(CHAT).len(), 2);
}

#[tokio::test]
async fn what_an_account_has_left_is_asked_before_a_chat_goes_on_by_itself() {
    for (used, goes_on) in [(100.0, false), (10.0, true)] {
        let mut theater = Theater::open();
        let (_, broker, _) = asked_as_it_replied(&theater);
        // What was read before says the other.
        has_used(&theater, 110.0 - used, used);
        broker.run_ended(&last_run(&theater, OTHER));
        ends_so(&theater, OTHER, "complete");
        if goes_on {
            next(&mut theater, OTHER).await.completes();
            continue;
        }
        let is_full = |_: &Theater| {
            let left = broker.unread();
            left.iter().any(|own| own.text.contains("usage limit"))
        };
        theater.until("told why not", is_full).await;
        nothing(&mut theater).await;
    }
}

// ---- Another computer ---------------------------------------------------------------------------------

#[tokio::test]
async fn a_chat_that_replies_on_another_computer_goes_on_with_a_question_once_it_ended() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    waits_elsewhere(&theater, OTHER, &[THIRD]);
    let run = last_run(&theater, CHAT);
    let broker = broker(&theater, &[(&run, CHAT)]);
    let said = agent.refused("chat_message", asks("nowhere")).await;
    assert!(said.contains("is replying on another computer"), "{said}");
    let said = agent.told("chat_message", asks("here")).await;
    assert!(
        said.contains(
            "is replying on another computer, and goes on with it once that reply has ended."
        ) && said.contains("so you may simply end your turn"),
        "{said}"
    );
    nothing(&mut theater).await;
    assert_eq!(broker.unread().len(), 1);
    // Its chat comes here, so that the stage may play what this has it do.
    stands_so(&theater, OTHER, |own| {
        own["settings"]["connectionId"] = ACCOUNT.into();
        reply(own)["status"] = "complete".into();
    });
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(playing.texts().last(), Some(&"Did it fail there too?"));
    playing.completes();
}

#[tokio::test]
async fn a_chat_that_replies_here_reads_what_it_is_written_wherever_it_goes_next() {
    let theater = Theater::open();
    let mut agent = two(&theater, true);
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "running".into();
        own["settings"]["connectionId"] = ELSEWHERE.into();
    });
    let broker = broker(&theater, &[(&last_run(&theater, OTHER), OTHER)]);
    let said = agent.told("chat_message", asks("nowhere")).await;
    assert!(said.contains("reads it with its next tool call."), "{said}");
    assert!(broker.deliver(OTHER).is_some());
}

#[tokio::test]
async fn what_another_computer_had_a_chat_go_on_with_is_heard_though_nobody_saw_it_run() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    looks(&theater).await;
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    stands_so(&theater, OTHER, |own| {
        own["settings"]["connectionId"] = ELSEWHERE.into();
    });
    playing.says("I asked the icon's chat.");
    playing.completes();
    let woken = next(&mut theater, CHAT).await;
    woken.completes();
    theater.ends(CHAT, "complete").await;
    // That chat went on there with what came back to it, between two looks from here, and the one it did so
    // for cannot be read just then.
    let mut brought = now(said("The chat \"Draw the icon\" has finished."));
    brought["senders"] = json!([{"chatId": THIRD, "name": "Draw the icon", "result": "complete"}]);
    brought[ANSWER_TO] = CHAT.into();
    brought[GOES_ON_WITH] = theater.messages(OTHER)[2]["id"].clone();
    let shows = {
        let chats = theater.app.state::<StartedChats>();
        let _one = lock(&chats.one);
        stands_so(&theater, OTHER, |own| {
            let messages = own["messages"].as_array_mut().unwrap();
            messages.extend([brought.clone(), now(answered("The blue one."))]);
        });
        changes_unread(&theater, CHAT, |_| {})
    };
    nothing(&mut theater).await;
    shows();
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(said.ends_with("Its reply:\n\nThe blue one."), "{said}");
    woken.completes();
    theater.ends(CHAT, "complete").await;
    nothing(&mut theater).await;
}

#[tokio::test]
async fn the_rest_of_an_answer_from_another_computer_is_for_whom_its_beginning_was() {
    let mut theater = Theater::open();
    let asks = |words: &str, by: &str, needed_for: &Value| {
        let mut message = said(words);
        message["senders"] = json!([{"chatId": by, "name": "Its chat"}]);
        message[ANSWER_TO] = by.into();
        message[NEEDED_FOR] = needed_for["id"].clone();
        message
    };
    let brings = |words: &str, from: &str, by: &str, goes_on_with: &Value| {
        let mut message = said(words);
        message["senders"] = json!([{"chatId": from, "name": "Its chat", "result": "complete"}]);
        message[ANSWER_TO] = by.into();
        message[GOES_ON_WITH] = goes_on_with["id"].clone();
        message
    };
    // The third asked the first, which asked the second there: that one said that it asks on.
    let drawing = said("Draw it");
    let asked = asks("Which one?", THIRD, &drawing);
    let further = asks("Which?", CHAT, &asked);
    let began = brings("It asks on.", OTHER, THIRD, &asked);
    let first = [asked, answered("I ask."), began, answered("I wait.")];
    let second = [further.clone(), answered("I ask on.")];
    let chats = [
        own(&theater, CHAT, "Fix the scrollbar", &first),
        own(&theater, OTHER, "Move the updates", &second),
        own(
            &theater,
            THIRD,
            "Draw the icon",
            &[drawing, answered("Drawn.")],
        ),
    ];
    theater.save(&chats, |_| {});
    begins(&theater);
    nothing(&mut theater).await;
    let rest = now(brings("It is blue.", THIRD, CHAT, &further));
    stands_so(&theater, OTHER, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([rest.clone(), now(answered("The blue one."))]);
    });
    let goes_on = next(&mut theater, CHAT).await;
    let came = theater.messages(CHAT);
    let came = &came[came.len() - 2];
    let asked = theater.messages(CHAT)[0]["id"].clone();
    assert_eq!(
        (&came[ANSWER_TO], &came[GOES_ON_WITH]),
        (&THIRD.into(), &asked)
    );
    goes_on.completes();
}

/// The second chat went on for the first with this, which another one had brought it.
fn the_rest_came(theater: &Theater, words: &str) {
    let request = theater.messages(OTHER)[2].clone();
    let mut brought = now(said("The chat \"Draw the icon\" has finished."));
    brought["senders"] = json!([{"chatId": THIRD, "name": "Draw the icon", "result": "complete"}]);
    brought[ANSWER_TO] = CHAT.into();
    brought[GOES_ON_WITH] = request["id"].clone();
    stands_so(theater, OTHER, |own| {
        reply(own)["status"] = "complete".into();
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([brought.clone(), now(answered(words))]);
    });
}

#[tokio::test]
async fn what_an_agent_reads_as_it_came_is_told_no_more() {
    for waits in [false, true] {
        let mut theater = Theater::open();
        let mut agent = two_unwatched(&theater, true);
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        stands_so(&theater, OTHER, |own| {
            own["settings"]["connectionId"] = ELSEWHERE.into();
        });
        playing.says("I asked the icon's chat.");
        playing.completes();
        theater.ends(OTHER, "complete").await;
        let said = agent.told("chat_read", json!({"chat": OTHER})).await;
        assert!(said.ends_with("I asked the icon's chat."), "{said}");
        // Its computer had it go on since, at which nobody looked here before the agent does.
        the_rest_came(&theater, "The blue one.");
        let said = match waits {
            true => agent.told("chat_wait", json!({})).await,
            false => agent.told("chat_read", json!({"chat": OTHER})).await,
        };
        assert!(said.ends_with("Its reply:\n\nThe blue one."), "{said}");
        looks(&theater).await;
        assert!(asked_of(&theater).is_empty(), "it is told once more");
    }
}

#[tokio::test]
async fn what_came_as_an_agent_is_woken_is_told_with_it() {
    for elsewhere in [false, true] {
        let mut theater = Theater::open();
        let mut agent = two_unwatched(&theater, false);
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        looks(&theater).await;
        if elsewhere {
            stands_so(&theater, OTHER, |own| {
                own["settings"]["connectionId"] = ELSEWHERE.into();
            });
        }
        playing.says("I asked the icon's chat.");
        playing.completes();
        theater.ends(OTHER, "complete").await;
        // It went on after the look that saw it at work, more than once.
        the_rest_came(&theater, "The blue one.");
        the_rest_came(&theater, "Its frame is grey.");
        has_room(&theater);
        let app = theater.app.clone();
        let woke = crate::panics::spawn_blocking_tokio(move || {
            let (chats, studio) = (app.state::<StartedChats>(), supervisor::host(&app));
            wake(&app, &chats, &studio, CHAT);
        });
        let woken = next(&mut theater, CHAT).await;
        woke.await.unwrap();
        let words = woken.texts().last().unwrap().to_string();
        assert!(
            words.ends_with("I asked the icon's chat.\n\nThe blue one.\n\nIts frame is grey."),
            "{words}"
        );
        woken.completes();
        theater.ends(CHAT, "complete").await;
        nothing(&mut theater).await;
        assert!(asked_of(&theater).is_empty(), "it waits for nothing more");
        if !elsewhere {
            continue;
        }
        // Of what that computer has it do for that later, it hears that alone.
        the_rest_came(&theater, "And its door is red.");
        has_room(&theater);
        looks(&theater).await;
        let woken = next(&mut theater, CHAT).await;
        let words = woken.texts().last().unwrap().to_string();
        assert!(
            words.ends_with("Its reply:\n\nAnd its door is red."),
            "{words}"
        );
        woken.completes();
    }
}

#[tokio::test]
async fn what_came_at_once_from_another_computer_each_hears_once() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    stands_so(&theater, OTHER, |own| {
        own["settings"]["connectionId"] = ELSEWHERE.into();
    });
    playing.fails("Overloaded");
    let woken = next(&mut theater, CHAT).await;
    let said_so = woken.texts().last().unwrap().to_string();
    assert!(said_so.contains("failed: Overloaded"), "{said_so}");
    woken.completes();
    theater.ends(CHAT, "complete").await;
    // Its user there tries that again, another agent asks it something, and its user has it do more, all before any
    // of it came here.
    let mut asked = now(said("Which one?"));
    asked["senders"] = json!([{"chatId": THIRD, "name": "Draw the icon"}]);
    asked[ANSWER_TO] = THIRD.into();
    let came = [
        // Its clock runs behind.
        answered("It failed there too."),
        asked.clone(),
        now(answered("The blue one.")),
        now(said("And now?")),
        now(answered("Nothing new.")),
    ];
    stands_so(&theater, OTHER, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.pop();
        messages.extend(came.clone());
    });
    let mut woken = [theater.next().await, theater.next().await];
    woken.sort_by_key(|own| own.request.conversation_id.clone());
    let words = woken
        .each_ref()
        .map(|own| own.texts().last().unwrap().to_string());
    assert!(
        words[0].ends_with("Its reply:\n\nIt failed there too."),
        "{words:?}"
    );
    assert!(
        words[1].ends_with("Its reply:\n\nThe blue one."),
        "{words:?}"
    );
    let [one, other] = woken;
    one.completes();
    other.completes();
    theater.ends(CHAT, "complete").await;
    theater.ends(THIRD, "complete").await;
    nothing(&mut theater).await;
    // What it answers one of them after that is told by itself.
    (asked["id"], asked["createdAt"]) = ("later".into(), now(json!({}))["createdAt"].clone());
    stands_so(&theater, OTHER, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([asked.clone(), now(answered("The red one."))]);
    });
    let woken = next(&mut theater, THIRD).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(
        words.ends_with("Its reply:\n\nThe red one.") && !words.contains("blue"),
        "{words}"
    );
    woken.completes();
    theater.ends(THIRD, "complete").await;
    nothing(&mut theater).await;
}

#[tokio::test]
async fn what_a_chat_works_on_as_the_app_begins_is_heard_and_nothing_before_it() {
    let mut theater = Theater::open();
    let asks = |words: &str| {
        let mut asked = now(said(words));
        asked["senders"] = json!([{"chatId": CHAT, "name": "Fix the scrollbar"}]);
        asked[ANSWER_TO] = CHAT.into();
        asked
    };
    let mut runs = now(answered("No."));
    runs["status"] = "running".into();
    let asker = [said("Fix it"), answered("I asked.")];
    let works = [
        asks("Did it fail there too?"),
        now(answered("Yes.")),
        asks("And on 2.0?"),
        runs,
    ];
    let mut elsewhere = own(&theater, OTHER, "Move the updates", &works);
    elsewhere["settings"]["connectionId"] = ELSEWHERE.into();
    let chats = [own(&theater, CHAT, "Fix the scrollbar", &asker), elsewhere];
    theater.save(&chats, |_| {});
    begins(&theater);
    nothing(&mut theater).await;
    let waits = lock(&theater.app.state::<StartedChats>().unheard).len();
    assert_eq!(waits, 1);
    ends_so(&theater, OTHER, "complete");
    let woken = next(&mut theater, CHAT).await;
    let words = woken.texts().last().unwrap().to_string();
    assert!(
        words.ends_with("Its reply:\n\nNo.") && !words.contains("Yes."),
        "{words}"
    );
    woken.completes();
}

/// What an agent asked of the second chat, which replies here, for a message that has yet to come here from another
/// computer: of a chat that is known here, whose agent can hear it, and of one that has yet to come itself, for which
/// it waits. Once that is here and its user took it back, nobody needs it any more.
#[tokio::test]
async fn what_is_for_a_message_that_has_yet_to_come_is_no_less_needed() {
    for (is_known, takes_back) in [(true, false), (false, false), (true, true)] {
        let mut theater = Theater::open();
        let wish = now(said("And on 2.0?"));
        let mut asker = own(
            &theater,
            CHAT,
            "Fix the scrollbar",
            &[said("Fix it"), answered("Done.")],
        );
        asker["settings"]["connectionId"] = ELSEWHERE.into();
        let mut asked = now(said("Did it fail there too?"));
        asked["senders"] = json!([{"chatId": CHAT, "name": "Fix the scrollbar"}]);
        asked[ANSWER_TO] = CHAT.into();
        asked[NEEDED_FOR] = wish["id"].clone();
        let mut asks_on = now(answered("I ask the icon's chat."));
        asks_on["status"] = "running".into();
        let run = text(&asks_on, "runId").unwrap().to_owned();
        let works = own(&theater, OTHER, "Move the updates", &[asked, asks_on]);
        let icon = [said("Draw it"), answered("Drawn.")];
        let icon = own(&theater, THIRD, "Draw the icon", &icon);
        let mut chats = vec![works, icon];
        if is_known {
            chats.push(asker.clone());
        }
        theater.save(&chats, |_| {});
        begins(&theater);
        looks(&theater).await;
        let mut second = Agent::of(&theater.app, OTHER, &run);
        let ask = json!({"chat": THIRD, "message": "Which one?", "answer_goes": "here"});
        second.told("chat_message", ask).await;
        let third = next(&mut theater, THIRD).await;
        ends_so(&theater, OTHER, "complete");
        looks(&theater).await;
        let comes = |theater: &Theater| {
            let mut came = asker.clone();
            came["messages"].as_array_mut().unwrap().push(wish.clone());
            let mut chats = theater.saved()["conversations"].as_array().unwrap().clone();
            chats.retain(|own| own["id"] != CHAT);
            chats.push(came);
            theater.save(&chats, |_| {});
        };
        if takes_back {
            comes(&theater);
            looks(&theater).await;
            stands_so(&theater, CHAT, |own| {
                let messages = own["messages"].as_array_mut().unwrap();
                messages.truncate(2);
                messages.push(now(said("Never mind.")));
            });
        }
        third.says("The blue one.");
        third.completes();
        theater.ends(THIRD, "complete").await;
        if takes_back {
            nothing(&mut theater).await;
            continue;
        }
        if !is_known {
            nothing(&mut theater).await;
            comes(&theater);
        }
        let goes_on = next(&mut theater, OTHER).await;
        let came = theater.messages(OTHER);
        assert_eq!(came[came.len() - 2][ANSWER_TO], CHAT);
        goes_on.completes();
    }
}

/// The same where a chat that had answered another one is asked before anything looked at it.
#[tokio::test]
async fn a_chat_that_is_asked_at_once_tells_nobody_what_it_had_answered_before() {
    let mut theater = Theater::open();
    let mut agent = two_unwatched(&theater, true);
    adds_a_third(&theater, &[said("Draw it"), answered("I asked.")]);
    stands_so(&theater, OTHER, |own| {
        let mut asked = said("Which one?");
        asked["senders"] = json!([{"chatId": THIRD, "name": "Draw the icon"}]);
        asked[ANSWER_TO] = THIRD.into();
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([asked, answered("The blue one.")]);
    });
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    looks(&theater).await;
    playing.completes();
    theater.ends(OTHER, "complete").await;
    nothing(&mut theater).await;
    let asked = asked_of(&theater);
    assert_eq!(asked.keys().collect::<Vec<_>>(), [CHAT]);
}

/// The second chat works here for the first, of which nothing came here yet. Where another computer runs that one, it
/// tells it, and this one where that ran here by the time the answer came, wherever it goes next.
#[tokio::test]
async fn an_answer_to_a_chat_that_had_yet_to_come_here_is_told_by_whoever_runs_that() {
    for runs_here in [false, true] {
        comes_late(runs_here).await;
    }
}
async fn comes_late(runs_here: bool) {
    let mut theater = Theater::open();
    let wish = now(said("Fix it"));
    let mut asked = now(said("Did it fail there too?"));
    asked["senders"] = json!([{"chatId": CHAT, "name": "Fix the scrollbar"}]);
    asked[ANSWER_TO] = CHAT.into();
    asked[NEEDED_FOR] = wish["id"].clone();
    let mut works = now(answered("Yes."));
    works["status"] = "running".into();
    let works = own(&theater, OTHER, "Move the updates", &[asked, works]);
    theater.save(&[works], |_| {});
    begins(&theater);
    looks(&theater).await;
    let account = json!({"connectionId": ELSEWHERE, "installed": true, "auth": "ready"});
    theater.app.state::<crate::devices::Devices>().knows(vec![
        json!({"environmentId": SERVER, "online": true, "connections": [account]}),
    ]);
    let comes = |theater: &Theater, asker: Value| {
        let mut chats = theater.saved()["conversations"].as_array().unwrap().clone();
        chats.push(asker);
        theater.save(&chats, |_| {});
    };
    if runs_here {
        let mut replies = now(answered("I ask."));
        replies["status"] = "running".into();
        let asker = own(&theater, CHAT, "Fix the scrollbar", &[wish, replies]);
        comes(&theater, asker);
        looks(&theater).await;
        ends_so(&theater, OTHER, "complete");
        looks(&theater).await;
        stands_so(&theater, CHAT, |own| {
            own["settings"]["connectionId"] = ELSEWHERE.into();
            reply(own)["status"] = "complete".into();
        });
        heard(&theater).await;
        assert!(theater.messages(CHAT).len() > 2);
        return;
    }
    ends_so(&theater, OTHER, "complete");
    looks(&theater).await;
    // That chat comes with what its own computer told it, and what it did with that.
    let mut told = now(said("The chat \"Move the updates\" has finished."));
    told["senders"] = json!([{"chatId": OTHER, "name": "Move the updates", "result": "complete"}]);
    told[GOES_ON_WITH] = wish["id"].clone();
    let messages = [
        wish,
        now(answered("I ask.")),
        told,
        now(answered("Then I fix both.")),
    ];
    let mut asker = own(&theater, CHAT, "Fix the scrollbar", &messages);
    asker["settings"]["connectionId"] = ELSEWHERE.into();
    comes(&theater, asker);
    nothing(&mut theater).await;
    assert!(asked_of(&theater).is_empty());
    assert_eq!(theater.messages(CHAT).len(), 4);
}

#[tokio::test]
async fn what_was_answered_before_the_app_began_is_told_no_more() {
    let mut theater = Theater::open();
    let mut asked = now(said("Did it fail there too?"));
    asked["senders"] = json!([{"chatId": CHAT, "name": "Fix the scrollbar"}]);
    asked[ANSWER_TO] = CHAT.into();
    let mut old = asked.clone();
    (old["id"], old["createdAt"]) = ("old".into(), "2026-12-20T14:00:00.000Z".into());
    let chats = [
        own(
            &theater,
            CHAT,
            "Fix the scrollbar",
            &[said("Fix it"), answered("I asked.")],
        ),
        own(
            &theater,
            OTHER,
            "Move the updates",
            &[asked, now(answered("Yes."))],
        ),
    ];
    theater.save(&chats, |_| {});
    begins(&theater);
    nothing(&mut theater).await;
    assert!(asked_of(&theater).is_empty());
    // One that comes late, as another computer had it, brings nothing new.
    adds_a_third(&theater, &[old, answered("No.")]);
    nothing(&mut theater).await;
    assert!(asked_of(&theater).is_empty());
    // Nor does what its user has the other one do since, on a computer whose clock runs behind.
    stands_so(&theater, OTHER, |own| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([said("And now?"), answered("Nothing new.")]);
    });
    nothing(&mut theater).await;
    assert!(asked_of(&theater).is_empty());
}

#[tokio::test]
async fn an_answer_follows_a_chat_that_moved_to_another_computer() {
    // What is still to come its new computer follows, and what came goes there from here.
    for came in [false, true] {
        let mut theater = Theater::open();
        let mut agent = two(&theater, true);
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        playing.says("Yes.");
        let mut playing = Some(playing);
        if came {
            playing.take().unwrap().completes();
            theater.ends(OTHER, "complete").await;
        }
        stands_so(&theater, CHAT, |own| {
            own["settings"]["connectionId"] = ELSEWHERE.into();
            reply(own)["status"] = "complete".into();
        });
        // That computer is here, as the relay knows it.
        let account = json!({"connectionId": ELSEWHERE, "installed": true, "auth": "ready"});
        theater.app.state::<crate::devices::Devices>().knows(vec![
            json!({"environmentId": SERVER, "online": true, "connections": [account]}),
        ]);
        looks(&theater).await;
        if let Some(playing) = playing {
            playing.completes();
            theater.ends(OTHER, "complete").await;
        }
        // Nothing is left here, once what the other one's account has left was asked.
        heard(&theater).await;
        let gone = theater.messages(CHAT).len() > 2;
        assert_eq!(gone, came);
    }
}

// ---- Between the two -------------------------------------------------------------------------------------

#[tokio::test]
async fn a_chat_that_works_for_an_agent_answers_it_once() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let runs = [last_run(&theater, CHAT), playing.request.run_id.clone()];
    let broker = broker(&theater, &[(&runs[0], CHAT), (&runs[1], OTHER)]);
    // What it asks more of it meanwhile belongs into the answer it waits for already.
    let more = json!({"chat": OTHER, "message": "And on 2.0?", "answer_goes": "here"});
    let said = agent.told("chat_message", more).await;
    assert!(
        said.ends_with("It answers with its reply, which comes back to you as before."),
        "{said}"
    );
    let read = broker.deliver(OTHER).unwrap();
    assert!(read.contains("put it into your final answer"), "{read}");
    broker.run_ended(&runs[1]);
    playing.says("On both.");
    playing.completes();
    let said = agent.told("chat_wait", json!({})).await;
    assert!(said.ends_with("Its reply:\n\nOn both."), "{said}");
    nothing(&mut theater).await;
    assert_eq!(theater.messages(OTHER).len(), 4, "it is asked once");
}

#[tokio::test]
async fn a_wait_for_all_goes_on_for_those_that_wait_for_nobody() {
    let mut theater = Theater::open();
    let (mut agent, [second, third]) = asked_two(&mut theater).await;
    let runs = [last_run(&theater, CHAT), second.request.run_id.clone()];
    let broker = broker(&theater, &[(&runs[0], CHAT), (&runs[1], OTHER)]);
    let mut other = Agent::of(&theater.app, OTHER, &runs[1]);
    let back = json!({"chat": CHAT, "message": "Which one?", "answer_goes": "here"});
    other.told("chat_message", back).await;
    broker.deliver(CHAT).unwrap();
    broker.run_ended(&runs[1]);
    second.says("I asked you.");
    second.completes();
    theater.ends(OTHER, "complete").await;
    agent.waits_for(&theater, json!({})).await;
    looks(&theater).await;
    agent.waits();
    third.says("The blue one.");
    third.completes();
    let (said, error) = agent.hears().await;
    assert!(
        !error && said.ends_with("The blue one.") && !said.contains("I asked you."),
        "{said}"
    );
}

#[tokio::test]
async fn a_chat_that_ends_as_it_starts_is_heard_of_all_the_same() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    let asked = json!({"title": "Review of the diff", "message": "Review it."});
    agent.told("chat_start", asked).await;
    // It fails before the app looks at its chats again.
    theater.next().await.fails("Overloaded");
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(
        said.contains(", which you started, failed: Overloaded"),
        "{said}"
    );
    woken.completes();
}
