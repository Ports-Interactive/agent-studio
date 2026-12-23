//! The colors an account can have, as one radio group (`.account-palette`): the chosen one keeps a
//! ring in its own color.
use crate::{
    look::HasLook,
    model::account_colors::PALETTE,
    motion::{EASE, moving},
    ui::{DISABLED, Held, Hinted, Touchable, account_color, faded, part, ringed},
};
use gpui_kit::{
    App, Axis, BoxShadow, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window, base, point,
    prelude::*, px,
};
use std::rc::Rc;

type OnChange = Rc<dyn Fn(&'static str, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Palette {
    id: ElementId,
    chosen: SharedString,
    disabled: bool,
    on_change: OnChange,
}

/// The palette with `chosen` in it, a color by its name.
pub fn palette(
    id: impl Into<ElementId>,
    chosen: impl Into<SharedString>,
    disabled: bool,
    on_change: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> Palette {
    Palette {
        id: id.into(),
        chosen: chosen.into(),
        disabled,
        on_change: Rc::new(on_change),
    }
}

/// A color as the palette names it: Blue (`accountColorLabel`).
fn label(name: &str) -> String {
    let (first, rest) = name.split_at(1);
    format!("{}{rest}", first.to_uppercase())
}

fn ring(color: Hsla, wide: Pixels) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: wide,
        inset: false,
    }
}

impl RenderOnce for Palette {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let count = PALETTE.len();
        let mut stops: Vec<FocusHandle> = Vec::with_capacity(count);
        let swatches: Vec<_> = PALETTE
            .into_iter()
            .enumerate()
            .map(|(at, name)| {
                let held = Held::new(part(&self.id, name), None, !self.disabled, window, cx);
                stops.push(held.focus.clone());
                let color = account_color(Some(name), &look);
                let chosen = self.chosen == name;
                let mut share = |property, on: bool| {
                    let to = if on { 1. } else { 0. };
                    let over = look.duration_fast;
                    moving(&held.id, property, to, over, EASE, window, cx)
                };
                let chosen_by = share("chosen", chosen);
                let hovered_by = share("hovered", held.hovered() && !chosen);
                let mut rings = Vec::new();
                // The gap between it and its ring is drawn over the ring.
                if chosen_by > 0. {
                    rings.push(ring(color, px(4. * chosen_by)));
                    rings.push(ring(look.surface_overlay, px(2. * chosen_by)));
                }
                if hovered_by > 0. {
                    rings.push(ring(color.opacity(0.28 * hovered_by), px(3. * hovered_by)));
                }
                let on_change = self.on_change.clone();
                let swatch = base::Radio::new(held.id.clone())
                    .checked(chosen)
                    .disabled(self.disabled)
                    .set_position(at + 1, count)
                    .track_focus(&held.focus)
                    .accessibility_label(label(name))
                    .on_change(move |_, _, window, cx| on_change(name, window, cx))
                    .touches(&held.touch)
                    .flex_none()
                    .size(px(22.))
                    .rounded_full()
                    .bg(color)
                    .shadow(rings)
                    .hint(label(name))
                    .map(|this| match self.disabled {
                        true => this.cursor_not_allowed(),
                        false => this.cursor_pointer(),
                    });
                let swatch = ringed(swatch, &held, px(11.)).offset(px(5.));
                faded(swatch, if self.disabled { DISABLED } else { 1. })
            })
            .collect();
        let on_change = self.on_change;
        base::RadioGroup::new(self.id)
            .axis(Axis::Horizontal)
            .aria_label("Color")
            // Its arrow keys are the group's own; Home and End go to its ends.
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let to = match event.keystroke.key.as_str() {
                    "home" => 0,
                    "end" => count - 1,
                    _ => return,
                };
                stops[to].focus(window, cx);
                on_change(PALETTE[to], window, cx);
                cx.stop_propagation();
            })
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .p(px(2.))
            .children(swatches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_named_as_the_palette_shows_them() {
        assert_eq!(label("blue"), "Blue");
        assert_eq!(label("gray"), "Gray");
    }
}
