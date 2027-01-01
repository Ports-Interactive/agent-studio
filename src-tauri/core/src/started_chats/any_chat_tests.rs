//! An agent writes to chats it did not start, over the app with no window and replies on a stage: its
//! calls go the way its CLI's do, and what they answer comes back that way.
use super::*;
use crate::{
    providers::{
        questions::Questions,
        workflow_calls::{Context, Session},
    },
    reservations::{Broker, Letter, ReadBy, Sink},
    sends::{
        limits::iso,
        tests::{answered, chat, cut, said, Played, Theater, ACCOUNT, CHAT, NEVER, OTHER},
    },
    usage::{LimitWindow, UsageSnapshot},
};
use std::collections::BTreeSet;

pub(super) const THIRD: &str = "a0000000-0000-4000-8000-00000000000c";

/// The agent of a reply of a chat, which calls Agent Studio's tools as its CLI has it do.
pub(super) struct Agent {
    session: Session,
    calls: usize,
}

impl Agent {
    /// Of a reply with this run in the chat `of`.
    pub(super) fn of(app: &App, of: &str, run: &str) -> Self {
        let hub = app.state::<Questions>().4.clone();
        let mut session = hub.open(run, Some(ACCOUNT.into()));
        let answers = app.clone();
        session.attach(Some(Context {
            conversation_id: of.into(),
            connection_id: Some(ACCOUNT.into()),
            mission: None,
            emit: Arc::new(move |call: &Call| {
                crate::workflows::calls::answer(&answers, call.clone());
            }),
            is_job: Some(Arc::new(|_: &str| false)),
        }));
        Self { session, calls: 0 }
    }

    /// Calls a tool, whose answer `hears` brings.
    pub(super) fn asks(&mut self, tool: &str, input: Value) {
        self.calls += 1;
        let id = format!("tool-{}", self.calls);
        self.session.observe_claude(&json!({
            "type": "assistant", "parent_tool_use_id": null, "message": {"content": [{
                "type": "tool_use", "id": id, "name": format!("mcp__agent_studio__{tool}"),
                "input": input,
            }]},
        }));
        let asked = self.session.claude(&json!({
            "type": "control_request", "request_id": id, "request": {
                "subtype": "mcp_message", "server_name": "agent_studio", "message": {
                    "jsonrpc": "2.0", "id": self.calls, "method": "tools/call",
                    "params": {"name": tool, "arguments": input},
                },
            },
        }));
        assert_eq!(asked, Some(None), "{tool} was not handed on");
    }

    pub(super) async fn hears(&mut self) -> (String, bool) {
        let answer = tokio::time::timeout(NEVER, self.session.rx.recv());
        let answer = answer.await.expect("an answer").unwrap();
        let said = &answer.payload["response"]["response"]["mcp_response"]["result"];
        let said = (
            text(&said["content"][0], "text").unwrap().to_owned(),
            said["isError"] == true,
        );
        self.session.delivered(answer, Ok(()));
        said
    }

    pub(super) async fn calls(&mut self, tool: &str, input: Value) -> (String, bool) {
        self.asks(tool, input);
        self.hears().await
    }
    /// What a call that is refused says.
    pub(super) async fn refused(&mut self, tool: &str, input: Value) -> String {
        let (said, error) = self.calls(tool, input).await;
        assert!(error, "{said}");
        said
    }
    pub(super) async fn told(&mut self, tool: &str, input: Value) -> String {
        let (said, error) = self.calls(tool, input).await;
        assert!(!error, "{said}");
        said
    }

    /// Calls chat_wait, which the app holds by then.
    pub(super) async fn waits_for(&mut self, theater: &Theater, input: Value) {
        let held = || lock(&theater.app.state::<StartedChats>().waits).len();
        let before = held();
        self.asks("chat_wait", input);
        theater.until("held its wait", |_| held() > before).await;
    }
    /// That nothing came for it.
    pub(super) fn waits(&mut self) {
        if let Ok(answer) = self.session.rx.try_recv() {
            panic!("it was answered: {}", answer.payload);
        }
    }
}

/// A chat of the user's, by its title, on this computer.
pub(super) fn own(theater: &Theater, id: &str, title: &str, messages: &[Value]) -> Value {
    let mut own = chat(id, messages);
    own["title"] = title.into();
    own["location"] = json!({
        "computerId": theater.index()["fleet"]["computers"][0]["id"],
        "environmentId": theater.computer, "path": "",
    });
    own
}

/// Two chats of the user's, the second put away, and the agent of the first, whose reply `running` tells.
pub(super) fn two(theater: &Theater, running: bool) -> Agent {
    let agent = two_unwatched(theater, running);
    crate::workflows::keep_running(&theater.app);
    agent
}
/// The same where the app looks at them only as a test, or a call of their agents, has it do so.
pub(super) fn two_unwatched(theater: &Theater, running: bool) -> Agent {
    let mut reply = answered("I ask the other chat.");
    let run = text(&reply, "runId").unwrap().to_owned();
    if running {
        reply["status"] = "running".into();
    }
    let asker = own(theater, CHAT, "Fix the scrollbar", &[said("Fix it"), reply]);
    let mut asked = own(
        theater,
        OTHER,
        "Move the updates",
        &[said("Move them"), answered("Moved.")],
    );
    asked["archived"] = true.into();
    theater.save(&[asker, asked], |_| {});
    is_ready(theater);
    Agent::of(&theater.app, CHAT, &run)
}
fn is_ready(theater: &Theater) {
    let sends = theater.app.state::<crate::sends::Sends>();
    sends.accounts.seen(ACCOUNT, true, "ready");
    crate::workflows::window_started(&theater.app);
}
/// The app begins to look at these chats.
pub(super) fn begins(theater: &Theater) {
    is_ready(theater);
    crate::workflows::keep_running(&theater.app);
}

pub(super) fn asks(answer_goes: &str) -> Value {
    json!({"chat": "Move the updates", "message": "Did it fail there too?", "answer_goes": answer_goes})
}

pub(super) fn asked_of(theater: &Theater) -> BTreeMap<String, BTreeSet<String>> {
    super::asked(&theater.app)
}
/// Whoever asked something heard what came of it.
pub(super) async fn heard(theater: &Theater) {
    let nobody_waits = |theater: &Theater| asked_of(theater).is_empty();
    theater.until("heard", nobody_waits).await;
}

