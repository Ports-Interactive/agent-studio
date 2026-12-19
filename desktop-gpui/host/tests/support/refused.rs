//! Strictly opt-in, single-use failures inside the synthetic CLI. The
//! destination must be the generated, disposable terminal test profile.
use super::{home, send, terminal_login};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead},
    process,
};

pub(super) fn intercept(args: &[String]) {
    assert!(terminal_login());
    let Some(session) = args
        .windows(2)
        .find(|w| w[0] == "--resume")
        .map(|w| w[1].as_str())
    else {
        return;
    };
    let marker = home().join(".fixture-no-resume");
    let Ok(request) = fs::read_to_string(&marker) else {
        return;
    };
    let Some((id, mode)) = request.trim().split_once(' ') else {
        return;
    };
    if id != session || !matches!(mode, "stderr" | "result" | "wrong" | "partial") {
        return;
    }
    fs::remove_file(marker).unwrap();
    let mut input = io::stdin().lock().lines();
    let mut next = || serde_json::from_str::<Value>(&input.next().unwrap().unwrap()).unwrap();
    let init = next();
    assert_eq!(init["request_id"], "studio-init");
    let detail = format!("No conversation found with session ID: {id}");
    if mode == "stderr" || mode == "wrong" {
        if mode == "wrong" {
            eprintln!("Session not found: 8cd8c1bd-6f02-4daf-a789-e0ebfa88ac42");
        } else {
            eprintln!("Error: {detail}");
        }
        process::exit(1);
    }
    send(
        json!({"type":"control_response","response":{"request_id":init["request_id"],"subtype":"success","response":{}}}),
    );
    loop {
        let frame = next();
        if frame["type"] == "user" {
            break;
        }
        assert_eq!(frame["type"], "control_request");
        send(
            json!({"type":"control_response","response":{"request_id":frame["request_id"],"subtype":"success","response":{}}}),
        );
    }
    if mode == "partial" {
        send(
            json!({"type":"system","subtype":"init","session_id":session,"model":"claude-opus-5"}),
        );
        send(
            json!({"type":"stream_event","session_id":session,"event":{"type":"message_start","message":{"id":"fixture"}}}),
        );
        send(
            json!({"type":"stream_event","session_id":session,"event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Partial answer"}}}),
        );
        send(
            json!({"type":"assistant","session_id":session,"message":{"id":"fixture","role":"assistant","model":"claude-opus-5",
            "content":[{"type":"text","text":"Partial answer"}]}}),
        );
    }
    send(
        json!({"type":"result","subtype":"error_during_execution","session_id":session,"errors":[detail],"is_error":true,"num_turns":0}),
    );
    process::exit(1);
}

pub(super) fn context(frame: &Value, session: &str) {
    if terminal_login() {
        assert_eq!(frame["shouldQuery"], false);
        let text = frame["message"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default();
        super::record_at(
            &home().join(".claude"),
            json!({
               "method":"context","session":session,
               "receivedInitial":text.contains("CLI TEST MESSAGE 1"),
               "receivedFollowup":text.contains("CLI TEST MESSAGE 2")
            }),
        );
    }
}
