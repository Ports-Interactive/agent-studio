//! What a compaction of a chat's context says (src/lib/compaction.ts): its row among a reply's
//! work, and the one quiet row that a `/compact` reply is.
use crate::{
    format,
    model::{Compaction, Message, Status},
};
use gpui_kit::SharedString;

pub fn is_running(compaction: &Compaction) -> bool {
    compaction.status == "running"
}

/// How a compaction among a reply's work went (`compactionLabel`).
pub fn label(compaction: &Compaction, reply: Status) -> &'static str {
    match (is_running(compaction), reply, compaction.trigger.as_ref()) {
        (true, Status::Running, _) => "Compacting context…",
        (true, ..) => "Compaction was not confirmed",
        (_, _, "auto") => "Context compacted automatically",
        _ => "Context compacted",
    }
}

/// The context it compacted and, where that was measured, what it left (`compactionTokens`), as
/// the context meter counts them. Claude's own count of what is left never stands for the size
/// after: it leaves out most of what the next request carries.
pub fn sizes(compaction: &Compaction, after: Option<f64>) -> Option<String> {
    let before = format::compact(compaction.pre_tokens? as f64);
    Some(match after.filter(|after| *after > 0.) {
        Some(after) => format!("{before} → {} tokens", format::compact(after)),
        None => format!("{before} tokens"),
    })
}

/// The reading a reply took after a compaction completed: what the compacted context holds
/// (`contextAfter`).
fn context_after(message: &Message, compaction: &Compaction) -> Option<f64> {
    let reading = message.usage.as_ref()?;
    let read = reading.context_input.filter(|read| *read > 0.)?;
    let newer = reading.revision.unwrap_or(0) > compaction.usage_revision.unwrap_or(0);
    (compaction.status == "complete" && newer).then_some(read)
}

/// What the row of a `/compact` reply says: how it went, the app's own while the chat was idle
/// apart from the user's.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: &'static str,
    pub done: bool,
    pub failed: bool,
    /// The words of what stopped it, else the sizes.
    pub detail: Option<SharedString>,
    pub before: Option<u64>,
    pub after: Option<f64>,
}

/// `problem` is what a usage limit said that stopped it.
pub fn row(message: &Message, problem: Option<SharedString>) -> Row {
    let mut compactions = message.compactions.iter().rev();
    let complete = compactions.find(|compaction| compaction.status == "complete");
    let compaction = complete.or(message.compactions.last());
    let done = complete.is_some();
    let failed = message.status == Status::Error;
    let label = match message.status {
        _ if done && message.idle_compact => "Compacted while idle",
        _ if done => "Context compacted",
        Status::Running => "Compacting context…",
        Status::Error => "Compaction failed",
        Status::Cancelled if compaction.is_none() => "Compaction stopped",
        // One stopped once the CLI began compacting may have compacted all the same.
        _ => "Compaction was not confirmed",
    };
    let after = compaction.and_then(|compaction| context_after(message, compaction));
    let detail = match compaction {
        _ if failed => problem.or(message.error.clone()),
        Some(compaction) => sizes(compaction, after).map(Into::into),
        None => None,
    };
    Row {
        label,
        done,
        failed,
        detail: detail.filter(|detail| !detail.is_empty()),
        before: compaction.and_then(|compaction| compaction.pre_tokens),
        after,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::slice;

    fn marker(more: Value) -> Compaction {
        let mut marker = json!({ "id": "c", "revision": 1, "status": "complete",
            "trigger": "auto", "preTokens": 90_000, "postTokens": 4_000, "usageRevision": 1 });
        let more = more.as_object().unwrap().clone();
        marker.as_object_mut().unwrap().extend(more);
        serde_json::from_value(marker).unwrap()
    }

    fn reply(status: &str, compactions: &[Compaction], more: Value) -> Message {
        let mut reply = json!({ "id": "r", "role": "assistant", "status": status,
            "compact": true, "createdAt": "", "compactions": compactions });
        let more = more.as_object().unwrap().clone();
        reply.as_object_mut().unwrap().extend(more);
        serde_json::from_value(reply).unwrap()
    }

    #[test]
    fn a_marker_says_how_it_went_and_what_it_compacted() {
        let done = marker(json!({}));
        assert_eq!(
            label(&done, Status::Complete),
            "Context compacted automatically"
        );
        let asked = marker(json!({ "trigger": "manual" }));
        assert_eq!(label(&asked, Status::Complete), "Context compacted");
        let runs = marker(json!({ "status": "running" }));
        assert_eq!(label(&runs, Status::Running), "Compacting context…");
        assert_eq!(
            label(&runs, Status::Cancelled),
            "Compaction was not confirmed"
        );
        // Claude's own count of what is left never stands for the size after.
        assert_eq!(sizes(&done, None).unwrap(), "90K tokens");
        assert_eq!(sizes(&done, Some(70_412.)).unwrap(), "90K → 70.4K tokens");
        let large = marker(json!({ "preTokens": 967_265 }));
        assert_eq!(sizes(&large, None).unwrap(), "967.3K tokens");
        let unknown = marker(json!({ "preTokens": null }));
        assert_eq!(sizes(&unknown, Some(70_412.)), None);
    }

    #[test]
    fn a_compact_reply_is_one_row_of_how_it_went_and_what_it_left() {
        let of = |status, compactions: &[Compaction], more| {
            let row = row(&reply(status, compactions, more), None);
            (
                row.label,
                row.done,
                row.failed,
                row.detail.map(|detail| detail.to_string()),
            )
        };
        let runs = marker(json!({ "status": "running", "trigger": "manual" }));
        let done = marker(json!({ "revision": 2 }));
        let before = Some("90K tokens".to_owned());
        assert_eq!(
            of("running", &[], json!({})),
            ("Compacting context…", false, false, None)
        );
        assert_eq!(
            of("running", slice::from_ref(&runs), json!({})),
            ("Compacting context…", false, false, before.clone())
        );
        assert_eq!(
            of("running", slice::from_ref(&done), json!({})),
            ("Context compacted", true, false, before.clone())
        );
        // Once the reply measured it, what that left.
        let measured = json!({ "usage": { "revision": 2, "contextInput": 70_412 } });
        assert_eq!(
            of("complete", slice::from_ref(&done), measured).3.unwrap(),
            "90K → 70.4K tokens"
        );
        // A reading from before it says nothing of it.
        let stale = json!({ "usage": { "revision": 1, "contextInput": 90_000 } });
        assert_eq!(of("complete", slice::from_ref(&done), stale).3, before);
        let idle = json!({ "idleCompact": true });
        assert_eq!(of("complete", &[done], idle).0, "Compacted while idle");
        assert_eq!(of("cancelled", &[], json!({})).0, "Compaction stopped");
        assert_eq!(
            of("cancelled", &[runs], json!({})).0,
            "Compaction was not confirmed"
        );
        assert_eq!(
            of("complete", &[], json!({})).0,
            "Compaction was not confirmed"
        );
    }

    #[test]
    fn a_failed_one_says_what_stopped_it() {
        let failed = reply(
            "error",
            &[],
            json!({ "error": "Not enough messages to compact." }),
        );
        let own = row(&failed, None);
        assert_eq!((own.label, own.failed), ("Compaction failed", true));
        assert_eq!(own.detail.unwrap(), "Not enough messages to compact.");
        let limit = row(&failed, Some("You've hit your session limit".into()));
        assert_eq!(limit.detail.unwrap(), "You've hit your session limit");
        assert_eq!(row(&reply("error", &[], json!({})), None).detail, None);
    }
}
