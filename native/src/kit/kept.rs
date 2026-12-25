//! Parts that stay as they were drawn while nothing they show has changed (`ui::kept`), nor where they
//! stand: what an element looks like goes by what it is in.
use super::{Child, standing};
use crate::ui;
use gpui_kit::{AnyElement, App, ElementId, EntityId, Pixels, Window};
use std::hash::Hash;

/// What `draw` draws, the part `name`, `width` wide, drawn again as `of`, what it reads or how what is
/// around it looks changes.
pub fn kept(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Child {
    let of = (ui::made_of(of), standing(cx));
    Child::Any(ui::kept(name, id, width, of, draw, window, cx))
}

/// As `kept`, though not drawn again as the entities of `of` change, whose number tells as much of
/// them as the part shows.
pub fn kept_but_for(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    (of, but_for): (u64, &[EntityId]),
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Child {
    let of = (ui::made_of((of, standing(cx))), but_for);
    Child::Any(ui::kept_but_for(name, id, width, of, draw, window, cx))
}

/// As `kept`, for a part of a page that scrolls: it is moved as it was drawn.
pub fn sliding(
    name: &'static str,
    id: impl Into<ElementId>,
    width: Pixels,
    of: impl Hash,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Child {
    let of = (ui::made_of(of), standing(cx));
    Child::Any(ui::sliding(name, id, width, of, draw, window, cx))
}
