//! Shared compact rows, disclosures, reading regions and labels.
use super::{
    View,
    groups::Outcome,
    state::{Flag, Scope},
};
use crate::{
    appearance::*,
    controls::{ButtonKind, command},
};
use gpui_kit::{
    base::{ScrollableMask, Scrollbar, SelectableText},
    component::tooltip::Tooltip,
    prelude::FluentBuilder as _,
    *,
};

pub(super) fn body() -> Div {
    col()
        .min_w_0()
        .w_full()
        .flex_none()
        .font_family(interface_font())
        .text_size(ui_px(12.))
        .line_height(ui_px(18.))
        .text_color(rgb(palette().sub))
}
pub(super) fn line(text: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(text.into())
}
pub(super) fn small(text: impl Into<SharedString>) -> Div {
    line(text)
        .text_size(ui_px(11.))
        .line_height(ui_px(16.))
        .text_color(rgb(palette().muted))
}
pub(super) fn note(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .max_w_full()
        .text_size(ui_px(12.))
        .line_height(ui_px(18.))
        .text_color(rgb(palette().muted))
        .child(text.into())
}
pub(super) fn plain(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .max_w_full()
        .child(SelectableText::new(id, text))
}
pub(super) fn button(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    command(id, name, ButtonKind::Quiet)
        .min_h(control_px(if touch_controls() { 36. } else { 24. }))
        .gap(zoom_px(5.))
        .px(zoom_px(6.))
        .py(zoom_px(2.))
        .text_size(ui_px(12.))
        .line_height(ui_px(17.))
}
// Only the action that expands the file list has a bordered surface.
fn action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    key: &Flag,
) -> Stateful<Div> {
    if matches!(key, Flag::List(..)) {
        command(id, label, ButtonKind::QuietBorder)
            .gap(zoom_px(5.))
            .mt(zoom_px(2.))
            .px(zoom_px(10.))
            .py(zoom_px(5.))
            .min_h(control_px(if touch_controls() { 30. } else { 24. }))
            .text_size(ui_px(11.))
            .line_height(ui_px(14.))
            .font_weight(FontWeight::MEDIUM)
            .rounded(radius(6.))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .bg(rgb(palette().layer))
    } else {
        button(id, label)
    }
}

