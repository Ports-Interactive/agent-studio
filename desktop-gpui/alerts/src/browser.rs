//! Paired PWA alerts. No browser API ever sees a relay token. Push operations
//! check the current workspace again after every permission or browser await.
use crate::{Lease, Read, Target};
use js_sys::{Function, Promise};
use serde::Deserialize;
use std::{cell::Cell, rc::Rc};
use studio_relay::Relay;
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::{JsFuture, spawn_local};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn supported() -> Result<bool, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn foreground() -> Result<bool, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn listen(callback: &Function) -> Result<Function, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn clear_hash() -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn badge(count: f64) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn showing(here: &str) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn close(registration: &JsValue, here: &str, stale: &str) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn permission() -> Result<String, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn request_permission() -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn registration() -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn ready(registration: &JsValue) -> Result<bool, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn subscription(registration: &JsValue) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn matches(subscription: &JsValue, key: &str) -> Result<bool, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn subscribe(registration: &JsValue, key: &str) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn unsubscribe(subscription: &JsValue) -> Result<Promise, JsValue>;
    #[wasm_bindgen(catch, js_namespace = studioAlerts)]
    fn serialize(subscription: &JsValue) -> Result<String, JsValue>;
}

pub const REFRESH_MS: u64 = 60_000;
const UNSUPPORTED: &str = "Notifications are not supported here.";
const REOPEN: &str = "Close and reopen the installed app to finish its update, then try again.";
const FAILED: &str = "Could not change notifications. Reconnect and try again.";
const PERMISSION: &str = "Notifications are blocked. Allow them in your browser or phone settings.";
const SESSION: &str = "Your workspace changed. Sign in again.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Refresh,
    Enable,
    Disable,
    Test,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Foreground(bool),
    Open(Target),
}

/// UI-safe fields. Never expose the push endpoint or keys to a settings view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub unavailable: bool,
    pub delivery_failed: bool,
    pub last_sent: Option<u64>,
    pub permission: String,
    pub expired: bool,
    /// The relay has confirmed a change, even if browser cleanup failed.
    pub warning: Option<&'static str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    public_key: String,
    enabled: bool,
    unavailable: bool,
    delivery_failed: bool,
    last_sent: Option<u64>,
}

pub struct Listener {
    stop: Function,
    _listener: Closure<dyn FnMut(String, JsValue)>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.stop.call0(&JsValue::UNDEFINED);
    }
}

#[derive(Default, Clone)]
pub struct Browser {
    active: bool,
    busy: Rc<Cell<bool>>,
}
impl Browser {
    /// Use false for fixture/demo mode. The independent browser build policy
    /// also excludes preview builds, insecure pages and local test origins.
    pub fn new(allow_system_integration: bool) -> Self {
        Self {
            active: allow_system_integration,
            ..Self::default()
        }
    }
    pub fn supported(&self) -> bool {
        self.active && supported().unwrap_or_default()
    }
    pub fn foreground(&self) -> bool {
        foreground().unwrap_or_default()
    }
    pub fn busy(&self) -> bool {
        self.busy.get()
    }
    pub fn permission(&self) -> String {
        if self.supported()
            && let Ok(value) = permission()
        {
            return value;
        }
        "default".into()
    }

    /// Listen once per window. Queue targets until the authenticated store
    /// is ready. Drop the returned token to remove every listener.
    pub fn listen(&self, mut observe: impl FnMut(Event) + 'static) -> Result<Listener, String> {
        let listener =
            Closure::wrap(
                Box::new(move |kind: String, value: JsValue| match kind.as_str() {
                    "open" => {
                        if let Some(target) =
                            value.as_string().and_then(|text| Target::from_hash(&text))
                        {
                            observe(Event::Open(target));
                        }
                    }
                    "foreground" => {
                        if let Some(shown) = value.as_bool() {
                            observe(Event::Foreground(shown));
                        }
                    }
                    _ => {}
                }) as Box<dyn FnMut(String, JsValue)>,
            );
        let stop = listen(listener.as_ref().unchecked_ref()).map_err(|_| UNSUPPORTED)?;
        Ok(Listener {
            stop,
            _listener: listener,
        })
    }
    /// Call after Router::follow succeeds.
    pub fn clear_hash(&self) {
        let _ = clear_hash();
    }
    /// Serialized on the browser side. Reapply on a checkpoint even for
    /// the same number because a background push can change this count.
    pub fn badge(&self, count: usize) {
        if self.active {
            let _ = badge(count as f64);
        }
    }

    /// Publish independently of OS integration so a paired non-installable
    /// viewer still suppresses alerts on other devices while reading a chat.
    pub fn publish(&self, lease: Lease, relay: &Relay) -> impl Future<Output = ()> + 'static {
        let active = self.active;
        // Set the current foreground owner before either async read starts.
        // A delayed service-worker lookup must not withdraw a later alert.
        if active {
            let _ = showing(lease.body["conversationId"].as_str().unwrap_or_default());
        }
        let relay = relay.clone();
        async move {
            if active && let Some(here) = lease.close_here.clone() {
                let session = relay.clone();
                spawn_local(async move {
                    withdraw(&session, &here, &[]).await;
                });
            }
            if let Ok(entries) = lease.publish(&relay).await
                && active
                && !entries.is_empty()
            {
                withdraw(&relay, "", &entries).await;
            }
        }
    }

    /// Call directly inside the Enable button gesture, then spawn the returned
    /// future on the foreground executor. The first permission call is synchronous
    /// so Safari receives it before any await or executor handoff.
    pub fn push(
        &self,
        relay: &Relay,
        action: Action,
    ) -> impl Future<Output = Result<Settings, String>> + 'static {
        let started = self.begin(relay, action);
        async move {
            let (job, permission) = started?;
            job.run(action, permission).await
        }
    }
    fn begin(&self, relay: &Relay, action: Action) -> Result<(Job, Option<JsFuture>), String> {
        if !self.supported() {
            return Err(UNSUPPORTED.into());
        }
        if !relay.is_connected() {
            return Err(SESSION.into());
        }
        if action == Action::Enable && self.permission() == "denied" {
            return Err(PERMISSION.into());
        }
        if self.busy.replace(true) {
            return Err("Notifications are being updated.".into());
        }
        let job = Job {
            relay: relay.clone(),
            busy: self.busy.clone(),
        };
        let prompt = if action == Action::Enable {
            // Observe immediate permission failures during the gesture.
            // WebKit reports a rejection before GPUI polls the next frame.
            Some(JsFuture::from(request_permission().map_err(|_| FAILED)?))
        } else {
            None
        };
        Ok((job, prompt))
    }
}

