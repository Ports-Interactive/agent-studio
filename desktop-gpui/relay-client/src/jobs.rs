//! Remote execution, heartbeat routing and cumulative event snapshots.
use crate::{
    Error, Relay, Result,
    transport::{Body, verify_id},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
mod screen_values;
#[cfg(not(target_family = "wasm"))]
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionStatus {
    pub connection_id: String,
    pub installed: bool,
    pub auth: String,
    pub detail: String,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub environment_id: String,
    pub online: bool,
    pub seen_at: u64,
    pub connections: Vec<ConnectionStatus>,
    pub running: Vec<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub queues: bool,
    #[serde(default)]
    pub repositories: bool,
    #[serde(default)]
    pub monitoring: Vec<String>,
    #[serde(default)]
    pub account_updates: Vec<Value>,
    pub start: Option<String>,
}

impl Presence {
    pub fn available(&self, connection: &str) -> bool {
        self.online
            && self
                .connections
                .iter()
                .any(|s| s.connection_id == connection && s.installed && s.auth == "ready")
    }
    pub fn accepts_sign_in(&self) -> bool {
        self.online && self.features.iter().any(|feature| feature == "signIn")
    }
}

/// The connection keeps its own WSL environment, even when a Windows host executes the job.
pub fn execution_host<'a>(fleet: &'a Value, environment: &str) -> Result<&'a str> {
    let selected = find(fleet, "environments", environment)?;
    let host = selected
        .get("discoveredOn")
        .unwrap_or(&selected["id"])
        .as_str()
        .ok_or(Error::WrongHost)?;
    verify_id(host)?;
    Ok(host)
}

fn find<'a>(fleet: &'a Value, group: &str, id: &str) -> Result<&'a Value> {
    let mut found = fleet[group]
        .as_array()
        .ok_or(Error::WrongHost)?
        .iter()
        .filter(|item| item["id"] == id);
    let selected = found.next().ok_or(Error::WrongHost)?;
    if found.next().is_some() {
        return Err(Error::WrongHost);
    }
    Ok(selected)
}

/// Resolve an exact target. Never choose another connection or a default local machine.
pub fn job_target<'a>(fleet: &'a Value, method: &str, args: &Value) -> Result<&'a str> {
    let environment = if matches!(method, "folders" | "repository" | "screens") {
        args["environmentId"].as_str().ok_or(Error::WrongHost)?
    } else {
        let connection = args["connectionId"].as_str().ok_or(Error::WrongHost)?;
        let item = find(fleet, "connections", connection)?;
        if method == "run" && args["request"]["agent"]["connectionId"] != connection {
            return Err(Error::WrongHost);
        }
        item["environmentId"].as_str().ok_or(Error::WrongHost)?
    };
    execution_host(fleet, environment)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Complete,
    Cancelled,
    Error,
}

impl JobStatus {
    pub fn terminal(self) -> bool {
        matches!(self, Self::Complete | Self::Cancelled | Self::Error)
    }
}

/// Jobs may contain transient sign-in data or tool output. Never serialize into a workspace.
#[derive(Clone, Deserialize)]
pub struct Job<Payload = Value> {
    pub id: String,
    pub source: String,
    pub target: String,
    pub method: String,
    pub args: Payload,
    pub status: JobStatus,
    pub events: Vec<Value>,
    pub result: Option<Payload>,
    pub error: Option<String>,
    pub cancel: bool,
}

impl Job {
    fn checked(self, expected: &str) -> Result<Self> {
        if self.id != expected {
            return Err(Error::InvalidResponse);
        }
        verify_id(&self.source)?;
        verify_id(&self.target)?;
        Ok(self)
    }

    /// Check before dispatching a job. The requesting device does not choose a local path or
    /// process. Native services must validate the method payload against their own schema.
    pub fn authorize(&self, relay: &Relay, fleet: &Value) -> Result<()> {
        relay.ensure_current()?;
        if self.target != relay.environment()
            || job_target(fleet, &self.method, &self.args)? != relay.environment()
        {
            return Err(Error::WrongHost);
        }
        if self.status != JobStatus::Running || self.cancel {
            return Err(Error::InvalidRequest);
        }
        validate_method(&self.id, &self.method, &self.args)
    }

