//! Only same-origin, server-verified sessions can load the GPUI Viewer.
use crate::{
    BridgeEvent,
    actor::{Action, Gate},
};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use studio_relay::{Error, Relay, Replica, Result};
use wasm_bindgen_futures::{JsFuture, spawn_local};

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
