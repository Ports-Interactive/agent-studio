//! The menus of workflows (`.menu` in WorkflowView.svelte): the steps to add, in two columns, under
//! their button or where a connection was dropped, what can be done where the graph was pressed, and
//! the kinds a chat can be made (`.workflow-from-menu`). Esc, a press elsewhere or a choice closes one,
//! and the arrow keys go through it.
use crate::{
    look::HasLook,
    motion::entering,
    ui::{
        DISABLED, Held, TextStyles, Touchable, faded, icon, in_pixel, layered, measured,
        room_before,
    },
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Context, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseDownEvent, ParentElement, Pixels, Point, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window,
    base::{POPUP_PRIORITY, layer_priority},
    canvas, div, point,
    prelude::*,
    px, size,
};
use std::{cell::Cell, rc::Rc};

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
/// Does what the item at a place does.
type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Something a menu does.
#[derive(Clone)]
pub struct Item {
    name: SharedString,
    icon: SharedString,
    danger: bool,
    disabled: bool,
    /// A line goes across the menu above it.
    apart: bool,
    act: Act,
}

impl Item {
    pub fn new(
        name: impl Into<SharedString>,
        icon: impl Into<SharedString>,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            icon: icon.into(),
            danger: false,
            disabled: false,
            apart: false,
            act: Rc::new(act),
        }
    }

    /// Deletes something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
}

/// A menu while it is open: what had the keyboard before it, and the item the keyboard is on.
pub struct Opened {
    focus: FocusHandle,
    before: Option<FocusHandle>,
    current: usize,
}

impl Opened {
    /// Takes the keyboard, so that Esc and the arrow keys reach the menu rather than the step that
    /// had it.
    pub fn new(items: &[Item], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let before = window.focused(cx);
        focus.focus(window, cx);
        Self {
            focus,
            before,
            current: items.iter().position(|item| !item.disabled).unwrap_or(0),
        }
    }

    fn give_back(&self, window: &mut Window, cx: &mut App) {
        if self.focus.contains_focused(window, cx)
            && let Some(before) = &self.before
        {
            before.focus(window, cx);
        }
    }
}

/// The item a key moves to from `at`, past those that cannot be used, and around the ends.
fn stepped(key: &str, at: usize, usable: &[bool]) -> Option<usize> {
    let count = usable.len();
    let (from, step) = match key {
        "down" | "right" => (at + 1, 1),
        "up" | "left" => (at + count - 1, count - 1),
        "home" => (0, 1),
        "end" => (count - 1, count - 1),
        _ => return None,
    };
    let mut around = (0..count).map(|taken| (from + taken * step) % count);
    around.find(|at| usable[*at])
}

/// Where a menu opens.
#[derive(Clone, Copy)]
pub enum MenuAt {
    /// Its corner there in the window.
    Place(Point<Pixels>),
    /// Under the box it is drawn in, a button's, beginning where that begins.
    Under,
    /// Under it, ending where it ends.
    UnderEnd,
}

#[derive(IntoElement)]
pub struct MenuView {
    id: SharedString,
    label: SharedString,
    opened: Entity<Opened>,
    items: Vec<Item>,
    columns: usize,
    /// How wide each is at the least.
    least: Pixels,
    at: MenuAt,
    close: Act,
}

