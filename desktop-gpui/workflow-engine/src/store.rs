//! The document store protocol. Capturing a store in an in-flight operation binds that
//! operation to one workspace even if the user signs out or pairs again.
use crate::{Lease, WorkflowDoc, WorkflowEvent, WorkflowSummary, validation::uuid};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use studio_relay::Relay;

#[cfg(not(target_family = "wasm"))]
mod local;
#[cfg(not(target_family = "wasm"))]
pub(crate) use local::{host_call, read_file, write_file};

pub const EVENTS_PER_FILE: u64 = 1000;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ListResult {
    pub revision: u64,
    pub now: u64,
    pub docs: Vec<WorkflowSummary>,
    pub removed: Vec<String>,
    pub leases: BTreeMap<String, Lease>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReadDoc {
    #[serde(flatten)]
    pub doc: WorkflowDoc,
    pub seq: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReadResult {
    pub revision: u64,
    pub now: u64,
    pub docs: Vec<ReadDoc>,
    pub events: BTreeMap<String, Vec<WorkflowEvent>>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LeaseResult {
    pub granted: bool,
    pub lease: Option<Lease>,
    pub now: u64,
    pub revision: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Written {
    pub id: String,
    pub revision: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum WriteResponse {
    Written {
        ok: bool,
        revision: u64,
        doc: Written,
        seq: u64,
    },
    Conflict {
        ok: bool,
        current: Option<WorkflowDoc>,
    },
}
#[derive(Clone, Debug)]
pub enum PutResult {
    Written {
        revision: u64,
        doc: Written,
        seq: u64,
    },
    Conflict(Option<WorkflowDoc>),
}
impl WriteResponse {
    fn checked(self, id: &str) -> Result<PutResult, String> {
        match self {
            Self::Written {
                ok: true,
                revision,
                doc,
                seq,
            } if doc.id == id => Ok(PutResult::Written { revision, doc, seq }),
            Self::Conflict { ok: false, current }
                if current.as_ref().is_none_or(|d| d.valid() && d.id == id) =>
            {
                Ok(PutResult::Conflict(current))
            }
            _ => Err("Invalid workflow write response.".into()),
        }
    }
}

enum Backend {
    Remote(Relay),
    #[cfg(not(target_family = "wasm"))]
    Local(Box<local::Local>),
}
/// Owned by one background service. The mutable receiver serializes its changes.
pub struct WorkflowStore(Backend);

fn check_id(id: &str) -> Result<(), String> {
    if uuid(id) {
        Ok(())
    } else {
        Err("Invalid workflow id.".into())
    }
}
fn relay_error(e: studio_relay::Error) -> String {
    e.to_string()
}
impl WorkflowStore {
    pub fn remote(relay: Relay) -> Result<Self, String> {
        if !relay.is_connected() || relay.initial_revision().workflows.is_none() {
            return Err("The workspace has no workflow store.".into());
        }
        Ok(Self(Backend::Remote(relay)))
    }
    #[cfg(not(target_family = "wasm"))]
    pub async fn desktop(
        client: studio_host::Client,
        environment_id: String,
    ) -> Result<Self, String> {
        check_id(&environment_id)?;
        Ok(Self(Backend::Local(Box::new(
            local::Local::open(client, environment_id).await?,
        ))))
    }
    pub fn mode(&self) -> &'static str {
        match self.0 {
            Backend::Remote(_) => "relay",
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(_) => "local",
        }
    }
    pub fn is_current(&self) -> bool {
        match &self.0 {
            Backend::Remote(relay) => relay.is_connected(),
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(_) => true,
        }
    }
    pub(crate) fn relay(&self) -> Option<&Relay> {
        match &self.0 {
            Backend::Remote(relay) => Some(relay),
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(_) => None,
        }
    }
    pub async fn list(&mut self, since: u64) -> Result<ListResult, String> {
        match &mut self.0 {
            Backend::Remote(relay) => relay.workflow_list(since).await.map_err(relay_error),
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(local) => Ok(local.list(since)),
        }
    }
    pub async fn read(
        &mut self,
        ids: &[String],
        after: &BTreeMap<String, u64>,
    ) -> Result<ReadResult, String> {
        for id in ids.iter().chain(after.keys()) {
            check_id(id)?;
        }
        let result: ReadResult = match &mut self.0 {
            Backend::Remote(relay) => relay.workflow_read(ids, after).await.map_err(relay_error)?,
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(local) => local.read(ids, after).await?,
        };
        let requested: std::collections::HashSet<_> = ids.iter().collect();
        if result
            .docs
            .iter()
            .any(|d| !d.doc.valid() || !requested.contains(&d.doc.id))
        {
            return Err("Invalid workflow document.".into());
        }
        Ok(result)
    }
    pub async fn one(&mut self, id: &str) -> Result<Option<WorkflowDoc>, String> {
        Ok(self
            .read(&[id.to_owned()], &BTreeMap::new())
            .await?
            .docs
            .pop()
            .map(|d| d.doc))
    }
    pub async fn put(
        &mut self,
        id: &str,
        kind: &str,
        expected: Option<u64>,
        body: &Value,
        events: &[WorkflowEvent],
    ) -> Result<PutResult, String> {
        check_id(id)?;
        if !matches!(kind, "definition" | "run")
            || !body.is_object()
            || events.iter().any(|e| e.kind.is_empty() || e.at.is_empty())
        {
            return Err("Invalid workflow data.".into());
        }
        match &mut self.0 {
            Backend::Remote(relay) => relay
                .workflow_put::<WriteResponse, _, _>(id, kind, expected, body, events)
                .await
                .map_err(relay_error)?
                .checked(id),
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(local) => local.put(id, kind, expected, body, events).await,
        }
    }
    pub async fn remove(&mut self, id: &str, expected: u64) -> Result<PutResult, String> {
        check_id(id)?;
        match &mut self.0 {
            Backend::Remote(relay) => relay
                .workflow_remove::<WriteResponse>(id, expected)
                .await
                .map_err(relay_error)?
                .checked(id),
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(local) => local.remove(id, expected).await,
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub async fn lease(
        &mut self,
        id: &str,
        ttl_ms: u64,
        release: bool,
    ) -> Result<LeaseResult, String> {
        check_id(id)?;
        match &mut self.0 {
            Backend::Remote(relay) => relay
                .workflow_lease(id, ttl_ms, release)
                .await
                .map_err(relay_error),
            Backend::Local(local) => local.lease(id, ttl_ms, release).await,
        }
    }
}
