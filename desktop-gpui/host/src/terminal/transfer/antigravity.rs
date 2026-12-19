// Included in the 1.x ACP decoder to reuse its quota and login rules.
// Never turn an ambiguous transport, login, timeout or model error into
// authorization to start another session and resend the chat history.
fn session_missing(error: &Value, id: &str) -> bool {
    if !error.is_object()
        || id.is_empty()
        || error["code"] == -32000
        || error.get("code").is_some_and(|code| !code.is_i64())
        || quota(error).is_some()
        || [error.get("sessionId"), error["data"].get("sessionId")]
            .into_iter()
            .flatten()
            .any(|session| session.as_str() != Some(id))
    {
        return false;
    }
    let Some(message) = error["message"].as_str().filter(|s| !s.trim().is_empty()) else {
        return false;
    };
    let text = message.trim().trim_end_matches('.');
    let reason = text.to_ascii_lowercase();
    [
        "session not found",
        "unknown session",
        "no such session",
        "session does not exist",
        "conversation not found",
    ]
    .iter()
    .any(|key| {
        reason == *key
            || (reason.starts_with(key) && text[key.len()..].strip_prefix(": ") == Some(id))
    }) || (reason.starts_with("session ")
        && reason.ends_with(" not found")
        && text[8..]
            .strip_prefix(id)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(" not found")))
}

#[cfg(test)]
mod resume_tests {
    use super::session_missing;
    use serde_json::json;

    #[test]
    fn only_an_unambiguous_missing_session_can_restart() {
        for error in [
            json!({"code":-32002,"message":"Session not found","vendorExtension":true}),
            json!({"code":-32602,"message":"Unknown session: id","data":{"sessionId":"id","unknown":true}}),
            json!({"message":"No such session."}),
            json!({"message":"Session id not found"}),
        ] {
            assert!(session_missing(&error, "id"), "{error}");
        }
        for error in [
            json!(null),
            json!(false),
            json!("Session not found"),
            json!({}),
            json!({"code":-32002}),
            json!({"code":"wrong","message":"Session not found"}),
            json!({"code":-32000,"message":"Session not found"}),
            json!({"code":-32002,"message":"Account session not found"}),
            json!({"code":-32002,"message":"Session not found: other"}),
            json!({"code":-32002,"message":"Session not found: ID"}),
            json!({"code":-32002,"message":"Session not found","data":{"sessionId":"other"}}),
            json!({"code":-32002,"message":"Session not found","data":{"message":"You have exhausted your quota on this model."}}),
            json!({"code":-32603,"message":"Server temporarily unavailable"}),
            json!({"code":-32602,"message":"Unknown model ID"}),
            json!({"code":-32002,"message":"Other vendor error"}),
        ] {
            assert!(!session_missing(&error, "id"), "{error}");
        }
    }
}
