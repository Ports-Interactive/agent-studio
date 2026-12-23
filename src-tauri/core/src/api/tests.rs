//! The API on its own: what it declares, how it reads a call's arguments, and calls of its
//! interfaces with no window. `drives_a_chat_from_start_to_end_with_no_window` is ticket 11's test.
use super::*;
use serde_json::json;

/// What the API declares to the interfaces that use it, which the page's guard reads
/// (`src/lib/interface-api.test.ts`): run with `UPDATE_API_SURFACE=1` to write it again.
#[test]
fn the_surface_lists_every_call_and_event() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/api/surface.json");
    let mut events: Vec<&str> = EVENTS.to_vec();
    events.sort_unstable();
    let surface = json!({"calls": calls(), "events": events});
    if std::env::var_os("UPDATE_API_SURFACE").is_some() {
        let text = serde_json::to_string_pretty(&surface).unwrap() + "\n";
        std::fs::write(&file, text).unwrap();
    }
    let written: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(written, surface, "surface.json is out of date");
}

#[test]
fn each_call_is_declared_once() {
    let names = calls();
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(names, unique);
    assert!(names.len() > 100);
    assert!(knows("send_message") && !knows("load_workspace") && !knows("save_workspace"));
}

#[test]
fn arguments_are_read_as_an_interface_names_them() {
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(rename_all = "camelCase")]
    struct Read {
        run_id: String,
        wait_for_completion: Option<bool>,
    }
    let call = Call::json("cancel_run", json!({"runId": "a", "extra": 1}));
    assert_eq!(
        call.arguments::<Read>().unwrap(),
        Read {
            run_id: "a".into(),
            wait_for_completion: None
        }
    );
    let bytes = Call::new("cancel_run", Input::Bytes(br#"{"runId":"b"}"#.to_vec()));
    assert_eq!(bytes.arguments::<Read>().unwrap().run_id, "b");
    let missing = Call::json("cancel_run", json!({})).arguments::<Read>();
    assert!(missing
        .unwrap_err()
        .starts_with("Invalid arguments for cancel_run"));
    // A call with nothing at all reads as one with no arguments.
    #[derive(serde::Deserialize)]
    struct Nothing {}
    assert!(Call::json("pc_state", Value::Null)
        .arguments::<Nothing>()
        .is_ok());
    // Bytes come raw, or as the numbers JSON makes of them.
    let image = Call::json("store_chat_image", json!([137, 80, 78, 71]));
    assert_eq!(image.bytes().unwrap(), [137, 80, 78, 71]);
    assert!(Call::json("store_chat_image", json!([1, 256]))
        .bytes()
        .is_err());
}

#[tokio::test]
async fn an_unknown_call_is_refused_and_a_panic_is_its_error() {
    let folder = tempfile::tempdir().unwrap();
    let app = App::headless(folder.path());
    crate::manage_states(&app);
    let interface = connect(&app, Arc::new(|_, _| Ok(())));
    let refused = interface
        .call(Call::json("load_workspace", json!({})))
        .await
        .unwrap_err();
    assert_eq!(refused, "Agent Studio has no call named load_workspace.");
    // A call whose arguments cannot be read answers why, and the app goes on.
    let invalid = interface
        .call(Call::json("cancel_run", json!({"runId": 3})))
        .await
        .unwrap_err();
    assert!(invalid.contains("invalid type"), "{invalid}");
    let answer = interface
        .call(Call::json("app_syncs_chats", Value::Null))
        .await
        .unwrap();
    assert_eq!(answer, Answer::Json("true".into()));
}

/// An interface of a test's: its connection to the app, and what it heard of what changed.
struct Interface {
    connection: Arc<Connection>,
    heard: Arc<std::sync::Mutex<Vec<(String, Value)>>>,
}

impl Interface {
    fn connect(app: &App) -> Self {
        let heard: Arc<std::sync::Mutex<Vec<(String, Value)>>> = Arc::default();
        let into = heard.clone();
        let connection = connect(
            app,
            Arc::new(move |event, payload| {
                let payload = serde_json::from_str(payload.get()).unwrap();
                into.lock().unwrap().push((event.to_owned(), payload));
                Ok(())
            }),
        );
        Self {
            connection: Arc::new(connection),
            heard,
        }
    }

    async fn call(&self, name: &str, arguments: Value) -> Value {
        let answer = self.connection.call(Call::json(name, arguments)).await;
        answer
            .and_then(|answer| answer.value())
            .unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    /// What it heard of `event`, which it then forgets.
    fn heard(&self, event: &str) -> Vec<Value> {
        let mut heard = self.heard.lock().unwrap();
        let (of, rest): (Vec<_>, Vec<_>) = heard.drain(..).partition(|(name, _)| name == event);
        *heard = rest;
        of.into_iter().map(|(_, payload)| payload).collect()
    }

    /// Follows the reply `run`: what it reports, and the call that answers with its end.
    fn follow(&self, run: &str) -> Following {
        let reported: Arc<std::sync::Mutex<Vec<Value>>> = Arc::default();
        let into = reported.clone();
        let sink: Sink = Arc::new(move |message| {
            let delivery: Value = serde_json::from_str(message.get()).unwrap();
            let mut reported = into.lock().unwrap();
            reported.extend(delivery["events"].as_array().unwrap().iter().cloned());
            Ok(())
        });
        let (connection, run) = (self.connection.clone(), run.to_owned());
        let end = tokio::spawn(async move {
            let call = Call::json("follow_run", json!({ "runId": run })).with_sink(sink);
            connection.call(call).await.and_then(|end| end.value())
        });
        Following { reported, end }
    }
}

struct Following {
    reported: Arc<std::sync::Mutex<Vec<Value>>>,
    end: tokio::task::JoinHandle<Result<Value, String>>,
}

impl Following {
    async fn hears(&self, text: &str) {
        for _ in 0..400 {
            let heard = {
                let reported = self.reported.lock().unwrap();
                reported.iter().any(|event| event["text"] == text)
            };
            if heard {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("never heard {text}");
    }
}

/// An interface takes the settings it reads unless it changed its own meanwhile. What it took is told
/// by its reading, so a later one it could not take is merged with its next change: a queued message
/// the app sent meanwhile does not come back, to be sent again.
#[tokio::test(flavor = "multi_thread")]
async fn settings_read_and_not_taken_are_merged_with_the_next_change() {
    use crate::sends::tests::{chat, id, Theater, CHAT};
    let theater = Theater::open();
    theater.save(&[chat(CHAT, &[])], |_| {});
    let (a, b) = (
        Interface::connect(&theater.app),
        Interface::connect(&theater.app),
    );
    for interface in [&a, &b] {
        interface.call("open_workspace", json!({})).await;
    }
    let queued = json!({
        "id": id(), "conversationId": CHAT, "text": "Next", "from": id(), "held": true,
        "at": "2026-12-20T14:00:00.000Z",
    });
    let saves = |index: Value, took: &Value| json!({ "index": index, "order": [CHAT], "changes": [], "adoptedMeta": took });
    let asks = json!({ "whole": [], "light": [], "meta": true });
    // Another queues a message, which this one takes.
    let mut waiting = theater.index();
    waiting["queuedMessages"] = json!([queued]);
    b.call("change_workspace", saves(waiting, &Value::Null))
        .await;
    let taken = a.call("adopt_chats", asks.clone()).await;
    // It goes, which this one reads as well, and leaves since it pins a chat itself.
    let mut sent = theater.index();
    sent["queuedMessages"] = json!([]);
    b.call("change_workspace", saves(sent, &Value::Null)).await;
    a.call("adopt_chats", asks).await;
    let mut own = taken["index"].clone();
    let pin = json!({ "conversationId": CHAT, "at": "2026-12-20T14:01:00.000Z" });
    own["pins"] = json!([pin]);
    assert!(taken["read"].is_u64());
    a.call("change_workspace", saves(own, &taken["read"])).await;
    let saved = theater.saved();
    assert_eq!(saved["queuedMessages"], json!([]));
    assert_eq!(saved["pins"], json!([pin]));
}

/// Ticket 11's test: an interface drives a chat from start to end through the API, with no window,
/// while another interface connected to the same app hears each change, follows the reply, and
/// changes the chat too, the app merging the two interfaces' changes.
#[tokio::test(flavor = "multi_thread")]
async fn drives_a_chat_from_start_to_end_with_no_window() {
    use crate::{
        relay_sync::json::message_text,
        sends::tests::{chat, id, said, Theater, CHAT},
    };
    let mut theater = Theater::open();
    let (a, b) = (
        Interface::connect(&theater.app),
        Interface::connect(&theater.app),
    );
    assert_ne!(a.connection.id(), b.connection.id());
    // Both open the chats this computer keeps: none yet.
    for interface in [&a, &b] {
        let opened = interface.call("open_workspace", json!({})).await;
        assert_eq!(opened, json!({"fresh": {"light": true}}));
    }
    // A starts a chat.
    let index = theater.index();
    let written = a
        .call(
            "change_workspace",
            json!({"index": index, "order": [CHAT], "changes": [{"id": CHAT, "whole": chat(CHAT, &[])}]}),
        )
        .await;
    assert!(written.as_u64().unwrap() > 0);
    // B hears of it as of what the sync saves, and takes it; A, whose change it is, hears nothing.
    let told = b.heard("studio-sync");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["chats"], json!([CHAT]));
    assert!(a.heard("studio-sync").is_empty());
    let taken = b
        .call(
            "adopt_chats",
            json!({"whole": [CHAT], "light": [], "meta": true}),
        )
        .await;
    assert_eq!(taken["chats"][0]["chat"]["title"], "A chat");
    // A sends a message: the app adds it and its reply to the chat and starts the reply.
    let run = id();
    let sent = a
        .call(
            "send_message",
            json!({"ask": {
                "conversationId": CHAT, "message": said("Write the tests"), "replyId": id(),
                "runId": run, "modelName": "Opus 5.5",
            }}),
        )
        .await;
    assert_eq!(sent["kind"], "sent");
    assert_eq!(sent["reply"]["status"], "running");
    // B hears that the chat changed and that a reply began in it; A asked, and hears neither.
    assert_eq!(b.heard("studio-sync")[0]["chats"], json!([CHAT]));
    assert_eq!(
        b.heard("studio-reply"),
        [json!({"conversationId": CHAT, "runId": run})]
    );
    assert!(a.heard("studio-reply").is_empty() && a.heard("studio-sync").is_empty());
    // Both follow the reply at once, each by its own call.
    let (by_a, by_b) = (a.follow(&run), b.follow(&run));
    let played = theater.next().await;
    assert_eq!(played.texts(), ["Write the tests"]);
    played.says("Tests written.");
    by_a.hears("Tests written.").await;
    by_b.hears("Tests written.").await;
    played.completes();
    assert_eq!(by_a.end.await.unwrap(), Ok(json!("complete")));
    assert_eq!(by_b.end.await.unwrap(), Ok(json!("complete")));
    theater.ends(CHAT, "complete").await;
    // A reads the chat alone, as the app recorded the reply.
    let read = a.call("read_saved_chats", json!({"ids": [CHAT]})).await;
    let saved = read[0].clone();
    let messages = saved["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["status"], "complete");
    assert_eq!(message_text(&messages[1]), "Tests written.");
    // B takes the chat as it is now, with its reply.
    let taken = b
        .call("adopt_chats", json!({"whole": [CHAT], "light": []}))
        .await;
    assert_eq!(taken["chats"][0]["chat"], saved);
    let taken_from = taken["chats"][0]["file"].clone();
    b.heard("studio-sync");
    // A moves it to History while B, from the copy it took, picks the next reply's model: the app
    // merges B's change with A's, as it merges two devices' changes, rather than one writing over
    // the other.
    let mut archived = saved.clone();
    archived["archived"] = true.into();
    a.call(
        "change_workspace",
        json!({"index": index, "order": [CHAT], "changes": [{"id": CHAT, "whole": archived}]}),
    )
    .await;
    assert_eq!(b.heard("studio-sync")[0]["chats"], json!([CHAT]));
    let mut switched = saved.clone();
    switched["settings"]["model"] = "sonnet".into();
    b.call(
        "change_workspace",
        json!({
            "index": index, "order": [CHAT], "changes": [{"id": CHAT, "whole": switched}],
            "adopted": [{"id": CHAT, "file": taken_from}],
        }),
    )
    .await;
    // A hears of the change, and B, whose change was merged, takes what it became.
    assert_eq!(a.heard("studio-sync")[0]["chats"], json!([CHAT]));
    assert_eq!(b.heard("studio-sync")[0]["chats"], json!([CHAT]));
    let merged = a.call("read_saved_chats", json!({"ids": [CHAT]})).await[0].clone();
    assert_eq!(merged["archived"], true);
    assert_eq!(merged["settings"]["model"], "sonnet");
    assert_eq!(merged["messages"].as_array().unwrap().len(), 2);
    assert_eq!(message_text(&merged["messages"][1]), "Tests written.");
    let listed = a.call("open_workspace", json!({})).await;
    assert_eq!(
        listed["parts"]["chats"].as_array().unwrap().len(),
        1,
        "no conflict copy"
    );
    // A deletes it: B hears it is gone, and it reads as gone.
    a.call(
        "change_workspace",
        json!({"index": index, "order": [], "changes": []}),
    )
    .await;
    assert_eq!(b.heard("studio-sync")[0]["removed"], json!([CHAT]));
    let gone = b.call("read_saved_chats", json!({"ids": [CHAT]})).await;
    assert_eq!(gone, json!([null]));
}
