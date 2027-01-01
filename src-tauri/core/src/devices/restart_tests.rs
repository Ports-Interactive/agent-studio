//! What two computers have of a reply while the relay between them goes away and comes back: a desk whose
//! window sends to a chat of the server's account, as the owner's do. The relay keeps requests in memory
//! alone, and each of its releases starts it anew.
use super::*;
use crate::{
    relay_sync::{
        json::message_text,
        tests::{RealRelay, Relay as TestRelay, TOKEN},
    },
    sends::tests::{ask, chat, id, said, Played, Theater, ACCOUNT, CHAT},
};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const DESK: &str = "d0000000-0000-4000-8000-00000000000c";
const SERVER: &str = "d0000000-0000-4000-8000-00000000000d";
const SOON: Duration = Duration::from_secs(30);

/// What stands before the relay on its server, as Caddy does: while nobody takes a connection behind it, it
/// answers 502 with no body.
struct Front(String);

impl Front {
    async fn before(relay: u16) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://127.0.0.1:{}/",
            listener.local_addr().unwrap().port()
        );
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                tokio::spawn(Self::passes(client, relay));
            }
        });
        Self(url)
    }
    async fn passes(mut client: TcpStream, relay: u16) {
        let mut asked = Vec::new();
        let mut buffer = vec![0u8; 65536];
        let length = loop {
            let read = client.read(&mut buffer).await.unwrap_or(0);
            if read == 0 {
                return;
            }
            asked.extend_from_slice(&buffer[..read]);
            if let Some(end) = asked.windows(4).position(|part| part == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&asked[..end]).to_lowercase();
                let length = head.lines().find_map(|line| {
                    let length = line.strip_prefix("content-length:")?;
                    length.trim().parse::<usize>().ok()
                });
                let closes = b"\r\nconnection: close";
                asked.splice(end..end, closes.iter().copied());
                break end + closes.len() + 4 + length.unwrap_or(0);
            }
        };
        while asked.len() < length {
            match client.read(&mut buffer).await.unwrap_or(0) {
                0 => return,
                read => asked.extend_from_slice(&buffer[..read]),
            }
        }
        let answered = async {
            let mut behind = TcpStream::connect(("127.0.0.1", relay)).await.ok()?;
            behind.write_all(&asked).await.ok()?;
            let mut answer = Vec::new();
            behind.read_to_end(&mut answer).await.ok()?;
            (!answer.is_empty()).then_some(answer)
        };
        let nobody = b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
        let answer = answered.await.unwrap_or_else(|| nobody.to_vec());
        let _ = client.write_all(&answer).await;
        let _ = client.shutdown().await;
    }
}

/// Has an app speak with the relay every few seconds, as each does, and end what nothing runs.
fn at_its_pace(app: &App) {
    crate::relay_sync::keep_synced(app);
    keep_answering(app);
    ends_abandoned(app);
}

/// Has an app end the replies it was to run and that nothing runs, as a server and 2.0's window do.
fn ends_abandoned(app: &App) {
    let computer = crate::profiles::installation(app).unwrap().id;
    crate::server::abandoned::keep_ending(app, computer);
}