    /// The live window is an optimization of the relay protocol. The host must also apply every
    /// original event to its conversation, including those this window has since replaced.
    pub fn push_event(&mut self, mut event: Value) {
        if self.method == "signIn" {
            self.events.clear();
            self.events.push(event);
            return;
        }
        let Some(kind) = event["kind"].as_str() else {
            return;
        };
        if kind == "question"
            && let Some(id) = event["draft"].as_str()
            && let Some(draft) = self
                .events
                .iter_mut()
                .find(|e| e["kind"] == "questiondraft" && e["questionDraft"]["id"] == id)
        {
            draft["questionDraft"]["closed"] = Value::Bool(true);
        }
        if let Some(current) = self
            .events
            .iter_mut()
            .find(|old| event_key(old) == event_key(&event))
        {
            let (previous, next) = (event_data(current), event_data(&event));
            if kind == "skillschanged" {
                event["revision"] = (current["revision"].as_u64().unwrap_or(1) + 1).into();
            } else if kind == "steering"
                || (kind == "proposedplan" && previous["complete"] == true)
                || (kind == "elicitation" && previous["status"] != "pending")
                || (kind == "tool"
                    && previous["status"] != "running"
                    && next["status"] == "running")
                || (kind == "questiondraft" && previous["closed"] == true)
                || (previous["revision"].is_u64()
                    && next["revision"].as_u64() <= previous["revision"].as_u64())
            {
                return;
            }
            *current = event;
            return;
        }
        if kind == "skillschanged" {
            event["revision"] = 1.into();
        }
        // Same live event windows as 1.x activity.ts. Keep every running call, question,
        // interim message and update even if that temporarily grows the live window.
        let window = match event["kind"].as_str() {
            Some("tool") => Some(("tool", 160)),
            Some("progress") if event["interim"] != true => Some(("progress", 64)),
            Some("activity") => Some(("activity", 30)),
            Some("reasoning") => Some(("reasoning", 64)),
            Some("visualization") => Some(("visualization", 12)),
            _ => None,
        };
        if let Some((label, capacity)) = window {
            let mut excess = (1 + self.events.iter().filter(|e| e["kind"] == label).count())
                .saturating_sub(capacity);
            if excess > 0 {
                self.events.retain(|e| {
                    if excess > 0
                        && e["kind"] == label
                        && e["interim"] != true
                        && e["tool"]["status"] != "running"
                    {
                        excess -= 1;
                        false
                    } else {
                        true
                    }
                });
            }
        }
        self.events.push(event);
    }
}

fn event_data(event: &Value) -> &Value {
    let field = match event["kind"].as_str() {
        Some("nativeworkflow") => "nativeWorkflows",
        Some("questiondraft") => "questionDraft",
        Some("publishedartifact") => "publishedArtifact",
        Some("filechanges") => "fileChanges",
        Some("accountusage") => "accountUsage",
        Some("timespent") => "timeSpent",
        Some("proposedplan") => "proposedPlan",
        Some("sentfiles") => "sentFiles",
        Some(kind) => kind,
        None => return event,
    };
    event.get(field).filter(|v| v.is_object()).unwrap_or(event)
}
fn event_key(event: &Value) -> (&str, Option<&str>) {
    let kind = event["kind"].as_str().unwrap_or_default();
    let id = match kind {
        "activity" => event["text"].as_str(),
        "progress" | "tool" | "questiondraft" | "question" | "proposedplan" | "elicitation"
        | "steering" | "reasoning" | "compaction" | "publishedartifact" | "screen" | "artifact"
        | "visualization" | "sentfiles" => event_data(event)["id"].as_str(),
        _ => None,
    };
    (kind, id)
}

/// The relay sends the latest value of each event on every GET. Feed only changed values
/// to the UI. Use a separate cursor per job.
#[derive(Default)]
pub struct EventCursor {
    job: String,
    previous: Vec<Value>,
}

