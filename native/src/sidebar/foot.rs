//! The foot of the sidebar: the update that is ready, and the bar of buttons its reader made up of the
//! pieces there are.
use super::shutdown::shutdown;
use crate::{
    customize,
    frame::{self, Fit},
    kit::{El, el, ib, icon},
    look::{HasLook, arranged::Meters},
    model::{HasModel, Place},
    resources,
    settings::own_window,
    updates::Phase,
};
use gpui_kit::{App, Context, SharedString, Window};

/// The bar at the foot, under the computer's meters where they show in full. In a low window those stand in it as small as
/// they can be, or the list above would have no room.
pub fn foot(window: &mut Window, cx: &mut App) -> El {
    let own = cx.own();
    let is_low = Fit::of(window).low();
    let (above, among): (Vec<&String>, Vec<&String>) =
        (own.foot.iter()).partition(|piece| !is_low && customize::is_above(piece, &own));
    let mut drawn = |pieces: Vec<&String>| -> Vec<El> {
        let pieces = pieces.into_iter();
        pieces.filter_map(|piece| draw(piece, window, cx)).collect()
    };
    let (above, among) = (drawn(above), drawn(among));
    el("footer.foot")
        .key("tools")
        .children(above)
        .child(el("div.bar").children(among))
}

/// The button of Usage, which opens the limits whichever of its pages showed last, and leads back to the chat from those.
fn usage(cx: &App) -> El {
    let on = *cx.model().nav.read(cx).place() == Place::Usage;
    ib("chart-column", "Usage")
        .key("foot/usage")
        .class_if(on, "is-on")
        .pressed(on)
        .press(|_, window, cx| {
            let (nav, rooms) = (cx.model().nav.clone(), frame::rooms(window, cx));
            let shown = nav.read(cx);
            let has_limits =
                *shown.place() == Place::Usage && shown.page(&Place::Usage) == "limits";
            match has_limits {
                true => nav.update(cx, |nav, cx| nav.toggle(Place::Usage, rooms, cx)),
                false => frame::go_usage("limits", cx),
            }
        })
}

/// The button of Settings, whose list takes the place of this one's chats and gives it back.
pub(super) fn settings(cx: &App) -> El {
    let on = *cx.model().nav.read(cx).place() == Place::Settings;
    ib("settings", "Settings")
        .key("settings")
        .class_if(on, "is-on")
        .pressed(on)
        .press(|_, _, cx| frame::toggle_settings(cx))
}

fn draw(piece: &str, window: &mut Window, cx: &mut App) -> Option<El> {
    let is_low = Fit::of(window).low();
    Some(match piece {
        "gap" => el("span.gap"),
        "meters" => {
            let how = cx.own().meters;
            resources::meters(if is_low { Meters::Compact } else { how }, cx)?
        }
        "gauge" => ib("gauge", "Builds and reservations")
            .key("gauge")
            .press(|_, _, cx| frame::go_usage("computer", cx)),
        "usage" => usage(cx),
        "accounts" => {
            let nav = cx.model().nav.read(cx);
            let on = *nav.place() == Place::Settings && nav.page(&Place::Settings) == "accounts";
            ib("plug", "Accounts")
                .key("connections")
                .class_if(on, "is-on")
                .press(|_, _, cx| frame::go_setting("accounts", cx))
        }
        "settings" => settings(cx),
        "time" => ib("clock", "Time and cost")
            .key("time")
            .press(|_, _, cx| frame::go_usage("time", cx)),
        "customize" => customize::brush(cx),
        "power" => power(cx)?,
        _ => return None,
    })
}

/// Shut down when chats finish: none where the computer is a server others use.
fn power(cx: &mut App) -> Option<El> {
    let server = {
        let workspace = cx.model().workspace.read(cx);
        let here = workspace.installation();
        here.is_none_or(|here| here.server == Some(true))
    };
    if server {
        return None;
    }
    let watch = shutdown(cx);
    let (on, hint) = {
        let watch = watch.read(cx);
        (watch.is_on(), watch.hint())
    };
    let button = ib("power", "Shut down when chats finish")
        .says(hint)
        .key("shut-down");
    let button = button.class_if(on, "is-on").pressed(on);
    Some(button.press(move |_, _, cx| watch.update(cx, |watch, cx| watch.toggle(cx))))
}

/// The button of an update that is ready, above the foot.
pub fn update(window: &mut Window, cx: &mut App) -> Option<El> {
    let own = own_window(cx)?;
    let running = own.replies_running(cx);
    let status = own.updates(cx);
    let (phase, version) = {
        let status = status.read(cx);
        (status.phase, status.version.clone())
    };
    // It was pressed, and what was written and changed is being saved.
    let pressed = window.use_keyed_state("sidebar-update-pressed", cx, |_, _| false);
    let installing = phase == Phase::Installing || *pressed.read(cx);
    if phase != Phase::Ready && !installing {
        return None;
    }
    let hint = match running {
        true => "Wait for the running replies to finish.".to_owned(),
        false => {
            let version = version.map(|version| version.to_string());
            format!("Version {} is ready.", version.unwrap_or_default())
        }
    };
    let label = if installing {
        "Restarting…"
    } else {
        "Restart to update"
    };
    let button = el("button.restart")
        .key("sidebar-update")
        .says(label)
        .title(SharedString::from(hint))
        .disabled(installing || running)
        .child(icon("refresh-cw", 14.))
        .child(label);
    Some(button.press(move |_, _, cx| {
        let presses = |now: bool| {
            move |pressed: &mut bool, cx: &mut Context<bool>| {
                *pressed = now;
                cx.notify();
            }
        };
        pressed.update(cx, presses(true));
        let (restarts, pressed) = (own.restart_to_update(cx), pressed.clone());
        cx.spawn(async move |cx| {
            let restarts = restarts.await;
            pressed.update(cx, presses(false));
            if let Err(error) = restarts {
                let nav = cx.update(|cx| cx.model().nav.clone());
                nav.update(cx, |nav, cx| nav.tell(error, cx));
            }
        })
        .detach();
    }))
}
