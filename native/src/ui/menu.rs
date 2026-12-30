//! ConversationContextMenu.svelte: actions that open at the pointer or a button, and Esc, a press
//! elsewhere or a choice closes.
use super::{Held, Hinted, TextStyles, Touchable, faded, icon, layered, measure, name_of, part};
use crate::{
    look::HasLook,
    motion::{entering, fading},
};
use agent_studio_markup::stays_out_of_view;
use gpui_kit::base::{POPUP_PRIORITY, layer_priority};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ElementId, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Point, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, prelude::*, px, size,
};
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// An action of a menu.
#[derive(Clone)]
pub struct Item {
    pub id: SharedString,
    pub name: SharedString,
    pub icon: &'static str,
    pub danger: bool,
    pub disabled: bool,
    /// Said on hover: what choosing it does, or why it cannot be chosen.
    pub hint: Option<SharedString>,
    act: Act,
}

impl Item {
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        icon: &'static str,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            icon,
            danger: false,
            disabled: false,
            hint: None,
            act: Rc::new(act),
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// An open menu: where it opened, and the item the keyboard stands on, which shows once a key is
/// used.
pub struct Menu {
    at: Point<Pixels>,
    focus: FocusHandle,
    before: Option<FocusHandle>,
    current: Option<usize>,
}

impl Menu {
    /// Opens a menu at `at` that takes the keyboard's focus, and gives it back as it closes.
    pub fn open(at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Self {
        let focus = cx.focus_handle();
        let before = window.focused(cx);
        focus.focus(window, cx);
        Self {
            at,
            focus,
            before,
            current: None,
        }
    }

    /// Gives focus back to what had it, unless what was chosen takes it.
    fn give_back(&self, window: &mut Window) {
        let before = self.before.clone();
        let focus = self.focus.clone();
        window.on_next_frame(move |window, cx| {
            let taken = window.focused(cx).is_some_and(|focused| focused != focus);
            if let Some(before) = &before
                && !taken
            {
                stays_out_of_view(before, window, cx);
                before.focus(window, cx);
            }
        });
    }
}

/// How much of an item shows while it cannot be used.
const DISABLED: f32 = 0.45;

#[derive(IntoElement)]
pub struct MenuView {
    id: ElementId,
    label: SharedString,
    menu: Entity<Menu>,
    items: Vec<Item>,
    close: Act,
}

/// `menu` with `items`; `close` takes it away.
pub fn menu(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    menu: &Entity<Menu>,
    items: Vec<Item>,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> MenuView {
    MenuView {
        id: id.into(),
        label: label.into(),
        menu: menu.clone(),
        items,
        close: Rc::new(close),
    }
}

/// Where a pointer at `at` opens a menu: a page is told of whole pixels alone.
pub fn pointed(at: Point<Pixels>) -> Point<Pixels> {
    at.map(|at| at.floor())
}

/// Whether a menu was asked for from the keyboard.
pub fn asks_menu(event: &KeyDownEvent) -> bool {
    let key = &event.keystroke;
    key.key == "menu" || (key.key == "f10" && key.modifiers.shift)
}

/// The item a key moves to from `at`, past those that cannot be used.
pub fn stepped(key: &str, at: Option<usize>, usable: &[bool]) -> Option<usize> {
    let count = usable.len();
    let around = |from: usize, step: usize| {
        (0..count)
            .map(|taken| (from + taken * step) % count)
            .find(|at| usable[*at])
    };
    if count == 0 {
        return None;
    }
    match key {
        "down" => around(at.map_or(0, |at| at + 1), 1),
        "up" => around(at.map_or(count - 1, |at| at + count - 1), count - 1),
        "home" => around(0, 1),
        "end" => around(count - 1, count - 1),
        _ => None,
    }
}

impl RenderOnce for MenuView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (at, focus, current) = {
            let menu = self.menu.read(cx);
            (menu.at, menu.focus.clone(), menu.current)
        };
        let usable: Vec<bool> = self.items.iter().map(|item| !item.disabled).collect();
        // The first that can be used has the keyboard as the menu opens.
        let current = current.or_else(|| usable.iter().position(|usable| *usable));
        let by_key = window.last_input_was_keyboard();
        let close = {
            let (menu, close) = (self.menu.clone(), self.close.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                menu.read(cx).give_back(window);
                close(window, cx);
            })
        };
        let rows: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let held = Held::new(
                    part(&self.id, item.id.clone()),
                    None,
                    !item.disabled,
                    window,
                    cx,
                );
                let lit = held.hovered() || (by_key && current == Some(index));
                let (background, color) = match (item.danger, lit) {
                    (true, true) => (look.danger_soft, look.danger),
                    (true, false) => (look.danger_soft.opacity(0.), look.danger),
                    (false, true) => (look.active, look.text),
                    (false, false) => (look.active.opacity(0.), look.text),
                };
                let background = fading(&held.id, "background", background, window, cx);
                let glyph = if item.danger {
                    look.danger
                } else {
                    look.text_muted
                };
                let (act, close) = (item.act.clone(), close.clone());
                let name = held.id.clone();
                let row = div()
                    .id(held.id.clone())
                    .touches(&held.touch)
                    .role(Role::MenuItem)
                    .aria_label(item.name.clone())
                    .when_some(item.hint.clone(), |row, hint| row.hint(hint))
                    .relative()
                    .flex()
                    .items_center()
                    .w_full()
                    .min_h(px(32.))
                    .px(px(9.))
                    .py(px(6.))
                    .gap(px(9.))
                    .rounded(look.radius_sm)
                    .bg(background)
                    .text_color(color)
                    .sized(look.text_base, &look)
                    // As `.danger` has every button that destroys something.
                    .when(item.danger, |row| row.leading(1.3))
                    .whitespace_nowrap()
                    .child(icon(item.icon, 15.).color(glyph))
                    .child(item.name.clone())
                    .child(
                        canvas(
                            move |bounds, _, cx| measure(|| name_of(&name), bounds, cx),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .map(|this| match item.disabled {
                        true => this.cursor_not_allowed(),
                        false => this.cursor_pointer().on_click(move |_, window, cx| {
                            close(window, cx);
                            act(window, cx);
                        }),
                    });
                faded(row, if item.disabled { DISABLED } else { 1. })
            })
            .collect();
        let keys = {
            let (menu, close) = (self.menu.clone(), close.clone());
            let acts: Vec<Act> = self.items.iter().map(|item| item.act.clone()).collect();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = event.keystroke.key.as_str();
                match key {
                    "escape" | "tab" => close(window, cx),
                    "enter" | "space" => {
                        if let Some(act) = current.and_then(|at| acts.get(at)).cloned() {
                            close(window, cx);
                            act(window, cx);
                        }
                    }
                    _ => match stepped(key, current, &usable) {
                        Some(to) => menu.update(cx, |menu, cx| {
                            menu.current = Some(to);
                            cx.notify();
                        }),
                        None => return,
                    },
                }
                cx.stop_propagation();
            }
        };
        let outside = close.clone();
        let panel = div()
            .id(self.id.clone())
            .occlude()
            .track_focus(&focus)
            .role(Role::Menu)
            .aria_label(self.label)
            .on_key_down(keys)
            .on_mouse_down_out(move |_, window, cx| outside(window, cx))
            .flex()
            .flex_col()
            .w(look.text_px(210.))
            .p(px(5.))
            .border_1()
            .border_color(look.border_strong)
            .rounded(look.radius_lg)
            .bg(look.surface_overlay)
            .shadow(look.shadow_lg.clone())
            .text_color(look.text)
            .children(rows);
        let shown = entering(&self.id, look.duration_fast, window, cx);
        placed_at(
            self.id,
            at,
            faded(layered(panel), shown)
                .reaching(px(120.))
                .into_any_element(),
        )
    }
}

