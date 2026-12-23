//! The time of a day, as 1.x's `<input type="time">` takes one: its hour and its minute are typed or
//! stepped apart, on a clock of twenty-four hours as everywhere in a workflow.
use crate::{
    look::HasLook,
    ui::{Touchable, field_box, glowing, icon, touch},
};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, Focusable, IntoElement, MouseButton,
    ParentElement, RenderOnce, Role, SharedString, Styled, Subscription, Window,
    base::{HourCycle, TimeField, TimeFieldEvent, TimeFieldState, TimePrecision},
    div,
    prelude::*,
    px, relative,
};
use std::rc::Rc;

type Chosen = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What the field keeps from frame to frame.
struct Kept {
    field: Entity<TimeFieldState>,
    /// The time it was given last.
    given: SharedString,
    chosen: Option<Chosen>,
    _heard: Subscription,
}

#[derive(IntoElement)]
pub struct Clock {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    chosen: Option<Chosen>,
}

/// The time `value`, `HH:MM`, named `label` for assistive technology.
pub fn clock(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
) -> Clock {
    Clock {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        chosen: None,
    }
}

impl Clock {
    pub fn on_change(mut self, chosen: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.chosen = Some(Rc::new(chosen));
        self
    }
}

/// The hour and the minute `HH:MM` says, or the day's start.
fn read(text: &str) -> (i8, i8) {
    let parts = text.split_once(':').and_then(|(hour, minute)| {
        let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
        ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some((hour, minute))
    });
    parts.unwrap_or_default()
}

fn written(field: &TimeFieldState) -> String {
    let time = field.time();
    format!("{:02}:{:02}", time.hour(), time.minute())
}

fn set(
    field: &mut TimeFieldState,
    text: &str,
    window: &mut Window,
    cx: &mut Context<TimeFieldState>,
) {
    let (hour, minute) = read(text);
    let time = field.time().with().hour(hour).minute(minute).build();
    if let Ok(time) = time {
        field.set_time(time, window, cx);
    }
}

impl Kept {
    fn hear(
        &mut self,
        field: &Entity<TimeFieldState>,
        _: &TimeFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let time = written(field.read(cx));
        if let Some(chosen) = self.chosen.clone().filter(|_| self.given != time) {
            chosen(&time, window, cx);
        }
    }
}

impl RenderOnce for Clock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let first = self.value.clone();
        let kept = window.use_keyed_state((self.id.clone(), "time"), cx, |window, cx| {
            let field = cx.new(|cx| {
                let mut field = TimeFieldState::new(window, cx)
                    .precision(TimePrecision::Minute)
                    .hour_cycle(HourCycle::H23);
                set(&mut field, &first, window, cx);
                field
            });
            let heard = cx.subscribe_in(&field, window, Kept::hear);
            Kept {
                field,
                given: first,
                chosen: None,
                _heard: heard,
            }
        });
        let field = kept.read(cx).field.clone();
        let changed = kept.update(cx, |kept, _| {
            kept.chosen = self.chosen;
            let changed = kept.given != self.value;
            kept.given = self.value.clone();
            changed
        });
        if changed && written(field.read(cx)) != self.value.as_ref() {
            field.update(cx, |field, cx| set(field, &self.value, window, cx));
        }
        let focus = field.focus_handle(cx);
        let focused = focus.is_focused(window);
        let (whole, glow) = field_box(&self.id, focused, false, window, cx);
        let touched = touch(&self.id, window, cx);
        let (selected, on) = (look.selection, look.text);
        let times = TimeField::new((self.id.clone(), "parts"), &field)
            .render_segment(move |part, state, _, _| {
                part.px(px(1.))
                    .rounded(px(2.))
                    .when(state.is_selected(), |part| part.bg(selected).text_color(on))
                    .into_any_element()
            })
            .flex()
            .flex_1()
            .items_center();
        let whole = whole
            .touches(&touched)
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .min_w(px(0.))
            .px(px(11.))
            .py(px(8.))
            .text_size(look.text_base)
            .line_height(relative(1.45))
            .font_features(look.interface.with(&[("tnum", 1)]))
            .text_color(look.text)
            .cursor_text()
            .role(Role::Group)
            .aria_label(self.label)
            // Beside its hour and its minute too.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focus.focus(window, cx)
            })
            .child(times)
            .child(
                div()
                    .flex_none()
                    .child(icon("clock", 14.).color(look.text_muted)),
            );
        glowing(&self.id, whole, glow, look.radius_md)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_reads_as_hours_and_minutes() {
        assert_eq!(read("08:05"), (8, 5));
        assert_eq!(read("23:59"), (23, 59));
        assert_eq!(read(""), (0, 0));
        assert_eq!(read("25:00"), (0, 0));
    }
}