impl EventCursor {
    pub fn changed<'a>(&mut self, job: &'a Job) -> Vec<&'a Value> {
        if self.job != job.id {
            self.job.clone_from(&job.id);
            self.previous.clear();
        }
        let mut result = Vec::new();
        self.previous.truncate(job.events.len());
        for (index, event) in job.events.iter().enumerate() {
            if self.previous.get(index) == Some(event) {
                continue;
            }
            if let Some(kept) = self.previous.get_mut(index) {
                kept.clone_from(event);
            } else {
                self.previous.push(event.clone());
            }
            result.push(event);
        }
        result
    }
}

fn validate_method(id: &str, method: &str, args: &Value) -> Result<()> {
    if !args.is_object()
        || !matches!(
            method,
            "run"
                | "usage"
                | "account"
                | "models"
                | "title"
                | "folderIcon"
                | "folders"
                | "context"
                | "mentions"
                | "nativeInstructions"
                | "toolOutput"
                | "toolOutputImage"
                | "toolOutputModel"
                | "toolOutputModelViews"
                | "toolOutputTable"
                | "toolOutputDocument"
                | "toolOutputFile"
                | "mcp"
                | "plugins"
                | "undoFiles"
                | "answer"
                | "elicitation"
                | "steer"
                | "release"
                | "screens"
                | "repository"
                | "signIn"
                | "signInCode"
        )
    {
        return Err(Error::InvalidRequest);
    }
    let field = if matches!(method, "folders" | "screens" | "repository") {
        "environmentId"
    } else {
        "connectionId"
    };
    verify_id(args[field].as_str().ok_or(Error::InvalidId)?)?;
    if method == "run"
        && (args["request"]["runId"] != id
            || args["request"]["agent"]["connectionId"] != args["connectionId"])
    {
        return Err(Error::InvalidRequest);
    }
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
#[derive(Serialize)]
struct Update<'a> {
    status: JobStatus,
    events: &'a [Value],
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<screen_values::Output<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
}

impl Relay {
    /// A Viewer is not an execution host, including when the caller supplies a desktop payload.
    pub async fn heartbeat(&self, details: &Value) -> Result<Vec<Presence>> {
        let mut body =
            json!({"environmentId": self.environment(), "running": [], "connections": []});
        if !cfg!(target_family = "wasm") {
            for key in [
                "start",
                "features",
                "queues",
                "repositories",
                "monitoring",
                "accountUpdates",
                "running",
            ] {
                if let Some(value) = details.get(key) {
                    body[key] = value.clone();
                }
            }
            if let Some(known) = details.get("connections") {
                let connections: Vec<ConnectionStatus> =
                    serde_json::from_value(known.clone()).map_err(|_| Error::InvalidRequest)?;
                body["connections"] = json!(connections);
            }
        }
        self.post("v1/heartbeat", &body).await
    }

