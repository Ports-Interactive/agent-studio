//! The heading of About: the version that runs, the releases this device follows, and the update that
//! waits. The window holds where it stands (updates/), whatever page shows.
use super::{
    own::{Own, own},
    parts::{alert, section, shows, then},
};
use crate::{
    format::{self, Look, Millis},
    identity::{PRODUCT_NAME, VERSION},
    kit::{Choice, El, el, icon, pick},
    sidebar::brand,
    updates::{Channel, Phase, Status},
    usage::while_shown,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Task, Window,
};
use std::time::Duration;

/// How often it is looked whether replies still run while an update waits for them, which nothing
/// tells.
const AGAIN: Duration = Duration::from_secs(5);
/// The page of Settings it stands on.
const PAGE: &str = "about";
const BLOCKED: &str = "Once the replies running here have finished";
/// What its button says, one of these at a time.
const CHECK: &str = "Check";
const RESTART: &str = "Restart";
const RESTARTS: &str = "Restarts…";

pub struct AppUpdates {
    status: Entity<Status>,
    replies_running: bool,
    notes_open: bool,
    busy: bool,
    /// It was asked to restart, and what was written and changed is being saved.
    restarting: bool,
    error: Option<SharedString>,
    _looks: Option<Task<()>>,
}

impl AppUpdates {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let status = own(cx).updates(cx);
        let card = Self::of(status, own(cx).replies_running(cx), cx);
        card.update(cx, |card, cx| {
            let looks = while_shown(|cx| shows(PAGE, cx), AGAIN, Self::look_again, window, cx);
            card._looks = Some(looks);
        });
        card
    }

    /// The part of `status`.
    pub fn of(status: Entity<Status>, replies_running: bool, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.observe(&status, |card, _, cx| {
                if shows(PAGE, cx) {
                    card.look_again(cx);
                }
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
                _looks: None,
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

    fn channel(status: &Status, cx: &mut Context<Self>) -> El {
        let choices = vec![
            Choice::new(Channel::Stable, "Stable"),
            Choice::new(Channel::Beta, "Beta"),
        ];
        let follow = cx.processor(|card: &mut Self, channel, _, cx| {
            card.act(cx, |own, cx| own.follow(channel, cx));
        });
        pick("Channel", status.channel, choices, follow)
            .draw()
            .key("channel")
    }

    /// The word of the button, which has the room of the longest it may get: what stands beside it stays where
    /// it is as one update after the other is looked for, comes and is gone into.
    fn word(own: &'static str) -> El {
        let others = [CHECK, RESTART, RESTARTS].into_iter();
        let others = others.filter(move |word| *word != own);
        el("span.in-turn")
            .child(el("span").child(own))
            .children(others.map(|word| el("span.unseen").child(word)))
    }

    /// What can be done now: look for one, or restart into the one that waits.
    fn action(&self, status: &Status, cx: &mut Context<Self>) -> Option<El> {
        let own = cx.weak_entity();
        Some(match status.phase {
            Phase::Unavailable => return None,
            Phase::Ready | Phase::Installing => {
                let installing = status.phase == Phase::Installing;
                let label = match installing || self.restarting {
                    true => RESTARTS,
                    false => RESTART,
                };
                let waits = self.replies_running && !installing;
                let restart = el("button.go")
                    .child(Self::word(label))
                    .says(label)
                    .key("restart-to-update")
                    .disabled(installing || self.busy || waits)
                    .press(move |_, _, cx| {
                        let _ = own.update(cx, |card, cx| card.restart(cx));
                    });
                match waits {
                    true => restart.title(BLOCKED),
                    false => restart,
                }
            }
            phase => {
                let working = matches!(phase, Phase::Checking | Phase::Downloading);
                el("button.soft")
                    .child(Self::word(CHECK))
                    .says(CHECK)
                    .key("check-for-updates")
                    .disabled(working || self.busy)
                    .press(move |_, _, cx| {
                        let _ = own.update(cx, |card, cx| {
                            card.act(cx, |own, cx| own.check_updates(cx));
                        });
                    })
            }
        })
    }

    /// What the update brings, once there is one.
    fn notes(&self, status: &Status, cx: &mut Context<Self>) -> Option<El> {
        let (notes, version) = (status.notes.clone()?, status.version.as_ref()?);
        if !matches!(status.phase, Phase::Ready | Phase::Downloading) {
            return None;
        }
        let (own, open) = (cx.weak_entity(), self.notes_open);
        let heading = el("button.file-sum")
            .key("notes")
            .expanded(open)
            .child(
                icon("chevron-right", 13.)
                    .class("turn")
                    .class_if(open, "down"),
            )
            .child(el("span").child(format!("What {version} brings")))
            .press(move |_, _, cx| {
                let _ = own.update(cx, |card, cx| {
                    card.notes_open = !open;
                    cx.notify();
                });
            });
        let lines = notes.lines().map(str::trim).filter(|line| !line.is_empty());
        let lines = lines.map(|line| {
            let line = line.trim_start_matches(['-', '*', '#']).trim_start();
            el("li").children(crate::kit::rich(line))
        });
        let list = open.then(|| el("ul.news").children(lines));
        Some(
            el("div.file")
                .class_if(open, "open")
                .child(heading)
                .children(list),
        )
    }
}

impl Render for AppUpdates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx).clone();
        let available = status.phase != Phase::Unavailable;
        let said = status.message.filter(|_| available).map(Into::into);
        let error = self.error.clone().or(said);
        let channel = available.then(|| Self::channel(&status, cx));
        let does = el("span.acts")
            .children(channel)
            .children(self.action(&status, cx));
        let mut stands = summary(&status);
        let checked = status.checked_at.and_then(|at| Millis::try_from(at).ok());
        if self.replies_running && status.phase == Phase::Ready {
            stands = format!("{stands}. {BLOCKED}");
        }
        // What stands there changes as an update goes on, and the controls beside it stay the same ones.
        let runs = el("span")
            .key(SharedString::from(format!("status: {stands}")))
            .child(el("b").child(format!("{PRODUCT_NAME} {VERSION}")))
            .child(el("small").child(stands));
        let heading = el("div.about").key("heading").child(brand(40.));
        let heading = heading.child(runs).child(does);
        let heading = match checked {
            Some(at) => heading.title(format!("Looked at {}", format::time(at, Look::Moment))),
            None => heading,
        };
        section("updates")
            .child(heading)
            .children(self.notes(&status, cx))
            .children(error.map(alert))
    }
}