/// The beginning of the name such a panel has in a frame, which no element of the sheets is, before its own.
#[cfg(test)]
pub const LIES_OVER: &str = "lies over ";

/// `panel` over everything with its corner at `at`, kept 8px within the window.
pub fn placed_at(id: ElementId, at: Point<Pixels>, panel: AnyElement) -> impl IntoElement {
    let mut panel = Some(panel);
    canvas(
        move |_, window, cx| {
            let mut panel = panel.take()?;
            let space = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let laid_out = panel.layout_as_root(space, window, cx);
            let (margin, viewport) = (px(8.), window.viewport_size());
            let within =
                |at: Pixels, long: Pixels, whole: Pixels| at.min(whole - long - margin).max(margin);
            let origin = point(
                within(at.x, laid_out.width, viewport.width),
                within(at.y, laid_out.height, viewport.height),
            );
            let bounds = Bounds::new(origin, laid_out);
            measure(|| name_of(&id), bounds, cx);
            window.defer_draw(panel, origin, layer_priority(POPUP_PRIORITY), None);
            Some((id, bounds))
        },
        |_, lies, window, _| {
            #[cfg(test)]
            if let Some((id, bounds)) = lies {
                window.record_debug_bounds(format!("{LIES_OVER}{}", name_of(&id)), bounds);
            }
            #[cfg(not(test))]
            let _: (Option<(ElementId, Bounds<Pixels>)>, &mut Window) = (lies, window);
        },
    )
    .absolute()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_around_a_menu_past_what_cannot_be_used() {
        let usable = [true, false, true];
        assert_eq!(stepped("down", None, &usable), Some(0));
        assert_eq!(stepped("down", Some(0), &usable), Some(2));
        assert_eq!(stepped("down", Some(2), &usable), Some(0));
        assert_eq!(stepped("up", Some(2), &usable), Some(0));
        assert_eq!(stepped("up", None, &usable), Some(2));
        assert_eq!(stepped("end", Some(0), &usable), Some(2));
        assert_eq!(stepped("a", Some(0), &usable), None);
        assert_eq!(stepped("down", None, &[]), None);
    }
}