pub(super) fn disclosure(expanded: bool) -> Svg {
    icon(
        if expanded {
            "chevron-up"
        } else {
            "chevron-down"
        },
        13.,
        palette().muted,
    )
}
pub(super) fn status(current: Outcome, motion: bool, live: bool, label: Option<String>) -> Div {
    let p = palette();
    let color = if current.failure() {
        token("danger")
    } else if current == Outcome::Running {
        p.accent_strong
    } else if current == Outcome::Complete {
        p.green
    } else {
        p.muted
    };
    let title = label.unwrap_or_else(|| current.label().to_owned());
    let text = match current {
        Outcome::Complete => false,
        Outcome::Running | Outcome::Background | Outcome::Left => !live,
        _ => true,
    };
    row()
        .min_w_0()
        .gap(zoom_px(4.))
        .text_size(ui_px(11.))
        .line_height(ui_px(16.))
        .text_color(rgb(color))
        .child(match current {
            Outcome::Running => spinning(motion, color),
            Outcome::Complete => icon("check", 13., color),
            Outcome::Background | Outcome::Left => icon("layers", 13., color),
            _ => icon("circle-alert", 13., color),
        })
        .when(text, |r| r.child(line(title)))
}
pub(super) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut result = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    result
}
pub(super) fn show_hint(button: Stateful<Div>, hint: Option<String>) -> Stateful<Div> {
    button.when_some(hint.filter(|s| !s.is_empty()), |button, hint| {
        button.tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
    })
}
pub(super) fn scroll(
    id: SharedString,
    label: &'static str,
    content: Div,
    height: Option<Pixels>,
    reader: Option<&crate::scroll::Reader>,
    w: &mut Window,
    cx: &mut App,
) -> Div {
    let state = w.use_keyed_state(id.clone(), cx, |_, _| ScrollHandle::default());
    let scroll = state.read(cx).clone();
    scroll_area(id, label, content, height, scroll, Role::Group, reader)
}
pub(super) fn scroll_area(
    id: SharedString,
    label: impl Into<SharedString>,
    content: Div,
    height: Option<Pixels>,
    scroll: ScrollHandle,
    role: Role,
    reader: Option<&crate::scroll::Reader>,
) -> Div {
    let reader = reader.cloned();
    let mut area = div()
        .id(id)
        .role(role)
        .aria_label(label)
        .tab_index(0)
        .w_full()
        .min_w_0()
        .track_scroll(&scroll)
        .overflow_x_scroll()
        .when_some(height, |d, h| d.max_h(h).overflow_y_scroll())
        .child(content)
        .relative();
    let keys = scroll.clone();
    area = area.on_key_down(move |event, _, cx| {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let mut pos = keys.offset();
        let end = keys.max_offset();
        let page = keys.bounds().size.height.max(zoom_px(30.));
        match event.keystroke.key.as_str() {
            "left" => pos.x += zoom_px(36.),
            "right" => pos.x -= zoom_px(36.),
            "down" => pos.y -= zoom_px(36.),
            "up" => pos.y += zoom_px(36.),
            "pagedown" => pos.y -= page,
            "pageup" => pos.y += page,
            "home" => pos = Point::default(),
            "end" => pos.y = -end.y,
            _ => return,
        }
        pos.x = pos.x.clamp(-end.x, px(0.));
        pos.y = pos.y.clamp(-end.y, px(0.));
        let exposed = match event.keystroke.key.as_str() {
            "down" | "pagedown" | "end" => Some(true),
            "up" | "pageup" | "home" => Some(false),
            _ => None,
        }
        .is_some_and(|end| {
            reader
                .as_ref()
                .is_some_and(|r| r.expose_child(keys.bounds(), end))
        });
        if keys.offset() != pos || exposed {
            keys.set_offset(pos);
            cx.stop_propagation();
            cx.refresh_windows();
        }
    });
    div()
        .relative()
        .min_w_0()
        .w_full()
        .overflow_hidden()
        .child(area)
        .children(crate::controls::pan::horizontal(&scroll))
        .child(ScrollableMask::new(Axis::Horizontal, &scroll))
        .child(Scrollbar::horizontal(&scroll))
        .when(height.is_some(), |d| d.child(Scrollbar::vertical(&scroll)))
}
impl View<'_, '_> {
    pub(super) fn action(
        &self,
        key: Flag,
        label: impl Into<SharedString>,
        expanded: bool,
    ) -> Stateful<Div> {
        let scope = self.scope.clone();
        let id = SharedString::from(scope.id(&format!("{key:?}")));
        action_button(id.clone(), label, &key)
            .relative()
            .children(
                self.history
                    .reading(&scope)
                    .map(|reader| reader.marks.part(id.clone())),
            )
            .aria_expanded(expanded)
            .children(self.history.mark(&scope, &key))
            .on_click(self.cx.listener(move |state, _, _, cx| {
                cx.stop_propagation();
                if let Some(reader) = state.reading(&scope) {
                    reader.hold_from(Some((&id, None)));
                }
                state.toggle(&scope, key.clone(), cx);
            }))
    }
    pub(super) fn agent_button(&self, message: &str, id: &str, name: &str) -> Stateful<Div> {
        let mut scope = Scope::reply(&self.chat.id, message);
        scope.agent = Some(id.into());
        let selected = self.active() == Some(&scope);
        button(SharedString::from(scope.id("open")), format!("Open {name}"))
            .children(self.history.mark(&scope, "Agent"))
            .aria_expanded(selected)
            .justify_start()
            .w_full()
            .gap(zoom_px(9.))
            .px(zoom_px(8.))
            .py(zoom_px(6.))
            .when(selected, |r| r.bg(rgba(token_rgba("selected"))))
            .tooltip(|w, cx| {
                Tooltip::new("Open this sub-agent’s conversation beside the chat").build(w, cx)
            })
            .on_click(self.cx.listener(move |state, _, _, cx| {
                cx.stop_propagation();
                state.open(scope.clone(), cx);
            }))
    }
}

#[cfg(test)]
mod tests {
    // Build the actual long-list action. GPUI checks duplicate interaction
    // registrations when constructing a button in debug builds.
    #[test]
    fn one_pointer_style_for_the_file_list_disclosure() {
        for memory in [false, true] {
            for all in [false, true] {
                let _button = super::action_button(
                    "list",
                    "Show all 7 files",
                    &super::Flag::List(memory, all),
                );
            }
        }
    }
}