/// `items` in `columns`; `close` takes them away.
pub fn menu(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    opened: &Entity<Opened>,
    items: Vec<Item>,
    columns: usize,
    at: MenuAt,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> MenuView {
    MenuView {
        id: id.into(),
        label: label.into(),
        opened: opened.clone(),
        items,
        columns,
        least: px(if columns > 1 { 140. } else { 170. }),
        at,
        close: Rc::new(close),
    }
}

impl MenuView {
    /// Has each column at least `least` wide.
    pub fn least(mut self, least: Pixels) -> Self {
        self.least = least;
        self
    }

    fn row(
        &self,
        index: usize,
        lit: bool,
        choose: &Choose,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let look = cx.look();
        let item = &self.items[index];
        let id = SharedString::from(format!("{}/{}", self.id, item.name));
        let held = Held::new(id.clone(), None, !item.disabled, window, cx);
        let color = match item.danger {
            true => look.danger,
            false => look.text_secondary,
        };
        let choose = choose.clone();
        let row = div()
            .id(held.id.clone())
            .touches(&held.touch)
            .role(Role::MenuItem)
            .aria_label(item.name.clone())
            .flex()
            .items_center()
            .min_w(self.least)
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .rounded(look.radius_md)
            .when(lit || held.hovered(), |row| row.bg(look.hover))
            .text_color(color)
            .sized(look.text_sm, &look)
            .whitespace_nowrap()
            .child(icon(item.icon.clone(), 15.).color(color))
            .child(item.name.clone())
            .map(|row| match item.disabled {
                true => row.cursor_not_allowed(),
                false => row
                    .cursor_pointer()
                    .on_click(move |_, window, cx| choose(index, window, cx)),
            });
        measured(id, faded(row, if item.disabled { DISABLED } else { 1. })).into_any_element()
    }
}

impl RenderOnce for MenuView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (focus, current) = {
            let opened = self.opened.read(cx);
            (opened.focus.clone(), opened.current)
        };
        let by_key = window.last_input_was_keyboard();
        let close: Act = {
            let (opened, close) = (self.opened.clone(), self.close.clone());
            Rc::new(move |window, cx| {
                opened.update(cx, |opened, cx| opened.give_back(window, cx));
                close(window, cx);
            })
        };
        let choose: Choose = {
            let acts: Vec<Option<Act>> = self
                .items
                .iter()
                .map(|item| (!item.disabled).then(|| item.act.clone()))
                .collect();
            let close = close.clone();
            Rc::new(move |index, window, cx| {
                if let Some(Some(act)) = acts.get(index) {
                    close(window, cx);
                    act(window, cx);
                }
            })
        };
        // Columns as wide as each other, each item in its own and a line across all of them.
        let mut rows = div().grid().grid_cols(self.columns as u16).gap(px(2.));
        for (index, item) in self.items.iter().enumerate() {
            if item.apart {
                let line = div().h(px(1.)).my(px(4.)).bg(look.border);
                rows = rows.child(line.col_span_full());
            }
            let lit = by_key && index == current;
            rows = rows.child(self.row(index, lit, &choose, window, cx));
        }
        let usable: Vec<bool> = self.items.iter().map(|item| !item.disabled).collect();
        let keys = {
            let (opened, close, choose) = (self.opened.clone(), close.clone(), choose.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                match event.keystroke.key.as_str() {
                    "escape" | "tab" => close(window, cx),
                    "enter" | "space" => choose(current, window, cx),
                    key => match stepped(key, current, &usable) {
                        Some(to) => opened.update(cx, |opened, cx| {
                            opened.current = to;
                            cx.notify();
                        }),
                        None => return,
                    },
                }
                cx.stop_propagation();
            }
        };
        // A press on the button it hangs from is that button's own, which closes it as it opened it.
        let hangs = Rc::new(Cell::new(Bounds::default()));
        let (from, outside) = (hangs.clone(), close.clone());
        let outside = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            if !from.get().contains(&event.position) {
                outside(window, cx);
            }
        };
        let panel = div()
            .id(self.id.clone())
            .occlude()
            .track_focus(&focus)
            .role(Role::Menu)
            .aria_label(self.label.clone())
            .on_key_down(keys)
            .on_mouse_down_out(outside)
            .p(px(6.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.surface_overlay)
            .shadow(look.shadow_lg.clone())
            .text_color(look.text)
            .child(rows);
        let shown = entering(&self.id.clone().into(), look.duration_fast, window, cx);
        let panel = faded(measured(self.id, panel), shown).reaching(px(120.));
        opened(self.at, hangs, panel.into_any_element())
    }
}

/// `panel` over everything and whole within the window: at a place of it, on a layer of its own as
/// whatever lies over the whole page is, or 6px under the box it is drawn in, which `hangs` keeps.
fn opened(at: MenuAt, hangs: Rc<Cell<Bounds<Pixels>>>, panel: AnyElement) -> impl IntoElement {
    let mut panel = Some(match at {
        MenuAt::Place(_) => layered(panel).into_any_element(),
        _ => panel,
    });
    canvas(
        move |bounds, window, cx| {
            let Some(panel) = panel.take() else {
                return;
            };
            let below = bounds.bottom() + px(6.);
            let corner = match at {
                MenuAt::Place(place) => place,
                MenuAt::Under => point(bounds.left(), below),
                // In a room as wide as what lies left of its button's end.
                MenuAt::UnderEnd => point(px(0.), below),
            };
            if !matches!(at, MenuAt::Place(_)) {
                hangs.set(bounds);
            }
            let (corner, into) = in_pixel(corner, window);
            let ends = matches!(at, MenuAt::UnderEnd);
            let room = room_before(into).when(ends, |room| room.w(bounds.right()).items_end());
            let mut panel = room.child(panel).into_any_element();
            let space = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let laid_out = panel.layout_as_root(space, window, cx);
            let (margin, view) = (px(8.), window.viewport_size());
            let within =
                |at: Pixels, long: Pixels, whole: Pixels| at.min(whole - long - margin).max(margin);
            let left = match ends {
                true => corner.x,
                false => within(corner.x, laid_out.width, view.width),
            };
            let origin = point(left, within(corner.y, laid_out.height, view.height));
            window.defer_draw(panel, origin, layer_priority(POPUP_PRIORITY), None);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_around_a_menu_past_what_cannot_be_used() {
        let usable = [true, false, true, true];
        assert_eq!(stepped("down", 0, &usable), Some(2));
        assert_eq!(stepped("right", 3, &usable), Some(0));
        assert_eq!(stepped("up", 0, &usable), Some(3));
        assert_eq!(stepped("left", 2, &usable), Some(0));
        assert_eq!(stepped("home", 3, &usable), Some(0));
        assert_eq!(stepped("end", 0, &usable), Some(3));
        assert_eq!(stepped("a", 0, &usable), None);
        assert_eq!(stepped("down", 0, &[false, false]), None);
    }
}
