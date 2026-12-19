//! Synthetic browser protocol driver. No test-only switches in the application.
#![cfg(target_family = "wasm")]

use js_sys::{Function, Promise};
use serde_json::json;
use studio_alerts::{
    View,
    browser::{Action, Browser, Event, Listener},
};
use studio_relay::Relay;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

#[path = "../legacy/mod.rs"]
mod legacy;

#[wasm_bindgen]
pub fn compare_transitions(source: &str) -> Result<u32, JsValue> {
    Ok(legacy::compare(source.as_bytes())?)
}

#[wasm_bindgen]
pub struct Driver {
    browser: Browser,
    listener: Option<Listener>,
    relay: Option<Relay>,
    view: View,
}

#[wasm_bindgen]
impl Driver {
    #[wasm_bindgen(constructor)]
    pub fn new(approved: bool) -> Self {
        Self {
            browser: Browser::new(approved),
            listener: None,
            relay: None,
            view: View::default(),
        }
    }
    pub async fn restore(&mut self, device: &str) -> Result<(), JsValue> {
        self.relay = Relay::restore(device).await.map_err(|e| e.to_string())?;
        if self.relay.is_none() {
            return Err("No fixture workspace.".into());
        }
        Ok(())
    }
    pub async fn pair(&mut self, device: &str, code: &str) -> Result<(), JsValue> {
        let relay = Relay::pair("", device, code, None)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(previous) = self.relay.replace(relay) {
            previous.retire();
        }
        self.view = View::default();
        Ok(())
    }
    pub fn connected(&self) -> bool {
        self.relay.as_ref().is_some_and(Relay::is_connected)
    }
    pub async fn disconnect(&self) -> Result<(), JsValue> {
        self.relay
            .as_ref()
            .unwrap()
            .disconnect()
            .await
            .map_err(|e| e.to_string().into())
    }
    pub fn supported(&self) -> bool {
        self.browser.supported()
    }
    pub fn busy(&self) -> bool {
        self.browser.busy()
    }
    pub fn clear(&self) {
        self.browser.clear_hash();
    }
    pub fn listen(&mut self, report: Function) -> Result<(), JsValue> {
        self.listener = Some(self.browser.listen(move |event| {
            let entry = match event {
                Event::Foreground(value) => json!({"foreground":value}),
                Event::Open(target) => json!({"open":target.hash()}),
            };
            let _ = report.call1(&JsValue::UNDEFINED, &entry.to_string().into());
        })?);
        Ok(())
    }
    pub fn stop(&mut self) {
        self.listener = None;
    }
    pub fn retire(&self) {
        self.relay.as_ref().unwrap().retire();
    }
    pub fn badge(&self, count: usize) {
        self.browser.badge(count);
    }
    pub fn push(&self, action: &str) -> Promise {
        let a = match action {
            "enable" => Action::Enable,
            "disable" => Action::Disable,
            "test" => Action::Test,
            _ => Action::Refresh,
        };
        let task = self.browser.push(self.relay.as_ref().unwrap(), a);
        future_to_promise(async move {
            let data = task.await?;
            let mut response = json!({
                "enabled":data.enabled,"unavailable":data.unavailable,"deliveryFailed":data.delivery_failed,
                "lastSent":data.last_sent,"permission":data.permission,"expired":data.expired,
            });
            if let Some(warning) = data.warning {
                response["warning"] = warning.into();
            }
            Ok(response.to_string().into())
        })
    }
    pub fn publish(&mut self, id: &str, shown: bool) -> Promise {
        let lease = self
            .view
            .observe(Some(id), shown, 1_755_555_555_000, true)
            .unwrap();
        let task = self.browser.publish(lease, self.relay.as_ref().unwrap());
        future_to_promise(async move {
            task.await;
            Ok(JsValue::UNDEFINED)
        })
    }
}
