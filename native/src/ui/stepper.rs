//! NumberStepper.svelte: a number to step or to type. The buttons and the arrow keys step it, and
//! what is typed applies once it is whole, on Enter or when the field is left.
use super::{
    Held, Touchable,
    field::{editing, field_box, glowing},
    icon, part, ringed,
};
use crate::{look::HasLook, motion::fading};
use gpui_kit::{
    App, ElementId, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled,
    Subscription, TextAlign, Window, base,
    base::input::{InputAccessibility, InputEvent, InputState},
    prelude::*,
};
use std::rc::Rc;

type OnChange = Rc<dyn Fn(f64, &mut Window, &mut App)>;
type Step = Rc<dyn Fn(f64, bool) -> f64>;

#[derive(IntoElement)]
pub struct Stepper {
    id: ElementId,
    label: SharedString,
    value: f64,
    least: f64,
    most: f64,
    precision: f64,
    unit: SharedString,
    step: Step,
    on_change: Option<OnChange>,
}

pub fn stepper(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: f64,
    [least, most]: [f64; 2],
) -> Stepper {
    Stepper {
        id: id.into(),
        label: label.into(),
        value,
        least,
        most,
        precision: 1.,
        unit: SharedString::default(),
        step: Rc::new(whole_step),
        on_change: None,
    }
}

/// The next whole number up or down.
fn whole_step(from: f64, up: bool) -> f64 {
    match up {
        true => (from + 1e-6).floor() + 1.,
        false => (from - 1e-6).ceil() - 1.,
    }
}

impl Stepper {
    /// What a typed number is rounded to, 1 unless told otherwise.
    pub fn precision(mut self, precision: f64) -> Self {
        self.precision = precision;
        self
    }

    /// Written after the number, such as %.
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    /// Where a step up or down goes: the next whole number unless told otherwise.
    pub fn step(mut self, step: impl Fn(f64, bool) -> f64 + 'static) -> Self {
        self.step = Rc::new(step);
        self
    }