/// Looks at the chats, as the app does every two seconds. A look that answers a wait ends once the agent took
/// that, so a test has to take it meanwhile.
pub(super) async fn looks(theater: &Theater) {
    let app = theater.app.clone();
    let looked = crate::panics::spawn_blocking_tokio(move || look(&app));
    let looked = tokio::time::timeout(NEVER, looked).await;
    looked.expect("a look ends").unwrap();
}
/// That no chat goes on, however often the app looks.
pub(super) async fn nothing(theater: &mut Theater) {
    for _ in 0..3 {
        looks(theater).await;
    }
    theater.nothing().await;
}

/// The reply that runs as the chat went on, with what its agent reads.
pub(super) async fn next(theater: &mut Theater, chat: &str) -> Played {
    let playing = theater.next().await;
    assert_eq!(playing.request.conversation_id.as_deref(), Some(chat));
    playing
}

#[tokio::test]
async fn an_agent_has_a_chat_at_rest_answer_it_and_waits_for_that() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    // A note goes nowhere, and says why.
    let note = json!({"chat": "Move the updates", "message": "Mine is on 2.0."});
    let said = agent.refused("chat_message", note).await;
    assert!(
        said.contains("is at rest") && said.contains("\"here\"") && said.contains("\"there\""),
        "{said}"
    );
    let said = agent.refused("chat_message", asks("nowhere")).await;
    assert!(said.contains("would start it for nothing"), "{said}");
    nothing(&mut theater).await;
    assert_eq!(theater.messages(OTHER).len(), 2);

    let said = agent.told("chat_message", asks("here")).await;
    assert!(
        said.starts_with("Sent: \"Move the updates\" goes on with it now."),
        "{said}"
    );
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(playing.texts().last(), Some(&"Did it fail there too?"));
    let told = playing.request.author.clone().unwrap();
    assert!(
        told.contains("\"Fix the scrollbar\"")
            && told.contains("It needs something from this chat"),
        "{told}"
    );
    assert!(playing.request.native_context().unwrap().contains(&told));
    // It is the user's chat, back from History, and its message says whose it is and who hears the answer.
    let saved = theater.chat(OTHER);
    assert_eq!(
        (&saved["archived"], &saved["startedBy"]),
        (&json!(false), &Value::Null)
    );
    let asked = &saved["messages"][2];
    assert_eq!(
        asked["senders"],
        json!([{"chatId": CHAT, "name": "Fix the scrollbar"}])
    );
    assert_eq!(asked[ANSWER_TO], CHAT);
    let waits = BTreeMap::from([(CHAT.to_owned(), BTreeSet::from([OTHER.to_owned()]))]);
    assert_eq!(asked_of(&theater), waits);

    agent.waits_for(&theater, json!({})).await;
    looks(&theater).await;
    agent.waits();
    playing.says("Yes, now and then.");
    playing.completes();
    let (said, error) = agent.hears().await;
    assert!(!error);
    assert!(
        said.starts_with("The chat \"Move the updates\" (id ")
            && said
                .ends_with(", which you wrote to, has finished. Its reply:\n\nYes, now and then."),
        "{said}"
    );
    heard(&theater).await;
    // It is told once.
    nothing(&mut theater).await;
    assert!(asked_of(&theater).is_empty());
}

#[tokio::test]
async fn an_agent_whose_reply_ended_goes_on_with_what_it_asked_for() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("Yes.");
    playing.completes();
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(
        said.contains(", which you wrote to, has finished. Its reply:\n\nYes."),
        "{said}"
    );
    assert_eq!(woken.request.author, None);
    let brought = json!([{"chatId": OTHER, "name": "Move the updates", "result": "complete"}]);
    assert_eq!(theater.messages(CHAT)[2]["senders"], brought);
    heard(&theater).await;
    woken.completes();
}

#[tokio::test]
async fn what_the_user_had_an_agent_say_is_theirs_to_hear_of() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    // One that a stop cut off goes on so as well.
    let mut asked = theater.chat(OTHER);
    asked["messages"][1] = cut("2026-12-28T23:46:00.000Z");
    let asker = theater.chat(CHAT);
    theater.save(&[asker, asked], |_| {});
    let said = agent.refused("chat_message", asks("here")).await;
    assert!(said.contains("was cut off"), "{said}");
    let said = agent.told("chat_message", asks("there")).await;
    assert!(
        said.contains("its answer stays there for the user"),
        "{said}"
    );
    let playing = next(&mut theater, OTHER).await;
    let told = playing.request.author.clone().unwrap();
    assert!(told.contains("says that the user told it to"), "{told}");
    let stopped = playing.request.stopped.clone().unwrap();
    assert!(stopped.contains("cut your reply off"), "{stopped}");
    let asked = &theater.messages(OTHER)[2];
    assert_eq!(
        asked["senders"],
        json!([{"chatId": CHAT, "name": "Fix the scrollbar"}])
    );
    assert!(asked.get(ANSWER_TO).is_none());
    assert!(asked_of(&theater).is_empty());
    playing.says("Went on.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    nothing(&mut theater).await;
    // The agent may read it all the same.
    let said = agent
        .told("chat_read", json!({"chat": "Move the updates"}))
        .await;
    assert!(said.ends_with("Its reply:\n\nWent on."), "{said}");
}

