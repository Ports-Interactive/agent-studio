//! This fixture runs only in the marked, synthetic terminal home.
use super::{record_at, send};
use serde_json::{json, Value};
use std::{fs, path::Path};

pub(super) fn simulated(dir: &Path, rpc: &Value, params: &Value, current: &mut String) -> bool {
    let marker = dir.join(".fixture-resume");
    let Ok(scenario) = fs::read_to_string(&marker) else {
        return false;
    };
    let Some((session, mode)) = scenario.split_once(' ') else {
        return false;
    };
    if params["sessionId"] != session {
        return false;
    }
    fs::remove_file(marker).unwrap();
    record_at(
        dir,
        json!({"method":"session/resume","mode":mode,"session":session}),
    );
    let error = match mode {
        "login" => json!({"code":-32000,"message":"Sign in again"}),
        "busy" => json!({"code":-32603,"message":"Please retry later"}),
        "model" => json!({"code":-32602,"message":"Unknown model ID"}),
        "quota" => {
            json!({"code":-32603,"message":"Unavailable","data":{"message":"You have exhausted your quota on this model."}})
        }
        "missing" => {
            json!({"code":-32002,"message":"Session not found","future":{"state":"fixture"}})
        }
        "wrong" => {
            json!({"code":-32002,"message":"Session not found","data":{"sessionId":"another"}})
        }
        "bad-error" => json!({"message":true}),
        "bad-result" => {
            send(json!({"jsonrpc":"2.0","id":rpc,"result":{"sessionId":7}}));
            return true;
        }
        "empty" => {
            send(json!({"jsonrpc":"2.0","id":rpc}));
            return true;
        }
        "other" => {
            send(json!({"jsonrpc":"2.0","id":rpc,"result":{"sessionId":crate::id()}}));
            return true;
        }
        "both" => {
            send(
                json!({"jsonrpc":"2.0","id":rpc,"result":{},"error":{"code":-32002,"message":"Session not found"}}),
            );
            return true;
        }
        "omitted" => {
            *current = session.to_owned();
            send(json!({"jsonrpc":"2.0","id":rpc,"result":{"unknown":true}}));
            return true;
        }
        _ => panic!("Unexpected simulated refusal"),
    };
    send(json!({"jsonrpc":"2.0","id":rpc,"error":error}));
    true
}