    pub fn on_change(mut self, on_change: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

/// Takes what was typed.
type Apply = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What is typed, until it applies, beside the value the field showed last.
struct Typing {
    input: Entity<InputState>,
    shown: SharedString,
    apply: Apply,
    _left: Subscription,
}

/// A number without a tail of floating point.
pub fn tidy(number: f64) -> f64 {
    (number * 1e4).round() / 1e4
}

/// The number `text` says, rounded to `precision`, or none.
fn typed(text: &str, unit: &str, precision: f64) -> Option<f64> {
    let text = text.replacen(unit, "", 1).replacen(',', ".", 1);
    let number: f64 = text.trim().parse().ok()?;
    number
        .is_finite()
        .then(|| (number / precision).round() * precision)
}

impl RenderOnce for Stepper {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (value, least, most) = (self.value, self.least, self.most);
        let shown: SharedString = format!("{}{}", tidy(value), self.unit).into();
        let change: OnChange = {
            let on_change = self.on_change;
            Rc::new(move |next, window, cx| {
                let next = tidy(next.clamp(least, most));
                if next != value
                    && let Some(on_change) = &on_change
                {
                    on_change(next, window, cx);
                }
            })
        };
        let apply: Apply = {
            let (change, unit, precision) = (change.clone(), self.unit.clone(), self.precision);
            Rc::new(move |text, window, cx| {
                if let Some(number) = typed(text, &unit, precision) {
                    change(number, window, cx);
                }
            })
        };
        let first = shown.clone();
        let applies = apply.clone();
        let typing = window.use_keyed_state((self.id.clone(), "typing"), cx, |window, cx| {
            let input = cx.new(|cx| {
                let mut input = InputState::new(window, cx).default_value(first.clone());
                input.set_text_align(TextAlign::Center, cx);
                input
            });
            let left = cx.subscribe_in(
                &input,
                window,
                |this: &mut Typing, input, event, window, cx| {
                    if matches!(event, InputEvent::Blur) {
                        let text = input.read(cx).value();
                        if text != this.shown {
                            let apply = this.apply.clone();
                            // Whatever was typed gives way to the number it came to.
                            this.shown = SharedString::default();
                            apply(&text, window, cx);
                        }
                        cx.notify();
                    }
                },
            );
            Typing {
                input,
                shown: first,
                apply: applies,
                _left: left,
            }
        });
        let input = typing.read(cx).input.clone();
        let named = InputAccessibility::new(Some(Role::SpinButton));
        let named = named.with_label(Some(self.label.clone()));
        input.update(cx, |input, _| input.set_accessibility(named));
        typing.update(cx, |typing, _| typing.apply = apply);
        // Another number shows at once, whatever was typed before it.
        if typing.read(cx).shown != shown {
            typing.update(cx, |typing, _| typing.shown = shown.clone());
            let next = shown.clone();
            input.update(cx, |input, cx| input.set_value(next, window, cx));
        }
        let focus = input.focus_handle(cx);
        let focused = focus.is_focused(window);
        let was = window.use_keyed_state((self.id.clone(), "focused"), cx, |_, _| false);
        if focused != *was.read(cx) {
            was.update(cx, |was, _| *was = focused);
            if focused {
                input.update(cx, |input, cx| input.select_all(window, cx));
            }
        }

        let step = self.step;
        let steps = |up: bool| {
            let (step, change) = (step.clone(), change.clone());
            move |window: &mut Window, cx: &mut App| change(step(value, up), window, cx)
        };
        let name = self.label.to_lowercase();
        let button = |up: bool, window: &mut Window, cx: &mut App| {
            let usable = if up { value < most } else { value > least };
            let (glyph, word) = if up {
                ("plus", "Increase")
            } else {
                ("minus", "Decrease")
            };
            let held = Held::new(part(&self.id, glyph), None, usable, window, cx);
            let color = if held.hovered() {
                look.text
            } else {
                look.text_muted
            };
            let color = fading(&held.id, "color", color, window, cx);
            let go = steps(up);
            let button = base::Button::new(held.id.clone())
                .disabled(!usable)
                .tab_stop(usable)
                .track_focus(&held.focus)
                .accessibility_label(format!("{word} {name}"))
                .on_click(move |_, window, cx| go(window, cx))
                .touches(&held.touch)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(look.control_px(28.))
                .when(usable, |this| this.cursor_pointer())
                .when(!usable, |this| this.cursor_not_allowed().opacity(0.35))
                .child(icon(glyph, 14.).color(color));
            ringed(button, &held, look.radius_sm)
        };
        let less = button(false, window, cx);
        let more = button(true, window, cx);
        let (up, down) = (steps(true), steps(false));
        let enter = {
            let (typing, input) = (typing.clone(), input.clone());
            move |window: &mut Window, cx: &mut App| {
                let text = input.read(cx).value();
                let apply = typing.read(cx).apply.clone();
                typing.update(cx, |typing, _| typing.shown = SharedString::default());
                apply(&text, window, cx);
                typing.update(cx, |_, cx| cx.notify());
            }
        };
        let (whole, glow) = field_box(&self.id, focused, false, window, cx);
        let whole = whole
            .role(Role::Group)
            .aria_label(self.label)
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "up" => up(window, cx),
                    "down" => down(window, cx),
                    "enter" => enter(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            })
            .flex()
            .flex_none()
            .items_stretch()
            .h(look.control_lg)
            .child(less)
            .child(
                editing(&input, look.text_base, cx)
                    .flex_none()
                    .flex()
                    .items_center()
                    .w(look.text_px(40.))
                    .line_height(look.line(look.text_base))
                    .font_features(look.interface.with(&[("tnum", 1)])),
            )
            .child(more);
        glowing(&self.id, whole, glow, look.radius_md)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_as_it_is_typed_and_stepped_to_whole_ones() {
        assert_eq!(typed("12,5 %", "%", 0.5), Some(12.5));
        assert_eq!(typed(" 13.7", "", 1.), Some(14.));
        assert_eq!(typed("", "", 1.), None);
        assert_eq!(typed("a", "", 1.), None);
        assert_eq!(whole_step(12.5, true), 13.);
        assert_eq!(whole_step(13., true), 14.);
        assert_eq!(whole_step(12.5, false), 12.);
        assert_eq!(whole_step(12., false), 11.);
        assert_eq!(tidy(0.1 + 0.2), 0.3);
    }
}