#[tokio::test]
async fn two_agents_each_hear_what_answers_them_and_nothing_the_user_wrote_after() {
    let mut theater = Theater::open();
    let mut one = two(&theater, true);
    let second = {
        let mut reply = answered("I ask as well.");
        reply["status"] = "running".into();
        let run = text(&reply, "runId").unwrap().to_owned();
        let mut chats = vec![theater.chat(CHAT), theater.chat(OTHER)];
        chats.push(own(
            &theater,
            THIRD,
            "Draw the icon",
            &[said("Draw it"), reply],
        ));
        theater.save(&chats, |_| {});
        Agent::of(&theater.app, THIRD, &run)
    };
    let mut two = second;
    one.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("For the first.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    two.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("For the second.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    let playing = theater.sends(OTHER, "And now?").await;
    // Its user's reply still runs, which neither waits for.
    for (agent, words) in [(&mut one, "For the first."), (&mut two, "For the second.")] {
        let said = agent.told("chat_wait", json!({})).await;
        assert!(said.ends_with(&format!("Its reply:\n\n{words}")), "{said}");
    }
    playing.completes();
}

#[tokio::test]
async fn a_chat_at_rest_that_cannot_go_on_says_why() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    let mut both = vec![theater.chat(CHAT), theater.chat(OTHER)];
    both.push(own(&theater, THIRD, "Fix it again", &[]));
    theater.save(&both, |_| {});
    let write = |chat: &str| json!({"chat": chat, "message": "Go on", "answer_goes": "there"});
    for (chat, says) in [
        (CHAT, "That is this chat."),
        ("Fix the scrollbar", "That is this chat."),
        ("Nobody", "The user has no chat called \"Nobody\"."),
    ] {
        let said = agent.refused("chat_message", write(chat)).await;
        assert!(said.contains(says), "{said}");
    }
    // Its own account and model stay.
    let mut other = write(OTHER);
    other["model"] = "haiku".into();
    let said = agent.refused("chat_message", other).await;
    assert!(
        said.contains("its own account, model and reasoning"),
        "{said}"
    );
    // What its user queued goes first.
    theater
        .app
        .state::<crate::sends::Sends>()
        .accounts
        .found("claude", Some(ACCOUNT), false);
    theater.queues(OTHER, "First this").await;
    let said = agent.refused("chat_message", write(OTHER)).await;
    assert!(said.contains("which goes first"), "{said}");
    theater.save(&both, |_| {});
    // At its limit it hears when that resets.
    let usage = theater.app.state::<crate::usage::UsageState>();
    let resets = crate::diagnostics::now_ms() as i64 + 3_600_000;
    let window = LimitWindow {
        checked_at: None,
        id: "five_hour".into(),
        label: "5-hour".into(),
        used_percent: Some(100.0),
        resets_at: iso(resets).into(),
        window_minutes: Some(300),
        model: None,
        bucket: "claude".into(),
    };
    let full = UsageSnapshot {
        provider: "claude".into(),
        checked_at: crate::usage::now() + 5,
        windows: vec![window],
        context: None,
        credits: None,
        detail: String::new(),
    };
    usage.read_as(ACCOUNT, "", full);
    let said = agent.refused("chat_message", write(OTHER)).await;
    assert!(
        said.contains("the account Work, which is at its usage limit until 20"),
        "{said}"
    );
    nothing(&mut theater).await;
}

#[tokio::test]
async fn a_chat_of_a_workflow_is_that_workflow_s_alone() {
    let theater = Theater::open();
    let mut agent = two(&theater, true);
    let mut chats = vec![theater.chat(CHAT), theater.chat(OTHER)];
    let mut under = own(&theater, THIRD, "Its helper", &[]);
    under["startedBy"] = json!({"chatId": OTHER});
    chats.push(under);
    theater.save(&chats, |_| {});
    let flows = theater.app.state::<Workflows>();
    flows.owns_for_a_test(OTHER);
    for chat in [OTHER, THIRD, "Its helper"] {
        let said = agent
            .refused(
                "chat_message",
                json!({"chat": chat, "message": "x", "answer_goes": "here"}),
            )
            .await;
        assert!(said.contains("belongs to a workflow"), "{said}");
    }
    let said = agent.told("chat_read", json!({"list": "history"})).await;
    assert_eq!(said, "The user has no other chat in History.");
}

#[tokio::test]
async fn an_agent_finds_the_user_s_chats_by_their_list_and_their_words() {
    let theater = Theater::open();
    let mut agent = two(&theater, true);
    let mut chats = vec![theater.chat(CHAT), theater.chat(OTHER)];
    let mut project = own(
        &theater,
        THIRD,
        "Move the icons",
        &[said("Go"), cut("2026-12-28T23:46:00.000Z")],
    );
    project["location"]["path"] = "C:\\work\\bluevox-next".into();
    project["updatedAt"] = "2026-12-21T14:00:00.000Z".into();
    project["settings"]["model"] = "claude-opus-5-6".into();
    chats.push(project);
    theater.save(&chats, |_| {});
    let said = agent.told("chat_read", json!({"list": "chats"})).await;
    let mut lines = said.lines();
    assert_eq!(
        lines.next(),
        Some("The user's chats in Chats, the last used first:")
    );
    let line = lines.next().unwrap();
    assert!(
        line.starts_with("- \"Move the icons\" (id a0000000): cut off by a stop, waits to go on, last used 2026-12-21 ")
            && line.ends_with(", bluevox-next, Opus 5.6"),
        "{line}"
    );
    assert_eq!(lines.next(), None);
    let said = agent
        .told("chat_read", json!({"search": "move UPDATES"}))
        .await;
    assert!(
        said.contains("- \"Move the updates\" (id a0000000): finished, last used ")
            && said.ends_with(", Standalone, Opus, in History")
            && !said.contains("icons"),
        "{said}"
    );
    let said = agent.told("chat_read", json!({"search": "bluevox"})).await;
    assert!(
        said.contains("Move the icons") && !said.contains("updates\""),
        "{said}"
    );
    // Words its title does not all have find it as well, in whichever list it lies.
    for search in [
        json!({"search": "the updates of bluevox", "list": "chats"}),
        json!({"search": "updates of Friday"}),
    ] {
        let said = agent.told("chat_read", search.clone()).await;
        assert!(
            said.contains("has all of these words") && said.contains("in its title or folder"),
            "{said}"
        );
    }
    let said = agent
        .told("chat_read", json!({"search": "updates", "list": "chats"}))
        .await;
    assert!(
        said.starts_with("The user's chats named so (\"updates\")")
            && said.contains("- \"Move the updates\"")
            && said.ends_with(", in History"),
        "{said}"
    );
    let said = agent.told("chat_read", json!({"search": "farol"})).await;
    assert!(
        said.starts_with("No chat of the user's has any of these words (\"farol\") in its title or folder. The user's chats, the last used first:\n")
            && said.contains("Move the icons")
            && said.contains("Move the updates"),
        "{said}"
    );
    let said = agent
        .told("chat_read", json!({"search": "move", "count": 1}))
        .await;
    assert!(
        said.contains("the last 1 of 2; count lists more") && said.contains("Move the icons"),
        "{said}"
    );
    // The start of an id that several share names none of them, and its answer tells them apart.
    let said = agent
        .refused("chat_read", json!({"chat": "a0000000"}))
        .await;
    assert!(
        said.starts_with("Several chats of the user's are called"),
        "{said}"
    );
}

