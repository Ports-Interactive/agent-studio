//! ValueSlider.svelte: a value along a line, which fills from its middle or shows the hues.
use super::{Held, Touchable, measure, name_of, shows_focus};
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    App, Bounds, BoxShadow, DispatchPhase, ElementId, Hsla, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, hsla,
    linear_color_stop, linear_gradient, point, prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

type OnChange = Rc<dyn Fn(f64, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct ValueSlider {
    id: ElementId,
    label: SharedString,
    value: f64,
    least: f64,
    most: f64,
    step: f64,
    value_text: SharedString,
    hue: Option<Hsla>,
    on_change: Option<OnChange>,
}

/// A slider from `least` to `most` in steps of `step`, whose value reads as `value_text`.
pub fn value_slider(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: f64,
    [least, most, step]: [f64; 3],
    value_text: impl Into<SharedString>,
) -> ValueSlider {
    ValueSlider {
        id: id.into(),
        label: label.into(),
        value,
        least,
        most,
        step,
        value_text: value_text.into(),
        hue: None,
        on_change: None,
    }
}

impl ValueSlider {
    /// Shows the hues along the line, and the thumb in `color`.
    pub fn hue(mut self, color: Hsla) -> Self {
        self.hue = Some(color);
        self
    }

    pub fn on_change(mut self, on_change: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

/// The thumb's width, whose middle stands on the value.
const THUMB: f32 = 16.;

/// The value a press at `x` of a slider `wide` names, on its steps.
pub fn value_at(x: f32, wide: f32, [least, most, step]: [f64; 3]) -> f64 {
    let share = ((x - THUMB / 2.) / (wide - THUMB).max(1.)).clamp(0., 1.) as f64;
    on_step(least + share * (most - least), [least, most, step])
}

fn on_step(value: f64, [least, most, step]: [f64; 3]) -> f64 {
    let stepped = least + ((value - least) / step).round() * step;
    stepped.clamp(least, most)
}

/// The value a key moves to, as a native range input's.
pub fn value_after(key: &str, value: f64, [least, most, step]: [f64; 3]) -> Option<f64> {
    let page = ((most - least) / 10.).max(step);
    let to = match key {
        "left" | "down" => value - step,
        "right" | "up" => value + step,
        "pagedown" => value - page,
        "pageup" => value + page,
        "home" => least,
        "end" => most,
        _ => return None,
    };
    Some(on_step(to, [least, most, step]))
}

impl RenderOnce for ValueSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, true, window, cx);
        let range = [self.least, self.most, self.step];
        let (value, hue) = (self.value, self.hue);
        let share = ((value - self.least) / (self.most - self.least)).clamp(0., 1.) as f32;
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let dragged = window.use_keyed_state((held.id.clone(), "dragged"), cx, |_, _| false);
        let is_dragged = *dragged.read(cx);
        let grown = if held.hovered() || is_dragged {
            1.1
        } else {
            1.
        };
        let grown = moving(
            &held.id,
            "thumb",
            grown,
            look.duration_fast,
            look.ease_out,
            window,
            cx,
        );
        let focused = if shows_focus(&held.focus, window) {
            1.
        } else {
            0.
        };
        let focused = moving(
            &held.id,
            "ring",
            focused,
            look.duration_fast,
            EASE,
            window,
            cx,
        );

        let line = match hue {
            Some(_) => div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(6.))
                .h(px(12.))
                .flex()
                .child(
                    div()
                        .h_full()
                        .w(px(THUMB / 2.))
                        .rounded_l(px(6.))
                        .bg(hsla(0., 1., 0.5, 1.)),
                )
                .children((0..6).map(|sixth| {
                    let stop = |at: usize| hsla(at as f32 / 6., 1., 0.5, 1.);
                    div().h_full().flex_1().bg(linear_gradient(
                        90.,
                        linear_color_stop(stop(sixth), 0.),
                        linear_color_stop(stop(sixth + 1), 1.),
                    ))
                }))
                .child(
                    div()
                        .h_full()
                        .w(px(THUMB / 2.))
                        .rounded_r(px(6.))
                        .bg(hsla(1., 1., 0.5, 1.)),
                ),
            None => div()
                .absolute()
                .left(px(THUMB / 2.))
                .right(px(THUMB / 2.))
                .top(px(10.))
                .h(px(4.))
                .rounded(px(2.))
                .bg(look.border_strong),
        };
        let filled = {
            let (from, to) = (share.min(0.5), share.max(0.5));
            let color = look.accent_strong;
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let wide = bounds.size.width - px(THUMB);
                    let left = bounds.left() + px(THUMB / 2.) + wide * from;
                    let filled = Bounds::from_corners(
                        point(left, bounds.top() + px(10.)),
                        point(left + wide * (to - from), bounds.top() + px(14.)),
                    );
                    window.paint_quad(gpui_kit::fill(filled, color));
                },
            )
            .absolute()
            .size_full()
        };
        let ring = |spread: f32, color: Hsla| BoxShadow {
            color: color.opacity(focused),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(spread),
            inset: false,
        };
        let mut shadows = Vec::new();
        if focused > 0. {
            shadows.push(ring(4., look.focus_ring));
            shadows.push(ring(2., look.surface_overlay));
        } else if hue.is_some() {
            shadows = look.shadow_md.clone();
        }
        let thumb = {
            let color = hue.unwrap_or(look.accent_strong);
            let edge = look.on_solid;
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let middle = point(
                        bounds.left() + px(THUMB / 2.) + (bounds.size.width - px(THUMB)) * share,
                        bounds.center().y,
                    );
                    let half = px(THUMB / 2. * grown);
                    let circle = Bounds::from_corners(
                        middle - point(half, half),
                        middle + point(half, half),
                    );
                    let radii = gpui_kit::Corners::all(half);
                    window.paint_drop_shadows(circle, radii, &shadows);
                    let thumb = gpui_kit::fill(circle, color).corner_radii(radii);
                    window.paint_quad(match hue {
                        Some(_) => thumb.border_widths(px(2. * grown)).border_color(edge),
                        None => thumb,
                    });
                },
            )
            .absolute()
            .size_full()
        };
        let on_change = self.on_change;
        let change = {
            let on_change = on_change.clone();
            move |next: f64, window: &mut Window, cx: &mut App| {
                if next != value
                    && let Some(on_change) = &on_change
                {
                    on_change(next, window, cx);
                }
            }
        };
        let tracked = {
            let (bounds, change, dragged) = (bounds.clone(), change.clone(), dragged.clone());
            let id = held.id.clone();
            canvas(
                move |area, _, cx| {
                    bounds.set(area);
                    measure(|| name_of(&id), area, cx);
                },
                move |area, _, window, _| {
                    if !is_dragged {
                        return;
                    }
                    // A drag follows the pointer wherever it goes, until it lets go.
                    let (change, moving) = (change.clone(), dragged.clone());
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture && *moving.read(cx) {
                            let x = (event.position.x - area.left()).as_f32();
                            change(value_at(x, area.size.width.as_f32(), range), window, cx);
                            cx.stop_propagation();
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture {
                            dragged.update(cx, |dragged, cx| {
                                *dragged = false;
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };
        let pressed = change.clone();
        let _ = fading;
        div()
            .id(held.id.clone())
            .touches(&held.touch)
            .track_focus(&held.focus.clone().tab_stop(true))
            .role(Role::Slider)
            .aria_label(self.label)
            .aria_value(self.value_text)
            .aria_numeric_value(value)
            .aria_min_numeric_value(self.least)
            .aria_max_numeric_value(self.most)
            .aria_numeric_value_step(self.step)
            .relative()
            .flex_1()
            .min_w(px(72.))
            .h(px(24.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    let area = bounds.get();
                    let x = (event.position.x - area.left()).as_f32();
                    pressed(value_at(x, area.size.width.as_f32(), range), window, cx);
                    dragged.update(cx, |dragged, cx| {
                        *dragged = true;
                        cx.notify();
                    });
                },
            )
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if let Some(next) = value_after(&event.keystroke.key, value, range) {
                    change(next, window, cx);
                    cx.stop_propagation();
                }
            })
            .child(line)
            .when(hue.is_none(), |this| {
                let middle = div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(7.))
                    .h(px(10.))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w(px(2.))
                            .h_full()
                            .rounded(px(1.))
                            .bg(look.border_hover),
                    );
                this.child(filled).child(middle)
            })
            .child(thumb)
            .child(tracked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_and_a_key_land_on_the_steps() {
        let range = [-100., 100., 5.];
        assert_eq!(value_at(8., 216., range), -100.);
        assert_eq!(value_at(108., 216., range), 0.);
        assert_eq!(value_at(111., 216., range), 5.);
        assert_eq!(value_at(500., 216., range), 100.);
        assert_eq!(value_after("left", 0., range), Some(-5.));
        assert_eq!(value_after("pageup", 90., range), Some(100.));
        assert_eq!(value_after("home", 90., range), Some(-100.));
        assert_eq!(value_after("a", 90., range), None);
    }
}