async fn withdraw(relay: &Relay, here: &str, stale: &[Read]) {
    if !relay.is_connected() {
        return;
    }
    let Ok(promise) = registration() else {
        return;
    };
    let Ok(reg) = JsFuture::from(promise).await else {
        return;
    };
    if reg.is_object()
        && relay.is_connected()
        && let Ok(json) = serde_json::to_string(stale)
    {
        let _ = close(&reg, here, &json);
    }
}

struct Job {
    relay: Relay,
    busy: Rc<Cell<bool>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.busy.set(false);
    }
}
impl Job {
    fn current(&self) -> Result<(), String> {
        if self.relay.is_connected() {
            Ok(())
        } else {
            Err(SESSION.into())
        }
    }
    async fn wait(&self, pending: Result<Promise, JsValue>) -> Result<JsValue, String> {
        self.completed(JsFuture::from(pending.map_err(|_| FAILED)?))
            .await
    }
    async fn completed(&self, pending: JsFuture) -> Result<JsValue, String> {
        let value = pending.await;
        self.current()?;
        value.map_err(|_| FAILED.into())
    }
    async fn status(&self) -> Result<Remote, String> {
        let response = self.relay.push_status().await.map_err(|e| e.to_string())?;
        serde_json::from_value(response).map_err(|_| "Cannot read notification settings.".into())
    }
    async fn settings(&self, state: Remote) -> Result<Settings, String> {
        let permission = permission().map_err(|_| UNSUPPORTED)?;
        let granted = permission == "granted";
        let expired = if state.enabled && granted {
            let reg = self.wait(registration()).await?;
            if reg.is_object() {
                let sub = self.wait(subscription(&reg)).await?;
                !sub.is_object() || !matches(&sub, &state.public_key).map_err(|_| FAILED)?
            } else {
                true
            }
        } else {
            false
        };
        Ok(Settings {
            enabled: state.enabled && granted && !expired,
            unavailable: state.unavailable,
            delivery_failed: state.delivery_failed,
            last_sent: state.last_sent,
            permission,
            expired,
            warning: None,
        })
    }
    async fn unsubscribe(&self) -> Result<(), String> {
        let reg = self.wait(registration()).await?;
        if reg.is_object() {
            let sub = self.wait(subscription(&reg)).await?;
            if sub.is_object() && self.wait(unsubscribe(&sub)).await?.as_bool() != Some(true) {
                return Err(FAILED.into());
            }
        }
        Ok(())
    }
    async fn run(&self, action: Action, prompt: Option<JsFuture>) -> Result<Settings, String> {
        self.current()?;
        match action {
            Action::Refresh => {}
            Action::Enable => {
                let granted = self.completed(prompt.ok_or(FAILED)?).await?;
                match granted.as_string().as_deref() {
                    Some("granted") => {}
                    Some("denied") => return Err(PERMISSION.into()),
                    _ => return Err(
                        "Notifications were not enabled. Tap Enable notifications to try again."
                            .into(),
                    ),
                }
                let state = self.status().await?;
                let reg = self.wait(registration()).await?;
                if !reg.is_object() || !ready(&reg).unwrap_or_default() {
                    return Err(REOPEN.into());
                }
                let mut sub = self.wait(subscription(&reg)).await?;
                if sub.is_object() && !matches(&sub, &state.public_key).map_err(|_| FAILED)? {
                    self.wait(unsubscribe(&sub)).await?;
                    sub = JsValue::NULL;
                }
                if !sub.is_object() {
                    sub = self.wait(subscribe(&reg, &state.public_key)).await?;
                }
                let value = serde_json::from_str(&serialize(&sub).map_err(|_| FAILED)?)
                    .map_err(|_| FAILED)?;
                let received = self
                    .relay
                    .push_register_status(&value)
                    .await
                    .map_err(|e| e.to_string())?;
                if let Some(status) = received {
                    let status = serde_json::from_value(status)
                        .map_err(|_| "Cannot read notification settings.")?;
                    return self.settings(status).await;
                }
            }
            Action::Disable => {
                // Once the relay revokes delivery, a browser failure or a lost
                // follow-up GET must not put the setting back to "Enabled".
                self.relay.push_remove().await.map_err(|e| e.to_string())?;
                let failed = self.unsubscribe().await.is_err();
                self.current()?;
                return Ok(Settings {
                    enabled: false,
                    unavailable: false,
                    delivery_failed: false,
                    last_sent: None,
                    permission: permission().unwrap_or_else(|_| "default".into()),
                    expired: false,
                    warning: failed.then_some("Could not remove the browser subscription."),
                });
            }
            Action::Test => {
                self.relay.push_test().await.map_err(|e| e.to_string())?;
            }
        }
        self.settings(self.status().await?).await
    }
}