#[tokio::test]
async fn the_window_shows_what_an_agent_asked_and_what_came_back() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    let told: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let into = told.clone();
    let broker = Broker::new(
        Box::new(move |view| {
            let letters = view.messages.iter();
            let letters = letters.map(|own| (own.from.clone(), own.to.clone()));
            into.lock().unwrap().extend(letters);
        }),
        Box::new(|chat| Some(format!("Chat {}", &chat[35..]))),
        Box::new(Vec::new),
        None,
    );
    theater.app.manage(broker.clone());
    let shown: Arc<Mutex<Vec<Value>>> = Arc::default();
    let into = shown.clone();
    let sink: Sink = Arc::new(move |tool| {
        into.lock()
            .unwrap()
            .push(serde_json::to_value(tool).unwrap());
    });
    broker.attach("run", CHAT, Some(sink));
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(
        told.lock().unwrap().last(),
        Some(&(CHAT.into(), OTHER.into()))
    );
    agent.asks("chat_wait", json!({}));
    playing.says("Yes.");
    playing.completes();
    agent.hears().await;
    theater
        .until("shown", |_| !shown.lock().unwrap().is_empty())
        .await;
    let came = shown.lock().unwrap()[0].clone();
    assert_eq!(came["operation"], "receivedMessage");
    assert_eq!(came["detail"], "the chat \"Chat b\" (id a0000000)");
    assert_eq!(came["facts"][0]["value"], "Yes.");
    let back = (OTHER.to_owned(), CHAT.to_owned());
    let came_back = |_: &Theater| told.lock().unwrap().last() == Some(&back);
    theater.until("carried back", came_back).await;
}

/// The broker of the app, with these replies running in chats as it was told of them.
pub(super) fn broker(theater: &Theater, runs: &[(&str, &str)]) -> Arc<Broker> {
    let titles = |chat: &str| match chat {
        CHAT => Some("Fix the scrollbar".to_owned()),
        OTHER => Some("Move the updates".to_owned()),
        THIRD => Some("Draw the icon".to_owned()),
        _ => None,
    };
    let broker = Broker::new(Box::new(|_| {}), Box::new(titles), Box::new(Vec::new), None);
    for (run, chat) in runs {
        broker.run_started(run, chat);
    }
    theater.app.manage(broker.clone());
    let asking = theater.app.clone();
    broker.set_asked(Box::new(move || asking.state::<Workflows>().wake()));
    broker
}

/// What the agent of a chat writes to another that replies, for what its last reply answers.
fn writes(theater: &Theater, from: &str, to: &str, text: &str, goes: Option<Answer>) {
    let broker = rest::broker(&theater.app).unwrap();
    let chats = theater.app.state::<StartedChats>();
    let own = theater.chat(from);
    let by = chats.asker(&own, &last_run(theater, from));
    let marks = rest::marks_of(&chats, &own, &by);
    let run = broker.run_of(to).unwrap();
    let reads = Asker::of(&theater.chat(to), &run);
    let letter = Letter {
        from,
        needed_for: by.needed_for(),
        to,
        text,
        reader: ReadBy {
            run: &run,
            answers: reads.needed_for(),
        },
        answer_goes: goes,
        answers: None,
        comes_back: false,
        marks: &marks,
        plans: false,
    };
    broker.write(letter).unwrap();
}

