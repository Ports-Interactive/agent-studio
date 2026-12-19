//! The document store protocol. Capturing a store in an in-flight operation binds that
//! operation to one workspace even if the user signs out or pairs again.
use crate::{Lease, WorkflowDoc, WorkflowEvent, WorkflowSummary, validation::uuid};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use studio_relay::Relay;

#[cfg(not(target_family = "wasm"))]
mod local;
mod wire;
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
#[serde(untagged, try_from = "wire::Write")]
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

impl WorkflowDoc {
    /// Read a record from the public workflowStore.docs array or its
    /// corresponding local file. Decode the opaque body independently of
    /// the call stack, even when a later envelope field is malformed.
    pub fn from_json(text: &str) -> Result<Self, String> {
        const INVALID: &str = "Invalid workflow document.";
        let doc = serde_json::from_str::<wire::Record>(text)
            .map_err(|_| INVALID)?
            .document();
        doc.valid().then_some(doc).ok_or_else(|| INVALID.into())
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
    /// The service can continue to poll, write and renew leases as an archive
    /// reads the captured local index or the existing verified relay session.
    /// Never expose a second writable store to a caller.
    pub(crate) fn export_task(
        &self,
    ) -> impl std::future::Future<Output = Result<crate::WorkflowValue, String>> + use<> {
        let mut reader = Self(match &self.0 {
            Backend::Remote(relay) => Backend::Remote(relay.clone()),
            #[cfg(not(target_family = "wasm"))]
            Backend::Local(local) => Backend::Local(local.clone()),
        });
        async move { reader.export_all().await }
    }

    /// Same format as the public 1.x workflow export. Live leases, local
    /// checkpoints and document sequence cursors stay with the service.
    pub async fn export_all(&mut self) -> Result<crate::WorkflowValue, String> {
        let ids: Vec<_> = self.list(0).await?.docs.into_iter().map(|d| d.id).collect();
        if ids.is_empty() {
            return Ok(serde_json::json!({"docs":[],"events":{}}).into());
        }
        let after = ids.iter().map(|id| (id.clone(), 0)).collect();
        let read = self.read(&ids, &after).await?;
        let mut missing = after;
        if read.events.keys().any(|key| !missing.contains_key(key)) {
            return Err("Unexpected workflow events.".into());
        }
        let mut docs = Vec::with_capacity(read.docs.len());
        for item in read.docs {
            if missing.remove(&item.doc.id).is_none() {
                return Err("Duplicate workflow document.".into());
            }
            let events = read.events.get(&item.doc.id).map_or(&[][..], Vec::as_slice);
            if events.len() as u64 != item.seq
                || events
                    .iter()
                    .enumerate()
                    .any(|(index, e)| e.seq != index as u64 + 1)
            {
                return Err("Workflow history is incomplete.".into());
            }
            docs.push(item.doc);
        }
        if !missing.is_empty() {
            return Err("The workflow list changed. Try again.".into());
        }
        // All identities and cursors have been checked. Move each opaque
        // body into the export once. Avoid recursive Value serialization
        // and a second copy of the complete history.
        let mut result = serde_json::json!({"events":read.events});
        result["docs"] = Value::Array(
            docs.into_iter()
                .map(|mut doc| {
                    let body = doc.body.take();
                    let mut item = serde_json::json!(doc);
                    item["body"] = body;
                    item
                })
                .collect(),
        );
        Ok(result.into())
    }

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
            Backend::Remote(relay) => relay
                .workflow_read::<wire::Read>(ids, after)
                .await
                .map_err(relay_error)?
                .decode()?,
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
    pub(crate) async fn put_run(
        &mut self,
        id: &str,
        expected: Option<u64>,
        run: &crate::WorkflowRun,
        events: &[WorkflowEvent],
    ) -> Result<PutResult, String> {
        let body = crate::tree::typed::encode(run)?;
        self.put(id, "run", expected, &body, events).await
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
                .workflow_put::<WriteResponse, _, _>(
                    id,
                    kind,
                    expected,
                    &crate::tree::Body(body),
                    events,
                )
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

/// The 1.x relay parses and serializes JSON with JavaScript. An integral GPUI
/// coordinate such as 160.0 therefore comes back as 160. No coercion for text,
/// null, missing keys, non-integral fractions or unsafe integers is allowed.
pub(crate) fn wire_equal(left: &Value, right: &Value) -> bool {
    equal(left, right, true)
}
pub(crate) fn exact_equal(left: &Value, right: &Value) -> bool {
    equal(left, right, false)
}
fn equal(left: &Value, right: &Value, wire: bool) -> bool {
    let mut work = vec![(left, right)];
    while let Some((a, b)) = work.pop() {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) if wire && x.is_f64() != y.is_f64() => {
                if !matches!((x.as_f64(),y.as_f64()), (Some(x),Some(y)) if x == y && x.abs()<9_007_199_254_740_992.0)
                {
                    return false;
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() {
                    return false;
                }
                work.extend(x.iter().zip(y));
            }
            (Value::Object(x), Value::Object(y)) => {
                if x.len() != y.len() {
                    return false;
                }
                for (k, v) in x {
                    let Some(other) = y.get(k) else { return false };
                    work.push((v, other));
                }
            }
            _ if a != b => return false,
            _ => {}
        }
    }
    true
}

#[cfg(test)]
mod wire_tests {
    use super::wire_equal;
    use serde_json::json;

    #[test]
    fn javascript_integral_positions_match_without_collapsing_different_edits() {
        let actual = json!({"position":[160.0,12.25,-0.0]});
        assert!(wire_equal(&actual, &json!({"position":[160,12.25,0]})));
        for bad in [
            json!({"position":[160,12.251,0]}),
            json!({"position":["160",12.25,0]}),
            json!({"position":[160,12.25]}),
            json!({"position":[160,12.25,0],"fork":null}),
        ] {
            assert!(!wire_equal(&actual, &bad));
            assert!(!wire_equal(&bad, &actual));
        }
        assert!(!wire_equal(
            &json!(9_007_199_254_740_993_u64),
            &json!(9_007_199_254_740_992.0)
        ));
    }
}
