//! Whether this computer tells of chats, with the chime, and of which, and whether the user's phones are
//! told. The app keeps whether it does and shows a test as it shows any alert (the core's
//! notifications.rs); of what it tells is this device's; and the relay tells the phones.
use super::parts::{alert, first, looks_again, section, then};
use crate::{
    connections::devices::{self, Devices},
    kit::{El, el, soft, switch, tell},
    model::{HasModel, new_id},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Task, Window,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::Duration;

/// How often the page asks again, since an alert that could not show says so there.
const AGAIN: Duration = Duration::from_secs(5);
/// And the relay for the phones.
const PHONES: Duration = Duration::from_secs(60);
/// Where this device keeps what it does not tell of.
const KEPT: &str = "agent-studio.alerts";

/// What an alert can be of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tells {
    Asks,
    Ends,
    Workflows,
}

impl Tells {
    const ALL: [Self; 3] = [Self::Asks, Self::Ends, Self::Workflows];

    fn id(self) -> &'static str {
        match self {
            Self::Asks => "asks",
            Self::Ends => "ends",
            Self::Workflows => "workflows",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Asks => "A chat needs me",
            Self::Ends => "A reply has finished",
            Self::Workflows => "A workflow needs me",
        }
    }
}

fn kept(cx: &App) -> Map<String, Value> {
    let text = cx.model().device.read(cx).get(KEPT);
    let kept = text.and_then(|text| serde_json::from_str(text).ok());
    kept.unwrap_or_default()
}

/// Whether this device tells of `what`: it does until that was turned off.
pub fn tells_of(what: Tells, cx: &App) -> bool {
    kept(cx).get(what.id()) != Some(&Value::Bool(false))
}

fn tell_of(what: Tells, on: bool, cx: &mut App) {
    let mut kept = kept(cx);
    match on {
        true => kept.remove(what.id()),
        false => kept.insert(what.id().into(), false.into()),
    };
    let kept = (!kept.is_empty()).then(|| Value::Object(kept).to_string());
    let device = cx.model().device.clone();
    device.update(cx, |device, cx| device.set(KEPT, kept, cx));
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    enabled: bool,
    sound: bool,
    #[serde(default)]
    last_error: Option<SharedString>,
}

pub(super) struct Notifications {
    settings: Option<Settings>,
    busy: bool,
    error: Option<SharedString>,
    /// Moves on with each change, so that a reading begun before it is not taken.
    revision: u64,
    /// The phones and browsers signed in to the relay, where that tells of them.
    phones: Option<Devices>,
    _rounds: [Task<()>; 2],
}