/// The number of the question that a chat's agent read last.
pub(super) fn number(read: &str) -> u64 {
    let at = read.rfind("answers: ").expect("it asks something") + "answers: ".len();
    let digits: String = read[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap()
}
pub(super) fn answer(chat: &str, words: &str, number: u64) -> Value {
    json!({"chat": chat, "message": words, "answers": number})
}

/// The run of a chat's last reply, as it is saved.
pub(super) fn last_run(theater: &Theater, chat: &str) -> String {
    let messages = theater.messages(chat);
    let reply = messages.iter().rev().find(|own| own["role"] == "assistant");
    text(reply.unwrap(), "runId").unwrap().to_owned()
}

/// Has a chat's last reply stand so.
pub(super) fn stands_so(theater: &Theater, chat: &str, change: impl Fn(&mut Value)) {
    let mut chats = theater.saved()["conversations"].as_array().unwrap().clone();
    let own = chats.iter_mut().find(|own| own["id"] == chat).unwrap();
    change(own);
    theater.save(&chats, |_| {});
}
pub(super) fn reply(chat: &mut Value) -> &mut Value {
    chat["messages"].as_array_mut().unwrap().last_mut().unwrap()
}

/// The first chat at rest after it asked the second something, which replies: that one's agent, and the number
/// of the question it read.
pub(super) fn asked_as_it_replied(theater: &Theater) -> (Agent, Arc<Broker>, u64) {
    two(theater, false);
    stands_so(theater, OTHER, |own| {
        own["archived"] = false.into();
        reply(own)["status"] = "running".into();
    });
    let (asker, asked) = (last_run(theater, CHAT), last_run(theater, OTHER));
    let broker = broker(theater, &[(&asker, CHAT), (&asked, OTHER)]);
    let goes = Some(Answer::Here);
    writes(theater, CHAT, OTHER, "Did it fail there too?", goes);
    // The window hears that the first waits for the second though its own reply ends.
    let waits = BTreeMap::from([(CHAT.to_owned(), BTreeSet::from([OTHER.to_owned()]))]);
    assert_eq!(asked_of(theater), waits);
    broker.run_ended(&asker);
    let read = broker.deliver(OTHER).unwrap();
    assert!(
        read.contains(
            "Did it fail there too?\nIt needs this from you: once you have it, write back"
        ),
        "{read}"
    );
    let agent = Agent::of(&theater.app, OTHER, &asked);
    (agent, broker, number(&read))
}

fn note(chat: &str, words: &str) -> Value {
    json!({"chat": chat, "message": words, "answer_goes": "nowhere"})
}

#[tokio::test]
async fn what_a_working_chat_was_asked_reaches_the_one_that_asked_though_its_reply_ended() {
    let mut theater = Theater::open();
    let (mut agent, broker, asked) = asked_as_it_replied(&theater);
    let asker = "Fix the scrollbar";
    // What does not say that it answers is asked whether it does, or is a note, which starts nothing.
    let bare = json!({"chat": asker, "message": "Yes."});
    let said = agent.refused("chat_message", bare).await;
    assert!(
        said.contains(&format!("waits for your answer to its message {asked}."))
            && said.contains(&format!("send it again with answers: {asked}")),
        "{said}"
    );
    let said = agent
        .refused("chat_message", note(asker, "I look into it."))
        .await;
    assert!(
        said.contains(&format!("send it again with answers: {asked}"))
            && said.contains("A mere note is not sent to a chat at rest."),
        "{said}"
    );
    // Nor is an answer one that asks something back, or that names another question.
    let mut back = answer(asker, "Which one?", asked);
    back["answer_goes"] = "here".into();
    let said = agent.refused("chat_message", back).await;
    assert!(said.contains("goes in a message of its own"), "{said}");
    let said = agent
        .refused("chat_message", answer(asker, "Yes.", asked + 9))
        .await;
    assert!(
        said.contains("asked you nothing with the number")
            && said.ends_with(&format!("is its message {asked}.")),
        "{said}"
    );
    nothing(&mut theater).await;
    for words in ["Yes, now and then.", "And once on 2.0."] {
        let said = agent
            .told("chat_message", answer(asker, words, asked))
            .await;
        assert_eq!(said, "Sent: \"Fix the scrollbar\" goes on with it now.");
        let playing = next(&mut theater, CHAT).await;
        assert_eq!(playing.texts().last(), Some(&words));
        let told = playing.request.author.clone().unwrap();
        assert!(
            told.contains("\"Move the updates\"")
                && told.ends_with("It is that agent's answer to what you had asked it: go on with that now, there is nothing left to wait for."),
            "{told}"
        );
        let messages = theater.messages(CHAT);
        let came = &messages[messages.len() - 2];
        let sender = json!({"chatId": OTHER, "name": "Move the updates"});
        assert_eq!(
            (&came["senders"], &came[ASKED_FOR]),
            (&json!([sender]), &json!(true))
        );
        assert!(came.get(ANSWER_TO).is_none());
        playing.says("Then I leave it.");
        playing.completes();
        theater.ends(CHAT, "complete").await;
    }
    // It goes on for its user, whose news its end is, and nobody hears it for another.
    heard(&theater).await;
    // Once that reply ended its number stands for nothing any more.
    broker.run_ended(&last_run(&theater, OTHER));
    let said = agent
        .refused("chat_message", answer(asker, "Again.", asked))
        .await;
    assert!(said.contains("that you can still answer"), "{said}");
    nothing(&mut theater).await;
}

#[tokio::test]
async fn only_the_question_an_answer_names_is_answered() {
    let mut theater = Theater::open();
    let (mut agent, broker, first) = asked_as_it_replied(&theater);
    writes(&theater, CHAT, OTHER, "And the icon?", Some(Answer::Here));
    let second = number(&broker.deliver(OTHER).unwrap());
    assert_ne!(first, second);
    agent
        .told("chat_message", answer(CHAT, "Yes.", first))
        .await;
    let playing = next(&mut theater, CHAT).await;
    assert_eq!(playing.texts().last(), Some(&"Yes."));
    playing.completes();
    theater.ends(CHAT, "complete").await;
    // It ends its reply without a word on the second, with which it goes on.
    let run = last_run(&theater, OTHER);
    broker.run_ended(&run);
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "complete".into()
    });
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(playing.texts().last(), Some(&"And the icon?"));
    playing.says("It is blue.");
    playing.completes();
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(said.ends_with("Its reply:\n\nIt is blue."), "{said}");
    woken.completes();
    theater.ends(CHAT, "complete").await;
    nothing(&mut theater).await;
}

#[tokio::test]
async fn an_answer_waits_for_a_chat_its_user_put_away_or_stopped_since() {
    let mut theater = Theater::open();
    let (mut agent, broker, asked) = asked_as_it_replied(&theater);
    stands_so(&theater, CHAT, |own| own["archived"] = true.into());
    let said = agent
        .told("chat_message", answer(CHAT, "Yes.", asked))
        .await;
    assert_eq!(said, "\"Fix the scrollbar\" asked you for this, but was put away by the user. It reads your message once it goes on.");
    nothing(&mut theater).await;
    assert_eq!(theater.messages(CHAT).len(), 2);
    // Once its user takes it back it goes on by itself.
    stands_so(&theater, CHAT, |own| own["archived"] = false.into());
    let playing = next(&mut theater, CHAT).await;
    assert_eq!(playing.texts().last(), Some(&"Yes."));
    playing.stops();
    theater.ends(CHAT, "cancelled").await;
    // One they stopped goes on only as they say, and reads it then.
    let said = agent
        .told("chat_message", answer(CHAT, "Twice.", asked))
        .await;
    assert!(said.contains("but was stopped by the user."), "{said}");
    nothing(&mut theater).await;
    broker.run_started("later", CHAT);
    looks(&theater).await;
    let read = broker.deliver(CHAT).unwrap();
    assert!(
        read.contains("Twice.\nIt is that agent's answer to what you had asked it."),
        "{read}"
    );
}

#[tokio::test]
async fn an_answer_its_reader_never_read_has_that_go_on() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "running".into()
    });
    let (asker, asked) = (last_run(&theater, CHAT), last_run(&theater, OTHER));
    let broker = broker(&theater, &[(&asker, CHAT), (&asked, OTHER)]);
    let said = agent.told("chat_message", asks("here")).await;
    assert!(
        said.contains("reads it with its next tool call. What it answers comes back to you as a message, also once your reply has ended"),
        "{said}"
    );
    let question = number(&broker.deliver(OTHER).unwrap());
    let mut other = Agent::of(&theater.app, OTHER, &asked);
    let said = other
        .told("chat_message", answer(CHAT, "Yes, twice.", question))
        .await;
    assert!(said.contains("reads it with its next tool call."), "{said}");
    // Both end, the one that asked without another call.
    broker.run_ended(&asked);
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "complete".into()
    });
    broker.run_ended(&asker);
    nothing(&mut theater).await;
    stands_so(&theater, CHAT, |own| {
        reply(own)["status"] = "complete".into()
    });
    let playing = next(&mut theater, CHAT).await;
    assert_eq!(playing.texts().last(), Some(&"Yes, twice."));
    assert_eq!(theater.messages(CHAT)[2][ASKED_FOR], true);
    playing.completes();
    nothing(&mut theater).await;
}

