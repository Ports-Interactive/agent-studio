//! A table's rows and columns (TableGrid.svelte): its first rows in the chat, or a whole sheet, of
//! which only what is in view is read and drawn, so one of any size scrolls at once. Its first row
//! stays above the others as its header, and the rows are numbered as the file numbers them.
mod draw;
mod layout;
mod pointer;

use super::{
    card::{own_keys, ring_within},
    room::shaped,
    table::Table,
};
use crate::{
    look::HasLook,
    ui::{Hinted, Item, Menu, menu, opaque, part, scroll_area},
};
use draw::{Drawing, Lines};
use gpui_kit::{
    App, Bounds, ClipboardItem, Context, ElementId, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Point, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, base::ScrollbarHandle, canvas, div, prelude::*, px,
};
use layout::{Cell, Layout, Scrolled, length};
use pointer::{hears, hovers};
use std::{cell::RefCell, ops::Range, rc::Rc};

/// What a grid keeps while it shows one sheet.
struct State {
    scrolled: Scrolled,
    focus: FocusHandle,
    /// The cells chosen, from where the pointer went down to where it went.
    chosen: Option<[Cell; 2]>,
    /// Where the pointer is while it chooses.
    chooses: Option<Point<Pixels>>,
    pressed: Option<Cell>,
    /// The cell under the pointer, and where it is, for one that is cut short.
    over: Option<(SharedString, Bounds<Pixels>)>,
    menu: Option<Entity<Menu>>,
    lines: Rc<RefCell<Lines>>,
}

impl State {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            scrolled: Scrolled::default(),
            focus: cx.focus_handle(),
            chosen: None,
            chooses: None,
            pressed: None,
            over: None,
            menu: None,
            lines: Rc::default(),
        }
    }

    /// The rows and columns chosen.
    fn range(&self) -> Option<(Range<usize>, Range<usize>)> {
        let [(row, column), (to_row, to_column)] = self.chosen?;
        Some((
            row.min(to_row)..row.max(to_row) + 1,
            column.min(to_column)..column.max(to_column) + 1,
        ))
    }
}

#[derive(IntoElement)]
pub struct Grid {
    id: ElementId,
    table: Entity<Table>,
    preview: bool,
}

/// The sheet `table` shows, whole.
pub fn grid(id: impl Into<ElementId>, table: &Entity<Table>) -> Grid {
    Grid {
        id: id.into(),
        table: table.clone(),
        preview: false,
    }
}

impl Grid {
    /// Its first rows alone, as a card in the chat shows them.
    pub fn preview(mut self) -> Self {
        self.preview = true;
        self
    }
}

impl RenderOnce for Grid {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let preview = self.preview;
        let sheet = self.table.read(cx).sheet;
        // Each sheet starts at its own first cell.
        let of = part(&self.id, format!("sheet {sheet}"));
        let state = window.use_keyed_state(of, cx, |_, cx| State::new(cx));
        let table = self.table.read(cx);
        let Some(layout) = Layout::of(table, preview, &look).map(Rc::new) else {
            return div().into_any_element();
        };
        let name = table.shown().map(|sheet| sheet.name.clone());
        let (scrolled, focus, over, menu_of) = {
            let state = state.read(cx);
            (
                state.scrolled.clone(),
                state.focus.clone(),
                state.over.clone(),
                state.menu.clone(),
            )
        };
        let (rows, columns) = (layout.rows, layout.columns);
        let drawn = {
            let (table, state, layout) = (self.table.clone(), state.clone(), layout.clone());
            let shape = layout.clone();
            canvas(
                move |bounds, window, cx| {
                    let past = scrolled_in(&state, bounds, &shape, cx);
                    let wanted = shape.in_view(past, bounds.size);
                    let read = table.read(cx);
                    let has = |row: Option<usize>| row.is_none_or(|row| read.row(row).is_some());
                    if !has(wanted.clone().next()) || !has(wanted.clone().next_back()) {
                        let table = table.clone();
                        window.defer(cx, move |_, cx| {
                            table.update(cx, |table, cx| table.need(wanted, cx));
                        });
                    }
                    (table, state, past)
                },
                move |bounds, (table, state, past), window, cx| {
                    let drawing = Drawing {
                        layout: &layout,
                        past,
                        bounds,
                        preview,
                        look: cx.look(),
                    };
                    drawing.paint(&table, &state, window, cx);
                    if !preview {
                        hears(&state, &layout, bounds, window, cx);
                    }
                    hovers(&table, &state, &layout, bounds, window);
                },
            )
            .size_full()
        };
        // A cell cut short, or long, says all of itself under the pointer.
        let over = over.map(|(text, at)| {
            let view = scrolled.viewport_bounds();
            let from = at.origin - view.origin;
            let hint = ElementId::from((self.id.clone(), text.clone()));
            div()
                .id(hint)
                .absolute()
                .left(from.x)
                .top(from.y)
                .w(at.size.width)
                .h(at.size.height)
                .hint(text)
        });
        let read = a11y_rows(&self.table, &layout, &scrolled, cx);
        let focus = focus.tab_stop(true);
        let content = div()
            .id((self.id.clone(), "table"))
            .when(!preview, |this| this.track_focus(&focus))
            .role(Role::Table)
            .when_some(name, |this, name| this.aria_label(name))
            .aria_row_count(rows)
            .aria_column_count(columns)
            .a11y_synthetic_children(move |builder| {
                for (at, text) in read {
                    let mut node = gpui_kit::accesskit::Node::new(Role::Row);
                    node.set_label(text);
                    node.set_row_index(at);
                    let id = builder.synthetic_node_id(at);
                    builder.push_child(id, node);
                }
            })
            .relative()
            .size_full()
            .child(drawn)
            .children(over);
        let area = scroll_area((self.id.clone(), "scroll"), &scrolled, content);
        let keyed = state.clone();
        let (copied, held) = (self.table.clone(), layout.clone());
        let area = match preview {
            // The chat scrolls on over it, and its table opens with a click.
            true => {
                let (wide, high) = (layout.wide(), layout.high() as f32);
                // With the room of its scrollbar where it needs one.
                let high = move |width| match wide > length(width) + 0.5 {
                    true => px(high + 10.),
                    false => px(high),
                };
                shaped(high, area.sideways().size_full()).into_any_element()
            }
            false => {
                let area = area.keys_from(&focus).size_full();
                let room = scrolled.viewport_bounds().size;
                let whole = [layout.wide(), layout.high()];
                let scrolls = [room.width, room.height]
                    .iter()
                    .zip(whole)
                    .any(|(room, whole)| whole > length(*room) + 0.5);
                // Once it scrolls it is a layer of its own, on its own ground.
                match scrolls {
                    true => opaque(area).into_any_element(),
                    false => area.into_any_element(),
                }
            }
        };
        div()
            .id((self.id.clone(), "grid"))
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .bg(look.surface_1)
            .when(!preview, |this| {
                this.on_key_down(move |event, window, cx| {
                    if key(&keyed, &copied, &held, event, cx) {
                        cx.stop_propagation();
                    }
                    own_keys(event, window, cx);
                })
            })
            .child(area)
            .children(ring_within(&focus, px(0.), window, cx).filter(|_| !preview))
            .children(menu_of.map(|open| copy_menu(&self.id, &open, &state, &self.table)))
            .into_any_element()
    }
}

