use super::at;
use agent_studio_native::{
    look::HasLook,
    settings::{Settings, Shown},
    ui::{TITLE_BAR, measured, title_bar},
    updates::{Channel, Phase, Status},
};
use gpui_kit::{
    AnyElement, App, AppContext, Entity, InteractiveElement, IntoElement, ParentElement, Styled,
    Window, div, px,
};

pub fn open(cx: &mut App) -> Entity<Settings> {
    cx.new(|_| Settings::of(Shown::default()))
}

pub fn draw(settings: &Entity<Settings>, _: &mut Window, cx: &mut App) -> AnyElement {
    let version = || Some("2.0.0".parse().unwrap());
    let status = |phase| Status {
        phase,
        ..Status::nothing(Channel::Stable)
    };
    let cards = [
        ("current", status(Phase::Current), false),
        (
            "downloading",
            Status {
                version: version(),
                downloaded: Some(42),
                total: Some(100),
                ..status(Phase::Downloading)
            },
            false,
        ),
        (
            "ready",
            Status {
                version: version(),
                notes: Some("A window of its own.\n\nChats open where you left them.".into()),
                channel: Channel::Beta,
                ..status(Phase::Ready)
            },
            false,
        ),
        (
            "failed",
            Status {
                message: Some("Could not reach the release server."),
                ..status(Phase::Failed)
            },
            false,
        ),
        (
            "blocked",
            Status {
                version: version(),
                ..status(Phase::Ready)
            },
            true,
        ),
        (
            "unavailable",
            Status {
                message: Some("Development builds do not update."),
                ..status(Phase::Unavailable)
            },
            false,
        ),
    ];
    // Two to a row, each as high as it is.
    let mut rows: Vec<Vec<AnyElement>> = Vec::new();
    for (at, (name, status, replies_running)) in cards.into_iter().enumerate() {
        let shown = Shown {
            status: Some(status),
            replies_running,
            ..Shown::default()
        };
        let card = settings.update(cx, |settings, cx| {
            settings.updates(&shown, cx).into_any_element()
        });
        let card = div()
            .id(name)
            .w(px(418.))
            .child(measured(name, card))
            .into_any_element();
        if at % 2 == 0 {
            rows.push(Vec::new());
        }
        rows.last_mut().unwrap().push(card);
    }
    let rows = rows
        .into_iter()
        .map(|row| div().flex().items_start().gap(px(16.)).children(row));
    div()
        .child(
            at(0., 0.)
                .w(px(900.))
                .h(px(TITLE_BAR))
                .bg(cx.look().bg_sidebar)
                .child(title_bar("Settings")),
        )
        .child(
            at(24., 60.)
                .w(px(852.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .children(rows),
        )
        .into_any_element()
}
