//! Remote operations carry their immutable UUID and a pinned execution environment.
//! A lost reply is checked by id. Only reads are retried, never the submission.
#[cfg(not(target_family = "wasm"))]
use crate::native::{sleep, spawn};
#[cfg(target_family = "wasm")]
use crate::viewer::{sleep, spawn};
use crate::{
    BridgeEvent, Platform,
    actor::{Action, Gate},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use studio_relay::{Error, EventCursor, Job, JobStatus, Relay, Replica, job_target};

#[cfg(not(target_family = "wasm"))]
mod host;
#[cfg(not(target_family = "wasm"))]
pub(crate) use host::ModelRequests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn remote_work_is_pinned_to_the_current_saved_reply() {
        let agent = json!({"provider":"codex","connectionId":"one","model":"test"});
        let chat = json!({"id":"conversation","messages":[{"id":"r","role":"assistant","status":"running","settings":agent,"runId":"run"}]});
        let args = json!({"connectionId":"one","request":{"assistantId":"r","conversationId":"conversation","runId":"run","agent":agent}});
        assert!(matching(&chat, &args).is_ok());
        for (key, value) in [
            ("runId", json!("other")),
            ("assistantId", json!("other")),
            ("conversationId", json!("other")),
            ("historyRevision", json!(5)),
            ("location", json!({"path":"elsewhere"})),
            (
                "agent",
                json!({"provider":"codex","connectionId":"two","model":"test"}),
            ),
        ] {
            let mut bad = args.clone();
            bad["request"][key] = value;
            assert_eq!(matching(&chat, &bad), Err(Error::Conflict));
        }
        let mut closed = chat;
        closed["messages"][0]["status"] = "complete".into();
        assert_eq!(matching(&closed, &args), Err(Error::Conflict));
    }
    #[test]
    fn handoff_matches_the_previous_running_reply_and_the_proposed_pair() {
        use studio_domain::{Message, Provider, Settings, new_id};
        let connection = new_id();
        let mut options = Settings {
            provider: Provider::Claude,
            connection_id: Some(connection.clone()),
            ..Default::default()
        };
        let mut last = Message::reply(options.clone(), 1);
        last.extra.insert("backgroundWait".into(), json!(8));
        let chat = json!({"id":new_id(),"messages":[last]});
        options.model = "sonnet".into();
        let mut next = Message::reply(options.clone(), 5);
        next.extra.insert("tookOver".into(), json!(last.id));
        let user = Message::user("Next".into(), 4);
        let args = json!({"connectionId":connection,"request":{
            "assistantId":next.id,"agent":options,"runId":next.run_id,"conversationId":chat["id"],
            "takeOver":{"runId":last.run_id, "wait":8, "messages":[user,next]}
        }});
        assert_eq!(matching(&chat, &args), Ok(()));
        for (pointer, value) in [
            ("/takeOver/runId", json!(new_id())),
            ("/takeOver/wait", json!(0)),
            ("/takeOver/messages/1/tookOver", json!(new_id())),
            ("/takeOver/messages/0/role", json!("assistant")),
            ("/takeOver/messages/1/id", json!(new_id())),
            (
                "/takeOver/messages/1/settings/connectionId",
                json!(new_id()),
            ),
            ("/agent/model", json!("other")),
            ("/takeOver/messages", json!([user])),
        ] {
            let mut bad = args.clone();
            *bad["request"].pointer_mut(pointer).unwrap() = value;
            assert!(matching(&chat, &bad).is_err(), "{pointer}");
        }
        let mut closed = chat;
        closed["messages"][0]["status"] = json!("complete");
        assert!(matching(&closed, &args).is_err());
    }
    #[test]
    fn two_operations_cannot_share_a_live_id() {
        let ids = Running::default();
        let id = studio_domain::new_id();
        let ticket = ids.start(&id).unwrap();
        assert!(ids.start(&id).is_err());
        drop(ticket);
        assert!(ids.start(&id).is_ok());
    }
}

