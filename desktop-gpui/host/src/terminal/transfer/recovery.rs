//! A delegated Claude login may have lost the session between replies.
//! Only the CLI can report that fact. Do not inspect the login's projects,
//! guess from arbitrary provider text, or automatically replay a message.
use crate::{authority::Scope, providers::RunRequest};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;

const OFFER: &str =
    "Claude Code could not find this session. Retry to start a new session from saved messages.";

struct Receipt {
    scope: Scope,
    run: String,
    binding: String,
}

/// One-shot receipts are ephemeral, local and bound to the failed input,
/// the previous native session and the lifetime of the exact login grant.
/// Never retain prompt text, subprocess lines or personal paths here.
#[derive(Clone, Default)]
pub(crate) struct Ledger(Arc<Mutex<HashMap<String, Receipt>>>);

impl Ledger {
    pub(super) fn retire(&self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, r| r.scope.current());
    }
    pub(crate) fn take(&self, chat: &str, run: &str) -> Option<String> {
        self.0
            .lock()
            .ok()?
            .remove(chat)
            .filter(|r| r.run != run && r.scope.current())
            .map(|r| r.binding)
    }
    fn refused(&self, chat: &str, run: &str, binding: String) -> Option<String> {
        let scope = Scope::capture();
        let mut ledger = self.0.lock().ok()?;
        if !scope.current() {
            return None;
        }
        ledger.insert(
            chat.to_owned(),
            Receipt {
                scope,
                run: run.into(),
                binding,
            },
        );
        Some(OFFER.into())
    }
}

#[derive(Default)]
struct Refusal {
    recognized: bool,
    blocked: bool,
}
fn missing(id: &str, message: &str) -> bool {
    let line = message.trim();
    let line = line.strip_prefix("Error: ").unwrap_or(line);
    [
        "No conversation found with session ID: ",
        "Session not found: ",
    ]
    .iter()
    .any(|prefix| line.strip_prefix(prefix) == Some(id))
}

impl Refusal {
    fn stderr(&mut self, id: &str, line: &str) {
        if missing(id, line) {
            self.recognized = true;
        } else if !line.trim().is_empty() {
            self.blocked = true;
        }
    }
    fn output(&mut self, id: &str, value: Option<&Value>) {
        let Some(v) = value else {
            self.blocked = true;
            return;
        };
        if !v["parent_tool_use_id"].is_null()
            || (!v["session_id"].is_null() && v["session_id"].as_str() != Some(id))
        {
            self.blocked = true;
            return;
        }
        if v["type"] == "control_response"
            && v["response"]["request_id"] == "studio-init"
            && v["response"]["subtype"] == "success"
        {
            return;
        }
        if v["type"] == "result" && v["is_error"] == true {
            let result = v["result"].as_str().filter(|s| !s.is_empty());
            let errors = v["errors"].as_array();
            let single = errors.and_then(|list| {
                if let [one] = list.as_slice() {
                    one.as_str()
                } else {
                    None
                }
            });
            if (v["result"].is_null()
                || result.is_some_and(|s| missing(id, s))
                || v["result"] == "")
                && (v["errors"].is_null()
                    || errors.is_some_and(Vec::is_empty)
                    || single.is_some_and(|s| missing(id, s)))
                && result.or(single).is_some()
            {
                self.recognized = true;
                return;
            }
        }
        // Any assistant text, system init, tool, usage, malformed or
        // unrecognized payload makes it unsafe to offer a fresh session.
        self.blocked = true;
    }
    fn eligible(&self) -> bool {
        self.recognized && !self.blocked
    }
}

/// Observe the streaming decoder's existing parse. No additional JSON
/// decoding, message hashing or I/O on the normal response path.
pub(crate) struct Probe<'a> {
    request: Option<&'a RunRequest>,
    id: &'a str,
    state: Refusal,
}
impl<'a> Probe<'a> {
    pub(crate) fn new(request: &'a RunRequest, fresh: bool) -> Self {
        let session = request
            .native_session
            .as_ref()
            .filter(|s| fresh && s.recovery.is_some());
        Self {
            request: session.map(|_| request),
            id: session.map(|s| s.id()).unwrap_or_default(),
            state: Refusal::default(),
        }
    }
    pub(crate) fn stderr(&mut self, line: &str) {
        if self.request.is_some() {
            self.state.stderr(self.id, line);
        }
        if self.state.blocked {
            self.request = None;
        }
    }
    pub(crate) fn output(&mut self, value: Option<&Value>) {
        if self.request.is_some() {
            self.state.output(self.id, value);
        }
        if self.state.blocked {
            self.request = None;
        }
    }
    pub(crate) fn failure(&self, stop: &CancellationToken) -> Option<String> {
        let request = self.request?;
        if !self.state.eligible() || stop.is_cancelled() {
            return None;
        }
        let session = request.native_session.as_ref()?;
        session.recovery.as_ref()?.refused(
            request.conversation_id.as_deref()?,
            &request.run_id,
            session.recovery_binding().ok()?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{missing, Refusal};
    use serde_json::json;
    const ID: &str = "76fc94e2-38e6-4d53-a2f2-e9d7e277225a";
    #[test]
    fn exact_native_id_only() {
        let reason = format!("No conversation found with session ID: {ID}");
        assert!(missing(ID, &format!("Error: {reason}\n")));
        assert!(missing(ID, &format!("Session not found: {ID}")));
        for unknown in [
            "No conversation found",
            "Session not found: someone-else",
            &format!("Failure: {reason}"),
            &format!("{reason} in tool"),
        ] {
            assert!(!missing(ID, unknown));
        }
        let mut guarded = Refusal::default();
        guarded.output(ID,Some(&json!({"type":"control_response","response":{"request_id":"studio-init","subtype":"success"}})));
        guarded.output(
            ID,
            Some(&json!({"type":"result","is_error":true,"errors":[reason],"session_id":ID})),
        );
        assert!(guarded.eligible());
        guarded.stderr(ID, "Additional diagnostics");
        assert!(!guarded.eligible());
    }
    #[test]
    fn mixed_or_partial_output_never_offers_replay() {
        let reason = format!("Session not found: {ID}");
        for line in [
            json!({"type":"assistant","message":reason}),
            json!({"type":"stream_event"}),
            json!({"type":"system","subtype":"init"}),
            json!({"type":"result","is_error":false,"result":reason}),
            json!({"type":"result","is_error":true,"errors":[reason,"other"]}),
            json!({"type":"result","is_error":true,"result":reason,"errors":["other"]}),
            json!({"type":"result","is_error":true,"result":reason,"session_id":"another"}),
            json!({"type":"result","is_error":true,"result":reason,"parent_tool_use_id":"child"}),
            json!({"type":"control_request"}),
        ] {
            let mut refusal = Refusal::default();
            refusal.output(ID, Some(&line));
            refusal.stderr(ID, &reason);
            assert!(!refusal.eligible());
        }
        let mut refusal = Refusal::default();
        refusal.stderr(ID, &reason);
        assert!(refusal.eligible());
        refusal.output(ID, None);
        assert!(!refusal.eligible());
    }
}
