//! The pointer over a sheet: it chooses cells, opens their menu, and reads a long one whole.
use super::{
    State,
    layout::{Layout, length},
};
use crate::{ui::Menu, viewers::table::Table};
use gpui_kit::{
    App, AppContext as _, Bounds, DispatchPhase, Entity, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, point,
};
use std::rc::Rc;

/// A cell longer than this says all of itself under the pointer.
const SHORT: usize = 12;

/// Follows the pointer as it chooses cells.
pub(super) fn hears(
    state: &Entity<State>,
    layout: &Rc<Layout>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let within = |at: Point<Pixels>, bounds: Bounds<Pixels>| {
        let at = at - bounds.origin;
        point(length(at.x), length(at.y))
    };
    let cell = {
        let (state, layout) = (state.clone(), layout.clone());
        move |at: Point<Pixels>, cx: &App| {
            let past = state.read(cx).scrolled.0.borrow().past;
            layout.cell_at(within(at, bounds), past)
        }
    };
    let (pressed, at) = (state.clone(), cell.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !bounds.contains(&event.position) {
            return;
        }
        let Some(cell) = at(event.position, cx) else {
            return;
        };
        let focus = pressed.read(cx).focus.clone();
        match event.button {
            MouseButton::Left => {
                focus.focus(window, cx);
                // The press is the grid's, which would else give the keyboard to what is behind.
                window.prevent_default();
                pressed.update(cx, |state, cx| {
                    let from = state.chosen.map(|[from, _]| from);
                    match from.filter(|_| event.modifiers.shift) {
                        Some(from) => state.chosen = Some([from, cell]),
                        None => state.chosen = None,
                    }
                    state.pressed = Some(from.filter(|_| event.modifiers.shift).unwrap_or(cell));
                    state.chooses = Some(event.position);
                    cx.notify();
                });
            }
            MouseButton::Right => {
                let chosen = pressed.read(cx).range();
                let inside = chosen.is_some_and(|(rows, columns)| {
                    rows.contains(&cell.0) && columns.contains(&cell.1)
                });
                let open = Menu::open(event.position, window, cx);
                let open = cx.new(|_| open);
                pressed.update(cx, |state, cx| {
                    if !inside {
                        state.chosen = Some([cell, cell]);
                    }
                    state.menu = Some(open);
                    cx.notify();
                });
            }
            _ => return,
        }
        cx.stop_propagation();
    });
    let chooses = state.read(cx).chooses;
    let Some(last) = chooses else { return };
    let (moved, at) = (state.clone(), cell.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let to = at(event.position, cx);
        moved.update(cx, |state, cx| {
            state.chooses = Some(event.position);
            if let (Some(from), Some(to)) = (state.pressed, to)
                && (state.chosen.is_some() || from != to)
            {
                state.chosen = Some([from, to]);
            }
            cx.notify();
        });
        cx.stop_propagation();
    });
    let released = state.clone();
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            released.update(cx, |state, cx| {
                state.chooses = None;
                state.pressed = None;
                cx.notify();
            });
        }
    });
    // Beyond the edges it scrolls on, faster the further out, and goes on choosing.
    let beyond = |at: Pixels, from: Pixels, to: Pixels| match at {
        at if at < from => length(at - from),
        at if at > to => length(at - to),
        _ => 0.,
    };
    let by = [
        beyond(last.x, bounds.left(), bounds.right()),
        beyond(last.y, bounds.top(), bounds.bottom()),
    ];
    if by != [0., 0.] {
        let (state, at) = (state.clone(), cell);
        window.on_next_frame(move |_, cx| {
            let to = at(last, cx);
            state.update(cx, |state, cx| {
                {
                    let mut place = state.scrolled.0.borrow_mut();
                    let past = place.past;
                    place.go([0, 1].map(|axis: usize| past[axis] + by[axis] * 0.15));
                }
                if let (Some(from), Some(to)) = (state.pressed, to) {
                    state.chosen = Some([from, to]);
                }
                cx.notify();
            });
        });
    }
}

/// Follows the pointer to the cell whose text it may read whole.
pub(super) fn hovers(
    table: &Entity<Table>,
    state: &Entity<State>,
    layout: &Rc<Layout>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let (table, state, layout) = (table.clone(), state.clone(), layout.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let shown = state.read(cx);
        let inside = bounds.contains(&event.position) && shown.chooses.is_none();
        let past = shown.scrolled.0.borrow().past;
        let origin = point(length(bounds.left()), length(bounds.top()));
        let at = event.position - bounds.origin;
        let cell = inside
            .then(|| layout.cell_at(point(length(at.x), length(at.y)), past))
            .flatten()
            .filter(|_| length(at.x) >= layout.gutter);
        let over = cell.and_then(|(row, column)| {
            let text = table.read(cx).row(row)?.get(column)?.clone();
            let long = text.chars().count() > SHORT;
            let place = layout.place((row, column), origin, past);
            long.then(|| (text, place.intersect(&bounds)))
        });
        if over != state.read(cx).over {
            state.update(cx, |state, cx| {
                state.over = over;
                cx.notify();
            });
        }
    });
}
