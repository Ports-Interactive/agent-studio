//! DesktopNotifications.svelte: whether this computer shows alerts for chats, and with the chime. The
//! app keeps both and shows a test as it shows any alert (the core's notifications.rs).
use super::parts::{actions, alert, checkbox_line, first, state, status, then};
use crate::{
    model::{HasModel, new_id},
    ui::{Button, Kind, card, checkbox},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString, Task,
    Window,
};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

/// How often the card asks again, since an alert that could not show says so there.
const AGAIN: Duration = Duration::from_secs(5);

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
    said: Option<&'static str>,
    /// Moves on with each change, so that a reading begun before it is not taken.
    revision: u64,
    _rounds: Task<()>,
}

impl Notifications {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            cx.observe_window_activation(window, |card: &mut Self, window, cx| {
                if window.is_window_active() {
                    card.refresh(cx);
                }
            })
            .detach();
            let rounds = cx.spawn(async move |card, cx| {
                loop {
                    cx.background_executor().timer(AGAIN).await;
                    let again = card.update(cx, |card: &mut Self, cx| card.refresh(cx));
                    if again.is_err() {
                        break;
                    }
                }
            });
            let read = Self::read(cx);
            first(cx, read, |card, read, _| card.take(0, read));
            Self {
                settings: None,
                busy: false,
                error: None,
                said: None,
                revision: 0,
                _rounds: rounds,
            }
        })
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
        self.said = None;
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
        then(cx, work, |card, came, _| {
            card.busy = false;
            match came {
                Ok(settings) => {
                    card.settings = Some(settings);
                    card.said = Some("Test sent. Check your desktop notifications.");
                }
                Err(error) => card.error = Some(error.into()),
            }
        });
    }
}

impl Render for Notifications {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = card("bell", "Notifications");
        let error = self.error.clone();
        let Some(Settings {
            enabled,
            sound,
            last_error,
        }) = self.settings.clone()
        else {
            return card.children(error.map(|error| alert(error, cx)));
        };
        let stands = if enabled {
            "Enabled on this computer"
        } else {
            "Off on this computer"
        };
        let chime = checkbox("chime", "Play the Agent Studio chime", sound)
            .disabled(self.busy)
            .on_change(cx.processor(move |card: &mut Self, sound, _, cx| {
                card.change(enabled, sound, cx);
            }));
        let row = if enabled {
            let test = Button::new("test", "Send test notification")
                .disabled(self.busy)
                .on_click(cx.listener(|card, _, _, cx| card.test(cx)));
            let disable = Button::new("disable", "Disable notifications")
                .kind(Kind::Text)
                .disabled(self.busy)
                .on_click(cx.listener(move |card, _, _, cx| card.change(false, sound, cx)));
            actions(14.).child(test).child(disable)
        } else {
            let label = match self.busy {
                true => "Enabling…",
                false => "Enable notifications",
            };
            let enable = Button::new("enable", label)
                .disabled(self.busy)
                .on_click(cx.listener(move |card, _, _, cx| card.change(true, sound, cx)));
            actions(14.).child(enable)
        };
        card.child(state(stands, cx))
            .child(checkbox_line(chime))
            .child(row)
            .children(error.or(last_error).map(|error| alert(error, cx)))
            .children(self.said.map(|said| status(said, cx)))
    }
}
