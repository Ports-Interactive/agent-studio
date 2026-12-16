//! What a Codex chat's agent says it will do once it wakes. Codex's instructions for Persistent
//! mode ask the agent to call `update_up_next` before each rest and leave the tool to the client:
//! Codex's own app offers it, its terminal does not (0.178.0). The next rest's record says it
//! (`ToolDecoder::codex_rest`), so that a reply resting for hours tells what it waits for.
use super::codex_chat::own_namespace;
use crate::protocol::activity::UP_NEXT;
use serde_json::{json, Value};

pub fn codex_tool() -> Value {
    json!({"type":"function","name":UP_NEXT,"deferLoading":false,
        "description":"In Persistent mode, tells the user what you will do after you wake, shown to them while you sleep. Call it right before you sleep, and with a null status once you work again. A final answer ends your work, so when the result the user asked for is ready and only monitoring remains, send that result with send_message_to_user_async before you sleep.",
        "inputSchema":{"type":"object","properties":{
            "status":{"type":["string","null"],"description":"One casual first-person sentence, at most about 90 characters, on what you will do after you wake, or null to clear it."},
            "history_summary":{"type":"string","description":"Only after meaningful progress: what you finished since the last one and what comes next, in at most about 300 characters."}
        },"required":["status"],"additionalProperties":false}})
}

/// The answer to a call of the tool, from the conversation's own agent alone. The decoder reads
/// what it said from the call itself.
pub fn codex_response(value: &Value, root: &str) -> Option<Value> {
    let params = &value["params"];
    if value["method"] != "item/tool/call" || params["tool"] != UP_NEXT {
        return None;
    }
    let said = &params["arguments"];
    let text = |value: &Value| {
        value.is_null() || value.as_str().is_some_and(|text| !text.trim().is_empty())
    };
    let own = !root.is_empty() && params["threadId"] == root && own_namespace(&params["namespace"]);
    let (success, answer) = if !own {
        (
            false,
            "Only the conversation's own agent says what comes next.",
        )
    } else if !said.is_object() || !text(&said["status"]) || !text(&said["history_summary"]) {
        (false, "Give status as a sentence, or null to clear it.")
    } else if said["status"].is_null() {
        (true, "Cleared.")
    } else {
        (true, "The user sees this while you sleep.")
    };
    Some(
        json!({"id":value["id"],"result":{"success":success,"contentItems":[{"type":"inputText","text":answer}]}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_conversations_own_agent_says_what_comes_next() {
        let call = |thread: &str, namespace: Value, arguments: Value| json!({"id":7,"method":"item/tool/call","params":{"threadId":thread,"turnId":"t","callId":"c","namespace":namespace,"tool":UP_NEXT,"arguments":arguments}});
        let answer = |value: &Value| {
            let response = codex_response(value, "root").expect("a call of the tool");
            assert_eq!(response["id"], 7);
            response["result"]["success"].as_bool().unwrap()
        };
        let next = json!({"status":"I'll check the build again."});
        assert!(answer(&call("root", Value::Null, next.clone())));
        assert!(answer(&call("root", json!("agent_studio"), next.clone())));
        assert!(answer(&call(
            "root",
            Value::Null,
            json!({"status":"Next I'll read the logs.","history_summary":"The build passes."})
        )));
        assert!(answer(&call("root", Value::Null, json!({"status":null}))));
        for refused in [
            call("child", Value::Null, next.clone()),
            call("root", json!("elsewhere"), next),
            call("root", Value::Null, json!({"status":" "})),
            call("root", Value::Null, json!({"status":3})),
            call(
                "root",
                Value::Null,
                json!({"status":null,"history_summary":["x"]}),
            ),
            call("root", Value::Null, json!("text")),
        ] {
            assert!(!answer(&refused), "{refused}");
        }
        let mut other = call("root", Value::Null, json!({"status":null}));
        other["params"]["tool"] = json!("visualize");
        assert!(codex_response(&other, "root").is_none());
    }
}