/// Notes how large the view is and what it scrolls, and answers how far past it is now.
fn scrolled_in(
    state: &Entity<State>,
    bounds: Bounds<Pixels>,
    layout: &Layout,
    cx: &App,
) -> [f64; 2] {
    let scrolled = &state.read(cx).scrolled;
    let mut place = scrolled.0.borrow_mut();
    place.view = bounds;
    place.content = [layout.wide(), layout.high()];
    let past = place.past;
    place.go(past);
    place.past
}

/// The rows in view as they are read aloud: the cells of each, by its place in the sheet.
fn a11y_rows(
    table: &Entity<Table>,
    layout: &Layout,
    scrolled: &Scrolled,
    cx: &App,
) -> Vec<(usize, String)> {
    let place = scrolled.0.borrow();
    let body = layout.in_view(place.past, place.view.size);
    let table = table.read(cx);
    let rows = [0].into_iter().chain(body);
    rows.filter_map(|row| Some((row, table.row(row)?.join(", "))))
        .collect()
}

fn key(
    state: &Entity<State>,
    table: &Entity<Table>,
    layout: &Layout,
    event: &KeyDownEvent,
    cx: &mut App,
) -> bool {
    let stroke = &event.keystroke;
    if !stroke.modifiers.secondary(cx) || stroke.modifiers.shift || stroke.modifiers.alt {
        return false;
    }
    match stroke.key.as_str() {
        "c" => copy(state, table, cx),
        "a" if layout.rows > 0 && layout.columns > 0 => {
            let last = (layout.rows - 1, layout.columns - 1);
            state.update(cx, |state, cx| {
                state.chosen = Some([(0, 0), last]);
                cx.notify();
            });
            true
        }
        _ => false,
    }
}

/// Copies the cells chosen, reading those that are not here yet. Answers whether there are any.
fn copy(state: &Entity<State>, table: &Entity<Table>, cx: &mut App) -> bool {
    let Some((rows, columns)) = state.read(cx).range() else {
        return false;
    };
    let text = table.update(cx, |table, cx| table.copy(rows, columns, cx));
    cx.spawn(async move |cx| {
        if let Ok(text) = text.await {
            cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
        }
    })
    .detach();
    true
}

fn copy_menu(
    id: &ElementId,
    open: &Entity<Menu>,
    state: &Entity<State>,
    table: &Entity<Table>,
) -> impl IntoElement + use<> {
    let (copied, closes, table) = (state.clone(), state.clone(), table.clone());
    let items = vec![Item::new("copy", "Copy", "copy", move |_, cx| {
        copy(&copied, &table, cx);
    })];
    menu(part(id, "menu"), "Table", open, items, move |_, cx| {
        closes.update(cx, |state, cx| {
            state.menu = None;
            cx.notify();
        });
    })
}
