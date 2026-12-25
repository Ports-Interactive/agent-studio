//! The foot of the sidebar: the computer's meters, the ready update, who holds the computer, the
//! pages, and Shut down when chats finish.
use super::shutdown::shutdown;
use crate::{
    look::HasLook,
    model::{HasModel, Place},
    motion::{EASE, fading, moving},
    reservations,
    resources::{self, Meters},
    settings::own_window,
    ui::{
        DISABLED, FootButton, Held, Hinted, TextStyles, Tones, Touchable, cut, faded, foot_button,
        icon, measured, ringed, scaled,
    },
    updates::Phase,
};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, Role, Styled, Window, div, prelude::*, px,
};

const GAP: f32 = 2.;

pub fn foot(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let look = cx.look();
    let (bars, meters) = match resources::meters(cx) {
        Some(Meters::Bars(bars)) => (Some(bars), None),
        Some(Meters::Button(button)) => (None, Some(button)),
        None => (None, None),
    };
    let held = reservations::button(cx);
    let server = {
        let workspace = cx.model().workspace.read(cx);
        workspace
            .installation()
            .is_none_or(|here| here.server == Some(true))
    };
    let pages = [
        page(
            "costs",
            Place::Usage,
            "Cost report",
            "chart-no-axes-column",
            cx,
        ),
        page("connections", Place::Connections, "Connections", "plug", cx),
        page("settings", Place::Settings, "Settings", "settings", cx),
    ];
    let update = update(window, cx);
    let power = (!server).then(|| power(cx));
    // Beside what takes a row of its own the buttons go on in another where they have no room.
    let wraps = bars.is_some() || update.is_some();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(GAP))
        .pt(px(8.))
        .pb(px(10.))
        .border_t_1()
        .border_color(look.border)
        .children(bars)
        .children(update)
        .child(
            div()
                .flex()
                .when(wraps, |row| row.flex_wrap())
                .items_center()
                .gap(px(GAP))
                .children(meters)
                .children(held)
                .children(pages)
                .children(power),
        )
}

/// The button `id` of the page `of`, which leads back to the chat while its page is open.
fn page(
    id: &'static str,
    of: Place,
    name: &'static str,
    glyph: &'static str,
    cx: &App,
) -> FootButton {
    let look = cx.look();
    let open = *cx.model().nav.read(cx).place() == of;
    let on = [look.selected, look.text];
    let tones = Tones {
        rest: on,
        hovered: on,
        pressed: on,
    };
    button(id, name, glyph)
        .toggled(open)
        .when(open, |button| {
            button.says("Back to conversation").tones(tones)
        })
        .on_click(move |_, _, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.toggle(of.clone(), cx));
        })
}

/// Shut down when chats finish, which stays in the accent while it watches.
fn power(cx: &mut App) -> FootButton {
    let look = cx.look();
    let watch = shutdown(cx);
    let (on, hint) = {
        let watch = watch.read(cx);
        (watch.is_on(), watch.hint())
    };
    let hovered = [look.accent_soft_hover, look.accent_hover];
    let tones = Tones {
        rest: [look.accent_soft, look.accent_text],
        hovered,
        pressed: hovered,
    };
    button("shut-down", "Shut down when chats finish", "power")
        .says(hint)
        .toggled(on)
        .when(on, |button| button.tones(tones))
        .on_click(move |_, _, cx| watch.update(cx, |watch, cx| watch.toggle(cx)))
}

fn button(id: &'static str, name: &'static str, glyph: &'static str) -> FootButton {
    foot_button(id, name, move |ink| {
        icon(glyph, 17.).color(ink).into_any_element()
    })
}

/// The button of a ready update, on a row of its own.
fn update(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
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
    let hint = if running {
        "Wait for the running replies to finish.".to_owned()
    } else {
        let version = version.map(|version| version.to_string());
        format!("Version {} is ready.", version.unwrap_or_default())
    };
    let label = if installing {
        "Restarting…"
    } else {
        "Restart to update"
    };
    let look = cx.look();
    let usable = !installing && !running;
    let held = Held::new("sidebar-update", None, usable, window, cx);
    let (ground, ink) = if held.hovered() {
        (look.accent_soft_hover, look.accent_hover)
    } else {
        (look.accent_soft, look.accent_text)
    };
    let ground = fading(&held.id, "background", ground, window, cx);
    let ink = fading(&held.id, "color", ink, window, cx);
    let button = div()
        .id(held.id.clone())
        .touches(&held.touch)
        .track_focus(&held.focus.clone().tab_stop(usable))
        .role(Role::Button)
        .aria_label(label)
        .hint(hint)
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .h(look.control_md)
        .px(px(10.))
        .gap(px(7.))
        .border_1()
        .border_color(look.accent_border)
        .rounded(look.radius_md)
        .bg(ground)
        .text_color(ink)
        .sized(look.text_sm, &look)
        .weight(600.)
        .when(usable, |button| {
            button.cursor_pointer().on_click(move |_, _, cx| {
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
            })
        })
        .child(icon("refresh-cw", 14.).color(ink))
        .child(div().min_w(px(0.)).child(cut(label)));
    let id = held.id.clone();
    let opacity = if usable { 1. } else { DISABLED };
    let opacity = moving(
        &id,
        "opacity",
        opacity,
        look.duration_fast,
        EASE,
        window,
        cx,
    );
    let scale = if held.pressed() { 0.97 } else { 1. };
    let button = faded(ringed(button, &held, look.radius_md), opacity);
    let button = scaled(&id, scale, button, window, cx);
    Some(
        div()
            .mb(px(4.))
            .child(measured("sidebar-update", button))
            .into_any_element(),
    )
}