#[tokio::test]
async fn a_chat_that_ended_without_answering_goes_on_with_what_it_was_asked() {
    for reads in [true, false] {
        let mut theater = Theater::open();
        let mut agent = two(&theater, true);
        let run = last_run(&theater, CHAT);
        let broker = broker(&theater, &[(&run, CHAT), ("asked", OTHER)]);
        // Nothing is needed for this one.
        let goes = Some(Answer::Nowhere);
        writes(&theater, CHAT, OTHER, "Mine is on 2.0.", goes);
        let goes = Some(Answer::Here);
        writes(&theater, CHAT, OTHER, "Did it fail there too?", goes);
        if reads {
            broker.deliver(OTHER).unwrap();
        }
        broker.run_ended("asked");
        // One that waits for it meanwhile is not told how it stood before.
        agent.asks("chat_wait", json!({}));
        let playing = next(&mut theater, OTHER).await;
        assert_eq!(playing.texts().last(), Some(&"Did it fail there too?"));
        assert_eq!(theater.messages(OTHER)[2][ANSWER_TO], CHAT);
        let waits = BTreeMap::from([(CHAT.to_owned(), BTreeSet::from([OTHER.to_owned()]))]);
        assert_eq!(asked_of(&theater), waits);
        agent.waits();
        playing.says("Yes.");
        playing.completes();
        let (said, error) = agent.hears().await;
        assert!(!error && said.ends_with("Its reply:\n\nYes."), "{said}");
        heard(&theater).await;
        // A later note is no answer to it.
        let theirs = theater.sends(OTHER, "And now?").await;
        let mut asked = Agent::of(&theater.app, OTHER, &theirs.request.run_id);
        broker.run_ended(&run);
        stands_so(&theater, CHAT, |own| {
            reply(own)["status"] = "complete".into()
        });
        let said = asked
            .refused("chat_message", note(CHAT, "I moved a file."))
            .await;
        assert!(said.contains("would start it for nothing"), "{said}");
        theirs.completes();
        nothing(&mut theater).await;
    }
}

#[tokio::test]
async fn whoever_asked_hears_where_nothing_comes_of_it() {
    // One that failed has the asker go on, whose reply ended.
    let mut theater = Theater::open();
    let (_, broker, _) = asked_as_it_replied(&theater);
    let run = last_run(&theater, OTHER);
    broker.run_ended(&run);
    stands_so(&theater, OTHER, |own| reply(own)["status"] = "error".into());
    let playing = next(&mut theater, CHAT).await;
    let said = playing.texts().last().unwrap().to_string();
    assert!(
        said.contains("ended its reply before it answered your message, and failed"),
        "{said}"
    );
    playing.completes();
    theater.ends(CHAT, "complete").await;
    heard(&theater).await;
    // Over one its user stopped nobody goes on: it hears so in its next reply.
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "running".into()
    });
    broker.run_started(&run, OTHER);
    writes(&theater, CHAT, OTHER, "And now?", Some(Answer::Here));
    broker.run_ended(&run);
    nothing(&mut theater).await;
    // They have it do something else at once, which has nothing to do with that question.
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "cancelled".into();
        let mut again = answered("I do this instead.");
        again["status"] = "running".into();
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([said_by_user("Do this instead."), again]);
    });
    broker.run_started("instead", OTHER);
    nothing(&mut theater).await;
    assert!(broker.deliver(OTHER).is_none());
    broker.run_started("later", CHAT);
    looks(&theater).await;
    let told = broker.deliver(CHAT).unwrap();
    assert!(
        told.contains("was stopped by the user before it answered your message"),
        "{told}"
    );
}
fn said_by_user(words: &str) -> Value {
    said(words)
}

#[tokio::test]
async fn what_an_agent_answers_goes_into_its_final_answer_where_that_goes_back() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let mut asked = Agent::of(&theater.app, OTHER, &playing.request.run_id);
    let said = asked
        .refused("chat_message", note(CHAT, "I am at it."))
        .await;
    assert!(said.contains("goes on with your final answer"), "{said}");
    playing.says("Yes.");
    playing.completes();
    let woken = next(&mut theater, CHAT).await;
    assert!(woken
        .texts()
        .last()
        .unwrap()
        .ends_with("Its reply:\n\nYes."));
    woken.completes();
}

/// Adds a third chat of the user's, at rest.
pub(super) fn adds_a_third(theater: &Theater, messages: &[Value]) {
    let mut chats = theater.saved()["conversations"].as_array().unwrap().clone();
    chats.push(own(theater, THIRD, "Draw the icon", messages));
    theater.save(&chats, |_| {});
}

#[tokio::test]
async fn what_a_chat_has_a_third_one_do_goes_on_with_what_it_was_asked() {
    let mut theater = Theater::open();
    let mut first = two(&theater, false);
    adds_a_third(&theater, &[said("Draw it"), answered("Drawn.")]);
    first.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    let mut second = Agent::of(&theater.app, OTHER, &playing.request.run_id);
    let asks = json!({"chat": THIRD, "message": "Which one?", "answer_goes": "here"});
    let said = second.told("chat_message", asks).await;
    assert!(said.contains("so you may simply end your turn"), "{said}");
    let third = next(&mut theater, THIRD).await;
    // It ends its reply, and has not finished: the first hears nothing of that yet, but where it reads it.
    playing.says("I asked the icon's chat.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    nothing(&mut theater).await;
    let said = first.told("chat_read", json!({"chat": OTHER})).await;
    assert!(
        said.contains("goes on once other chats answered what its agent asked them. What it wrote so far:\n\nI asked the icon's chat."),
        "{said}"
    );
    let all = [CHAT, OTHER].map(str::to_owned);
    let waits: BTreeSet<String> = asked_of(&theater).into_keys().collect();
    assert_eq!(waits, BTreeSet::from(all));
    third.says("The blue one.");
    third.completes();
    // What the third answers has the second go on for the first, and not for its own user.
    let goes_on = next(&mut theater, OTHER).await;
    let told = goes_on.request.author.clone().unwrap();
    assert!(told.contains("Your final answer goes back to it"), "{told}");
    let messages = theater.messages(OTHER);
    let brought = &messages[messages.len() - 2];
    assert_eq!(brought[ANSWER_TO], CHAT);
    assert_eq!(brought["senders"][0]["result"], "complete");
    goes_on.says("The blue one failed there too.");
    goes_on.completes();
    // It hears all of it, once.
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(
        said.ends_with("has finished. Its reply:\n\nI asked the icon's chat.\n\nThe blue one failed there too."),
        "{said}"
    );
    assert!(theater
        .messages(CHAT)
        .last()
        .unwrap()
        .get(ANSWER_TO)
        .is_none());
    woken.completes();
    theater.ends(CHAT, "complete").await;
    heard(&theater).await;
    nothing(&mut theater).await;
}

#[tokio::test]
async fn two_questions_to_one_chat_are_each_answered() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    for words in ["First.", "Second."] {
        agent.told("chat_message", asks("here")).await;
        let playing = next(&mut theater, OTHER).await;
        playing.says(words);
        playing.completes();
        theater.ends(OTHER, "complete").await;
    }
    let said = agent.told("chat_wait", json!({})).await;
    let parts: Vec<&str> = said.split("\n\n---\n\n").collect();
    assert_eq!(parts.len(), 2, "{said}");
    for (words, other) in [("First.", "Second."), ("Second.", "First.")] {
        let its = parts
            .iter()
            .filter(|part| part.ends_with(&format!("Its reply:\n\n{words}")));
        let its: Vec<_> = its.collect();
        assert!(its.len() == 1 && !its[0].contains(other), "{said}");
    }
    heard(&theater).await;
    // One its user takes back is answered by nothing that was there before.
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("Third.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    stands_so(&theater, OTHER, |own| {
        own["messages"].as_array_mut().unwrap().truncate(2)
    });
    let said = agent.told("chat_wait", json!({"chats": [OTHER]})).await;
    assert!(
        said.contains("back to before your message") || said.ends_with("Moved."),
        "{said}"
    );
    assert!(!said.contains("Third."), "{said}");
}