impl Notifications {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let rounds = [
                looks_again(AGAIN, Self::refresh, window, cx),
                looks_again(PHONES, Self::look, window, cx),
            ];
            let read = Self::read(cx);
            first(cx, read, |card, read, _| card.take(0, read));
            let mut own = Self {
                settings: None,
                busy: false,
                error: None,
                revision: 0,
                phones: None,
                _rounds: rounds,
            };
            own.looks_first(cx);
            own
        })
    }

    /// Asks the relay for the phones, and whether they are told.
    fn look(&mut self, cx: &mut Context<Self>) {
        if !cx.model().link.read(cx).is_paired() {
            self.phones = None;
            return;
        }
        let read = devices::read(&cx.model().client);
        then(cx, read, Self::knows);
    }

    /// The same as the page opens, which shows once it is known.
    fn looks_first(&mut self, cx: &mut Context<Self>) {
        if cx.model().link.read(cx).is_paired() {
            let read = devices::read(&cx.model().client);
            first(cx, read, Self::knows);
        }
    }

    fn knows(&mut self, read: Result<Option<Devices>, String>, _: &mut Context<Self>) {
        if let Ok(phones) = read {
            self.phones = phones;
        }
    }

    /// Has the relay tell the phones that take alerts of chats, or none of them.
    fn tell_phones(&mut self, on: bool, cx: &mut Context<Self>) {
        let told = devices::tell(&cx.model().client, on);
        // It shows as it was pressed, and is taken back where the relay does not take it.
        if let Some(phones) = &mut self.phones {
            phones.alerts = on;
        }
        cx.notify();
        then(cx, told, move |card, told, _| match told {
            Ok(phones) => card.phones = phones,
            Err(error) => {
                if let Some(phones) = &mut card.phones {
                    phones.alerts = !on;
                }
                card.error = Some(error.into());
            }
        });
    }

    /// The switch for the phones, once the relay told of them.
    fn phones(&self, cx: &mut Context<Self>) -> Option<El> {
        let phones = self.phones.as_ref()?;
        let takes = phones.devices.iter().any(|device| device.alerts);
        let note = (!takes).then(|| "None takes alerts yet".into());
        let own = cx.weak_entity();
        let set = move |on: bool, _: &mut Window, cx: &mut App| {
            let _ = own.update(cx, |card, cx| card.tell_phones(on, cx));
        };
        Some(switch("Tell my phone", note, takes && phones.alerts, takes, set).key("phone"))
    }

    fn read(cx: &App) -> impl Future<Output = Result<Settings, String>> + use<> {
        let client = &cx.model().client;
        client.call("desktop_notification_settings", json!({}))
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (read, revision) = (Self::read(cx), self.revision);
        then(cx, read, move |card, read, _| card.take(revision, read));
    }

    /// Takes a reading begun at `revision`.
    fn take(&mut self, revision: u64, read: Result<Settings, String>) {
        if self.busy || self.revision != revision {
            return;
        }
        match read {
            Ok(settings) => {
                self.settings = Some(settings);
                self.error = None;
            }
            Err(error) => self.error = Some(error.into()),
        }
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.busy = true;
        self.error = None;
        cx.notify();
    }

    fn change(&mut self, enabled: bool, sound: bool, cx: &mut Context<Self>) {
        self.begin(cx);
        let arguments = json!({ "enabled": enabled, "sound": sound });
        let client = &cx.model().client;
        let changed = client.call::<Settings>("set_desktop_notifications", arguments);
        then(cx, changed, |card, changed, _| {
            card.busy = false;
            match changed {
                Ok(settings) => card.settings = Some(settings),
                Err(error) => card.error = Some(error.into()),
            }
        });
    }

    fn test(&mut self, cx: &mut Context<Self>) {
        self.begin(cx);
        let client = cx.model().client.clone();
        let notice = json!({ "kind": "test", "tag": format!("test:{}", new_id()) });
        let shown = client.call::<()>("desktop_notification", json!({ "notice": notice }));
        let work = async move {
            shown.await?;
            let read = client.call::<Settings>("desktop_notification_settings", json!({}));
            read.await
        };
        then(cx, work, |card, came, cx| {
            card.busy = false;
            match came {
                Ok(settings) => {
                    card.settings = Some(settings);
                    tell("A test is on its way.", cx);
                }
                Err(error) => card.error = Some(error.into()),
            }
        });
    }

    fn of_what(cx: &mut Context<Self>) -> Vec<El> {
        let switches = Tells::ALL.map(|what| {
            let own = cx.weak_entity();
            let on = tells_of(what, cx);
            switch(what.name(), None, on, true, move |on, _, cx| {
                tell_of(what, on, cx);
                let _ = own.update(cx, |_, cx| cx.notify());
            })
            .key(SharedString::from(format!("tells/{}", what.id())))
        });
        [el("h4").child("When")]
            .into_iter()
            .chain(switches)
            .collect()
    }
}

impl Render for Notifications {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let section = section("notifications");
        let error = self.error.clone();
        let Some(Settings {
            enabled,
            sound,
            last_error,
        }) = self.settings.clone()
        else {
            return section.children(error.map(alert));
        };
        let tells = cx.processor(move |card: &mut Self, enabled, _, cx| {
            card.change(enabled, sound, cx);
        });
        let chimes = cx.processor(move |card: &mut Self, sound, _, cx| {
            card.change(enabled, sound, cx);
        });
        let test = cx.weak_entity();
        let test = soft("Send a test")
            .key("test")
            .disabled(self.busy || !enabled)
            .press(move |_, _, cx| {
                let _ = test.update(cx, |card, cx| card.test(cx));
            });
        section
            .child(
                switch("Tell me on this computer", None, enabled, !self.busy, tells).key("tells"),
            )
            .child(switch("Play the chime", None, sound, !self.busy, chimes).key("chime"))
            .children(self.phones(cx))
            .children(Self::of_what(cx))
            .child(el("div.acts").child(test))
            .children(error.or(last_error).map(alert))
    }
}
