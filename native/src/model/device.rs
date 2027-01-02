//! What this device keeps of its interface (the core's device_settings.rs), by the names 1.x keeps it
//! under, `agent-studio.*`: the sidebar's width, what is folded, readings kept between starts. It
//! never enters the workspace, an export or the sync. Changes go to the app one call after another,
//! and again after one that failed (`keptSettings` in src/lib/device-storage.ts): the last stands.
use crate::client::Client;
use futures::{FutureExt, channel::oneshot, future::BoxFuture};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

/// How long what the app could not keep waits before it is asked again, by its failures so far.
fn retry_after(failures: u32) -> Duration {
    Duration::from_secs(1 << failures.saturating_sub(1).min(6)).min(Duration::from_secs(60))
}

pub struct Device {
    client: Client,
    kept: BTreeMap<String, String>,
    /// The names of what changed since the app was last asked.
    changed: BTreeSet<String>,
    sending: Option<Task<()>>,
    /// Why the app could not keep the last change, until it has.
    pub trouble: Option<SharedString>,
    /// Told once the app has kept every change.
    waiting: Vec<oneshot::Sender<()>>,
}

impl Device {
    pub fn new(client: &Client, kept: BTreeMap<String, String>, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            client: client.clone(),
            kept,
            changed: BTreeSet::new(),
            sending: None,
            trouble: None,
            waiting: Vec::new(),
        })
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.kept.get(name).map(String::as_str)
    }

    /// What is kept as JSON under `name`, or none when it is no `T`.
    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        serde_json::from_str(self.get(name)?).ok()
    }

    /// Keeps `value` under `name`, or lets go of what was kept there.
    pub fn set(&mut self, name: &str, value: Option<String>, cx: &mut Context<Self>) {
        if self.kept.get(name) == value.as_ref() {
            return;
        }
        match &value {
            Some(value) => self.kept.insert(name.to_owned(), value.clone()),
            None => self.kept.remove(name),
        };
        self.changed.insert(name.to_owned());
        self.send(cx);
        cx.notify();
    }

    /// Asks the app to keep what changed, and answers which names that is.
    fn ask(&mut self) -> (BTreeSet<String>, BoxFuture<'static, Result<(), String>>) {
        let names = std::mem::take(&mut self.changed);
        let changes: BTreeMap<_, _> = names.iter().map(|name| (name, self.get(name))).collect();
        let changes = json!({ "changes": changes });
        let kept = self.client.call::<()>("change_device_settings", changes);
        (names, kept)
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.sending.is_some() {
            return;
        }
        let (mut names, mut keeping) = self.ask();
        self.sending = Some(cx.spawn(async move |device, cx| {
            let mut failures = 0;
            loop {
                match keeping.await {
                    Ok(()) => failures = 0,
                    Err(error) => {
                        eprintln!("{error}");
                        failures += 1;
                        let again = device.update(cx, |device, cx| {
                            device.changed.extend(names);
                            device.tell(Some(error.into()), cx);
                        });
                        if again.is_err() {
                            return;
                        }
                        cx.background_executor().timer(retry_after(failures)).await;
                    }
                }
                let next = device.update(cx, |device, cx| {
                    if failures == 0 {
                        device.tell(None, cx);
                    }
                    if !device.changed.is_empty() {
                        return Some(device.ask());
                    }
                    device.sending = None;
                    for told in device.waiting.drain(..) {
                        let _ = told.send(());
                    }
                    None
                });
                let Ok(Some(next)) = next else { return };
                (names, keeping) = next;
            }
        }));
    }

    /// Tells why the last change could not be kept, or that it was.
    fn tell(&mut self, trouble: Option<SharedString>, cx: &mut Context<Self>) {
        if self.trouble != trouble {
            self.trouble = trouble;
            cx.notify();
        }
    }

    /// Ends once the app has kept what changed until now.
    pub fn saved(&mut self) -> BoxFuture<'static, ()> {
        let (told, kept) = oneshot::channel();
        if self.sending.is_some() {
            self.waiting.push(told);
        }
        kept.map(drop).boxed()
    }

    pub fn write(&mut self, name: &str, value: &impl Serialize, cx: &mut Context<Self>) {
        let text = serde_json::to_string(value).ok();
        self.set(name, text, cx);
    }
}

#[cfg(test)]
mod tests {
    use crate::model::{HasModel, Model, staged::Staged};
    use futures::FutureExt;
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};
    use std::time::Duration;

    const CHANGE: &str = "change_device_settings";

    fn set(name: &str, value: &str, cx: &mut TestAppContext) {
        let device = cx.update(|cx| cx.model().device.clone());
        device.update(cx, |device, cx| device.set(name, Some(value.into()), cx));
        cx.run_until_parked();
    }

    fn asked(staged: &Staged) -> Vec<Value> {
        let asked = staged.asked(CHANGE).into_iter();
        asked.map(|asked| asked["changes"].clone()).collect()
    }

    fn staged(cx: &mut TestAppContext) -> Staged {
        let staged = cx.update(|cx| Model::stage(json!({}), 0, cx));
        cx.run_until_parked();
        staged.holds(CHANGE);
        staged
    }

    #[gpui_kit::test]
    fn changes_go_one_call_after_another(cx: &mut TestAppContext) {
        let staged = staged(cx);
        set("width", "1", cx);
        // Two calls side by side could be answered the other way round.
        set("width", "2", cx);
        set("width", "3", cx);
        set("sound", "on", cx);
        assert_eq!(asked(&staged), [json!({ "width": "1" })]);
        staged.release(CHANGE, Ok(Value::Null));
        cx.run_until_parked();
        let last = json!({ "width": "3", "sound": "on" });
        assert_eq!(asked(&staged)[1..], [last]);
        staged.release(CHANGE, Ok(Value::Null));
        cx.run_until_parked();
        assert_eq!(asked(&staged).len(), 2);
    }

    #[gpui_kit::test]
    fn an_app_that_ends_waits_for_the_last_change(cx: &mut TestAppContext) {
        let staged = staged(cx);
        let saved = |cx: &mut TestAppContext| {
            let device = cx.update(|cx| cx.model().device.clone());
            device.update(cx, |device, _| device.saved())
        };
        assert_eq!(saved(cx).now_or_never(), Some(()), "nothing changed");
        set("width", "1", cx);
        set("width", "2", cx);
        let mut waits = saved(cx);
        for _ in 0..2 {
            assert_eq!((&mut waits).now_or_never(), None);
            staged.release(CHANGE, Ok(Value::Null));
            cx.run_until_parked();
        }
        assert_eq!(waits.now_or_never(), Some(()));
    }

    #[gpui_kit::test]
    fn a_change_the_app_did_not_keep_is_asked_again(cx: &mut TestAppContext) {
        let staged = staged(cx);
        set("width", "1", cx);
        staged.release(CHANGE, Err("The disk is full.".into()));
        cx.run_until_parked();
        set("sound", "on", cx);
        assert_eq!(asked(&staged).len(), 1, "a moment later");
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        let both = json!({ "width": "1", "sound": "on" });
        assert_eq!(asked(&staged)[1..], [both]);
        // Each time it fails it waits longer.
        staged.release(CHANGE, Err("The disk is full.".into()));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(asked(&staged).len(), 2);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(asked(&staged).len(), 3);
        staged.release(CHANGE, Ok(Value::Null));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(60));
        cx.run_until_parked();
        assert_eq!(asked(&staged).len(), 3);
    }
}