#[tokio::test]
async fn chats_that_would_wait_for_each_other_are_told_so() {
    let theater = Theater::open();
    let mut one = two(&theater, true);
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "running".into()
    });
    let mut running = answered("I draw.");
    running["status"] = "running".into();
    adds_a_third(&theater, &[said("Draw it"), running]);
    let mut two = Agent::of(&theater.app, OTHER, &last_run(&theater, OTHER));
    let mut three = Agent::of(&theater.app, THIRD, &last_run(&theater, THIRD));
    one.waits_for(&theater, json!({"chats": [OTHER]})).await;
    two.waits_for(&theater, json!({"chats": [THIRD]})).await;
    looks(&theater).await;
    one.waits();
    two.waits();
    for chat in [CHAT, OTHER] {
        let said = three.refused("chat_wait", json!({"chats": [chat]})).await;
        assert!(
            said.contains("waits for this chat with chat_wait"),
            "{said}"
        );
    }
}

#[tokio::test]
async fn a_chat_is_read_as_it_stands_and_an_answer_until_it_was_read() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.says("Yes.");
    playing.completes();
    theater.ends(OTHER, "complete").await;
    // Its user goes on there: a read of the last message alone tells nothing of the answer.
    let theirs = theater.sends(OTHER, "And now?").await;
    let said = agent
        .told("chat_read", json!({"chat": OTHER, "count": 1}))
        .await;
    assert!(!said.contains("Yes."), "{said}");
    assert!(!asked_of(&theater).is_empty(), "its answer was not read");
    let said = agent.told("chat_read", json!({"chat": OTHER})).await;
    assert!(
        said.contains("which you wrote to, has finished. Its reply:\n\nYes.")
            && said.ends_with("is still working."),
        "{said}"
    );
    heard(&theater).await;
    // From then on it is told how the chat stands.
    let said = agent.told("chat_read", json!({"chat": OTHER})).await;
    assert!(
        said.ends_with("is still working.") && !said.contains("Yes."),
        "{said}"
    );
    agent.waits_for(&theater, json!({"chats": [OTHER]})).await;
    looks(&theater).await;
    agent.waits();
    theirs.says("Now it is done.");
    theirs.completes();
    let (said, _) = agent.hears().await;
    assert!(
        said.ends_with("Its reply:\n\nNow it is done.") && !said.contains("Yes."),
        "{said}"
    );
}

#[tokio::test]
async fn a_chat_its_user_stopped_owes_nobody_an_answer() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, false);
    let broker = broker(&theater, &[]);
    agent.told("chat_message", asks("here")).await;
    let playing = next(&mut theater, OTHER).await;
    playing.stops();
    theater.ends(OTHER, "cancelled").await;
    theater
        .until("dropped", |theater| asked_of(theater).is_empty())
        .await;
    assert_eq!(broker.unread().len(), 1, "its next reply reads that");
    // They try it again, and stop that as well.
    stands_so(&theater, OTHER, |own| {
        own["messages"].as_array_mut().unwrap().pop();
    });
    let again = theater.retries(OTHER).await;
    looks(&theater).await;
    again.stops();
    theater.ends(OTHER, "cancelled").await;
    let hears = |theater: &Theater| asked_of(theater).is_empty() && broker.unread().len() == 2;
    theater.until("dropped again", hears).await;
    let theirs = theater.sends(OTHER, "Do this instead.").await;
    theirs.says("Done.");
    theirs.completes();
    theater.ends(OTHER, "complete").await;
    nothing(&mut theater).await;
    assert_eq!(theater.messages(CHAT).len(), 2);
    assert_eq!(broker.unread().len(), 2, "it reads each once");
}

#[tokio::test]
async fn a_chat_with_words_of_its_user_to_answer_is_left_to_those() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    // As a comparison's later run, which begins once those before it have ended.
    adds_a_third(&theater, &[said("Draw it")]);
    for goes in ["here", "there"] {
        let ask = json!({"chat": THIRD, "message": "Which one?", "answer_goes": goes});
        let said = agent.refused("chat_message", ask).await;
        assert!(
            said.contains("has yet to answer what its user wrote there"),
            "{said}"
        );
    }
    nothing(&mut theater).await;
}

