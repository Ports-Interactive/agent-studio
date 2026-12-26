//! The foot of the sidebar: the update that is ready, and the bar of buttons its reader made up of the
//! pieces there are.
use super::shutdown::shutdown;
use crate::{
    customize::{self, Bar},
    frame,
    kit::{El, el, ib, icon},
    look::HasLook,
    model::{HasModel, Place},
    resources,
    settings::own_window,
    updates::Phase,
};
use gpui_kit::{App, Context, SharedString, Window};

/// The bar at the foot, under the computer's meters where they show in full.
pub fn foot(window: &mut Window, cx: &mut App) -> El {
    let own = cx.own();
    let above = customize::above(
        Bar::Foot,
        "meters",
        |cx| resources::meters(own.meters, cx),
        cx,
    );
    let pieces = own.foot.iter();
    let pieces = pieces.filter(|piece| !customize::is_above(piece, &own));
    let pieces = pieces
        .map(|piece| (piece.clone(), draw(piece, window, cx)))
        .collect();
    let bar = customize::bar(Bar::Foot, pieces, cx);
    let foot = customize::part(el("footer.foot").key("tools"), "footer", 0, true);
    foot.children(above).child(bar)
}

/// The button of the page `of`, which leads back to the chat while its page shows.
fn page(key: &'static str, icon: &str, name: &'static str, of: Place, cx: &App) -> El {
    let on = *cx.model().nav.read(cx).place() == of;
    ib(icon, name)
        .key(key)
        .class_if(on, "is-on")
        .pressed(on)
        .press(move |_, _, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.toggle(of.clone(), cx));
        })
}

fn draw(piece: &str, window: &mut Window, cx: &mut App) -> Option<El> {
    let _ = window;
    Some(match piece {
        "gap" => el("span.gap"),
        "meters" => resources::meters(cx.own().meters, cx)?,
        "gauge" => ib("gauge", "Builds and reservations")
            .key("gauge")
            .press(|_, _, cx| frame::go_usage("computer", cx)),
        "usage" => page("costs", "chart-column", "Usage", Place::Usage, cx),
        "accounts" => {
            let model = cx.model();
            let on = *model.nav.read(cx).place() == Place::Settings
                && model.frame.read(cx).setting == "accounts";
            ib("plug", "Accounts")
                .key("connections")
                .class_if(on, "is-on")
                .press(|_, _, cx| frame::go_setting("accounts", cx))
        }
        "settings" => page("settings", "settings", "Settings", Place::Settings, cx),
        "time" => ib("clock", "Time and cost")
            .key("time")
            .press(|_, _, cx| frame::go_usage("time", cx)),
        "customize" => {
            let on = cx.model().frame.read(cx).edit.is_some();
            ib("paintbrush", "Customize")
                .key("customize")
                .class_if(on, "is-on")
                .press(|_, _, cx| frame::customize("", cx))
        }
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
