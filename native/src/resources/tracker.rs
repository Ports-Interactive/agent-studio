//! This computer's CPU, memory and GPU at the sidebar's foot (ResourceTracker.svelte), as Settings →
//! Appearance has them: a row of bars with names and values, three slim meters among the buttons, or
//! a button alone. Each is all the computer does, with Agent Studio's part of it in the accent.
use super::words::{Meter, meters};
use crate::{
    look::{HasLook, Tokens},
    model::resources::Usage,
    motion::{fading, moving},
    ui::{Held, Hinted, TextStyles, Touchable, foot_button, icon, part, ringed, scaled},
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, ParentElement, RenderOnce, Styled, Window, base,
    div, prelude::*, px, relative,
};
use std::rc::Rc;

/// How the meters show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// A row of their own, with their names and values.
    Bars,
    /// Three slim meters that fill upwards, among the buttons.
    Compact,
    /// A button alone, whose hover text tells the numbers.
    Button,
}

#[derive(IntoElement)]
pub struct Tracker {
    pub usage: Rc<Usage>,
    pub style: Style,
}

/// What a meter is filled with: all that is used, and Agent Studio's part over it. Each glides to
/// where it is now.
fn filled(
    id: &ElementId,
    meter: &Meter,
    upwards: bool,
    look: &Tokens,
    window: &mut Window,
    cx: &mut App,
) -> [Div; 2] {
    let parts = [
        ("total", meter.total, look.chart_rest),
        ("studio", meter.studio, look.accent_strong),
    ];
    parts.map(|(name, share, color)| {
        let slow = look.duration_slow;
        let share = moving(id, name, share, slow, look.ease_out, window, cx);
        let filled = div().absolute().bottom_0().left_0().bg(color);
        // It ends as its track does where it reaches the end.
        let (round, full) = (px(2.), share > 0.97);
        match upwards {
            true => filled
                .w_full()
                .h(relative(share))
                .rounded_b(round)
                .when(full, |filled| filled.rounded_t(round)),
            false => filled
                .h_full()
                .w(relative(share))
                .rounded_l(round)
                .when(full, |filled| filled.rounded_r(round)),
        }
    })
}

impl Tracker {
    fn bars(&self, held: &Held, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let look = cx.look();
        let value = if held.hovered() {
            look.text
        } else {
            look.text_secondary
        };
        let meters = meters(&self.usage).into_iter();
        meters
            .map(|meter| {
                let id = part(&held.id, meter.id);
                let filled = filled(&id, &meter, false, &look, window, cx);
                let head = div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(px(4.))
                    .leading(1.)
                    .whitespace_nowrap()
                    .child(div().min_w(px(0.)).overflow_hidden().child(meter.name))
                    .child(
                        div()
                            .text_color(value)
                            .font_features(look.interface.with(&[("tnum", 1)]))
                            .child(meter.value),
                    );
                let track = div()
                    .relative()
                    .h(px(4.))
                    .rounded_full()
                    .bg(look.meter_track)
                    .overflow_hidden()
                    .children(filled);
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(head)
                    .child(track)
                    .into_any_element()
            })
            .collect()
    }

    fn compact(&self, held: &Held, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let look = cx.look();
        let meters = meters(&self.usage).into_iter();
        meters
            .map(|meter| {
                let id = part(&held.id, meter.id);
                let filled = filled(&id, &meter, true, &look, window, cx);
                div()
                    .relative()
                    .flex_none()
                    .w(look.control_px(4.))
                    .h(look.control_px(16.))
                    .rounded(px(2.))
                    .bg(look.meter_track)
                    .overflow_hidden()
                    .children(filled)
                    .into_any_element()
            })
            .collect()
    }
}

impl RenderOnce for Tracker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let says: Vec<String> = meters(&self.usage)
            .into_iter()
            .map(|meter| meter.says)
            .collect();
        let hint = says.join("\n");
        if self.style == Style::Button {
            let button = foot_button("resources-button", "Resources", |color| {
                icon("cpu", 17.).color(color).into_any_element()
            });
            let button = button.says(hint).on_click(|_, _, cx| super::open(cx));
            return button.into_any_element();
        }
        let held = Held::new("resources-meters", None, true, window, cx);
        let (ground, ink) = match held.hovered() {
            true => (look.hover, look.text),
            false => (gpui_kit::transparent_black(), look.text_muted),
        };
        let ground = fading(&held.id, "background", ground, window, cx);
        let ink = fading(&held.id, "color", ink, window, cx);
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .bg(ground)
            .cursor_pointer()
            .hint(hint)
            .accessibility_label(format!("Resources: {}", says.join("; ")))
            .on_click(|_, _, cx| super::open(cx));
        if self.style == Style::Bars {
            let bars = self.bars(&held, window, cx);
            let button = button
                .w_full()
                .flex()
                .gap(px(10.))
                .min_w(px(0.))
                .pt(px(6.))
                .px(px(8.))
                .pb(px(7.))
                .rounded(look.radius_md)
                .text_color(ink)
                .text_size(look.text_xs)
                .children(bars);
            let button = ringed(button, &held, look.radius_md);
            return div().w_full().mb(px(4.)).child(button).into_any_element();
        }
        let side = look.control_px(34.);
        let compact = self.compact(&held, window, cx);
        let button = button
            .flex()
            .items_center()
            .justify_center()
            .gap(look.control_px(3.))
            // As the buttons beside it, which share the row's width where it is short.
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(look.control_px(28.))
            .min_w(px(0.))
            .max_w(side)
            .h(side)
            .rounded(look.radius_sm)
            .children(compact);
        let gives = if held.pressed() { 0.93 } else { 1. };
        let id = held.id.clone();
        let button = ringed(button, &held, look.radius_sm);
        scaled(&id, gives, button, window, cx).into_any_element()
    }
}