#[tokio::test]
async fn a_limit_a_chat_ran_into_holds_though_nothing_was_read_since() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    let resets = crate::diagnostics::now_ms() as i64 + 3_600_000;
    stands_so(&theater, OTHER, |own| {
        let last = reply(own);
        last["status"] = "error".into();
        last["usageLimit"] = json!({"text": "You've hit your limit"});
        last["autoContinue"] = json!({"at": iso(resets), "off": true});
    });
    let said = agent.refused("chat_message", asks("there")).await;
    assert!(
        said.contains("which is at its usage limit until 20"),
        "{said}"
    );
    nothing(&mut theater).await;
    // Once its use was read again that tells.
    let usage = theater.app.state::<crate::usage::UsageState>();
    let room = UsageSnapshot {
        provider: "claude".into(),
        checked_at: crate::usage::now(),
        windows: vec![],
        context: None,
        credits: None,
        detail: String::new(),
    };
    usage.read_as(ACCOUNT, "", room);
    agent.told("chat_message", asks("there")).await;
    next(&mut theater, OTHER).await.completes();
}

#[tokio::test]
async fn a_chat_that_changed_meanwhile_takes_nothing_written_for_how_it_was() {
    let mut theater = Theater::open();
    two(&theater, true);
    let app = theater.app.clone();
    let before = theater.chat(OTHER);
    let sends = |before: Value| {
        let app = app.clone();
        crate::panics::spawn_blocking_tokio(move || {
            let studio = supervisor::host(&app);
            let still = rest::as_read(&before);
            studio.send_marked(OTHER, "Go on", json!({}), None, still)
        })
    };
    let rewound = |own: &mut Value| own["rewind"] = json!({"removed": [], "at": 1});
    let more = |own: &mut Value| {
        let messages = own["messages"].as_array_mut().unwrap();
        messages.extend([said("And this"), answered("Done.")]);
    };
    let moved = |own: &mut Value| own["settings"]["connectionId"] = THIRD.into();
    let switched = |own: &mut Value| own["settings"]["model"] = "claude-haiku-5-5".into();
    let away = |own: &mut Value| own["archived"] = false.into();
    let changes: [&dyn Fn(&mut Value); 5] = [&rewound, &more, &moved, &switched, &away];
    for change in changes {
        stands_so(&theater, OTHER, change);
        let sent = sends(before.clone()).await.unwrap();
        assert!(sent.is_err(), "it went");
        stands_so(&theater, OTHER, |own| *own = before.clone());
    }
    // Nor one its user has a message on the way to.
    let sends_of = theater.app.state::<crate::sends::Sends>();
    sends_of.accounts.found("claude", Some(ACCOUNT), false);
    theater.queues(OTHER, "First this").await;
    assert!(sends(before.clone()).await.unwrap().is_err());
    nothing(&mut theater).await;
    stands_so(&theater, OTHER, |_| {});
    let sent = sends(before).await.unwrap().unwrap();
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(playing.request.run_id, sent.1);
    assert_eq!(theater.messages(OTHER)[2]["id"], sent.0);
    playing.completes();
}

#[tokio::test]
async fn a_question_left_unread_goes_the_way_of_its_chat() {
    let mut theater = Theater::open();
    two(&theater, false);
    // Its own started chat goes on as with any message of its starter's.
    stands_so(&theater, OTHER, |own| {
        own["archived"] = false.into();
        own["startedBy"] = json!({"chatId": CHAT});
    });
    let broker = broker(&theater, &[("asked", OTHER)]);
    let asks = |theater: &Theater| {
        writes(theater, CHAT, OTHER, "And on 2.0?", Some(Answer::Here));
    };
    asks(&theater);
    broker.run_ended("asked");
    let playing = next(&mut theater, OTHER).await;
    let message = theater.messages(OTHER)[2].clone();
    assert_eq!(message["senders"][0]["chatId"], CHAT);
    assert!(message.get(ANSWER_TO).is_none());
    assert_eq!(playing.request.author, None);
    playing.says("On 2.0 as well.");
    playing.completes();
    let woken = next(&mut theater, CHAT).await;
    let said = woken.texts().last().unwrap().to_string();
    assert!(
        said.contains(", which you started, has finished."),
        "{said}"
    );
    woken.completes();
    theater.ends(CHAT, "complete").await;
    // A workflow's chat is that workflow's to send on, which the asker hears.
    theater.app.state::<Workflows>().owns_for_a_test(OTHER);
    broker.run_started("again", OTHER);
    asks(&theater);
    broker.run_ended("again");
    let told = next(&mut theater, CHAT).await;
    let said = told.texts().last().unwrap().to_string();
    assert!(said.contains("belongs to a workflow"), "{said}");
    told.completes();
}

#[tokio::test]
async fn a_chat_a_workflow_began_is_its_own_before_its_store_is_read() {
    let theater = Theater::open();
    let reply = {
        let mut reply = answered("I ask.");
        reply["status"] = "running".into();
        reply
    };
    let run = text(&reply, "runId").unwrap().to_owned();
    let asker = own(
        &theater,
        CHAT,
        "Fix the scrollbar",
        &[said("Fix it"), reply],
    );
    let mut task = said("Move them");
    task["sentBy"] = "workflow".into();
    let theirs = own(
        &theater,
        OTHER,
        "Move the updates",
        &[task, answered("Moved.")],
    );
    theater.save(&[asker, theirs], |_| {});
    let mut agent = Agent::of(&theater.app, CHAT, &run);
    let said = agent.refused("chat_message", asks("there")).await;
    assert!(said.contains("belongs to a workflow"), "{said}");
    let said = agent.told("chat_read", json!({"search": "updates"})).await;
    assert_eq!(said, "The user has no other chat.");
}

#[tokio::test]
async fn what_reaches_a_chat_as_its_reply_ends_has_it_go_on() {
    let mut theater = Theater::open();
    let mut agent = two(&theater, true);
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "running".into()
    });
    // The broker knows of no reply of it any more, and its end is yet to be saved.
    broker(&theater, &[("asker", CHAT)]);
    let said = agent.told("chat_message", asks("here")).await;
    assert!(
        said.starts_with("Sent: \"Move the updates\" goes on with it as its reply ends. What it answers comes back to you"),
        "{said}"
    );
    let note = agent.refused("chat_message", asks("nowhere")).await;
    assert!(
        note.contains("not replying now") || note.contains("No chat named"),
        "{note}"
    );
    nothing(&mut theater).await;
    stands_so(&theater, OTHER, |own| {
        reply(own)["status"] = "complete".into()
    });
    let playing = next(&mut theater, OTHER).await;
    assert_eq!(playing.texts().last(), Some(&"Did it fail there too?"));
    assert_eq!(theater.messages(OTHER)[2][ANSWER_TO], CHAT);
    playing.completes();
}
