//! Entries one can drag into another order and take away: the lists of the sidebar, the tabs of the side
//! panel and the tiles on top of its work.
use super::{bench::Bench, choices::Ordered};
use crate::{
    kit::{El, el, follows, icon},
    look::{
        self,
        arranged::{self, Arranged},
    },
    sidebar,
};
use gpui_kit::{
    App, Bounds, Context, InteractiveElement as _, KeyDownEvent, MouseButton, Pixels, Point,
    SharedString,
};
use serde_json::json;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// An entry that is held, and the order as it stands meanwhile.
pub(super) struct Moving {
    of: Ordered,
    held: &'static str,
    list: Vec<&'static str>,
}

/// Where the entries lie, by their names.
pub(super) type Lies = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

/// Everything that can stand in it: how it is kept, what it is called and its icon.
fn all(of: Ordered) -> Vec<(&'static str, &'static str, &'static str)> {
    match of {
        Ordered::Lists => {
            let of = |list: &arranged::List| {
                let (name, icon) = sidebar::list_of(*list);
                (list.word(), name, icon)
            };
            arranged::List::ALL.iter().map(of).collect()
        }
        Ordered::Tabs => vec![
            ("work", "Work", "activity"),
            ("changes", "Changes", "file-pen"),
            ("context", "Context", "database"),
            ("results", "Results", "package"),
            ("details", "Details", "info"),
        ],
        Ordered::Tiles => vec![
            ("context", "Context", "database"),
            ("limits", "Limits", "gauge"),
            ("time", "Time", "clock"),
            ("changes", "Changes", "file-pen"),
        ],
    }
}

fn now(of: Ordered, own: &Arranged) -> Vec<&'static str> {
    match of {
        Ordered::Lists => own.lists.iter().map(|own| own.word()).collect(),
        Ordered::Tabs => own.tabs.iter().map(|own| own.word()).collect(),
        Ordered::Tiles => own.tiles.iter().map(|own| own.word()).collect(),
    }
}

fn path(of: Ordered) -> &'static str {
    match of {
        Ordered::Lists => "lists",
        Ordered::Tabs => "tabs",
        Ordered::Tiles => "tiles",
    }
}

fn set(of: Ordered, list: &[&str], cx: &mut App) {
    look::set(path(of), json!(list), cx);
}

impl Bench {
    /// The entry that is held passes the one at `at` and takes its place.
    fn passes(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(moving) = &mut self.moving else {
            return;
        };
        let lies = self.lies.borrow();
        let over = moving.list.iter().position(|id| {
            let own = lies.get(id);
            own.is_some_and(|own| at.y >= own.top() && at.y <= own.bottom())
        });
        let from = moving.list.iter().position(|id| *id == moving.held);
        if let (Some(from), Some(to)) = (from, over)
            && from != to
        {
            let own = moving.list.remove(from);
            moving.list.insert(to, own);
            drop(lies);
            cx.notify();
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        let Some(moving) = self.moving.take() else {
            return;
        };
        cx.notify();
        if moving.list != now(moving.of, &look::chosen(cx)) {
            set(moving.of, &moving.list, cx);
        }
    }

    pub(super) fn order(&self, name: &'static str, of: Ordered, cx: &mut Context<Self>) -> El {
        let now = now(of, &look::chosen(cx));
        let moving = self.moving.as_ref().filter(|moving| moving.of == of);
        let list = moving.map_or_else(|| now.clone(), |moving| moving.list.clone());
        let held = moving.map(|moving| moving.held);
        let all = all(of);
        let key =
            |id: &str, part: &str| SharedString::from(format!("order/{}/{id}{part}", path(of)));
        let face = |id: &'static str| all.iter().find(|own| own.0 == id).copied();
        let last = list.len() < 2 && of != Ordered::Tiles;
        let check = |id: &'static str, name: &'static str, on: bool, off: bool| {
            let mut to = now.clone();
            match on {
                true => to.retain(|own| *own != id),
                false => to.push(id),
            }
            el("input")
                .key(key(id, "/shows"))
                .attr("type", "checkbox")
                .role("checkbox")
                .checked(on)
                .aria(on)
                .disabled(off)
                .says(name)
                .press(move |_, _, cx| set(of, &to, cx))
        };
        let mut rows: Vec<El> = Vec::new();
        for (at, id) in list.iter().copied().enumerate() {
            let Some((_, name, glyph)) = face(id) else {
                continue;
            };
            let (own, lies) = (cx.weak_entity(), self.lies.clone());
            let order = list.clone();
            let holds =
                move |_: &gpui_kit::MouseDownEvent, _: &mut gpui_kit::Window, cx: &mut App| {
                    let moving = Moving {
                        of,
                        held: id,
                        list: order.clone(),
                    };
                    let _ = own.update(cx, |own, cx| {
                        own.moving = Some(moving);
                        cx.notify();
                    });
                };
            let order = list.clone();
            let steps = move |event: &KeyDownEvent, _: &mut gpui_kit::Window, cx: &mut App| {
                let to = match event.keystroke.key.as_str() {
                    "up" => at.checked_sub(1),
                    "down" => Some(at + 1).filter(|to| *to < order.len()),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(to) = to {
                    let mut order = order.clone();
                    order.swap(at, to);
                    set(of, &order, cx);
                }
            };
            let grip = el("button.hold-it")
                .key(key(id, "/move"))
                .says(format!("Move {name}"))
                .title("Drag, or use the arrows")
                .may_answer_later("It is held and dragged, or moved by the arrows")
                .on_mouse_down(MouseButton::Left, holds)
                .on_key_down(steps)
                .press(|_, _, _| {})
                .child(icon("grip-vertical", 14.));
            rows.push(
                el("div.order")
                    .key(key(id, ""))
                    .class_if(held == Some(id), "held")
                    .lies(move |bounds, _, _| {
                        lies.borrow_mut().insert(id, bounds);
                    })
                    .child(grip)
                    .child(icon(glyph, 15.))
                    .child(el("span").child(name))
                    .child(check(id, name, true, last)),
            );
        }
        for (id, name, glyph) in all.iter().copied().filter(|own| !list.contains(&own.0)) {
            rows.push(
                el("div.order.is-off")
                    .key(key(id, ""))
                    .child(el("span.hold-it"))
                    .child(icon(glyph, 15.))
                    .child(el("span").child(name))
                    .child(check(id, name, false, false)),
            );
        }
        let orders = el("div.orders").children(rows);
        let orders = match held {
            None => orders,
            Some(_) => {
                let (moves, ends) = (cx.weak_entity(), cx.weak_entity());
                orders.still(follows(
                    move |at, _, cx| _ = moves.update(cx, |own, cx| own.passes(at, cx)),
                    move |_, cx| _ = ends.update(cx, |own, cx| own.let_go(cx)),
                ))
            }
        };
        super::draw::choice(name).child(orders)
    }
}