    pub async fn submit(&self, id: &str, target: &str, method: &str, args: &Value) -> Result<Job> {
        verify_id(id)?;
        verify_id(target)?;
        validate_method(id, method, args)?;
        if method == "run" {
            self.require_images(crate::images::message_hashes(&args["request"]["messages"]))
                .await?;
        }
        #[derive(Serialize)]
        struct Submit<'a> {
            source: &'a str,
            target: &'a str,
            id: &'a str,
            method: &'a str,
            args: screen_values::Arguments<'a>,
        }
        let submit = async {
            let job = self
                .request(
                    "POST",
                    "v1/jobs",
                    Body::json(&Submit {
                        source: self.environment(),
                        target,
                        id,
                        method,
                        args: screen_values::Arguments::new(method, args)?,
                    })?,
                )
                .await?
                .checked()?
                .one_job()?;
            if job.source != self.environment() || job.target != target || job.method != method {
                return Err(Error::InvalidResponse);
            }
            job.checked(id)
        };
        if method == "signIn" {
            self.submit_login(id, target, args, submit).await
        } else {
            submit.await
        }
    }

    pub async fn job(&self, id: &str) -> Result<Job> {
        verify_id(id)?;
        let response = self
            .request("GET", &format!("v1/jobs/{id}"), Body::Empty)
            .await
            .and_then(|reply| reply.checked()?.one_job());
        if matches!(response, Err(Error::Http(404))) {
            self.missing_login(id);
        }
        let job = response?.checked(id)?;
        self.observed_login(&job);
        Ok(job)
    }

    pub async fn cancel(&self, id: &str) -> Result<Job> {
        verify_id(id)?;
        let _write = self.cancelling_login(id)?;
        let job = self
            .request("POST", &format!("v1/jobs/{id}/cancel"), Body::Empty)
            .await?
            .checked()?
            .one_job()?
            .checked(id)?;
        self.observed_login(&job);
        Ok(job)
    }

    /// Claims are destructive reads. Never call twice to recover a lost response.
    #[cfg(not(target_family = "wasm"))]
    pub async fn claim(&self) -> Result<Vec<Job>> {
        let jobs = self
            .request("GET", "v1/jobs", Body::Empty)
            .await?
            .checked()?
            .jobs()?;
        let mut ids = HashSet::new();
        for job in &jobs {
            verify_id(&job.id)?;
            if job.target != self.environment()
                || job.status != JobStatus::Running
                || !ids.insert(&job.id)
            {
                return Err(Error::InvalidResponse);
            }
        }
        Ok(jobs)
    }

    /// The return value includes the requester's latest cancellation bit.
    #[cfg(not(target_family = "wasm"))]
    pub async fn update(&self, job: &Job) -> Result<Job> {
        verify_id(&job.id)?;
        if job.target != self.environment() || job.status == JobStatus::Queued {
            return Err(Error::WrongHost);
        }
        let body = Update {
            status: job.status,
            events: &job.events,
            result: screen_values::result(job)?,
            error: job.error.as_deref(),
        };
        self.request("PUT", &format!("v1/jobs/{}", job.id), Body::json(&body)?)
            .await?
            .checked()?
            .one_job()?
            .checked(&job.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_wsl_connection_follows_the_owning_machine() {
        let host = uuid::Uuid::new_v4().to_string();
        let wsl = uuid::Uuid::new_v4().to_string();
        let connection = uuid::Uuid::new_v4().to_string();
        let fleet = json!({"environments":[{"id":host},{"id":wsl,"discoveredOn":host}], "connections":[{"id":connection,"environmentId":wsl}]});
        assert_eq!(
            job_target(&fleet, "models", &json!({"connectionId":connection})).unwrap(),
            host
        );
        assert_eq!(
            job_target(&fleet, "screens", &json!({"environmentId":wsl})).unwrap(),
            host
        );
        assert_eq!(
            job_target(&fleet, "models", &json!({"connectionId":host})),
            Err(Error::WrongHost)
        );
        assert_eq!(
            job_target(
                &fleet,
                "run",
                &json!({"connectionId":connection, "request":{"agent":{"connectionId":host}}})
            ),
            Err(Error::WrongHost)
        );
    }

    #[test]
    fn cumulative_events_arrive_once_and_stale_revisions_cannot_revive_a_tool() {
        let mut job: Job = serde_json::from_value(json!({"id":"job","source":"a","target":"b","method":"run","args":{},"status":"running","events":[],"cancel":false})).unwrap();
        let mut reader = EventCursor::default();
        job.push_event(json!({"kind":"text","text":"Line"}));
        job.push_event(json!({"kind":"tool","tool":{"id":"a","status":"running","revision":1}}));
        assert_eq!(reader.changed(&job).len(), 2);
        assert_eq!(reader.changed(&job).len(), 0);
        job.push_event(json!({"kind":"text","text":"Line ✅"}));
        job.push_event(json!({"kind":"tool","tool":{"id":"a","status":"complete","revision":2}}));
        job.push_event(json!({"kind":"tool","tool":{"id":"a","status":"running","revision":3}}));
        assert_eq!(reader.changed(&job).len(), 2);
        assert_eq!(job.events[0]["text"], "Line ✅");
        assert_eq!(job.events[1]["tool"]["status"], "complete");
    }
}
