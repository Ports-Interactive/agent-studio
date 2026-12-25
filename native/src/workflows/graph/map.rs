//! The small map of a large graph at the canvas's lower right: all of its cards, and what of them shows.
//! A press or a drag in it moves the graph.
use super::{Canvas, Family, View, wires::ink};
use crate::kit::{El, el};
use gpui_kit::{
    App, Bounds, Context, Entity, InteractiveElement as _, IntoElement as _, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Styled as _, Window, fill, point, px, size,
};
use std::{cell::Cell, rc::Rc};

/// How large it is at most, with the room around the graph in it.
const WIDE: f64 = 148.;
const HIGH: f64 = 112.;
const ROOM: f64 = 6.;

/// How the graph lies in the map.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lie {
    from: (f64, f64),
    scale: f64,
    size: (f64, f64),
}

impl Lie {
    fn new(all: &super::lay::Around) -> Self {
        let (wide, high) = ((all.right - all.left).max(1.), (all.foot - all.top).max(1.));
        let scale = ((WIDE - 2. * ROOM) / wide).min((HIGH - 2. * ROOM) / high);
        Self {
            from: (all.left, all.top),
            scale,
            size: (wide * scale + 2. * ROOM, high * scale + 2. * ROOM),
        }
    }

    fn place(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            (x - self.from.0) * self.scale + ROOM,
            (y - self.from.1) * self.scale + ROOM,
        )
    }

    fn graph(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            (x - ROOM) / self.scale + self.from.0,
            (y - ROOM) / self.scale + self.from.1,
        )
    }
}

fn boxed(sign: &'static str, (x, y): (f64, f64), (wide, high): (f64, f64)) -> El {
    el(sign).style(format!(
        "left:{x}px;top:{y}px;width:{wide}px;height:{high}px"
    ))
}

pub fn map(
    held: &Entity<Canvas>,
    canvas: &Canvas,
    window: &mut Window,
    cx: &mut Context<Canvas>,
) -> El {
    let lie = Lie::new(&canvas.all());
    let (graph, laid) = (canvas.shows.graph.clone(), canvas.laid.clone());
    let inks = Family::ALL.map(|family| (family, ink(&["div.w-map", dot(family)], window, cx)));
    // A graph moves with every frame, and may have hundreds of them: they are painted, and no elements.
    let cards = gpui_kit::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            for card in &graph.cards {
                let Some(spot) = laid.at.get(&card.id) else {
                    continue;
                };
                let (x, y) = lie.place((spot.left(), spot.y));
                let (wide, high) = ((spot.w * lie.scale).max(2.), (spot.h * lie.scale).max(2.));
                let own = Bounds::new(
                    bounds.origin + point(px(x as f32), px(y as f32)),
                    size(px(wide as f32), px(high as f32)),
                );
                let known = inks.iter().find(|(family, _)| *family == card.family);
                let ink = known.map(|(_, ink)| *ink).unwrap_or_default();
                window.paint_quad(fill(own, ink).corner_radii(px(2.)));
            }
        },
    );
    let cards = cards.absolute().size_full().into_any_element();
    let (wide, high) = canvas.size();
    let (from, to) = (
        canvas.shown.graph((0., 0.)),
        canvas.shown.graph((wide, high)),
    );
    let clamp = |(x, y): (f64, f64)| {
        let (x, y) = lie.place((x, y));
        (x.clamp(1., lie.size.0 - 1.), y.clamp(1., lie.size.1 - 1.))
    };
    let (from, to) = (clamp(from), clamp(to));
    let sight = boxed("i.w-sight", from, (to.0 - from.0, to.1 - from.1));
    let lies: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    // What is pressed in it comes to the middle of the canvas.
    let goes = {
        let (held, lies) = (held.clone(), lies.clone());
        Rc::new(move |at: gpui_kit::Point<Pixels>, cx: &mut App| {
            let at = at - lies.get().origin;
            let (x, y) = lie.graph((f64::from(at.x), f64::from(at.y)));
            held.update(cx, |canvas, cx| {
                let (wide, high) = canvas.size();
                let z = canvas.shown.z;
                let view = View {
                    x: wide / 2. - x * z,
                    y: high / 2. - y * z,
                    z,
                };
                canvas.put(view, cx);
            });
        })
    };
    let (pressed, dragged) = (goes.clone(), goes);
    el("div.w-map")
        .key("graph/map")
        .role("img")
        .says("Map of the graph")
        .style(format!("width:{}px;height:{}px", lie.size.0, lie.size.1))
        .lies(move |bounds, _, _| lies.set(bounds))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window: &mut Window, cx| {
                cx.stop_propagation();
                window.prevent_default();
                pressed(event.position, cx);
            },
        )
        .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
            if event.pressed_button == Some(MouseButton::Left) {
                dragged(event.position, cx);
            }
        })
        .put(cards)
        .child(sight)
}

fn dot(family: Family) -> &'static str {
    match family {
        Family::Agents => "i.w-dot-card.f-agents",
        Family::You => "i.w-dot-card.f-you",
        Family::Order => "i.w-dot-card.f-order",
        Family::Computer => "i.w-dot-card.f-computer",
        Family::Start => "i.w-dot-card.f-start",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::graph::lay::Around;

    #[test]
    fn the_map_holds_the_whole_graph() {
        let all = Around {
            left: -100.,
            top: 0.,
            right: 300.,
            foot: 1600.,
        };
        let lie = Lie::new(&all);
        assert!((lie.size.1 - HIGH).abs() < 1e-9 && lie.size.0 < WIDE);
        assert_eq!(lie.place((-100., 0.)), (ROOM, ROOM));
        let (x, y) = lie.graph(lie.place((40., 900.)));
        assert!((x - 40.).abs() < 1e-9 && (y - 900.).abs() < 1e-9);
    }
}
