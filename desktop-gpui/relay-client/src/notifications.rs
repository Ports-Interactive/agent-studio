//! Notification view leases and the paired browser's opt-in subscription.
//! These requests share the workspace connection's identity and retirement checks.
#[cfg(target_family = "wasm")]
use crate::transport::Body;
use crate::{Relay, Result};
use serde_json::Value;

impl Relay {
    /// Send a revisioned per-window view. A null conversation releases the lease.
    /// The response includes alerts read elsewhere that the Viewer should close.
    pub async fn notification_view(&self, body: &Value) -> Result<Value> {
        self.post("v1/notification-view", body).await
    }
}

#[cfg(target_family = "wasm")]
impl Relay {
    pub async fn push_status(&self) -> Result<Value> {
        self.get("v1/push").await
    }

    /// Supply the unwrapped result of PushSubscription.toJSON().
    pub async fn push_register(&self, subscription: &Value) -> Result<()> {
        self.push_register_status(subscription).await.map(|_| ())
    }

    /// The 1.x PUT returns the subscription state it committed. An older
    /// endpoint may acknowledge the request without returning that state.
    pub async fn push_register_status(&self, subscription: &Value) -> Result<Option<Value>> {
        let response = self
            .request("PUT", "v1/push", Body::json(subscription)?)
            .await?
            .checked()?;
        if response.bytes.is_empty() {
            return Ok(None);
        }
        let status = response.json::<Value>()?;
        Ok(status.get("enabled").is_some().then_some(status))
    }

    pub async fn push_remove(&self) -> Result<()> {
        self.request("DELETE", "v1/push", Body::Empty)
            .await?
            .checked()?;
        Ok(())
    }

    /// Only send after an explicit user action in the paired Viewer.
    pub async fn push_test(&self) -> Result<()> {
        self.request("POST", "v1/push/test", Body::Empty)
            .await?
            .checked()?;
        Ok(())
    }
}
