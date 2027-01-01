//! A phone reaching a computer whose app runs with no window (docs/decisions/one-core.md): it
//! starts a chat there, follows its reply, stops it and asks for folders, through a relay that
//! answers as relay/server.ts does. A stage stands in the place of the agents' CLIs, and the opt-in
//! test at the end does the same with the installed Claude and the relay itself.
use super::*;
use crate::relay_sync::tests::RealRelay;
use crate::{
    live_usage::LiveUsage,
    protocol::RunEvent,
    relay_sync::{
        json::message_text,
        tests::{Relay as TestRelay, TOKEN},
    },
    runner::Runs,
    sends::{
        tests::{chat, cut, id, said, settings, Played, Theater, ACCOUNT, CHAT, ELSEWHERE, OTHER},
        Sends, BEGAN,
    },
    sign_in,
};
use serde_json::json;

const PHONE: &str = "e0000000-0000-4000-8000-00000000000a";
/// What the test waits for what takes a few polls.
const SOON: Duration = Duration::from_secs(20);

/// A computer whose app is paired with a relay, with no window, and the phone that reaches it
/// there.
struct Scene {
    relay: TestRelay,
    theater: Theater,
    phone: crate::relay::Relay,
}

impl Scene {
    async fn open() -> Self {
        Self::with(&[], |_| {}).await
    }
    async fn with(chats: &[Value], change: impl FnOnce(&mut Value)) -> Self {
        let scene = Self::paired(chats, change).await;
        keep_answering(&scene.theater.app);
        scene.online().await;
        scene
    }
    /// The same before its app says anything.
    async fn paired(chats: &[Value], change: impl FnOnce(&mut Value)) -> Self {
        let relay = TestRelay::start().await;
        let theater = Theater::open();
        theater.save(chats, change);
        relay.keep_fleet(theater.index()["fleet"].clone());
        let phone = crate::relay::Relay::default();
        phone.pair_unsaved(&relay.url, TOKEN, PHONE).await.unwrap();
        let computer = theater.app.state::<crate::relay::Relay>();
        computer
            .pair_unsaved(&relay.url, TOKEN, &theater.computer)
            .await
            .unwrap();
        crate::relay_sync::poll(&theater.app, false).await.unwrap();
        Self {
            relay,
            theater,
            phone,
        }
    }
    fn says(&self) -> Option<Value> {
        let held = self.relay.held.lock().unwrap();
        held.peers
            .get(&self.theater.computer)
            .map(|peer| peer.0.clone())
    }
    fn beats(&self) -> usize {
        let held = self.relay.held.lock().unwrap();
        held.peers
            .get(&self.theater.computer)
            .map_or(0, |peer| peer.1)
    }
    async fn online(&self) {
        self.sees("online", |scene| scene.says().is_some()).await;
    }
    async fn sees(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let until = Instant::now() + SOON;
        while !done(self) {
            assert!(Instant::now() < until, "never {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    async fn posts(&self, path: &str, body: Value) -> (u64, Value) {
        let body = Some(body.to_string().into_bytes());
        let answer = crate::relay::request(&self.phone, "POST", path, body)
            .await
            .unwrap();
        (answer["status"].as_u64().unwrap(), answer["body"].clone())
    }
    /// The phone asks this computer for something.
    async fn asks(&self, id: &str, method: &str, args: Value) {
        let job = json!({"id": id, "source": PHONE, "target": self.theater.computer, "method": method, "args": args});
        let (status, _) = self.posts("v1/jobs", job).await;
        assert_eq!(status, 200);
    }
    async fn cancels(&self, id: &str) {
        self.posts(&format!("v1/jobs/{id}/cancel"), json!({})).await;
    }
    /// The request once it ended.
    async fn ended(&self, id: &str) -> Value {
        let ended = |scene: &Self| {
            !matches!(
                scene.relay.job(id)["status"].as_str(),
                Some("queued" | "running")
            )
        };
        self.sees("ended", ended).await;
        self.relay.job(id)
    }
    /// What the phone's request of an account answers.
    async fn answer(&self, method: &str, args: Value) -> Value {
        let asked = id();
        self.asks(&asked, method, args).await;
        self.ended(&asked).await
    }
    /// The phone adds a message to a chat, publishes it and asks for its reply, as the Viewer does.
    async fn sends(&self, chat_id: &str, words: &str) -> Sent {
        let sent = Sent::new(chat_id, words);
        self.relay.publish(sent.chat.clone());
        self.asks(&sent.run, "run", sent.request.clone()).await;
        sent
    }
}

/// A message the phone sends: the chat as it publishes it and the request for its reply.
struct Sent {
    run: String,
    chat: Value,
    request: Value,
}

impl Sent {
    fn new(chat_id: &str, words: &str) -> Self {
        let (message, reply_id, run) = (said(words), id(), id());
        let reply = json!({
            "id": reply_id, "role": "assistant", "runId": run, "status": "running", "blocks": [],
            "createdAt": "2026-12-20T14:00:00.000Z", "settings": settings(), "modelName": "Opus 5.5",
        });
        let mut started = chat(chat_id, &[message.clone(), reply]);
        started["title"] = "From the phone".into();
        let request = json!({
            "connectionId": ACCOUNT,
            "request": {
                "runId": run, "assistantId": reply_id, "conversationId": chat_id,
                "agent": settings(), "historyRevision": 0,
                "messages": [{"role": "user", "text": words}],
            },
        });
        Self {
            run,
            chat: started,
            request,
        }
    }
}

fn kinds(job: &Value) -> Vec<String> {
    let events = job["events"].as_array().unwrap();
    let kind = |event: &Value| event["kind"].as_str().unwrap().to_owned();
    events.iter().map(kind).collect()
}

async fn plays(scene: &mut Scene) -> Played {
    scene.theater.next().await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_started_on_the_phone_runs_with_no_window() {
    let mut scene = Scene::open().await;
    let sent = scene.sends(CHAT, "Fix the login").await;
    let played = plays(&mut scene).await;
    assert_eq!(played.request.run_id, sent.run);
    assert_eq!(played.texts(), ["Fix the login"]);
    // The chat came with the sync before its reply began, and an interface hears of the reply.
    assert_eq!(scene.theater.chat(CHAT)["title"], "From the phone");
    let began = scene.theater.heard(BEGAN);
    assert_eq!(began, [json!({"conversationId": CHAT, "runId": sent.run})]);
    let live = scene.theater.app.state::<Runs>().2.live();
    assert!(live[0].job && live[0].run_id == sent.run);
    let work = scene.theater.app.state::<Devices>().work();
    assert_eq!(work[0].conversation_id.as_deref(), Some(CHAT));
    assert!(work[0].holds);
    // The relay hears that the reply runs, and the phone follows it.
    let run = sent.run.clone();
    let named = move |scene: &Scene| {
        let running = scene.says().unwrap()["running"].clone();
        running.as_array().unwrap().contains(&json!(run))
    };
    scene.sees("named as running", named).await;
    played.says("Fixing it");
    let run = sent.run.clone();
    let shown = move |scene: &Scene| {
        let job = scene.relay.job(&run);
        job["events"] == json!([{"kind": "text", "text": "Fixing it"}])
    };
    scene.sees("shown", shown).await;
    assert_eq!(scene.relay.job(&sent.run)["status"], "running");
    played.says("Fixed.");
    played.completes();
    let job = scene.ended(&sent.run).await;
    assert_eq!(job["status"], "complete");
    assert_eq!(job["result"], "complete");
    assert_eq!(job["events"], json!([{"kind": "text", "text": "Fixed."}]));
    // The app recorded the reply in its chat, which goes to the relay with the next sync.
    scene.theater.ends(CHAT, "complete").await;
    assert_eq!(message_text(&scene.theater.messages(CHAT)[1]), "Fixed.");
    crate::relay_sync::poll(&scene.theater.app, true)
        .await
        .unwrap();
    let published = scene.relay.chat(CHAT).unwrap();
    assert_eq!(published["messages"][1]["status"], "complete");
    assert_eq!(message_text(&published["messages"][1]), "Fixed.");
    let idle = |scene: &Scene| scene.theater.app.state::<Devices>().work().is_empty();
    scene.sees("idle", idle).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_stops_a_reply() {
    let mut scene = Scene::open().await;
    let sent = scene.sends(CHAT, "Fix the login").await;
    let played = plays(&mut scene).await;
    played.says("Fixing it");
    // A reply with nothing new asks whether it was cancelled, and sends its events no more.
    let run = sent.run.clone();
    let asked = move |scene: &Scene| {
        let held = scene.relay.held.lock().unwrap();
        held.told.get(&run).is_some_and(|told| told.0 > 1)
    };
    scene.sees("asked about", asked).await;
    let updates = scene.relay.held.lock().unwrap().told[&sent.run].1;
    assert!(updates <= 3, "{updates} updates of one event");
    scene.cancels(&sent.run).await;
    let job = scene.ended(&sent.run).await;
    assert_eq!(job["status"], "cancelled");
    assert_eq!(kinds(&job), ["text"]);
    scene.theater.ends(CHAT, "cancelled").await;
    drop(played);
    // One cancelled as this computer took it stops as soon as it begins.
    let sent = Sent::new(OTHER, "Never mind");
    scene.relay.publish(sent.chat.clone());
    let taken = json!({
        "id": sent.run, "source": PHONE, "target": scene.theater.computer, "method": "run",
        "args": sent.request, "status": "running", "events": [], "cancel": true,
    });
    {
        let mut held = scene.relay.held.lock().unwrap();
        held.jobs.insert(sent.run.clone(), taken.clone());
    }
    let link = verified(&scene.theater.app).unwrap();
    jobs::begin(&scene.theater.app, link, vec![taken]);
    assert_eq!(scene.ended(&sent.run).await["status"], "cancelled");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_that_reloads_knows_of_a_reply_about_to_begin() {
    let mut scene = Scene::open().await;
    let sent = Sent::new(CHAT, "Fix the login");
    // Its chat is not on the relay yet, so the reply waits a moment for it.
    scene.relay.held.lock().unwrap().slow = true;
    scene.asks(&sent.run, "run", sent.request.clone()).await;
    let app = scene.theater.app.clone();
    let waits = |_: &Scene| !upcoming(&app).is_empty();
    scene.sees("about to begin", waits).await;
    let listed = serde_json::to_value(upcoming(&app)).unwrap();
    assert_eq!(
        listed,
        json!([{"runId": sent.run, "conversationId": CHAT, "job": true, "ended": false, "seq": 0}])
    );
    let following = {
        let (app, run) = (app.clone(), sent.run.clone());
        tokio::spawn(async move { feed(&app, &run).await })
    };
    scene.relay.publish(sent.chat.clone());
    scene.relay.held.lock().unwrap().slow = false;
    let played = plays(&mut scene).await;
    assert_eq!(following.await.unwrap().unwrap().run_id(), sent.run);
    assert!(upcoming(&app).is_empty());
    assert_eq!(scene.theater.messages(CHAT).len(), 2, "its chat came first");
    played.completes();
    scene.ended(&sent.run).await;
    assert!(feed(&app, &id()).await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_ended_before_its_chat_came_is_saved_whole_once_it_does() {
    let mut scene = Scene::open().await;
    // A phone publishes a long chat now and then, so the request can come before it.
    let sent = Sent::new(CHAT, "Fix the login");
    scene.asks(&sent.run, "run", sent.request.clone()).await;
    let played = plays(&mut scene).await;
    played.says("Fixed.");
    // A reload of the window meanwhile is nothing to it.
    scene.theater.app.state::<Runs>().reloaded(1);
    played.completes();
    assert_eq!(scene.ended(&sent.run).await["status"], "complete");
    assert_eq!(scene.theater.saved()["conversations"], json!([]));
    scene.relay.publish(sent.chat.clone());
    crate::relay_sync::poll(&scene.theater.app, false)
        .await
        .unwrap();
    scene.theater.ends(CHAT, "complete").await;
    let reply = scene.theater.messages(CHAT)[1].clone();
    assert_eq!(message_text(&reply), "Fixed.");
    assert!(reply["durationMs"].is_u64());
    // A window that took the chat as the sync brought it hears of it again.
    let told = json!({"chats": [CHAT], "removed": [], "meta": false});
    let heard = |scene: &Scene| {
        let heard = scene.theater.heard(crate::relay_sync::EVENT);
        heard.iter().filter(|event| **event == told).count() > 1
    };
    scene.sees("told again", heard).await;
    // The relay hears of its end with the next sync, whatever became of the phone.
    crate::relay_sync::poll(&scene.theater.app, true)
        .await
        .unwrap();
    let published = scene.relay.chat(CHAT).unwrap();
    assert_eq!(published["messages"][1]["status"], "complete");
    // One that arrives while its reply goes on is recorded from then on.
    let sent = Sent::new(OTHER, "And test it");
    scene.asks(&sent.run, "run", sent.request.clone()).await;
    let played = plays(&mut scene).await;
    played.says("Testing");
    scene.relay.publish(sent.chat.clone());
    crate::relay_sync::poll(&scene.theater.app, false)
        .await
        .unwrap();
    scene
        .theater
        .until("recorded", |theater| {
            message_text(&theater.messages(OTHER)[1]) == "Testing"
        })
        .await;
    played.completes();
    scene.theater.ends(OTHER, "complete").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_reaches_the_phone_at_once_and_a_failure_says_why() {
    let mut scene = Scene::open().await;
    let sent = scene.sends(CHAT, "Fix the login").await;
    let played = plays(&mut scene).await;
    let question = crate::providers::questions::Request {
        id: id(),
        revision: 1,
        status: "pending".into(),
        questions: vec![serde_json::from_value(json!({
            "id": "scope", "header": "Scope", "question": "Which folder?",
            "options": [{"label": "src", "description": ""}], "multiSelect": false,
        }))
        .unwrap()],
        plan_approval: None,
        nonblocking: false,
        asked_at: None,
        response: None,
    };
    played.reports(RunEvent::Question {
        question,
        draft: None,
    });
    let run = sent.run.clone();
    let asked = move |scene: &Scene| kinds(&scene.relay.job(&run)) == ["question"];
    scene.sees("asked", asked).await;
    played.fails("Provider overloaded");
    let job = scene.ended(&sent.run).await;
    assert_eq!(job["status"], "error");
    assert_eq!(job["error"], "Provider overloaded");
    // Another message to a chat that replies is refused, and nothing of it runs.
    let sent = scene.sends(OTHER, "One").await;
    let played = plays(&mut scene).await;
    let second = Sent::new(OTHER, "Two");
    scene.asks(&second.run, "run", second.request.clone()).await;
    let refused = scene.ended(&second.run).await;
    assert_eq!(refused["error"], crate::runner::BUSY);
    played.completes();
    assert_eq!(scene.ended(&sent.run).await["status"], "complete");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_names_an_account_or_a_computer_of_this_one() {
    let scene = Scene::open().await;
    let root = scene.theater.data.path().join("projects");
    std::fs::create_dir_all(root.join("login")).unwrap();
    let here = json!({"environmentId": scene.theater.computer, "path": root.to_string_lossy()});
    let listed = scene.answer("folders", here).await;
    assert_eq!(listed["status"], "complete");
    assert_eq!(listed["result"]["entries"][0]["name"], "login");
    let refused = scene
        .answer(
            "models",
            json!({"provider": "claude", "connectionId": ELSEWHERE}),
        )
        .await;
    assert_eq!(refused["status"], "error");
    assert!(refused["error"]
        .as_str()
        .unwrap()
        .contains("owned by this environment"));
    let elsewhere = json!({"environmentId": "d0000000-0000-4000-8000-00000000000b", "path": ""});
    let refused = scene.answer("folders", elsewhere).await;
    assert_eq!(refused["status"], "error");
    // What a newer device asks that this version does not know says so.
    let unknown = scene
        .answer("teleport", json!({"connectionId": ACCOUNT}))
        .await;
    assert!(unknown["error"].as_str().unwrap().contains("does not know"));
    // A chat's own identity is checked too.
    let mut sent = Sent::new(CHAT, "Go");
    sent.request["request"]["runId"] = id().into();
    let refused = scene.answer("run", sent.request).await;
    assert_eq!(refused["error"], "Remote run identity mismatch.");
    // Letting go of a chat nothing runs for answers at once.
    let release = json!({"conversationId": CHAT, "connectionId": ACCOUNT, "closed": true});
    let released = scene.answer("release", release).await;
    assert_eq!(released["status"], "complete");
    assert_eq!(released["result"], Value::Null);
}

/// A phone has a chat that a stop cut off go on here, and hears which could not.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_has_a_chat_a_stop_cut_off_go_on() {
    let reply = cut("2020-12-28T23:46:00.000Z");
    let seen = reply["id"].clone();
    let stopped = [
        chat(CHAT, &[said("Go"), reply]),
        chat(OTHER, &[said("Go"), cut("2020-12-28T23:46:00.000Z")]),
    ];
    let mut scene = Scene::with(&stopped, |_| {}).await;
    let (asked, gone) = (id(), id());
    let chats = json!([{"chat": CHAT, "reply": seen}, {"chat": gone, "reply": id()}]);
    let args = json!({"connectionId": ACCOUNT, "chats": chats});
    scene.asks(&asked, "goOn", args).await;
    let played = plays(&mut scene).await;
    assert_eq!(played.request.conversation_id.as_deref(), Some(CHAT));
    let told = played.texts().last().unwrap().to_string();
    assert!(told.starts_with("The computer stopped at "), "{told}");
    let job = scene.ended(&asked).await;
    assert_eq!(job["status"], "complete");
    assert_eq!(job["result"].as_array().unwrap().len(), 1);
    assert_eq!(job["result"][0]["chat"], gone.as_str());
    let went_on = scene.theater.messages(CHAT);
    assert_eq!(went_on[2]["afterStop"], json!({"by": "computer"}));
    // The other waits for its user still.
    assert_eq!(scene.theater.messages(OTHER).len(), 2);
    played.completes();
    // With what the phone chose for it unread, nothing goes on, and the phone hears so.
    scene.relay.held.lock().unwrap().slow = true;
    let reply = scene.theater.messages(OTHER)[1]["id"].clone();
    let args = json!({"connectionId": ACCOUNT, "chats": [{"chat": OTHER, "reply": reply}]});
    let refused = scene.answer("goOn", args).await;
    assert_eq!(refused["status"], "error");
    let why = refused["error"].as_str().unwrap();
    assert!(why.contains("could not sync"), "{why}");
    assert_eq!(scene.theater.messages(OTHER).len(), 2);
}

/// A window has a chat go on whose account another computer runs: that one does it, and alone changes the
/// chat, since only it knows whether the chat can.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_of_another_computer_goes_on_there() {
    use crate::sends::after_stop;
    let reply = cut("2020-12-28T23:46:00.000Z");
    let mut far = chat(CHAT, &[said("Go"), reply.clone()]);
    far["settings"]["connectionId"] = ELSEWHERE.into();
    let mut refused = far.clone();
    refused["id"] = OTHER.into();
    let scene = Scene::with(&[far.clone(), refused], |_| {}).await;
    let went = |chat: &str| {
        let asked = json!([{"chat": chat, "reply": reply["id"]}]);
        let (app, asked) = (
            scene.theater.app.clone(),
            serde_json::from_value(asked).unwrap(),
        );
        tokio::spawn(async move { after_stop::go_on(&app, asked).await })
    };
    let asked = |chat: &str| {
        let held = scene.relay.held.lock().unwrap();
        let mut jobs = held.jobs.iter();
        let own = jobs
            .find(|(_, job)| job["method"] == "goOn" && job["args"]["chats"][0]["chat"] == chat);
        own.map(|(id, job)| (id.clone(), job.clone()))
    };
    let ends = |id: &str, result: Value| {
        let mut held = scene.relay.held.lock().unwrap();
        let job = held.jobs.get_mut(id).unwrap();
        job["status"] = "complete".into();
        job["result"] = result;
    };
    // It cannot be asked while that one is off, and the chat stays as it is.
    let stayed = went(CHAT).await.unwrap();
    assert_eq!(stayed[0].error, "That environment is offline.");
    assert_eq!(scene.theater.messages(CHAT).len(), 2);
    let there = scene.theater.index()["fleet"]["environments"][1]["id"].clone();
    let there = there.as_str().unwrap().to_owned();
    let peer = (json!({"computerId": there}), 1);
    scene.relay.held.lock().unwrap().peers.insert(there, peer);
    let one = went(CHAT);
    scene.sees("asked for", |_| asked(CHAT).is_some()).await;
    let (id, job) = asked(CHAT).unwrap();
    assert_eq!(job["args"]["connectionId"], ELSEWHERE);
    assert_eq!(job["args"]["chats"][0]["reply"], reply["id"]);
    // Nothing of it changes here until that computer says so.
    assert_eq!(scene.theater.messages(CHAT).len(), 2);
    assert!(!one.is_finished());
    let mut on = said("Go on.");
    on["afterStop"] = json!({"by": "computer"});
    let messages = far["messages"].as_array_mut().unwrap();
    messages.push(on);
    messages.push(cut("2020-12-28T23:55:00.000Z"));
    scene.relay.publish(far);
    ends(&id, json!([]));
    assert_eq!(one.await.unwrap(), []);
    assert_eq!(scene.theater.messages(CHAT).len(), 4);
    // One it does not go on with stays, and says why.
    let other = went(OTHER);
    scene.sees("asked for", |_| asked(OTHER).is_some()).await;
    let error = "This chat went on meanwhile, and was cut off again.";
    ends(
        &asked(OTHER).unwrap().0,
        json!([{"chat": OTHER, "error": error}]),
    );
    let stayed = other.await.unwrap();
    assert_eq!(stayed.len(), 1);
    assert_eq!(
        (stayed[0].chat.as_str(), stayed[0].error.as_str()),
        (OTHER, error)
    );
    assert_eq!(scene.theater.messages(OTHER).len(), 2);
}

/// A phone reads what a command prints here while it runs: all there is of it, and then what comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_reads_what_a_command_prints_while_it_runs() {
    use crate::live_output::{Printing, Reply, Sent, Source};
    let scene = Scene::open().await;
    let (run, call, sent) = (id(), "codex:thread:call", Sent::default());
    let reply = Reply::new(&scene.theater.app, &run, None).unwrap();
    reply.begin(vec![Printing {
        tool_id: call.into(),
        source: Source::Sent(sent.clone()),
    }]);
    sent.push("one\ntw");
    let mut args = json!({"runId": run, "toolId": call, "connectionId": ACCOUNT});
    let first = scene.answer("liveOutput", args.clone()).await;
    assert_eq!(first["status"], "complete");
    let told = first["result"].clone();
    assert_eq!(
        (&told["lines"], &told["line"]),
        (&json!("one\n"), &json!("tw"))
    );
    args["after"] = json!({"from": told["from"], "seen": told["seen"], "known": told["known"]});
    let next = id();
    scene.asks(&next, "liveOutput", args).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let status = scene.relay.job(&next)["status"].clone();
    assert!(status == "running" || status == "queued", "{status}");
    sent.push("o\n");
    let next = scene.ended(&next).await;
    assert_eq!(next["result"]["lines"], "two\n");
    assert_eq!(next["result"]["over"], false);
}

/// A phone looks at what a reply edited here, undoes one of its files, brings that back and undoes all of
/// them, and the chat says each time what is undone.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_undoes_files_of_a_reply_and_brings_them_back() {
    use crate::protocol::file_changes::{Edit, FilePatch, Hunk, Snapshot};
    let run = id();
    let reply = json!({
        "id": id(), "role": "assistant", "runId": run, "status": "complete",
        "createdAt": "2026-12-20T14:00:00.000Z", "settings": settings(),
        "blocks": [{"type": "markdown", "text": "Done."}],
    });
    let edited = chat(CHAT, &[said("Change both"), reply]);
    let scene = Scene::with(&[edited], |_| {}).await;
    let app = scene.theater.app.clone();
    // It worked in the folder of chats without one of their own.
    let folder = scene.theater.data.path().join("chat-runtime");
    std::fs::create_dir_all(&folder).unwrap();
    let read = |file: &str| std::fs::read_to_string(folder.join(file)).unwrap();
    let files = ["a.txt", "b.txt"].map(|file| {
        std::fs::write(folder.join(file), "after\n").unwrap();
        FilePatch {
            path: file.into(),
            previous_path: None,
            kind: "modified".into(),
            hunks: Some(vec![Hunk {
                old_start: 1,
                old_lines: 1,
                new_start: 1,
                new_lines: 1,
                lines: vec!["-before".into(), "+after".into()],
            }]),
        }
    });
    let snapshot = Snapshot {
        revision: 1,
        edits: vec![Edit {
            id: "edit".into(),
            files: files.into(),
        }],
    };
    let request =
        json!({"runId": run, "conversationId": CHAT, "agent": settings(), "messages": []});
    let request: crate::providers::RunRequest = serde_json::from_value(request).unwrap();
    let profile = crate::profiles::resolve(&app, "claude", Some(ACCOUNT)).unwrap();
    let captured = crate::undo::capture(&app, &request, &snapshot);
    crate::profiles::scope(profile, captured).await.unwrap();

    let undo = async |commit: bool, more: Value| {
        let mut args = json!({"conversationId": CHAT, "runId": run, "connectionId": ACCOUNT, "commit": commit});
        let more = more.as_object().cloned().unwrap();
        args.as_object_mut().unwrap().extend(more);
        let answer = scene.answer("undoFiles", args).await;
        assert_eq!(answer["status"], "complete", "{answer}");
        answer["result"].clone()
    };
    let told = || scene.theater.chat(CHAT)["messages"][1].clone();
    let look = undo(false, json!({"files": []})).await;
    let part = |name: &str, undone: bool| json!({"name": name, "paths": [name], "undone": undone, "changed": false});
    assert_eq!(
        look["parts"],
        json!([part("a.txt", false), part("b.txt", false)])
    );
    assert_eq!(told().get("undoneEdits"), None);

    let undone = undo(true, json!({"files": ["a.txt"]})).await;
    assert_eq!(
        (read("a.txt"), read("b.txt")),
        ("before\n".into(), "after\n".into())
    );
    let edits = json!({"revision": 1, "files": ["a.txt"]});
    assert_eq!(told()["undoneEdits"], edits);
    assert_eq!(
        undone["marks"],
        json!([{"runId": run, "filesUndone": false, "undoneEdits": edits}])
    );
    let on_relay = |edits: Value| {
        move |scene: &Scene| {
            let chat = scene.relay.chat(CHAT);
            chat.is_some_and(|chat| chat["messages"][1]["undoneEdits"] == edits)
        }
    };
    scene
        .sees("told to the other devices", on_relay(edits))
        .await;

    let back = undo(true, json!({"back": undone["receipt"]})).await;
    assert_eq!(
        (back["undone"].as_bool(), read("a.txt")),
        (Some(false), "after\n".into())
    );
    let edits = json!({"revision": 2, "files": []});
    assert_eq!(told()["undoneEdits"], edits);
    scene.sees("told that they are back", on_relay(edits)).await;

    // An earlier release's call: all of them, which it marks as it knows to.
    let all = undo(true, json!({})).await;
    assert_eq!(
        (all["undone"].as_bool(), read("b.txt")),
        (Some(true), "before\n".into())
    );
    assert_eq!(told()["filesUndone"], true);
    assert_eq!(told()["undoneEdits"]["revision"], 3);
    assert_eq!(scene.theater.chat(CHAT)["historyRevision"], 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_another_device_just_added_here_is_waited_for() {
    let scene = Scene::open().await;
    let added = "b0000000-0000-4000-8000-00000000000c";
    let asked = id();
    let release = json!({"conversationId": CHAT, "connectionId": added});
    scene.asks(&asked, "release", release).await;
    let taken = asked.clone();
    let taken = move |scene: &Scene| scene.relay.job(&taken)["status"] == "running";
    scene.sees("taken", taken).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(scene.relay.job(&asked)["status"], "running");
    let mut fleet = scene.theater.index()["fleet"].clone();
    let account = fleet["accounts"][0]["id"].clone();
    fleet["connections"].as_array_mut().unwrap().push(json!({
        "id": added, "environmentId": scene.theater.computer, "accountId": account, "profile": "isolated",
    }));
    scene.relay.keep_fleet(fleet);
    crate::relay_sync::poll(&scene.theater.app, false)
        .await
        .unwrap();
    assert_eq!(scene.ended(&asked).await["status"], "complete");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_heartbeat_tells_of_the_accounts_the_replies_and_the_monitors() {
    let mut scene = Scene::open().await;
    let says = scene.says().unwrap();
    assert_eq!(says["features"], json!(["signIn"]));
    assert_eq!(
        (&says["queues"], &says["repositories"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(says["subAgents"], true);
    assert_eq!(says["start"], crate::session::started().id.as_str());
    assert!(says.get("monitoring").is_none());
    assert_eq!(says["connections"], json!([]), "no account was checked yet");
    // What a check finds of an account goes out, and what its replies say of it.
    let app = scene.theater.app.clone();
    let failed = crate::sends::accounts::check(&app, "codex", Some(ACCOUNT)).await;
    assert!(failed.is_err(), "the account is Claude's");
    let status = move |installed: bool| {
        move |scene: &Scene| {
            let says = scene.says().unwrap();
            says["connections"][0]["connectionId"] == ACCOUNT
                && says["connections"][0]["installed"] == installed
        }
    };
    scene.sees("told of the account", status(false)).await;
    // Readings of an account the relay does not know yet keep no heartbeat from it.
    scene.relay.held.lock().unwrap().unknown_account = true;
    let line = json!({"type": "rate_limit_event", "parent_tool_use_id": null, "rate_limit_info": {
        "status": "allowed", "rateLimitType": "five_hour", "utilization": 0.4, "resetsAt": 1_900_000_000u64}});
    app.state::<LiveUsage>().reported(ACCOUNT, "claude", &line);
    let beats = scene.beats();
    scene
        .sees("heard again", |scene| scene.beats() > beats + 1)
        .await;
    assert_eq!(scene.says().unwrap()["accountUpdates"], json!([]));
    scene.relay.held.lock().unwrap().unknown_account = false;
    let read = |scene: &Scene| {
        let says = scene.says().unwrap();
        says["accountUpdates"][0]["connectionId"] == ACCOUNT
            && says["accountUpdates"][0]["snapshot"]["windows"][0]["usedPercent"] == 40.0
    };
    scene.sees("read", read).await;
    // A chat a Monitor keeps at work is told at once, and once it does no more.
    let watch = crate::background_work::watch(&app, CHAT, "session");
    let sent = scene.sends(CHAT, "Watch the build").await;
    let played = plays(&mut scene).await;
    let monitor: crate::protocol::activity::ToolActivity =
        crate::protocol::activity::ToolActivity::background_launch("toolu_1", true, None);
    watch.follow(&sent.run);
    watch.tool(&sent.run, &monitor);
    let before = Instant::now();
    let watched = |scene: &Scene| scene.says().unwrap()["monitoring"] == json!([CHAT]);
    scene.sees("watched", watched).await;
    assert!(before.elapsed() < BEAT_EVERY, "told at once");
    watch.ended();
    let over = |scene: &Scene| scene.says().unwrap().get("monitoring").is_none();
    scene.sees("over", over).await;
    // So is a command that waits for a PowerShell which does not start.
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    broker.run_started(&sent.run, CHAT);
    crate::powershell::hangs_in(&broker, CHAT, 1_798_506_000_000);
    app.manage(broker.clone());
    let hangs = json!({"since": 1_798_506_000_000u64, "chats": [CHAT]});
    let told = move |scene: &Scene| scene.says().unwrap().get("hangs") == Some(&hangs);
    scene.sees("told that it hangs", told).await;
    played.completes();
    scene.ended(&sent.run).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_goes_on_while_the_relay_cannot_be_reached_and_tells_its_end_then() {
    let mut scene = Scene::open().await;
    let sent = scene.sends(CHAT, "Fix the login").await;
    let played = plays(&mut scene).await;
    scene.relay.held.lock().unwrap().down = true;
    played.says("Fixed.");
    tokio::time::sleep(Duration::from_millis(900)).await;
    played.completes();
    scene.theater.ends(CHAT, "complete").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(scene.relay.job(&sent.run)["status"], "running");
    scene.relay.held.lock().unwrap().down = false;
    let job = scene.ended(&sent.run).await;
    assert_eq!(job["status"], "complete");
    assert_eq!(job["events"][0]["text"], "Fixed.");
    // A relay that started again knows nothing of a request. It hears of it anew, but for an earlier
    // release, and the reply ends here all the same.
    for (chat, older) in [(OTHER.to_owned(), false), (id(), true)] {
        let sent = scene.sends(&chat, "And test it").await;
        let played = plays(&mut scene).await;
        {
            let mut held = scene.relay.held.lock().unwrap();
            held.jobs.clear();
            held.older = older;
        }
        played.says("Tested.");
        tokio::time::sleep(Duration::from_millis(900)).await;
        played.completes();
        scene.theater.ends(&chat, "complete").await;
        assert_eq!(message_text(&scene.theater.messages(&chat)[1]), "Tested.");
        let done = |scene: &Scene| scene.theater.app.state::<Devices>().lock().work.is_empty();
        scene.sees("told", done).await;
        let held = scene.relay.held.lock().unwrap();
        let told = held.jobs.get(&sent.run).map(|job| &job["result"]);
        assert_eq!(told, (!older).then_some(&json!("complete")));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_the_relay_refuses_says_so() {
    let scene = Scene::open().await;
    scene.relay.held.lock().unwrap().refuses = Some(413);
    let here = json!({"environmentId": scene.theater.computer, "path": scene.theater.data.path().to_string_lossy()});
    let refused = scene.answer("folders", here.clone()).await;
    assert_eq!(refused["status"], "error");
    assert_eq!(
        refused["error"],
        "The result is larger than the relay accepts."
    );
    scene.relay.held.lock().unwrap().refuses = Some(400);
    let refused = scene.answer("folders", here).await;
    assert_eq!(
        refused["error"],
        "The result could not be sent through the relay: Too much."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_quits_takes_no_more_work_and_still_says_it_is_here() {
    let mut scene = Scene::open().await;
    let paused = crate::sends::pause(&scene.theater.app);
    let sent = scene.sends(CHAT, "Fix the login").await;
    let beats = scene.beats();
    scene
        .sees("heard again", |scene| scene.beats() > beats + 1)
        .await;
    assert_eq!(scene.relay.job(&sent.run)["status"], "queued");
    drop(paused);
    plays(&mut scene).await.completes();
    assert_eq!(scene.ended(&sent.run).await["status"], "complete");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_takes_over_a_waiting_reply_for_an_older_device() {
    let mut scene = Scene::open().await;
    let waiting = scene.sends(CHAT, "Run the suite").await;
    let first = plays(&mut scene).await;
    first.reports(RunEvent::BackgroundWait { wait: Some(1) });
    let next = Sent::new(CHAT, "What is 17 + 25?");
    let mut request = next.request.clone();
    request["request"]["takeOver"] =
        json!({"runId": waiting.run, "wait": 1, "messages": next.chat["messages"]});
    scene.asks(&next.run, "run", request).await;
    let second = plays(&mut scene).await;
    assert_eq!(
        second.request.take_over.as_ref().unwrap().run_id,
        waiting.run
    );
    second.says("42");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(scene.theater.messages(CHAT).len(), 2, "nothing joined yet");
    first.completes();
    second.reports(RunEvent::TakeOver);
    second.completes();
    let job = scene.ended(&next.run).await;
    assert_eq!(job["status"], "complete");
    assert_eq!(kinds(&job), ["text", "takeover"]);
    scene.theater.ends(CHAT, "complete").await;
    let messages = scene.theater.messages(CHAT);
    assert_eq!(messages.len(), 4);
    assert_eq!(message_text(&messages[2]), "What is 17 + 25?");
    assert_eq!(message_text(&messages[3]), "42");
    // One the waiting reply refuses stays with the device that sent it.
    let waiting = scene.sends(OTHER, "Run the suite").await;
    let first = plays(&mut scene).await;
    let next = Sent::new(OTHER, "And lint");
    let mut request = next.request.clone();
    request["request"]["takeOver"] =
        json!({"runId": waiting.run, "wait": 1, "messages": next.chat["messages"]});
    scene.asks(&next.run, "run", request).await;
    plays(&mut scene)
        .await
        .fails(crate::providers::take_over::BUSY);
    let job = scene.ended(&next.run).await;
    assert_eq!(job["error"], crate::providers::take_over::BUSY);
    assert_eq!(scene.theater.messages(OTHER).len(), 2);
    first.completes();
    scene.ended(&waiting.run).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_s_states_reach_the_device_that_opened_it() {
    let scene = Scene::open().await;
    let app = &scene.theater.app;
    let view = |phase| sign_in::View {
        id: "sign-in".into(),
        provider: "codex".into(),
        connection_id: Some(ACCOUNT.into()),
        phase,
        url: None,
        code: false,
        code_expected: false,
        user_code: None,
        message: String::new(),
    };
    let devices = app.state::<Devices>();
    let mut heard = devices.sign_ins.0.subscribe();
    let notify = sign_in::notifier(app);
    notify(&view(sign_in::Phase::Waiting));
    notify(&view(sign_in::Phase::Cancelled));
    assert_eq!(heard.recv().await.unwrap().phase, sign_in::Phase::Waiting);
    assert_eq!(heard.recv().await.unwrap().phase, sign_in::Phase::Cancelled);
    assert_eq!(scene.theater.heard(sign_in::EVENT).len(), 2);
    // An account signed in is checked at once, and the devices hear what it is now.
    let known = &app.state::<Sends>().inner().accounts;
    assert!(known.status(ACCOUNT).is_none());
    notify(&view(sign_in::Phase::Connected));
    scene
        .sees("checked", |_| known.status(ACCOUNT).is_some())
        .await;
    // A code goes only to a sign-in that waits for its connection.
    let code = json!({"connectionId": ACCOUNT, "id": "sign-in", "code": "good#state"});
    let refused = scene.answer("signInCode", code).await;
    assert!(refused["error"].as_str().unwrap().contains("has ended"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_deleted_on_the_phone_goes_here_with_what_its_work_held() {
    let scene = Scene::with(&[chat(CHAT, &[said("Hi")])], |_| {}).await;
    crate::relay_sync::poll(&scene.theater.app, true)
        .await
        .unwrap();
    assert!(scene.relay.chat(CHAT).is_some());
    let data = scene.theater.data.path();
    let held = crate::leases::folder(data, CHAT);
    std::fs::create_dir_all(&held).unwrap();
    scene.relay.forget(CHAT);
    crate::relay_sync::poll(&scene.theater.app, true)
        .await
        .unwrap();
    scene.sees("let go", |_| !held.exists()).await;
    assert_eq!(scene.theater.saved()["conversations"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interface_hears_how_the_relay_knows_the_devices() {
    let scene = Scene::paired(&[], |_| {}).await;
    let heard = hear(&scene.theater.app, vec![OTHER.into(), "x".into()])
        .await
        .unwrap();
    assert_eq!(
        heard.peers[0]["environmentId"],
        scene.theater.computer.as_str()
    );
    assert_eq!(heard.peers[0]["online"], true);
    assert!(heard.work.is_empty());
    // Which chats wait for chats their agents started is the app's to say (started_chats.rs), not
    // the window's, beside those Monitors keep at work.
    assert!(scene.says().unwrap().get("monitoring").is_none());
    awaiting(&scene.theater.app, vec![OTHER.into(), "x".into()]);
    hear(&scene.theater.app, Vec::new()).await.unwrap();
    assert_eq!(scene.says().unwrap()["monitoring"], json!([OTHER]));
    awaiting(&scene.theater.app, Vec::new());
    hear(&scene.theater.app, Vec::new()).await.unwrap();
    assert!(scene.says().unwrap().get("monitoring").is_none());
    // Nothing is told to a relay whose workspace is not known to be this computer's.
    let computer = scene.theater.app.state::<crate::relay::Relay>();
    computer
        .pair_unsaved(&scene.relay.url, TOKEN, &scene.theater.computer)
        .await
        .unwrap();
    assert!(hear(&scene.theater.app, Vec::new()).await.is_err());
    crate::relay_sync::poll(&scene.theater.app, false)
        .await
        .unwrap();
    assert!(hear(&scene.theater.app, Vec::new()).await.is_ok());
}

/// A phone on the relay itself (relay/server.ts).
struct Phone(crate::relay::Relay);

impl Phone {
    async fn on(relay: &RealRelay) -> Self {
        let phone = crate::relay::Relay::default();
        phone.pair_unsaved(&relay.url, TOKEN, PHONE).await.unwrap();
        Self(phone)
    }
    async fn asks(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let body = body.map(|body| body.to_string().into_bytes());
        let answer = crate::relay::request(&self.0, method, path, body)
            .await
            .unwrap();
        assert_eq!(answer["status"], 200, "{method} {path}: {answer}");
        answer["body"].clone()
    }
    /// How the relay knows a computer, once it is as `done` says.
    async fn knows(&self, computer: &str, done: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..600 {
            let here = json!({"environmentId": PHONE, "connections": [], "running": []});
            let peers = self.asks("POST", "v1/heartbeat", Some(here)).await;
            let peer = peers.as_array().unwrap().iter().find(|peer| {
                peer["environmentId"] == computer && peer["online"] == true && done(peer)
            });
            if let Some(peer) = peer {
                return peer.clone();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the relay never knew it so");
    }
    async fn publishes(&self, chat: &Value) {
        let revision = self.asks("GET", "v1/state/revision", None).await["revision"].clone();
        let patch = json!({"revision": revision, "upsert": [chat]});
        self.asks("POST", "v1/state/patch", Some(patch)).await;
    }
    async fn chat(&self, id: &str) -> Value {
        let ids = json!({ "ids": [id] });
        let answer = self.asks("POST", "v1/state/chats", Some(ids)).await;
        answer["chats"][0].clone()
    }
    /// Sends a request and gives it once it is as `done` says.
    async fn request(
        &self,
        id: &str,
        computer: &str,
        method: &str,
        args: Value,
        done: impl Fn(&Value) -> bool,
    ) -> Value {
        let job =
            json!({"id": id, "source": PHONE, "target": computer, "method": method, "args": args});
        self.asks("POST", "v1/jobs", Some(job)).await;
        for _ in 0..3_000 {
            let job = self.asks("GET", &format!("v1/jobs/{id}"), None).await;
            if done(&job) {
                return job;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the request never came so far");
    }
    async fn answer(&self, computer: &str, method: &str, args: Value) -> Value {
        let ended = |job: &Value| !matches!(job["status"].as_str(), Some("queued" | "running"));
        let job = self.request(&id(), computer, method, args, ended).await;
        assert_eq!(job["status"], "complete", "{method}: {}", job["error"]);
        job["result"].clone()
    }
}

/// Opt-in: the relay itself takes what this computer says and hands it what a phone asks, with the
/// installed Claude behind the accounts and no window from beginning to end: a chat started on the
/// phone is answered, named and saved here and there, a folder is listed, and a sign-in of a
/// separate account shows its page on the phone, which cancels it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "Opt-in installed Claude CLI test over relay/server.ts; uses a little subscription capacity."]
async fn installed_claude_answers_a_phone_through_the_real_relay_with_no_window() {
    let relay = RealRelay::start();
    let theater = Theater::installed();
    let app = theater.app.clone();
    // The account of this computer's own login, and one of a separate profile nobody signed in to.
    let separate = "b0000000-0000-4000-8000-00000000000d";
    theater.save(&[], |workspace| {
        let account = workspace["fleet"]["accounts"][0]["id"].clone();
        let connections = workspace["fleet"]["connections"].as_array_mut().unwrap();
        connections.push(json!({
            "id": separate, "environmentId": theater.computer, "accountId": account,
            "profile": "isolated", "sharedContext": "none",
        }));
    });
    let computer = theater.computer.clone();
    app.state::<crate::relay::Relay>()
        .pair_unsaved(&relay.url, TOKEN, &computer)
        .await
        .unwrap();
    crate::relay_sync::keep_synced(&app);
    keep_answering(&app);
    crate::sends::keep_sending(&app);
    let phone = Phone::on(&relay).await;
    phone.knows(&computer, |_| true).await;
    for account in [ACCOUNT, separate] {
        crate::sends::accounts::check(&app, "claude", Some(account))
            .await
            .unwrap();
    }
    let known = phone
        .knows(&computer, |peer| {
            peer["connections"].as_array().unwrap().len() == 2
        })
        .await;
    for account in known["connections"].as_array().unwrap() {
        let signed_in = account["connectionId"] == ACCOUNT;
        assert_eq!(account["auth"] == "ready", signed_in, "{account}");
        assert_eq!(account["installed"], true);
    }
    // The chat, published before its reply is asked for, as the Viewer does.
    let mut sent = Sent::new(CHAT, "Answer with exactly the word Marimba.");
    for settings in [
        &mut sent.chat["settings"],
        &mut sent.request["request"]["agent"],
    ] {
        settings["model"] = "haiku".into();
        settings["reasoning"] = "".into();
    }
    sent.chat["messages"][1]["settings"] = sent.chat["settings"].clone();
    phone.publishes(&sent.chat).await;
    let ended = |job: &Value| !matches!(job["status"].as_str(), Some("queued" | "running"));
    let job = phone
        .request(&sent.run, &computer, "run", sent.request.clone(), ended)
        .await;
    assert_eq!(job["status"], "complete", "{}", job["error"]);
    let said = job["events"].as_array().unwrap().iter();
    let said: Vec<_> = said.filter(|event| event["kind"] == "text").collect();
    assert!(said[0]["text"].as_str().unwrap().contains("Marimba"));
    theater.ends(CHAT, "complete").await;
    let saved = theater.messages(CHAT);
    assert!(message_text(&saved[1]).contains("Marimba"));
    assert!(saved[1]["usage"]["output"].as_u64().is_some());
    for _ in 0..100 {
        if phone.chat(CHAT).await["messages"][1]["status"] == "complete" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let published = phone.chat(CHAT).await["messages"].clone();
    assert!(
        crate::relay_sync::json_same(&published, &json!(saved)),
        "{published}"
    );
    let title = json!({"conversationId": CHAT, "provider": "claude", "connectionId": ACCOUNT, "firstMessage": "Answer with exactly the word Marimba."});
    let title = phone.answer(&computer, "title", title).await;
    assert!(!title["title"].as_str().unwrap().is_empty());
    let folder = json!({"environmentId": computer, "path": theater.data.path().to_string_lossy()});
    let listed = phone.answer(&computer, "folders", folder).await;
    let entries = listed["entries"].as_array().unwrap();
    assert!(
        entries.iter().any(|entry| entry["name"] == "chats"),
        "{listed}"
    );
    let models = json!({"provider": "claude", "connectionId": ACCOUNT});
    let models = phone.answer(&computer, "models", models).await;
    assert!(models["claude"].as_array().unwrap().len() > 1, "{models}");
    // The sign-in's page reaches the phone and opens nowhere, and Cancel there ends it here.
    let opened = id();
    let sign_in = json!({"provider": "claude", "connectionId": separate});
    let shown = phone
        .request(&opened, &computer, "signIn", sign_in, |job| {
            job["events"][0]["url"].is_string() || ended(job)
        })
        .await;
    let view = &shown["events"][0];
    assert_eq!(view["phase"], "waiting", "{shown}");
    assert_eq!(view["codeExpected"], true);
    assert_eq!(app.state::<sign_in::SignIns>().list().len(), 1);
    phone
        .asks("POST", &format!("v1/jobs/{opened}/cancel"), Some(json!({})))
        .await;
    let mut over = Value::Null;
    for _ in 0..200 {
        over = phone.asks("GET", &format!("v1/jobs/{opened}"), None).await;
        if ended(&over) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(over["status"], "complete", "{over}");
    assert_eq!(over["result"]["phase"], "cancelled");
    assert!(app.state::<sign_in::SignIns>().list().is_empty());
    app.state::<crate::pool::Pool>().shutdown().await;
}
