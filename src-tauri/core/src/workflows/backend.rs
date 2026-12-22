//! The workflow store a computer uses (docs/WORKFLOWS.md): the relay's once its revision answer names
//! one, this computer's own otherwise (store.rs). Both answer alike, as `src/lib/workflow-store.ts`
//! answers on the relay and the window's `Backend` read it.
use super::store::{Store, Write};
use crate::App;
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone)]
pub enum Backend {
    Local(Arc<Store>),
    /// The relay of this pairing.
    Relay {
        app: App,
        link: u64,
    },
}

impl Backend {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Local(_) => "local",
            Self::Relay { .. } => "relay",
        }
    }
    /// Whether two backends are the same store.
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Local(a), Self::Local(b)) => Arc::ptr_eq(a, b),
            (Self::Relay { link: a, .. }, Self::Relay { link: b, .. }) => a == b,
            _ => false,
        }
    }

    /// A request of the relay's store, waited for on this thread. `conflict` takes a 409 for an
    /// answer, as a write that lost is.
    fn relay(
        &self,
        method: &str,
        path: &str,
        body: Value,
        conflict: bool,
    ) -> Result<Value, String> {
        let Self::Relay { app, link } = self else {
            return Err("No relay keeps these workflows.".into());
        };
        let path = format!("v1/workflows/{path}");
        let asked = crate::devices::ask(app, *link, method, &path, Some(&body));
        let (status, answer) = crate::runtime::handle().block_on(asked)?;
        if status == 200 || conflict && status == 409 {
            return Ok(answer);
        }
        let error = answer["error"].as_str().map(str::to_owned);
        Err(error.unwrap_or_else(|| format!("The workflow store answered {status}.")))
    }

    pub fn list(&self, since: u64) -> Result<Value, String> {
        match self {
            Self::Local(store) => store.list(since),
            Self::Relay { .. } => self.relay("POST", "list", json!({"since": since}), false),
        }
    }
    pub fn read(&self, ids: &[String], events: &BTreeMap<String, u64>) -> Result<Value, String> {
        match self {
            Self::Local(store) => store.read(ids, events),
            Self::Relay { .. } => {
                let body = json!({"ids": ids, "events": events});
                self.relay("POST", "read", body, false)
            }
        }
    }
    pub fn put(&self, write: Write) -> Result<Value, String> {
        match self {
            Self::Local(store) => store.put(write),
            Self::Relay { .. } => {
                let body = json!({
                    "kind": write.kind,
                    "expected": write.expected,
                    "body": write.body,
                    "events": write.events,
                });
                self.relay("PUT", &write.id, body, true)
            }
        }
    }
    pub fn remove(&self, id: &str, expected: u64) -> Result<Value, String> {
        match self {
            Self::Local(store) => store.remove(id, expected),
            Self::Relay { .. } => {
                let body = json!({"expected": expected});
                self.relay("POST", &format!("{id}/delete"), body, true)
            }
        }
    }
    pub fn lease(&self, id: &str, holder: &str, ttl: i64, release: bool) -> Result<Value, String> {
        match self {
            Self::Local(store) => store.lease(id, holder, ttl, release),
            Self::Relay { .. } => {
                let mut body = json!({"holder": holder, "ttlMs": ttl});
                if release {
                    body["release"] = true.into();
                }
                self.relay("POST", &format!("{id}/lease"), body, false)
            }
        }
    }
}
