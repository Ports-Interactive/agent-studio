//! Workflow endpoints. The engine supplies wire types, so large read responses decode once
//! without a second copy of each document and event.
use crate::{
    Relay, Result,
    transport::{Body, verify_id},
};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

#[derive(Serialize)]
struct Read<'a> {
    ids: &'a [String],
    events: &'a BTreeMap<String, u64>,
}
#[derive(Serialize)]
struct Put<'a, B, E> {
    kind: &'a str,
    expected: Option<u64>,
    body: &'a B,
    events: &'a [E],
}

impl Relay {
    pub async fn workflow_list<T: DeserializeOwned>(&self, since: u64) -> Result<T> {
        self.post("v1/workflows/list", &serde_json::json!({"since":since}))
            .await
    }
    pub async fn workflow_read<T: DeserializeOwned>(
        &self,
        ids: &[String],
        events: &BTreeMap<String, u64>,
    ) -> Result<T> {
        for id in ids.iter().chain(events.keys()) {
            verify_id(id)?;
        }
        self.post("v1/workflows/read", &Read { ids, events }).await
    }
    /// Failed compare-and-set operations expose the winning document as a regular result,
    /// including a tombstone when the winning operation removed the document.
    async fn workflow_write<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Body,
    ) -> Result<T> {
        let response = self.request(method, path, body).await?;
        if response.status == 409 {
            return response.json();
        }
        response.checked()?.json()
    }
    pub async fn workflow_put<T: DeserializeOwned, B: Serialize, E: Serialize>(
        &self,
        id: &str,
        kind: &str,
        expected: Option<u64>,
        body: &B,
        events: &[E],
    ) -> Result<T> {
        verify_id(id)?;
        self.workflow_write(
            "PUT",
            &format!("v1/workflows/{id}"),
            Body::json(&Put {
                kind,
                expected,
                body,
                events,
            })?,
        )
        .await
    }
    pub async fn workflow_remove<T: DeserializeOwned>(&self, id: &str, expected: u64) -> Result<T> {
        verify_id(id)?;
        self.workflow_write(
            "POST",
            &format!("v1/workflows/{id}/delete"),
            Body::json(&serde_json::json!({"expected":expected}))?,
        )
        .await
    }
    /// A desktop can only claim or release its own lease. The browser never drives runs.
    #[cfg(not(target_family = "wasm"))]
    pub async fn workflow_lease<T: DeserializeOwned>(
        &self,
        id: &str,
        ttl_ms: u64,
        release: bool,
    ) -> Result<T> {
        verify_id(id)?;
        self.post(
            &format!("v1/workflows/{id}/lease"),
            &serde_json::json!({"holder":self.environment(),"ttlMs":ttl_ms,"release":release}),
        )
        .await
    }
}
