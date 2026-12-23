//! The small map of a large graph at the canvas's lower right (@xyflow/svelte's MiniMap): all of its
//! cards, what is out of sight dimmed. Dragging in it moves the view, and the wheel zooms it.
use super::{
    Canvas,
    controls::MARGIN,
    view::{Rect, bounds as around},
};
use crate::{look::HasLook, ui::hairline, wheel::LINE};
use agent_studio_core::workflows::model::Position;
use gpui_kit::{
    App, Bounds, Corners, CursorStyle, Entity, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Role, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement, Styled, canvas, div, fill, point, px, size,
};

const WIDTH: f64 = 200.0;
const HEIGHT: f64 = 150.0;
/// How round its cards are, in the graph.
const ROUND: f64 = 5.0;
/// The room around the graph, in the map.
const ROOM: f64 = 5.0;

/// How the graph lies in the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lie {
    /// The part of the graph the map holds.
    from: Position,
    /// How much of the graph a pixel of the map is, the room around it left out.
    scale: f64,
    /// How much it is with that room.
    unit: f64,
    /// What the canvas shows.
    sight: Rect,
}

impl Lie {
    fn new(cards: &[Rect], sight: Rect) -> Self {
        let whole = around(cards.iter().chain([&sight])).unwrap_or(sight);
        let scale = (whole.width / WIDTH).max(whole.height / HEIGHT);
        let (width, height) = (scale * WIDTH, scale * HEIGHT);
        let room = ROOM * scale;
        Self {
            from: Position {
                x: whole.x - (width - whole.width) / 2.0 - room,
                y: whole.y - (height - whole.height) / 2.0 - room,
            },
            scale,
            // The map keeps its shape: the side with less room decides.
            unit: ((width + 2.0 * room) / WIDTH).max((height + 2.0 * room) / HEIGHT),
            sight,
        }
    }

    /// Where `rect` of the graph is in the map.
    fn place(&self, rect: &Rect) -> Rect {
        Rect {
            x: (rect.x - self.from.x) / self.unit,
            y: (rect.y - self.from.y) / self.unit,
            width: rect.width / self.unit,
            height: rect.height / self.unit,
        }
    }
}

impl Canvas {
    fn lie(&self) -> Option<Lie> {
        let (width, height) = self.size?;
        Some(Lie::new(
            &self.scene.rects(),
            self.view.shown(width, height),
        ))
    }

    /// The pointer went to `to` with the map's ground in hand.
    fn drag_map(&mut self, to: gpui_kit::Point<Pixels>, cx: &mut gpui_kit::Context<Self>) {
        let (Some(from), Some(lie)) = (self.maps, self.lie()) else {
            return;
        };
        self.maps = Some(to);
        let by = to - from;
        let zoom = self.view.zoom;
        let far = lie.scale * zoom.max(zoom.ln());
        self.flying = None;
        self.panned = true;
        self.view = self
            .view
            .moved(-f64::from(by.x) * far, -f64::from(by.y) * far);
        cx.notify();
    }
}

fn shown(rect: Rect, corner: gpui_kit::Point<Pixels>) -> Bounds<Pixels> {
    let from = point(px(rect.x as f32), px(rect.y as f32));
    let extent = size(px(rect.width as f32), px(rect.height as f32));
    Bounds::new(corner + from, extent)
}

pub fn map(held: &Entity<Canvas>, cx: &App) -> impl IntoElement {
    let look = cx.look();
    let line = hairline(&look);
    let (entity, moving, wheeling, down) = (held.clone(), held.clone(), held.clone(), held.clone());
    let drawing = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let look = cx.look();
            let canvas = entity.read(cx);
            let Some(lie) = canvas.lie() else { return };
            let corner = bounds.origin;
            for card in canvas.scene.rects() {
                let radius = px((ROUND / lie.unit) as f32);
                let place = fill(shown(lie.place(&card), corner), look.surface_3);
                window.paint_quad(place.corner_radii(Corners::all(radius)));
            }
            // All around what the canvas shows.
            let dim = look.bg.opacity(0.6);
            let sight = shown(lie.place(&lie.sight), corner);
            let (left, top) = (
                sight.left().max(bounds.left()),
                sight.top().max(bounds.top()),
            );
            let right = sight.right().min(bounds.right());
            let bottom = sight.bottom().min(bounds.bottom());
            for around in [
                Bounds::from_corners(corner, point(bounds.right(), top)),
                Bounds::from_corners(point(bounds.left(), bottom), bounds.bottom_right()),
                Bounds::from_corners(point(bounds.left(), top), point(left, bottom)),
                Bounds::from_corners(point(right, top), point(bounds.right(), bottom)),
            ] {
                window.paint_quad(fill(around, dim));
            }
            let canvas = moving.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                if canvas.read(cx).maps.is_some() {
                    canvas.update(cx, |canvas, cx| canvas.drag_map(event.position, cx));
                }
            });
            let canvas = moving.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                if canvas.read(cx).maps.is_some() {
                    canvas.update(cx, |canvas, _| canvas.maps = None);
                }
            });
        },
    );
    div()
        .id("map")
        .role(Role::Image)
        .aria_label("Mini Map")
        .absolute()
        .right(px(MARGIN) + line)
        .bottom(px(MARGIN) + line)
        .occlude()
        .cursor(CursorStyle::Arrow)
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_md)
        .overflow_hidden()
        .bg(look.surface_1)
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            down.update(cx, |canvas, _| canvas.maps = Some(event.position));
        })
        .on_scroll(move |event: &ScrollEvent, _, cx| {
            let by = match event.delta {
                ScrollDelta::Lines(lines) => f64::from(lines.y * LINE),
                ScrollDelta::Pixels(pixels) => f64::from(pixels.y),
            };
            wheeling.update(cx, |canvas, cx| {
                canvas.panned = true;
                canvas.zoom_by(2f64.powf(by * 0.002), cx);
            });
            cx.stop_propagation();
        })
        .child(
            div()
                .w(px(WIDTH as f32))
                .h(px(HEIGHT as f32))
                .child(drawing.size_full()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_holds_the_graph_and_what_the_canvas_shows_of_it() {
        let card = |x: f64, y: f64| Rect {
            x,
            y,
            width: 248.0,
            height: 96.0,
        };
        let sight = Rect {
            x: -100.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let lie = Lie::new(&[card(0.0, 0.0), card(0.0, 1504.0)], sight);
        let first = lie.place(&card(0.0, 0.0));
        let last = lie.place(&card(0.0, 1504.0));
        assert!(first.y > 0.0 && last.bottom() < HEIGHT);
        let seen = lie.place(&sight);
        assert!(seen.x > 0.0 && seen.right() < WIDTH);
        // As far from the top as from the bottom.
        assert!((first.y - (HEIGHT - last.bottom())).abs() < 1e-9);
    }
}
