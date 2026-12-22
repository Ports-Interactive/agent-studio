//! SegmentedChoice.svelte: a few choices side by side with one chosen, for a setting whose choices
//! are worth seeing at once.
use super::{Held, TextStyles, Touchable, icon, part, ringed};
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    App, Axis, BoxShadow, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window, base, point, prelude::*, px,
};
use std::rc::Rc;

/// One of a few choices.
#[derive(Clone)]
pub struct Segment {
    pub id: SharedString,
    pub name: SharedString,
    pub icon: Option<&'static str>,
}

impl Segment {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            icon: None,
        }
    }

    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }
}

type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    label: SharedString,
    options: Vec<Segment>,
    value: SharedString,
    on_change: Option<OnChange>,
}

pub fn segmented(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    options: Vec<Segment>,
    value: impl Into<SharedString>,
) -> Segmented {
    Segmented {
        id: id.into(),
        label: label.into(),
        options,
        value: value.into(),
        on_change: None,
    }
}

impl Segmented {
    pub fn on_change(
        mut self,
        on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let count = self.options.len();
        let segments: Vec<_> = self
            .options
            .into_iter()
            .enumerate()
            .map(|(at, option)| {
                let id = part(&self.id, option.id.clone());
                let held = Held::new(id, None, true, window, cx);
                let chosen = option.id == self.value;
                let color = if chosen || held.hovered() {
                    look.text
                } else {
                    look.text_muted
                };
                let background = if chosen {
                    look.surface_3
                } else {
                    look.surface_3.opacity(0.)
                };
                let color = fading(&held.id, "color", color, window, cx);
                let background = fading(&held.id, "background", background, window, cx);
                let raised = if chosen { 1. } else { 0. };
                let raised = moving(
                    &held.id,
                    "raised",
                    raised,
                    look.duration_fast,
                    EASE,
                    window,
                    cx,
                );
                let edge = BoxShadow {
                    color: look.border,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: true,
                };
                let shadows = look.shadow_sm.iter().cloned().chain([edge]);
                let shadows: Vec<_> = shadows
                    .map(|shadow| BoxShadow {
                        color: shadow.color.opacity(raised),
                        ..shadow
                    })
                    .collect();
                let on_change = self.on_change.clone();
                let segment = base::Radio::new(held.id.clone())
                    .checked(chosen)
                    .set_position(at + 1, count)
                    .track_focus(&held.focus)
                    .accessibility_label(option.name.clone())
                    .on_change(move |_, _, window, cx| {
                        if let Some(on_change) = &on_change {
                            on_change(&option.id, window, cx);
                        }
                    })
                    .touches(&held.touch)
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_h(look.control_px(26.))
                    .px(px(10.))
                    .py(px(3.))
                    .gap(px(6.))
                    .rounded(look.radius_sm)
                    .bg(background)
                    .when(raised > 0., |this| this.shadow(shadows))
                    .text_color(color)
                    .sized(look.text_sm, &look)
                    .weight(500.)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .children(option.icon.map(|name| icon(name, 14.).color(color)))
                    .child(option.name);
                ringed(segment, &held, look.radius_sm)
            })
            .collect();
        base::RadioGroup::new(self.id)
            .axis(Axis::Horizontal)
            .aria_label(self.label)
            .flex()
            .flex_none()
            .gap(px(2.))
            .p(px(2.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_md)
            .bg(look.hover)
            .children(segments)
    }
}
