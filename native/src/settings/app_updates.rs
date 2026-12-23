//! AppUpdates.svelte: the version that runs, the releases this device follows, and the update that
//! waits. The window holds where it stands (updates/), whatever page shows.
use super::{
    own::{Own, own},
    parts::{actions, alert, field, paragraph, state, status as said, then},
};
use crate::{
    format::{self, Look, Millis},
    identity::VERSION,
    look::HasLook,
    ui::{
        Button, Hinted, Kind, Segment, TextStyles, card, disclosure, measured, segmented, spoken,
    },
    updates::{Channel, Phase, Status},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render,
    SharedString, Styled, Window, div, prelude::*, px,
};
use std::time::Duration;

/// How often the card looks whether replies still run while an update waits for them, which nothing
/// tells it.
const AGAIN: Duration = Duration::from_secs(5);
const BLOCKED: &str = "Restart after replies running on this computer finish.";

pub struct AppUpdates {
    status: Entity<Status>,
    replies_running: bool,
    notes_open: bool,
    busy: bool,
    /// It was asked to restart, and what was written and changed is being saved.
    restarting: bool,
    error: Option<SharedString>,
}

impl AppUpdates {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        let status = own(cx).updates(cx);
        let card = Self::of(status, own(cx).replies_running(cx), cx);
        card.update(cx, |_, cx| {
            cx.spawn(async move |card, cx| {
                loop {
                    cx.background_executor().timer(AGAIN).await;
                    let looked = card.update(cx, |card, cx| card.look_again(cx));
                    if looked.is_err() {
                        break;
                    }
                }
            })
            .detach();
        });
        card
    }

    /// The card of `status`.
    pub fn of(status: Entity<Status>, replies_running: bool, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.observe(&status, |card, _, cx| {
                card.look_again(cx);
                cx.notify();
            })
            .detach();
            Self {
                status,
                replies_running,
                notes_open: false,
                busy: false,
                restarting: false,
                error: None,
            }
        })
    }

    fn look_again(&mut self, cx: &mut Context<Self>) {
        if self.status.read(cx).phase != Phase::Ready {
            return;
        }
        let running = own(cx).replies_running(cx);
        if running != self.replies_running {
            self.replies_running = running;
            cx.notify();
        }
    }

    fn act(
        &mut self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&dyn Own, &mut App) -> super::own::Answer<()>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let done = action(&*own(cx), cx);
        then(cx, done, |card, done, _| {
            card.busy = false;
            card.error = done.err().map(Into::into);
        });
        cx.notify();
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        (self.busy, self.restarting, self.error) = (true, true, None);
        let restarts = own(cx).restart_to_update(cx);
        then(cx, restarts, |card, done, _| {
            (card.busy, card.restarting) = (false, false);
            card.error = done.err().map(Into::into);
        });
        cx.notify();
    }

    fn channel(&self, status: &Status, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = match status.channel {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        };
        let choices = vec![
            Segment::new("stable", "Stable"),
            Segment::new("beta", "Beta"),
        ];
        let follow = cx.processor(|card: &mut Self, id: SharedString, _, cx| {
            let channel = match &*id {
                "beta" => Channel::Beta,
                _ => Channel::Stable,
            };
            card.act(cx, |own, cx| own.follow(channel, cx));
        });
        let choices = segmented("channel", "Update channel", choices, chosen)
            .on_change(move |id, window, cx| follow(id.clone(), window, cx));
        field("Channel", None, div().flex().child(choices), cx).my(px(14.))
    }

    /// Where the update stands, with when that was found.
    fn standing(&self, status: &Status, cx: &App) -> AnyElement {
        let checked = status.checked_at.and_then(|at| Millis::try_from(at).ok());
        let mut words = summary(status);
        if let Some(at) = checked
            && status.phase == Phase::Current
        {
            words.push_str(&format!(" Checked {}.", format::time(at, Look::Time2)));
        }
        let Some(at) = checked else {
            return said(words, cx);
        };
        div()
            .id("standing")
            .hint(format::time(at, Look::Moment))
            .child(said(words, cx))
            .into_any_element()
    }

    /// What the update brings, once there is one.
    fn notes(&self, status: &Status, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (notes, version) = (status.notes.clone()?, status.version.as_ref()?);
        if !matches!(status.phase, Phase::Ready | Phase::Downloading) {
            return None;
        }
        let heading = format!("What’s new in {version}");
        let toggle = cx.processor(|card: &mut Self, open, _, cx| {
            card.notes_open = open;
            cx.notify();
        });
        let notes = disclosure("notes", heading, self.notes_open)
            .fits()
            .content(|_, cx| paragraph(notes, cx))
            .on_change(toggle);
        let most = cx.look().text_px(640.);
        Some(div().my(px(12.)).max_w(most).child(notes))
    }

    fn action(&self, status: &Status, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let row = actions(14.);
        match status.phase {
            Phase::Unavailable => row,
            Phase::Ready | Phase::Installing => {
                let installing = status.phase == Phase::Installing;
                let label = if installing || self.restarting {
                    "Restarting…"
                } else {
                    "Restart to update"
                };
                let waits = self.replies_running && !installing;
                let restart = Button::new("restart-to-update", label)
                    .kind(Kind::Primary)
                    .disabled(installing || self.busy || waits)
                    .on_click(cx.listener(|card, _, _, cx| card.restart(cx)));
                row.child(restart).when(waits, |row| {
                    let hint = spoken("waits", BLOCKED);
                    let hint = hint.sized(look.text_sm, &look).text_color(look.text_muted);
                    row.child(hint.child(BLOCKED))
                })
            }
            phase => {
                let label = match phase {
                    Phase::Checking => "Checking…",
                    _ => "Check for updates",
                };
                let working = matches!(phase, Phase::Checking | Phase::Downloading);
                let check = cx.listener(|card, _, _, cx| {
                    card.act(cx, |own, cx| own.check_updates(cx));
                });
                row.child(
                    Button::new("check-for-updates", label)
                        .disabled(working || self.busy)
                        .on_click(check),
                )
            }
        }
    }
}

