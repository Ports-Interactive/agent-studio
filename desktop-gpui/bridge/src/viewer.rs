//! Only same-origin, server-verified sessions can load the GPUI Viewer.
use crate::{
    BridgeEvent,
    actor::{Action, Gate},
};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use studio_relay::{Error, Relay, Replica, Result};
use wasm_bindgen_futures::{JsFuture, spawn_local};

/// Per-device workspace preferences are not part of the sync wire.
/// Defer acknowledgment until both the checkpoint and the private setting
/// have committed. The controller can roll back a failed setting before retry.
pub(crate) struct Preferences {
    saved: Value,
    pending: Option<Value>,
}

const SETTINGS: &str = "workspace-preferences.v1";

impl Preferences {
    pub async fn read(relay: &Relay) -> Result<Self> {
        let mut meta = studio_domain::Meta::default();
        if let Some(data) = relay.read_preference(SETTINGS).await? {
            meta.preferences = serde_json::from_str(&data).unwrap_or_default();
            if meta.validate().is_err() {
                // A damaged local setting must not lock a user out. Retain
                // all workspace, draft and other per-device records.
                relay
                    .update_preference(SETTINGS, move |current| Ok(current.filter(|s| s != &data)))
                    .await?;
                meta = studio_domain::Meta::default();
            }
        }
        Ok(Self {
            saved: meta.preferences,
            pending: None,
        })
    }
    pub fn initial(&self) -> Value {
        self.saved.clone()
    }
    pub fn rollback(&mut self) {
        self.pending = None;
    }
    pub fn stage(&mut self, value: &Value) -> Result<()> {
        if self.saved == *value {
            self.pending = None;
        } else if self.pending.as_ref() != Some(value) {
            let meta = studio_domain::Meta {
                preferences: value.clone(),
                ..Default::default()
            };
            meta.validate().map_err(|_| Error::InvalidRequest)?;
            self.pending = Some(meta.preferences);
        }
        Ok(())
    }
    pub async fn persist(&mut self, relay: &Relay) -> Result<()> {
        if let Some(value) = &self.pending {
            let before = self.saved.clone();
            let after = value.clone();
            relay
                .update_preference(SETTINGS, move |latest| {
                    let current = latest.as_deref().and_then(|s| serde_json::from_str(s).ok());
                    let mut local = studio_domain::Meta {
                        preferences: current.unwrap_or_else(|| before.clone()),
                        ..Default::default()
                    };
                    if local.validate().is_err() {
                        local.preferences = before.clone();
                    }
                    crate::preferences::apply(&before, &after, &mut local.preferences);
                    local.validate().map_err(|_| Error::InvalidRequest)?;
                    serde_json::to_string(&local.preferences)
                        .map(Some)
                        .map_err(|_| Error::Storage)
                })
                .await?;
            self.saved = self.pending.take().ok_or(Error::Storage)?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct Platform;
pub(crate) fn spawn(future: impl Future<Output = ()> + 'static) {
    spawn_local(future)
}
pub(crate) async fn sleep(ms: u32) {
    let timer = js_sys::Promise::new(&mut |done, fail| {
        if web_sys::window().is_none_or(|w| {
            w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms as i32)
                .is_err()
        }) {
            let _ = fail.call0(&wasm_bindgen::JsValue::NULL);
        }
    });
    let _ = JsFuture::from(timer).await;
}

impl Platform {
    pub async fn connect(&self, pair: Option<(String, String)>) -> Result<Option<Relay>> {
        let id = Relay::environment_id()?;
        match pair {
            Some((origin, key)) => Relay::pair(&origin, &id, &key, None).await.map(Some),
            None => Relay::restore(&id).await,
        }
    }
    pub async fn clear_pairing(&self) -> Result<()> {
        // There is no verified local session to clear. Another tab could already
        // have paired to a different workspace on this same origin.
        Ok(())
    }
    pub async fn replica(&self, relay: &Relay) -> Result<Replica> {
        Replica::load(relay).await
    }
    pub async fn missing_images(&self, _relay: &Relay, _hashes: &[String]) -> Result<()> {
        Err(Error::MissingImages)
    }
    pub fn listen(&self, gate: Gate, relay: Relay, _advertise: Arc<Mutex<Value>>) {
        spawn(async move {
            while gate.active() && relay.is_connected() {
                match relay.heartbeat(&Value::Null).await {
                    Ok(computers) => gate.emit(BridgeEvent::Presence(computers)),
                    Err(err) => gate.post(Action::Failed(err)),
                }
                sleep(2500).await;
            }
        });
    }
}
