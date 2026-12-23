//! The line under the composer: the context and each limit, a bar each, side by side. Any of them
//! opens the details.
use super::Shown;
use crate::{
    format,
    look::HasLook,
    ui::{Held, Hinted, TextStyles, container_width, measured, part, ringed, spoken},
    usage::{
        figures::Figures,
        limits::percentage,
        meter::{Fill, Meter, Room},
        meter_bar::{Shares, meter_bar},
        pace::Tone,
        pressed::pressed,
        shown::{Limit, as_meter, bar_heading},
        state,
    },
};
use gpui_kit::{
    AnyElement, App, ElementId, Hsla, IntoElement, ParentElement, Role, SharedString, Styled,
    Window, div, prelude::*, px,
};

/// What the width of the line is kept as, which the details are as wide as.
pub const LINE: &str = "usage-line";

/// A count of tokens in the system's language.
pub fn tokens(count: f64) -> String {
    format::number(count, 0)
}

/// How full the context is, for its bar.
pub fn shares(context: &Meter) -> Shares {
    Shares {
        used: context.percent(),
        ..Shares::default()
    }
}

pub fn fill_color(room: &Room, cx: &App) -> Hsla {
    let look = cx.look();
    match room.tone() {
        Tone::Watch => look.warning,
        Tone::Danger => look.danger,
        _ => look.accent_strong,
    }
}

/// `123K / 1M`, or what is known of it.
fn context_value(context: &Meter) -> String {
    let short = |count: f64| format::compact(count);
    match (context.tokens, context.capacity) {
        (None, _) => "Not measured yet".into(),
        (Some(used), Some(capacity)) if context.percent().is_some() => {
            format!("{} / {}", short(used), short(capacity))
        }
        (Some(used), _) => format!("{} tokens", short(used)),
    }
}

fn context_title(context: &Meter, room: &Room) -> String {
    let (Some(used), Some(capacity), Some(percent)) =
        (context.tokens, context.capacity, context.percent())
    else {
        return context.missing.into();
    };
    let compacts = match context.compacts_at {
        Some(at) => format!("; compacts at {}", tokens(at)),
        None => String::new(),
    };
    format!(
        "{} of {} tokens used ({}){compacts}. {}. {}",
        tokens(used),
        tokens(capacity),
        percentage(percent),
        room.label,
        room.advice,
    )
}

/// The context's bar for assistive technology.
fn context_spoken(context: &Meter) -> String {
    let Some(used) = context.tokens else {
        return "Not measured yet".into();
    };
    let used = format!("{} tokens", tokens(used));
    match context.percent() {
        Some(percent) => format!("{used}, {} used", percentage(percent)),
        None => format!("{used}, capacity unknown"),
    }
}

/// One of the line's buttons, which shows or closes the details.
fn chip(
    name: SharedString,
    says: String,
    title: Option<String>,
    is_open: bool,
    inner: Vec<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id = part(&ElementId::from("usage"), name);
    let held = Held::new(id, None, true, window, cx);
    let button = pressed(&held, says, move |_, cx| {
        let usage = state::state(cx);
        usage.update(cx, |usage, cx| usage.show(!is_open, cx));
    })
    .aria_expanded(is_open)
    .flex()
    .flex_col()
    .items_stretch()
    .justify_center()
    .w_full()
    .min_w(px(0.))
    .min_h(px(34.))
    .gap(px(5.))
    .px(px(8.))
    .py(px(4.))
    .rounded(look.radius_md)
    .when(held.hovered(), |this| this.bg(look.hover))
    .sized(look.text_xs, &look)
    .when_some(title, |this, title| this.hint(title))
    .children(inner);
    let radius = look.radius_md;
    div()
        .flex_1()
        .min_w(px(0.))
        .child(ringed(button, &held, radius))
        .into_any_element()
}

fn context(shown: &Shown, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let (context, room) = (&shown.context, &shown.room);
    let warns = matches!(room.fill, Fill::Watch | Fill::Near | Fill::Full);
    let says = match room.fill {
        Fill::Unknown => context.missing,
        _ => room.label,
    };
    let value = div()
        .weight(500.)
        .figures(&look)
        .text_color(if warns {
            look.warning
        } else {
            look.text_secondary
        })
        .child(context_value(context));
    let name = div().text_color(look.text_muted).child("Context");
    let bar = meter_bar(shares(context), fill_color(room, cx)).compact();
    let meter = as_meter(
        div().w_full(),
        "context-meter",
        "Context used".into(),
        context.percent(),
        context_spoken(context),
    );
    let inner = vec![
        bar_heading(name, value, None, false).into_any_element(),
        meter
            .child(measured("usage/context/bar", bar))
            .into_any_element(),
    ];
    let title = context_title(context, room);
    let says = format!("Show context usage details. {says}");
    chip(
        "context".into(),
        says,
        Some(title),
        shown.open,
        inner,
        window,
        cx,
    )
}

fn limit(shown: &Shown, limit: &Limit, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let id = limit.window.id.clone();
    let label = limit.window.label.clone();
    let warns = limit.pace.tone().warns();
    let own = |name: &str| ElementId::from(SharedString::from(format!("usage/{id}/{name}")));
    let value = div()
        .weight(500.)
        .figures(&look)
        .text_color(if warns {
            look.warning
        } else {
            look.text_secondary
        })
        .child(limit.value());
    let name = div().text_color(look.text_muted).child(label.clone());
    let bar = limit.bar(cx).compact();
    let meter = as_meter(
        div().w_full(),
        own("meter"),
        format!("{label} limit used"),
        limit.used(),
        limit.bar_value(shown.now),
    )
    .when_some(limit.bar_title(shown.now), |this, title| this.hint(title));
    let inner = vec![
        bar_heading(name, value, limit.mark(own("pace"), cx), false).into_any_element(),
        meter
            .child(measured(own("bar").to_string(), bar))
            .into_any_element(),
    ];
    let says = format!("Show {label} usage details. {}", limit.pace.state.label());
    chip(
        id,
        says,
        limit.title(shown.now),
        shown.open,
        inner,
        window,
        cx,
    )
}

pub fn strip(shown: &Shown, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let mut chips = vec![context(shown, window, cx)];
    for one in &shown.limits {
        chips.push(limit(shown, one, window, cx));
    }
    let (_, watch) = container_width(&LINE.into(), window, cx);
    // Nearer one another in a narrow window.
    let apart = match window.viewport_size().width <= px(900.) {
        true => 4.,
        false => 6.,
    };
    let line = div()
        .relative()
        .flex()
        .items_end()
        .w_full()
        .gap(px(apart))
        .child(watch)
        .children(chips);
    let old = (shown.is_stale() && !shown.limits.is_empty()).then(|| {
        spoken("usage-old", "Last reported")
            .pl(px(8.))
            .sized(look.text_2xs, &look)
            .text_color(look.warning)
            .child("Last reported")
    });
    let panel = div()
        .id("usage")
        .role(Role::Region)
        .aria_label("Usage and context")
        .w_full()
        .min_w(px(0.))
        .mt(px(8.))
        .child(line)
        .children(old);
    measured("usage", panel).into_any_element()
}