/// Where an update stands.
fn summary(status: &Status) -> String {
    let version = match &status.version {
        Some(version) => version.to_string(),
        None => "the update".into(),
    };
    match status.phase {
        Phase::Unavailable => status.message.unwrap_or("Updates unavailable.").into(),
        Phase::Idle => "Has not looked for updates yet".into(),
        Phase::Checking => "Looks for updates…".into(),
        // Updates never go back, so a copy that left Beta waits for Stable to pass it.
        Phase::Current if status.ahead => {
            let release = match status.channel {
                Channel::Beta => "release",
                Channel::Stable => "stable release",
            };
            format!("Stays until a newer {release}")
        }
        Phase::Current => "Up to date".into(),
        Phase::Downloading => match (status.downloaded, status.total) {
            (Some(downloaded), Some(total)) if total > 0 => {
                format!("Loads {version}, {}%", downloaded.min(total) * 100 / total)
            }
            _ => format!("Loads {version}…"),
        },
        Phase::Ready => match &status.version {
            Some(version) => format!("{version} is ready"),
            None => "An update is ready".into(),
        },
        Phase::Installing => format!("Installs {version}…"),
        Phase::Failed => "The update failed".into(),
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
        assert_eq!(summary(&status), "Loads 2.1.0…");
        status.total = Some(200);
        assert_eq!(summary(&status), "Loads 2.1.0, 25%");
        status.phase = Phase::Ready;
        assert_eq!(summary(&status), "2.1.0 is ready");
        status.phase = Phase::Current;
        status.ahead = true;
        assert_eq!(summary(&status), "Stays until a newer stable release");
    }
}