/// Has it do so all the time, for a test that is over soon.
fn at_once(app: &App) {
    let app = app.clone();
    tokio::spawn(async move {
        loop {
            let _ = hear(&app, Vec::new()).await;
            let _ = crate::relay_sync::poll(&app, false).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
}

/// The desk and the server whose account answers its chat, over a relay at `url`.
async fn two(url: &str, speak: fn(&App)) -> (Theater, Theater) {
    let (desk, server) = (Theater::open(), Theater::open());
    let fleet = json!({
        "computers": [{"id": DESK, "name": "Desk"}, {"id": SERVER, "name": "VPS"}],
        "environments": [
            {"id": desk.computer, "computerId": DESK, "name": "Windows", "platform": "windows"},
            {"id": server.computer, "computerId": SERVER, "name": "Linux", "platform": "linux"},
        ],
        "accounts": [{"id": DESK, "name": "Work", "provider": "claude", "purpose": "work"}],
        "connections": [
            {"id": ACCOUNT, "environmentId": server.computer, "accountId": DESK, "profile": "existing"},
        ],
    });
    desk.save(&[chat(CHAT, &[])], |workspace| {
        workspace["fleet"] = fleet.clone();
    });
    server.save(&[], |workspace| workspace["fleet"] = fleet);
    for theater in [&desk, &server] {
        let relay = theater.app.state::<Relay>();
        relay
            .pair_unsaved(url, TOKEN, &theater.computer)
            .await
            .unwrap();
        crate::relay_sync::poll(&theater.app, true).await.unwrap();
        speak(&theater.app);
    }
    let there = server.computer.clone();
    desk.until("online", |desk| {
        let mut peers = routed::peers(&desk.app).into_iter();
        peers.any(|peer| peer["environmentId"] == there.as_str() && peer["online"] == true)
    })
    .await;
    (desk, server)
}

/// How the desk has the reply from now on, each time that changes: its state, and why it ended.
fn films(desk: &Theater) -> Arc<Mutex<Vec<String>>> {
    let (film, app) = (Arc::new(Mutex::new(Vec::new())), desk.app.clone());
    let (shown, began) = (film.clone(), Instant::now());
    tokio::spawn(async move {
        let mut last = String::new();
        loop {
            let root = app.path().app_local_data_dir().unwrap();
            let saved = crate::chat_files::WORKSPACE.find(&root, CHAT);
            let saved: Option<Value> = saved.ok().flatten().and_then(|text| {
                let chat: Value = serde_json::from_str(&text).ok()?;
                Some(chat["messages"].as_array()?.last()?.clone())
            });
            if let Some(reply) = saved {
                let now = format!(
                    "{} {} “{}”",
                    reply["status"].as_str().unwrap_or_default(),
                    reply["error"].as_str().unwrap_or("-"),
                    message_text(&reply)
                );
                if now != last {
                    let at = began.elapsed().as_secs_f32();
                    eprintln!("{at:6.1} s  {now}");
                    shown.lock().unwrap().push(now.clone());
                    last = now;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
    film
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + SOON;
    while !done() {
        assert!(Instant::now() < until, "never {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The desk's window sends a message, whose reply the server runs: its run, and that reply.
async fn sends(desk: &Theater, server: &mut Theater, words: &str) -> (String, Played) {
    let sent = ask(CHAT, Some(said(words)));
    let run = sent.run_id.clone();
    crate::sends::send(&desk.app, desk.window(), sent)
        .await
        .unwrap();
    let played = server.next().await;
    assert_eq!(played.request.run_id, run);
    (run, played)
}

fn reply(desk: &Theater) -> Value {
    desk.messages(CHAT).last().unwrap().clone()
}
fn shows(desk: &Theater, words: &str) -> bool {
    message_text(&reply(desk)) == words
}
/// That the desk had the reply as running until it ended with `end`, and as nothing else.
async fn ran_until(film: &Arc<Mutex<Vec<String>>>, end: &str) {
    let ended = || film.lock().unwrap().iter().any(|now| now.starts_with(end));
    until("ended", ended).await;
    let film = film.lock().unwrap();
    let else_ended = |now: &&String| !now.starts_with("running -") && !now.starts_with(end);
    assert_eq!(film.iter().find(else_ended), None, "{film:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_goes_on_while_the_relay_starts_again_and_can_be_stopped_as_before() {
    let relay = TestRelay::start().await;
    let (desk, mut server) = two(&relay.url, at_once).await;
    ends_abandoned(&desk.app);
    ends_abandoned(&server.app);
    let film = films(&desk);
    let (run, played) = sends(&desk, &mut server, "Fix the login").await;
    played.says("Reading the code");
    until("shown", || shows(&desk, "Reading the code")).await;
    relay.held.lock().unwrap().away = true;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    played.says("Changing it");
    relay.starts_again();
    // The server tells the relay anew what it was asked, and by whom.
    let known = || relay.held.lock().unwrap().jobs.contains_key(&run);
    until("known again", known).await;
    let job = relay.job(&run);
    assert_eq!(job["source"], desk.computer.as_str());
    assert_eq!(
        (&job["method"], &job["status"]),
        (&json!("run"), &json!("running"))
    );
    assert_eq!(job["args"]["request"]["conversationId"], CHAT);
    until("shown", || shows(&desk, "Changing it")).await;
    routed::cancel(&desk.app, &run).await.unwrap();
    server.ends(CHAT, "cancelled").await;
    until("stopped", || reply(&desk)["status"] == "cancelled").await;
    ran_until(&film, "cancelled -").await;
}

/// An earlier release on the server, or as the relay: nobody tells the relay of the reply again.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_the_relay_never_hears_of_again_goes_on_in_its_chat() {
    let relay = TestRelay::start().await;
    relay.held.lock().unwrap().older = true;
    let (desk, mut server) = two(&relay.url, at_once).await;
    ends_abandoned(&desk.app);
    ends_abandoned(&server.app);
    let film = films(&desk);
    let (run, played) = sends(&desk, &mut server, "Fix the login").await;
    played.says("Reading the code");
    until("shown", || shows(&desk, "Reading the code")).await;
    relay.starts_again();
    // Stop says that it does not come there.
    let stopped = routed::cancel(&desk.app, &run).await;
    assert_eq!(stopped.unwrap_err(), routed::ONLY_THERE);
    played.says("Fixed.");
    until("shown", || shows(&desk, "Fixed.")).await;
    played.completes();
    until("over", || reply(&desk)["status"] == "complete").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    ran_until(&film, "complete -").await;
    assert!(relay.held.lock().unwrap().jobs.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_its_computer_never_took_ends_with_why_and_runs_nowhere() {
    let relay = TestRelay::start().await;
    let (desk, mut server) = two(&relay.url, at_once).await;
    // The server is there and takes nothing.
    let paused = crate::sends::pause(&server.app);
    let sent = ask(CHAT, Some(said("Fix the login")));
    let run = sent.run_id.clone();
    crate::sends::send(&desk.app, desk.window(), sent)
        .await
        .unwrap();
    let waits = || relay.held.lock().unwrap().jobs.contains_key(&run);
    until("asked for", waits).await;
    relay.starts_again();
    drop(paused);
    until("over", || reply(&desk)["status"] == "error").await;
    assert_eq!(reply(&desk)["error"], routed::UNREACHED);
    server.nothing().await;
    // So it does in the server's copy.
    until("told", || {
        server.messages(CHAT)[1]["error"] == routed::UNREACHED
    })
    .await;
    // One that cannot even be asked for says why.
    relay.held.lock().unwrap().away = true;
    let sent = ask(CHAT, Some(said("Again")));
    crate::sends::send(&desk.app, desk.window(), sent)
        .await
        .unwrap();
    until("over", || reply(&desk)["status"] == "error").await;
    assert_eq!(reply(&desk)["error"], "The relay does not answer.");
    relay.held.lock().unwrap().away = false;
    server.nothing().await;
}

/// The relay takes Stop, and starts again before the server heard of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_the_relay_forgot_still_comes_there() {
    let relay = TestRelay::start().await;
    let (desk, mut server) = two(&relay.url, at_once).await;
    let (run, played) = sends(&desk, &mut server, "Fix the login").await;
    until("taken", || relay.job(&run)["status"] == "running").await;
    routed::cancel(&desk.app, &run).await.unwrap();
    relay.starts_again();
    server.ends(CHAT, "cancelled").await;
    until("stopped", || reply(&desk)["status"] == "cancelled").await;
    drop(played);
}

/// A computer that goes away in the middle is told of as gone once the relay has not heard it for a while.
/// It ran on all the same, and what it says of the reply stands as soon as it is back.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_taken_for_ended_goes_on_once_its_computer_is_back() {
    let relay = TestRelay::start().await;
    let (desk, mut server) = two(&relay.url, at_once).await;
    let (run, played) = sends(&desk, &mut server, "Fix the login").await;
    played.says("Reading the code");
    until("shown", || shows(&desk, "Reading the code")).await;
    let gone = "The execution environment disconnected.";
    {
        let mut held = relay.held.lock().unwrap();
        held.unheard.insert(server.computer.clone());
        let job = held.jobs.get_mut(&run).unwrap();
        (job["status"], job["error"]) = ("error".into(), gone.into());
        job["silent"] = true.into();
    }
    until("gone", || reply(&desk)["status"] == "error").await;
    assert_eq!(reply(&desk)["error"], gone);
    let told = || relay.chat(CHAT).unwrap()["messages"][1]["status"] == "error";
    until("told", told).await;
    // Nothing more is said there, and it goes on.
    relay.held.lock().unwrap().unheard.clear();
    until("back", || reply(&desk)["status"] == "running").await;
    assert_eq!(reply(&desk).get("error"), None);
    assert_eq!(server.messages(CHAT)[1]["status"], "running");
    // One that failed there says why itself, whatever another device took it for.
    played.fails("Provider overloaded");
    until("over", || reply(&desk)["error"] == "Provider overloaded").await;
}

/// Whatever one computer asks of another outlives the relay's start, its result with it.
#[tokio::test(flavor = "multi_thread")]
async fn what_ended_while_the_relay_was_away_is_told_once_it_is_back() {
    use crate::live_output::{Printing, Reply, Sent, Source};
    let relay = TestRelay::start().await;
    let (desk, server) = two(&relay.url, at_once).await;
    let (run, call, sent) = (id(), "codex:thread:call", Sent::default());
    let printing = Reply::new(&server.app, &run, None).unwrap();
    printing.begin(vec![Printing {
        tool_id: call.into(),
        source: Source::Sent(sent.clone()),
    }]);
    sent.push("one\n");
    let asks = |after: Option<Value>| {
        let (app, there) = (desk.app.clone(), server.computer.clone());
        let mut args = json!({"runId": run, "toolId": call, "connectionId": ACCOUNT});
        if let Some(after) = after {
            args["after"] = after;
        }
        let asked = id();
        let own = asked.clone();
        let answer =
            tokio::spawn(
                async move { routed::routed(&app, &there, "liveOutput", args, &own).await },
            );
        (asked, answer)
    };
    let first = asks(None).1.await.unwrap().unwrap();
    assert_eq!(first["lines"], "one\n");
    let after = json!({"from": first["from"], "seen": first["seen"], "known": first["known"]});
    let (asked, answer) = asks(Some(after));
    let taken = || {
        let held = relay.held.lock().unwrap();
        held.jobs
            .get(&asked)
            .is_some_and(|job| job["status"] == "running")
    };
    until("taken", taken).await;
    relay.held.lock().unwrap().away = true;
    sent.push("two\n");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    // It is done, and keeps nobody from leaving a relay that may not come back.
    assert_eq!(server.app.state::<Devices>().work(), []);
    assert!(!answer.is_finished());
    relay.starts_again();
    let answer = tokio::time::timeout(SOON, answer).await.unwrap();
    assert_eq!(answer.unwrap().unwrap()["lines"], "two\n");
}

/// The relay itself is updated under a reply the server runs for the desk: it goes away for some seconds,
/// in which its server answers 502, and comes back knowing nothing of the request.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts relay/server.ts with node: cargo test -p agent-studio-core real_relay -- --ignored"]
async fn a_reply_goes_on_while_the_real_relay_is_updated() {
    let mut relay = RealRelay::start();
    let front = Front::before(relay.port).await;
    let (desk, mut server) = two(&front.0, at_its_pace).await;
    let film = films(&desk);
    let (_, played) = sends(&desk, &mut server, "Fix the login").await;
    played.says("Reading the code");
    until("shown", || shows(&desk, "Reading the code")).await;
    eprintln!("the relay stops");
    relay.stop();
    tokio::time::sleep(Duration::from_secs(6)).await;
    relay.start_again();
    eprintln!("the relay listens again");
    tokio::time::sleep(Duration::from_secs(8)).await;
    played.says("Fixed.");
    played.completes();
    server.ends(CHAT, "complete").await;
    until("over", || {
        shows(&desk, "Fixed.") && reply(&desk)["status"] == "complete"
    })
    .await;
    ran_until(&film, "complete -").await;
}
