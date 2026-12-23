//! `.tabs` of the dialogs and the sidebar's modes: a few views with one shown, whose arrow keys
//! move along them.
use super::{DISABLED, Held, TextStyles, Touchable, part, ringed};
use crate::{
    look::HasLook,
    motion::{EASE, fading, moving},
};
use gpui_kit::{
    App, BoxShadow, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::*, px,
};
use std::rc::Rc;

type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// How tabs look.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TabStyle {
    /// In a tray, the shown one raised.
    #[default]
    Tray,
    /// As a tray, within a page's text.
    Small,
    /// Over a hairline, a line under the shown one.
    Line,
}

#[derive(IntoElement)]
pub struct Tabs {
    id: ElementId,
    label: SharedString,
    tabs: Vec<(SharedString, SharedString)>,
    value: SharedString,
    style: TabStyle,
    fill: bool,
    along: Option<Pixels>,
    off: Option<SharedString>,
    on_change: Option<OnChange>,
}

/// Tabs by their ids and names, `value` the one shown.
pub fn tabs(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tabs: Vec<(SharedString, SharedString)>,
    value: impl Into<SharedString>,
) -> Tabs {
    Tabs {
        id: id.into(),
        label: label.into(),
        tabs,
        value: value.into(),
        style: TabStyle::default(),
        fill: false,
        along: None,
        off: None,
        on_change: None,
    }
}

impl Tabs {
    pub fn style(mut self, style: TabStyle) -> Self {
        self.style = style;
        self
    }

    /// The room above and below each name, where that is not its style's own.
    pub fn along(mut self, along: Pixels) -> Self {
        self.along = Some(along);
        self
    }

    /// Shares the width they stand in between them, as the sidebar's do.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// The tab that has nothing to show now, which cannot be gone to.
    pub fn off(mut self, id: Option<impl Into<SharedString>>) -> Self {
        self.off = id.map(Into::into);
        self
    }

    pub fn on_change(
        mut self,
        on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

/// The tab a key moves to from `at`, around the ends.
fn stepped(key: &str, at: usize, count: usize) -> Option<usize> {
    Some(match key {
        _ if count == 0 => return None,
        "left" => (at + count - 1) % count,
        "right" => (at + 1) % count,
        "home" => 0,
        "end" => count - 1,
        _ => return None,
    })
}

impl RenderOnce for Tabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let style = self.style;
        let count = self.tabs.len();
        let ids: Vec<SharedString> = self.tabs.iter().map(|(id, _)| id.clone()).collect();
        let shown = ids.iter().position(|id| *id == self.value).unwrap_or(0);
        let off = ids.iter().position(|id| Some(id) == self.off.as_ref());
        let helds: Vec<Held> = ids
            .iter()
            .enumerate()
            .map(|(at, id)| {
                let id = part(&self.id, id.clone());
                Held::new(id, None, off != Some(at), window, cx)
            })
            .collect();
        let focuses: Rc<Vec<_>> = Rc::new(helds.iter().map(|held| held.focus.clone()).collect());
        let ids = Rc::new(ids);
        let rows: Vec<_> = helds
            .into_iter()
            .zip(self.tabs)
            .enumerate()
            .map(|(at, (held, (id, name)))| {
                let (chosen, is_off) = (at == shown, off == Some(at));
                // In a tray only the shown one stands out, whatever the pointer is on.
                let lit = style == TabStyle::Line && held.hovered();
                let color = match (is_off, chosen || lit) {
                    (true, _) => look.text_faint,
                    (_, true) => look.text,
                    _ => look.text_muted,
                };
                let color = fading(&held.id, "color", color, window, cx);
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
                let thumb = if chosen {
                    look.surface_3
                } else {
                    look.surface_3.opacity(0.)
                };
                let thumb = fading(&held.id, "background", thumb, window, cx);
                let shadows: Vec<BoxShadow> = look
                    .shadow_sm
                    .iter()
                    .map(|shadow| BoxShadow {
                        color: shadow.color.opacity(raised),
                        ..shadow.clone()
                    })
                    .collect();
                let on_change = self.on_change.clone();
                let pressed = on_change.clone();
                let (ids, focuses) = (ids.clone(), focuses.clone());
                let radius = match style {
                    TabStyle::Line => look.radius_xs,
                    _ => look.radius_sm,
                };
                let tab = div()
                    .id(held.id.clone())
                    .touches(&held.touch)
                    // One tab is a stop of the keyboard's, and the arrows go along the others.
                    .track_focus(&held.focus.clone().tab_stop(chosen))
                    .role(Role::Tab)
                    .aria_label(name.clone())
                    .aria_selected(chosen)
                    .aria_position_in_set(at + 1)
                    .aria_size_of_set(count)
                    .flex()
                    .map(|this| match self.fill {
                        true => this.flex_1().min_w(px(0.)),
                        false => this.flex_none(),
                    })
                    .items_center()
                    .justify_center()
                    .weight(500.)
                    .whitespace_nowrap()
                    .text_color(color)
                    .map(|this| match is_off {
                        true => this.cursor_not_allowed().opacity(DISABLED),
                        false => this.cursor_pointer(),
                    })
                    .map(|this| match style {
                        TabStyle::Tray => this
                            .px(px(12.))
                            .py(px(5.))
                            .rounded(radius)
                            .sized(look.text_sm, &look),
                        TabStyle::Small => this
                            .px(px(9.))
                            .py(px(3.))
                            .rounded(radius)
                            .sized(look.text_xs, &look),
                        TabStyle::Line => this
                            .px(px(8.))
                            .pt(px(9.))
                            .pb(px(10.))
                            .mb(px(-1.))
                            .border_b_2()
                            .border_color(look.accent.opacity(raised))
                            .sized(look.text_sm, &look),
                    })
                    .when_some(self.along, |this, along| this.py(along))
                    .when(style != TabStyle::Line, |this| {
                        this.bg(thumb).shadow(shadows)
                    })
                    .on_click(move |_, window, cx| {
                        if let Some(on_change) = pressed.as_ref().filter(|_| !is_off) {
                            on_change(&id, window, cx);
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let to = stepped(&event.keystroke.key, at, count);
                        let Some(to) = to.filter(|to| off != Some(*to)) else {
                            return;
                        };
                        focuses[to].focus(window, cx);
                        if let Some(on_change) = &on_change {
                            on_change(&ids[to], window, cx);
                        }
                        cx.stop_propagation();
                    })
                    .child(name);
                ringed(tab, &held, radius)
            })
            .collect();
        div()
            .id(self.id)
            .role(Role::TabList)
            .aria_label(self.label)
            .flex()
            .flex_none()
            .map(|this| match style {
                TabStyle::Line => this.gap(px(4.)).border_b_1().border_color(look.border),
                _ => this
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(look.radius_md)
                    .bg(look.hover),
            })
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_go_around_the_tabs() {
        assert_eq!(stepped("right", 2, 3), Some(0));
        assert_eq!(stepped("left", 0, 3), Some(2));
        assert_eq!(stepped("end", 0, 3), Some(2));
        assert_eq!(stepped("down", 0, 3), None);
        assert_eq!(stepped("right", 0, 0), None);
    }
}
