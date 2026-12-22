//! The settings of the window itself: its theme, what happens as it closes and as the computer
//! starts, and the app's updates. The other cards of 1.x's Settings come with docs/MIGRATION-2.0.md's
//! ticket 13.
use crate::{
    autostart,
    identity::{PRODUCT_NAME, VERSION},
    look::{self, HasLook, appearance::Preference},
    ui::{
        Button, Kind, Segment, TextStyles, card, card_text, checkbox, disclosure, measured, page,
        segmented,
    },
    updates::{Channel, Phase, Status},
    window::Studio,
};
use gpui_kit::{
    App, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div,
    prelude::*, px,
};

/// What the page shows of the window's own state, which the app holds (window::Studio).
#[derive(Clone, Default)]
pub struct Shown {
    pub close_to_tray: bool,
    pub tray_unavailable: Option<&'static str>,
    pub starts_with_computer: bool,
    pub status: Option<Status>,
    pub replies_running: bool,
}

pub struct Settings {
    /// Set for pictures, which have no app behind them.
    shown: Option<Shown>,
    /// Whether the app starts as the user signs in, which the system keeps.
    starts: bool,
    notes_open: bool,
    error: Option<SharedString>,
    update_error: Option<SharedString>,
}

impl Settings {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let status = cx.global::<Studio>().update_status.clone();
        cx.observe(&status, |_, _, cx| cx.notify()).detach();
        Self {
            shown: None,
            starts: autostart::enabled(),
            notes_open: false,
            error: None,
            update_error: None,
        }
    }

    #[cfg(any(feature = "pictures", feature = "checks"))]
    pub fn of(shown: Shown) -> Self {
        Self {
            shown: Some(shown),
            starts: false,
            notes_open: false,
            error: None,
            update_error: None,
        }
    }

    fn shown(&self, cx: &App) -> Shown {
        if let Some(shown) = &self.shown {
            return shown.clone();
        }
        let studio = cx.global::<Studio>();
        Shown {
            close_to_tray: studio.tray.close_to_tray(),
            tray_unavailable: studio.tray.unavailable(),
            starts_with_computer: self.starts,
            status: Some(studio.update_status.read(cx).clone()),
            replies_running: studio.updates.replies_running(),
        }
    }

    fn keep_running(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let result = Studio::update(cx, |studio, _| {
            let core = studio.core.clone();
            studio.tray.set_close_to_tray(enabled, &core)
        });
        self.error = result.err().map(Into::into);
        cx.notify();
    }

    fn start_with_computer(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.error = autostart::set(enabled).err().map(Into::into);
        self.starts = autostart::enabled();
        cx.notify();
    }

    fn follow(&mut self, channel: Channel, cx: &mut Context<Self>) {
        let updates = cx.global::<Studio>().updates.clone();
        self.act(async move { updates.follow(channel).await }, cx);
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        let updates = cx.global::<Studio>().updates.clone();
        self.act(
            async move {
                updates.check().await;
                Ok(())
            },
            cx,
        );
    }

    /// Runs `work` on the core's runtime and shows why it failed.
    fn act(
        &mut self,
        work: impl Future<Output = Result<(), String>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.update_error = None;
        let work = agent_studio_core::runtime::spawn(work);
        cx.spawn(async move |settings, cx| {
            let result = work.await.unwrap_or_else(|error| Err(error.to_string()));
            let _ = settings.update(cx, |settings, cx| {
                settings.update_error = result.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let preference = look::preference(cx);
        let options = [Preference::System, Preference::Dark, Preference::Light];
        let segments = options.map(|option| {
            let (name, icon) = match option {
                Preference::System => ("System", "monitor"),
                Preference::Dark => ("Dark", "moon"),
                Preference::Light => ("Light", "sun"),
            };
            Segment::new(option.text(), name).icon(icon)
        });
        let theme = segmented("theme", "Theme", segments.to_vec(), preference.text());
        card("palette", "Appearance").child(div().flex().mt(px(8.)).child(
            theme.on_change(|id, _, cx| look::prefer(Preference::read(Some(id.as_ref())), cx)),
        ))
    }

    fn background(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement {
        let (place, computer) = match std::env::consts::OS {
            "macos" => ("menu bar", "Start when I sign in"),
            _ => ("system tray", "Start with Windows"),
        };
        let keeps = shown.close_to_tray && shown.tray_unavailable.is_none();
        let running = checkbox(
            "close-to-tray",
            format!("Keep running in the {place} when the window closes"),
            keeps,
        )
        .disabled(shown.tray_unavailable.is_some())
        .on_change(cx.processor(|settings, enabled, _, cx| settings.keep_running(enabled, cx)));
        let starting = checkbox("start-with-computer", computer, shown.starts_with_computer)
            .on_change(
                cx.processor(|settings, enabled, _, cx| settings.start_with_computer(enabled, cx)),
            );
        let starts = cfg!(any(windows, target_os = "macos"));
        card("app-window", "Background")
            .child(div().flex().mt(px(14.)).mb(px(2.)).child(running))
            .when(starts, |card| {
                card.child(div().flex().mt(px(10.)).mb(px(2.)).child(starting))
            })
            .children(shown.tray_unavailable.map(|reason| card_text(reason, cx)))
            .children(self.error.clone().map(|error| alert(error, cx)))
    }

    /// The card of the app's own updates.
    pub fn updates(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let Some(status) = shown.status.clone() else {
            return card("refresh-cw", "App updates");
        };
        let state = card_text(format!("Current version {VERSION}"), cx)
            .text_color(look.text)
            .weight(500.);
        let available = status.phase != Phase::Unavailable;
        let channel = match status.channel {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        };
        let channels = vec![
            Segment::new("stable", "Stable"),
            Segment::new("beta", "Beta"),
        ];
        let follow = cx.processor(|settings: &mut Self, id: SharedString, _, cx| {
            let beta = id == "beta";
            settings.follow(if beta { Channel::Beta } else { Channel::Stable }, cx);
        });
        let channels = segmented("channel", "Update channel", channels, channel)
            .on_change(move |id, window, cx| follow(id.clone(), window, cx));
        let field = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .my(px(14.))
            .sized(look.text_sm, &look)
            .text_color(look.text_secondary)
            .child("Channel")
            .child(channels);
        let error = self
            .update_error
            .clone()
            .or(status.message.filter(|_| available).map(Into::into));
        card("refresh-cw", "App updates")
            .child(measured("version", state))
            .when(available, |card| card.child(field))
            .child(card_text(summary(&status), cx))
            .children(self.notes(&status, cx))
            .child(self.update_action(&status, shown.replies_running, cx))
            .children(error.map(|error| alert(error, cx)))
    }

    /// What the update brings, once there is one.
    fn notes(&self, status: &Status, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (notes, version) = (status.notes.clone()?, status.version.as_ref()?);
        if !matches!(status.phase, Phase::Ready | Phase::Downloading) {
            return None;
        }
        let heading = format!("What’s new in {version}");
        let toggle = cx.processor(|settings: &mut Self, open, _, cx| {
            settings.notes_open = open;
            cx.notify();
        });
        let notes = disclosure("notes", heading, self.notes_open)
            .fits()
            .content(|_, cx| card_text(notes, cx))
            .on_change(toggle);
        Some(
            div()
                .my(px(12.))
                .max_w(cx.look().text_px(640.))
                .child(notes),
        )
    }

    fn update_action(
        &self,
        status: &Status,
        replies_running: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .mt(px(14.));
        match status.phase {
            Phase::Unavailable => row,
            Phase::Ready | Phase::Installing => {
                let installing = status.phase == Phase::Installing;
                let label = if installing {
                    "Restarting…"
                } else {
                    "Restart to update"
                };
                let restart = Button::new("restart-to-update", label)
                    .kind(Kind::Primary)
                    .disabled(installing || replies_running)
                    .on_click(cx.listener(|settings, _, _, cx| {
                        settings.update_error =
                            crate::window::restart_to_update(cx).err().map(Into::into);
                        cx.notify();
                    }));
                let blocked = replies_running && !installing;
                row.child(restart).when(blocked, |row| {
                    let hint = div().sized(look.text_sm, &look).text_color(look.text_muted);
                    row.child(hint.child(BLOCKED))
                })
            }
            phase => {
                let label = match phase {
                    Phase::Checking => "Checking…",
                    _ => "Check for updates",
                };
                let working = matches!(phase, Phase::Checking | Phase::Downloading);
                row.child(
                    Button::new("check-for-updates", label)
                        .disabled(working)
                        .on_click(cx.listener(|settings, _, _, cx| settings.check(cx))),
                )
            }
        }
    }

    fn about(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        card("info", "About").child(
            card_text(format!("{PRODUCT_NAME} {VERSION}"), cx)
                .text_color(look.text)
                .weight(500.),
        )
    }
}

const BLOCKED: &str = "Restart after replies running on this computer finish.";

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

fn alert(error: SharedString, cx: &App) -> impl IntoElement + use<> {
    let look = cx.look();
    card_text(error, cx).text_color(look.danger)
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let shown = self.shown(cx);
        let cards = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(measured("appearance", self.appearance(cx)))
            .child(measured("background", self.background(&shown, cx)))
            .child(measured("updates", self.updates(&shown, cx)))
            .child(measured("about", self.about(cx)));
        page(look.page_px(800.), cards)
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