#[derive(Default, Clone)]
pub(crate) struct Running(Arc<Mutex<HashMap<String, Arc<Signal>>>>);
struct Signal {
    cancelled: AtomicBool,
    #[cfg(not(target_family = "wasm"))]
    changed: tokio::sync::Notify,
}
struct Ticket {
    id: String,
    signal: Arc<Signal>,
    running: Running,
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.running.0.lock().unwrap().remove(&self.id);
    }
}
impl Running {
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn holds(&self, id: &str) -> bool {
        self.0.lock().unwrap().contains_key(id)
    }
    fn start(&self, id: &str) -> Result<Ticket, String> {
        studio_domain::uuid(id)?;
        let mut active = self.0.lock().unwrap();
        if active.contains_key(id) {
            return Err("This operation is already running.".into());
        }
        let signal = Arc::new(Signal {
            cancelled: AtomicBool::new(false),
            #[cfg(not(target_family = "wasm"))]
            changed: tokio::sync::Notify::new(),
        });
        active.insert(id.to_owned(), signal.clone());
        Ok(Ticket {
            id: id.to_owned(),
            signal,
            running: self.clone(),
        })
    }
}

pub(crate) fn matching(chat: &Value, args: &Value) -> studio_relay::Result<()> {
    let req = &args["request"];
    let last = chat["messages"]
        .as_array()
        .and_then(|list| list.last())
        .ok_or(Error::Conflict)?;
    let connection = &args["connectionId"];
    if chat["id"] != req["conversationId"]
        || req["agent"]["connectionId"] != *connection
        || last["role"] != "assistant"
        || last["status"] != "running"
        || last["settings"]["connectionId"] != *connection
        || last["settings"]["provider"] != req["agent"]["provider"]
        || chat["historyRevision"].as_u64().unwrap_or(0)
            != req["historyRevision"].as_u64().unwrap_or(0)
        || (chat["location"]["path"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
            && chat["location"] != req["location"])
        || (chat["location"]["path"].as_str().is_none_or(str::is_empty)
            && !req["location"].is_null())
    {
        return Err(Error::Conflict);
    }
    if req["takeOver"].is_null() {
        if last["id"] != req["assistantId"]
            || last["runId"] != req["runId"]
            || last["settings"]["model"] != req["agent"]["model"]
        {
            return Err(Error::Conflict);
        }
    } else {
        // Only the old, still-running reply is on disk. Never manufacture
        // the proposed turn in the replica to make the identity check pass.
        let turn: studio_domain::Takeover =
            studio_domain::decode(req["takeOver"].clone()).map_err(|_| Error::InvalidRequest)?;
        let earlier = studio_domain::decode(last.clone()).map_err(|_| Error::InvalidRequest)?;
        if req["takeOver"]["messages"][1]["settings"] != req["agent"]
            || req["agent"]["provider"] != "claude"
            || turn
                .validate(
                    &earlier,
                    req["runId"].as_str().ok_or(Error::InvalidId)?,
                    req["assistantId"].as_str().ok_or(Error::InvalidId)?,
                )
                .is_err()
        {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}

pub(crate) struct Operation {
    pub id: String,
    pub method: String,
    pub args: Value,
}
pub(crate) fn start(
    platform: &Platform,
    running: &Running,
    gate: &Gate,
    relay: &Relay,
    replica: &Replica,
    op: Operation,
) -> Result<(), String> {
    let fleet = &replica.meta()["fleet"];
    let target = job_target(fleet, &op.method, &op.args)
        .map_err(|e| e.to_string())?
        .to_owned();
    let ticket = running.start(&op.id)?;
    if target == relay.environment() {
        #[cfg(not(target_family = "wasm"))]
        {
            host::run(platform, gate, ticket, op, None);
            return Ok(());
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = platform;
            return Err(Error::WrongHost.to_string());
        }
    }
    let gate = gate.clone();
    let relay = relay.clone();
    spawn(async move {
        let result = remote(&gate, &relay, &ticket, &target, &op).await;
        gate.emit(finished(op.id, op.method == "run", result));
        gate.poll();
    });
    Ok(())
}

fn streamed(id: &str, run: bool, event: Value) -> BridgeEvent {
    if run {
        BridgeEvent::RunEvent {
            run_id: id.into(),
            event,
        }
    } else {
        BridgeEvent::RequestEvent {
            id: id.into(),
            event,
        }
    }
}
fn finished(id: String, run: bool, result: Result<Value, String>) -> BridgeEvent {
    if run {
        BridgeEvent::Finished { run_id: id, result }
    } else {
        BridgeEvent::Response { id, result }
    }
}
fn remote_error(gate: &Gate, e: Error) -> String {
    if e.session_ended() || e.transient() {
        gate.post(Action::Failed(e));
    }
    match e {
        Error::Http(404) => {
            "Request unavailable. Check the executing computer before retrying.".into()
        }
        _ => e.to_string(),
    }
}
async fn remote(
    gate: &Gate,
    relay: &Relay,
    ticket: &Ticket,
    target: &str,
    op: &Operation,
) -> Result<Value, String> {
    let run = op.method == "run";
    if !gate.active() {
        return Err(Error::SignedOut.to_string());
    }
    let mut first = match relay.submit(&op.id, target, &op.method, &op.args).await {
        Ok(job) => Some(job),
        // The server may have accepted the body before the reply was lost. Observe by
        // original id even after a temporary outage, never send another provider request.
        Err(e) if e.transient() => {
            gate.post(Action::Failed(e));
            None
        }
        Err(e) => return Err(remote_error(gate, e)),
    };
    let mut cursor = EventCursor::default();
    loop {
        if !gate.active() {
            return Err(Error::SignedOut.to_string());
        }
        let changed = if let Some(job) = first.take() {
            Ok(job)
        } else if ticket.signal.cancelled.swap(false, Ordering::AcqRel) {
            stop_job(gate, relay, &op.id).await
        } else {
            relay.job(&op.id).await
        };
        match changed {
            Ok(job) => {
                if job.source != relay.environment()
                    || job.target != target
                    || job.method != op.method
                {
                    return Err(Error::InvalidResponse.to_string());
                }
                for event in cursor.changed(&job) {
                    gate.emit(streamed(&op.id, run, event.clone()));
                }
                match job.status {
                    JobStatus::Complete => return Ok(job.result.unwrap_or_default()),
                    JobStatus::Cancelled => return Ok("cancelled".into()),
                    JobStatus::Error => {
                        return Err(job.error.unwrap_or_else(|| "Remote request failed.".into()));
                    }
                    _ => {}
                }
            }
            Err(e) if e.transient() => {
                gate.post(Action::Failed(e));
            }
            Err(e) => return Err(remote_error(gate, e)),
        }
        sleep(700).await;
    }
}

/// A lost acknowledgement is ambiguous. Observe the same job until a
/// definitive response arrives. Never repost a cancellation automatically.
async fn stop_job(gate: &Gate, relay: &Relay, id: &str) -> studio_relay::Result<Job> {
    let problem = match relay.cancel(id).await {
        Ok(job) => return Ok(job),
        Err(error) if error.session_ended() => return Err(error),
        Err(error) => error,
    };
    if problem.transient() {
        gate.post(Action::Failed(problem));
    }
    loop {
        if !gate.active() || !relay.is_connected() {
            return Err(Error::SignedOut);
        }
        match relay.job(id).await {
            Ok(job) => {
                if !job.cancel && !job.status.terminal() {
                    gate.emit(BridgeEvent::CancelFailed {
                        id: id.into(),
                        error: format!("{problem} Try stopping it again."),
                    });
                }
                return Ok(job);
            }
            Err(error) if error.transient() => {
                gate.post(Action::Failed(error));
                sleep(700).await;
            }
            Err(error) => return Err(error),
        }
    }
}

/// A relay read can finish after the worker claimed the job or a parked
/// process woke up. Check both sources again before confirming an absence.
/// The UI also revalidates its current chat and message before changing them.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn check_reply(
    client: studio_host::Client,
    running: Running,
    gate: Gate,
    relay: Relay,
    check: studio_domain::ReplyCheck,
) {
    spawn(async move {
        let id = &check.key.run;
        let held = || running.holds(id);
        let missing = !held()
            && gate.active()
            && match relay.job(id).await {
                Ok(job) => {
                    job.method == "run"
                        && job.target == relay.environment()
                        && job.status.terminal()
                }
                Err(Error::Http(404)) => true,
                Err(error) => {
                    if error.session_ended() {
                        gate.post(Action::Failed(error));
                    }
                    false
                }
            };
        let absent = missing
            && gate.active()
            && crate::native::call(&client, "live_runs", serde_json::json!({}))
                .await
                .is_ok_and(|runs| {
                    runs.as_array().is_some_and(|list| {
                        list.iter().all(|item| {
                            item["runId"].as_str().is_some_and(|run| run != id)
                                || item["ended"] == true
                        })
                    })
                })
            && !held();
        gate.emit(BridgeEvent::ReplyChecked { check, absent });
    })
}

pub(crate) fn cancel(
    platform: &Platform,
    running: &Running,
    gate: Gate,
    relay: Option<Relay>,
    id: String,
) {
    if let Some(signal) = running.0.lock().unwrap().get(&id) {
        signal.cancelled.store(true, Ordering::Release);
        #[cfg(not(target_family = "wasm"))]
        signal.changed.notify_one();
        return;
    }
    // After a reload this window may no longer have a ticket. A relay cancellation
    // remains valid for a workspace member. Local-only runs stop through the host.
    #[cfg(not(target_family = "wasm"))]
    let client = platform.client.clone();
    #[cfg(target_family = "wasm")]
    let _ = platform;
    spawn(async move {
        #[cfg(not(target_family = "wasm"))]
        if let Ok(runs) = crate::native::call(&client, "live_runs", serde_json::json!({})).await
            && runs.as_array().is_some_and(|list| {
                list.iter()
                    .any(|run| run["runId"] == id && run["ended"] != true)
            })
        {
            if let Err(e) =
                crate::native::call(&client, "cancel_run", serde_json::json!({"runId":id})).await
            {
                gate.emit(BridgeEvent::CancelFailed { id, error: e });
            }
            return;
        }
        let result = match relay {
            Some(relay) => stop_job(&gate, &relay, &id).await,
            None => Err(Error::SignedOut),
        };
        if let Err(error) = result {
            gate.emit(BridgeEvent::CancelFailed {
                id,
                error: remote_error(&gate, error),
            });
        }
    })
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn accept(
    platform: &Platform,
    running: &Running,
    gate: &Gate,
    relay: &Relay,
    replica: &Replica,
    claim: crate::leases::Claim,
) {
    let crate::leases::Claim { mut job, lease } = claim;
    let authorized = job
        .authorize(relay, &replica.meta()["fleet"])
        .and_then(|_| {
            if job.method == "run" {
                let id = job.args["request"]["conversationId"]
                    .as_str()
                    .ok_or(Error::InvalidId)?;
                matching(replica.chat(id).ok_or(Error::Conflict)?, &job.args)?;
            }
            Ok(())
        });
    let ticket = authorized
        .map_err(|e| e.to_string())
        .and_then(|_| running.start(&job.id));
    match ticket {
        Ok(ticket) => {
            let op = Operation {
                id: job.id.clone(),
                method: job.method.clone(),
                // Only this read needs its operation when encoding a
                // possibly deep result. Never retain the submitted value.
                args: if job.method == "screens" && job.args["request"]["op"] == "load" {
                    job.args.clone()
                } else {
                    job.args.take()
                },
            };
            host::run(
                platform,
                gate,
                ticket,
                op,
                Some((relay.clone(), job, lease)),
            );
        }
        Err(error) => {
            job.status = JobStatus::Error;
            job.error = Some(error);
            let relay = relay.clone();
            let gate = gate.clone();
            spawn(async move {
                let _lease = lease;
                while gate.active() && relay.is_connected() {
                    match relay.update(&job).await {
                        Ok(_) | Err(Error::Http(404)) => break,
                        Err(err) if err.transient() => {
                            gate.post(Action::Failed(err));
                            sleep(700).await;
                        }
                        Err(err) => {
                            gate.post(Action::Failed(err));
                            break;
                        }
                    }
                }
            });
        }
    }
}
