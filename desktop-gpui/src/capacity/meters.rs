use super::*;
use pc::resources::Meter;
use pc::{Mark, MarkKind};

fn button(key: &str, name: impl Into<SharedString>, tip: impl Into<SharedString>) -> Stateful<Div> {
    let tip = tip.into();
    command(key.to_owned(), name, ButtonKind::Quiet)
        .size(control_px(34.))
        .rounded(radius(6.))
        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
}
fn rail(small: bool) -> Div {
    let d = div()
        .relative()
        .rounded_full()
        .overflow_hidden()
        .bg(rgba(token_rgba("meter-track")));
    if small {
        d.w(control_px(4.)).h(control_px(16.)).flex_none()
    } else {
        d.w_full().h(zoom_px(4.))
    }
}
fn track(m: &Meter, from: Option<&Meter>, small: bool, t: f32) -> Div {
    let length = |a: f64, b: f64| relative((a + (b - a) * f64::from(t)) as f32);
    let old = from.unwrap_or(m);
    let mut d = rail(small);
    for (n, (before, current)) in [(old.total, m.total), (old.studio, m.studio)]
        .into_iter()
        .enumerate()
    {
        let mut band = div().absolute().bottom_0().left_0().bg(if n == 0 {
            rgba(token_rgba("chart-rest"))
        } else {
            rgba(token_rgba("accent-strong"))
        });
        band = if small {
            band.w_full().h(length(before, current))
        } else {
            band.h_full().w(length(before, current))
        };
        d = d.child(band);
    }
    d
}
fn tracker(view: &Entity<Capacity>, wide: bool, w: &Window, cx: &App) -> Option<Stateful<Div>> {
    let s = view.read(cx);
    let style = s.state.style();
    let meters = &s.state.tracker().meters;
    if !s.desktop() || style == Style::Off || (wide != (style == Style::Bars)) {
        return None;
    }
    // Controls in the footer must stay put between pointer down and up.
    // Leave the tracks empty until the sampler supplies genuine readings.
    let labels = if meters.is_empty() {
        vec!["Reading…"]
    } else {
        meters.iter().map(|m| m.text.as_str()).collect::<Vec<_>>()
    };
    let text = labels.join("\n");
    let mut b = match style {
        Style::Button => {
            button("pc-resources", "Resources", text).child(icon("cpu", 17., palette().sub))
        }
        Style::Compact => button(
            "pc-resources",
            format!("Resources: {}", labels.join("; ")),
            text,
        )
        .gap(control_px(3.))
        .max_w(control_px(34.)),
        Style::Bars => command(
            "pc-resources",
            format!("Resources: {}", labels.join("; ")),
            ButtonKind::Quiet,
        )
        .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
        .w_full()
        .gap(zoom_px(10.))
        .px(zoom_px(8.))
        .pt(zoom_px(6.))
        .pb(zoom_px(7.))
        .mb(zoom_px(4.)),
        Style::Off => return None,
    };
    if style == Style::Compact && meters.is_empty() {
        b = b.children((0..3).map(|_| rail(true)));
    } else if style == Style::Bars && meters.is_empty() {
        b = b.child(
            col()
                .w_full()
                .gap(zoom_px(5.))
                .child(small("Reading…"))
                .child(rail(false)),
        );
    } else if style != Style::Button {
        let t = if cx.reduce_motion() || s.previous_meters.is_empty() {
            1.
        } else {
            (s.meters_at.elapsed().as_secs_f32() / 0.24).min(1.)
        };
        if t < 1. {
            w.request_animation_frame()
        }
        for meter in meters {
            let prev = s.previous_meters.iter().find(|m| m.kind == meter.kind);
            let bar = track(meter, prev, !wide, 1. - (1. - t).powi(3));
            b = if wide {
                b.child(
                    col()
                        .min_w_0()
                        .flex_1()
                        .gap(zoom_px(5.))
                        .child(
                            row()
                                .gap(zoom_px(4.))
                                .justify_between()
                                .child(small(meter.name).min_w_0().truncate())
                                .child(label(meter.value.clone(), 11., palette().sub).flex_none()),
                        )
                        .child(bar),
                )
            } else {
                b.child(bar)
            };
        }
    }
    Some(usable(b, "resources", view, cx, |s, w, cx| {
        s.show(Page::Resources, w, cx)
    }))
}
/// Full resource bars occupy a row above the sidebar tools.
pub fn meters(view: &Entity<Capacity>, w: &Window, cx: &App) -> Option<Stateful<Div>> {
    tracker(view, true, w, cx)
}

impl Capacity {
    /// Resource meters can sit above the footer or occupy a button in it.
    /// Compute the slots from the chosen style, independent of sample arrival.
    pub(crate) fn sidebar_tool_count(&self) -> usize {
        usize::from(self.available())
            + usize::from(self.desktop())
            + usize::from(
                self.desktop() && matches!(self.state.style(), Style::Compact | Style::Button),
            )
    }
}