impl Render for AppUpdates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx).clone();
        let available = status.phase != Phase::Unavailable;
        let said = status.message.filter(|_| available).map(Into::into);
        let error = self.error.clone().or(said);
        let version = state(format!("Current version {VERSION}"), cx);
        card("refresh-cw", "App updates")
            .child(measured("version", version))
            .when(available, |card| card.child(self.channel(&status, cx)))
            .child(self.standing(&status, cx))
            .children(self.notes(&status, cx))
            .child(self.action(&status, cx))
            .children(error.map(|error| alert(error, cx)))
    }
}

/// Where an update stands, in 1.x's words (src/lib/app-updates.ts).
fn summary(status: &Status) -> String {
    let version = match &status.version {
        Some(version) => format!("version {version}"),
        None => "the update".into(),
    };
    match status.phase {
        Phase::Unavailable => status.message.unwrap_or("Updates unavailable.").into(),
        Phase::Idle => "Not checked yet.".into(),
        Phase::Checking => "Checking for updates…".into(),
        // Updates never go back, so a copy that left Beta waits for Stable to pass it.
        Phase::Current if status.ahead => {
            let release = match status.channel {
                Channel::Beta => "release",
                Channel::Stable => "stable release",
            };
            format!("Stays on {VERSION} until a newer {release}.")
        }
        Phase::Current => "Up to date.".into(),
        Phase::Downloading => match (status.downloaded, status.total) {
            (Some(downloaded), Some(total)) if total > 0 => {
                format!(
                    "Downloading {version} ({}%)",
                    downloaded.min(total) * 100 / total
                )
            }
            _ => format!("Downloading {version}…"),
        },
        Phase::Ready => match &status.version {
            Some(version) => format!("Version {version} is ready."),
            None => "An update is ready.".into(),
        },
        Phase::Installing => format!("Installing {version}…"),
        Phase::Failed => "Update failed.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_says_how_far_it_is() {
        let mut status = Status {
            phase: Phase::Downloading,
            version: Some("2.1.0".parse().unwrap()),
            downloaded: Some(50),
            ..Status::nothing(Channel::Stable)
        };
        assert_eq!(summary(&status), "Downloading version 2.1.0…");
        status.total = Some(200);
        assert_eq!(summary(&status), "Downloading version 2.1.0 (25%)");
        status.phase = Phase::Ready;
        assert_eq!(summary(&status), "Version 2.1.0 is ready.");
        status.phase = Phase::Current;
        status.ahead = true;
        let stays = format!("Stays on {VERSION} until a newer stable release.");
        assert_eq!(summary(&status), stays);
    }
}
