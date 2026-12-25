//! Whether this computer tells of chats, and with the chime: the app keeps that (the core's
//! notifications.rs), and tells without a window too. Customize shows what it keeps, and has it keep what
//! is chosen there.
use crate::{kit, look, model::HasModel};
use gpui_kit::{App, Global};
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
struct Told {
    enabled: bool,
    sound: bool,
}

/// What the app keeps, once that was read.
#[derive(Default)]
struct Kept(Option<Told>);

impl Global for Kept {}

fn chosen(cx: &App) -> Told {
    let acts = look::acts(cx);
    Told {
        enabled: acts.alerts,
        sound: acts.chime,
    }
}

/// Shows what the app keeps.
fn take(told: Told, cx: &mut App) {
    cx.set_global(Kept(Some(told)));
    look::learn(cx, |own| {
        (own.acts.alerts, own.acts.chime) = (told.enabled, told.sound)
    });
}

/// Reads what the app keeps, which Settings and another window of it change as well.
pub(super) fn read(cx: &mut App) {
    let read = cx
        .model()
        .client
        .call::<Told>("desktop_notification_settings", json!({}));
    cx.spawn(async move |cx| {
        if let Ok(told) = read.await {
            cx.update(|cx| take(told, cx));
        }
    })
    .detach();
}

/// Has the app keep what is chosen from now on.
pub(super) fn follow(cx: &mut App) {
    cx.set_global(Kept::default());
    look::on_change(cx, |cx| {
        let now = chosen(cx);
        let before = cx.global::<Kept>().0;
        let Some(before) = before.filter(|before| *before != now) else {
            return;
        };
        cx.set_global(Kept(Some(now)));
        let keep = json!({ "enabled": now.enabled, "sound": now.sound });
        let kept = cx
            .model()
            .client
            .call::<Told>("set_desktop_notifications", keep);
        cx.spawn(async move |cx| {
            if let Err(error) = kept.await {
                cx.update(|cx| {
                    take(before, cx);
                    kit::tell(error, cx);
                });
            }
        })
        .detach();
    });
}