pub fn footer(view: &Entity<Capacity>, width: Pixels, w: &Window, cx: &App) -> Option<Div> {
    let s = view.read(cx);
    if !s.available() {
        return None;
    }
    let p = palette();
    let info = &s.cards;
    let color = if info.measuring {
        p.accent_strong
    } else if info.busy {
        p.orange
    } else {
        p.sub
    };
    let gauge = marks::mark(
        MarkKind::Reserving,
        info.measuring.then_some(true),
        17.,
        color,
        s.motion && !cx.reduce_motion(),
    );
    let b = button("pc-reservations", info.title.clone(), info.title.clone())
        .max_w(width)
        .child(gauge)
        .when(info.busy, |d| {
            d.bg(rgba(token_rgba(if info.measuring {
                "accent-soft"
            } else {
                "warning-soft"
            })))
        });
    Some(
        row()
            .min_w_0()
            .gap(zoom_px(3.))
            .children(tracker(view, false, w, cx).map(|d| d.max_w(width)))
            .child(usable(b, "reservations", view, cx, |s, w, cx| {
                s.show(Page::Reservations, w, cx)
            })),
    )
}
pub fn shutdown(view: &Entity<Capacity>, width: Pixels, cx: &App) -> Option<Stateful<Div>> {
    let s = view.read(cx);
    if !s.desktop() {
        return None;
    }
    let active = s.watching();
    let b = button(
        "pc-power",
        "Shut down when chats finish",
        s.state.watch().title(),
    )
    .max_w(width)
    .aria_toggled(if active {
        Toggled::True
    } else {
        Toggled::False
    })
    .when(active, |d| d.bg(rgba(token_rgba("warning-soft"))))
    .child(icon(
        "power",
        17.,
        if active {
            palette().orange
        } else {
            palette().sub
        },
    ));
    Some(if s.state.watch().toggling() {
        unavailable(b)
    } else {
        usable(b, "power", view, cx, |s, w, cx| s.toggle(w, cx))
    })
}
pub fn settings(view: &Entity<Capacity>, cx: &App) -> Option<Div> {
    let s = view.read(cx);
    if !s.available() {
        return None;
    }
    let mut section = col().w_full().min_w_0().gap(zoom_px(14.)).child(
        row()
            .gap(zoom_px(8.))
            .child(icon("gauge", 18., palette().sub))
            .child(title("Reservations", 15., palette().txt)),
    );
    if s.state.settings().is_some() {
        section = section.child(
            col()
                .min_w_0()
                .w_full()
                .max_w(ui_px(320.))
                .gap(zoom_px(6.))
                .child(tone("Hold other chats after"))
                .child(
                    div()
                        .w_full()
                        .relative()
                        .children(s.at("settings"))
                        .child(s.picker.clone()),
                ),
        )
    }
    if let Some(error) = s.state.settings_error() {
        let retry = quiet("pc-settings-retry", "Retry").child("Retry");
        section = section.child(
            row()
                .gap(zoom_px(6.))
                .child(label(error.to_string(), 12., palette().orange))
                .child(usable(retry, "settings-retry", view, cx, |s, w, cx| {
                    s.state.read_settings();
                    s.sync_picker(cx);
                    s.flush(w, cx, true)
                })),
        )
    }
    Some(section)
}

fn inline_mark(mark: &Mark, motion: bool) -> AnyElement {
    let p = palette();
    let color = match mark.kind {
        MarkKind::Waiting => p.orange,
        MarkKind::Reserving if mark.measuring != Some(true) => p.orange,
        MarkKind::Turn => p.muted,
        _ => p.accent_strong,
    };
    marks::mark(
        mark.kind,
        (mark.kind == MarkKind::Reserving).then_some(mark.measuring.unwrap_or(false)),
        14.,
        color,
        motion,
    )
}
/// The envelope and the one winning broker mark are independent from a
/// chat's plan count, elapsed time and other activity. Expose all notes even
/// when a higher-priority state hides the broker mark (row-icon.ts).
#[derive(Default)]
pub struct Standing {
    pub mail: Option<AnyElement>,
    pub mark: Option<AnyElement>,
    pub notes: Vec<String>,
}

pub fn row_standing(
    view: &Entity<Capacity>,
    ids: &[&str],
    state: pc::RowState,
    cx: &App,
) -> Standing {
    let s = view.read(cx);
    if !s.available() {
        return Standing::default();
    }
    let marks = match ids {
        [] => return Standing::default(),
        [id] => std::borrow::Cow::Borrowed(s.marks(id)),
        _ => std::borrow::Cow::Owned(s.comparison(ids)),
    };
    let mut notes = ids
        .iter()
        .filter_map(|id| s.cards.chats.get(*id)?.unread.clone())
        .collect::<Vec<_>>();
    let moves = s.motion && !cx.reduce_motion();
    let mail = s.mail.envelope(&s.cards, ids, moves);
    notes.extend(marks.iter().map(|m| m.title.clone()));
    Standing {
        mail,
        mark: state.broker_mark(&marks).map(|m| inline_mark(m, moves)),
        notes,
    }
}
