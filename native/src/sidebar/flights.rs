//! The wire a message travels along from one chat's row to another's (`MessageFlights.svelte`), drawn
//! over the list by a view of its own, so that a frame of it draws nothing else again.
use super::{
    lines::{Line, chat_key},
    list::Shown,
    mail::Travels,
    state::{Lists, lists},
    wire::{self, End, Point as At, Stretch, Wire},
};
use crate::{
    look::HasLook,
    model::HasModel,
    reservations::{self, Message},
    ui::{marks_move, measured},
};
use gpui_kit::{
    App, Bounds, BoxShadow, Context, Entity, Hsla, IntoElement, ParentElement, PathBuilder, Pixels,
    Point, Render, SharedString, Styled, Window, canvas, div, fill, point, px,
};
use std::{cell::RefCell, rc::Rc, time::Instant};

/// Where the list lay when it was last drawn.
#[derive(Clone)]
pub struct Laid {
    pub shown: Rc<Shown>,
    pub origin: Point<Pixels>,
    pub view: Bounds<Pixels>,
}

/// What the list tells what is drawn over it and around it.
#[derive(Default)]
pub struct Stage {
    pub laid: Option<Laid>,
    pub travels: Travels,
    /// It has more than its room shows at once: a browser then has it, and what stands under it, on
    /// layers of their own (`ui::layered`).
    pub scrolls: bool,
}

pub type Shared = Rc<RefCell<Stage>>;

/// A message on its way.
struct Flight {
    message: u64,
    wire: Wire,
    began: Instant,
    landed: bool,
}

pub struct Flights {
    stage: Shared,
    lists: Entity<Lists>,
    flights: Vec<Flight>,
}

impl Flights {
    pub fn new(stage: &Shared, cx: &mut Context<Self>) -> Self {
        Self {
            stage: stage.clone(),
            lists: lists(cx),
            flights: Vec::new(),
        }
    }

    /// Sends off the messages this window has not shown yet.
    fn launch(&mut self, window: &Window, cx: &mut Context<Self>) {
        let messages = reservations::messages(cx);
        let now = cx.model().clock.read(cx).now();
        let fresh = self.stage.borrow_mut().travels.take(&messages, now);
        if fresh.is_empty() {
            return;
        }
        let (moves, began) = (marks_move(cx), cx.background_executor().now());
        for message in fresh {
            let wire = moves.then(|| self.plan(&message, window, cx)).flatten();
            match wire {
                Some(wire) => self.flights.push(Flight {
                    message: message.id,
                    wire,
                    began,
                    landed: false,
                }),
                None => self.land(message.id, cx),
            }
        }
    }

    /// Its envelope shows from now on.
    fn land(&self, message: u64, cx: &mut Context<Self>) {
        self.stage.borrow_mut().travels.land(message);
        let lists = self.lists.clone();
        cx.defer(move |cx| lists.update(cx, |_, cx| cx.notify()));
    }

    /// How a message travels, from where its rows are now.
    fn plan(&self, message: &Message, window: &Window, cx: &App) -> Option<Wire> {
        let stage = self.stage.borrow();
        let laid = stage.laid.as_ref()?;
        let list = (laid.view.top().as_f32(), laid.view.bottom().as_f32());
        let look = cx.look();
        let end = |id: &SharedString| -> Option<(End, f32)> {
            let key = chat_key(id);
            let board = laid.shown.board.borrow();
            let row = laid.shown.lines.iter().find(|placed| {
                matches!(&placed.line, Line::Chat { .. })
                    && placed.line.key(&board, laid.shown.scope) == key
            })?;
            let left = laid.origin.x.as_f32() + laid.shown.left_of(row);
            let top = laid.origin.y.as_f32() + row.top;
            let current = cx.model().nav.read(cx).chat() == Some(id);
            // It plugs into the mark the row starts with, or into the bar of the open chat's row,
            // which it meets without crossing.
            let mark = look.control_px(7.).as_f32() + 8. - 9.;
            let at = At {
                x: if current { left } else { left + mark },
                y: top + row.height / 2.,
            };
            Some((wire::end(at, (top, top + row.height), list), left))
        };
        let (sender, reader) = (end(&message.from), end(&message.to));
        let shown = |end: &Option<(End, f32)>| {
            let end = end.as_ref().map(|(end, _)| end);
            end.filter(|end| end.shown).map(|end| end.at)
        };
        let from = match &sender {
            Some((end, _)) => *end,
            None => wire::drop_from(shown(&reader)?),
        };
        let to = match &reader {
            Some((end, _)) => *end,
            None => wire::lift_to(shown(&sender)?),
        };
        let lefts: Vec<f32> = [&sender, &reader]
            .into_iter()
            .flatten()
            .map(|(_, left)| *left)
            .collect();
        Wire::new(from, to, wire::rail(&lefts), window.scale_factor())
    }
}

/// Draws what of a wire shows `ms` after it set off.
fn draw(wire: &Wire, ms: f32, color: Hsla, window: &mut Window) {
    let (tail, head) = wire.shown(ms);
    let half = wire.line / 2.;
    let mut along = 0.;
    for stretch in &wire.stretches {
        let length = stretch.length();
        let (from, to) = ((tail - along).max(0.), (head - along).min(length));
        along += length;
        if to <= from {
            continue;
        }
        let (a, b) = (stretch.at(from), stretch.at(to));
        if let Stretch::Straight { .. } = stretch {
            let level = (a.y - b.y).abs() < 0.01;
            let (across, down) = if level { (0., half) } else { (half, 0.) };
            let part = Bounds::from_corners(
                point(px(a.x.min(b.x) - across), px(a.y.min(b.y) - down)),
                point(px(a.x.max(b.x) + across), px(a.y.max(b.y) + down)),
            );
            window.paint_quad(fill(part, color));
            continue;
        }
        let mut bend = PathBuilder::stroke(px(wire.line));
        bend.move_to(point(px(a.x), px(a.y)));
        let steps = 8;
        for step in 1..=steps {
            let at = stretch.at(from + (to - from) * step as f32 / steps as f32);
            bend.line_to(point(px(at.x), px(at.y)));
        }
        if let Ok(bend) = bend.build() {
            window.paint_path(bend, color);
        }
    }
}

/// The bright point that leads it, with a soft glow.
fn lead(at: At, shows: f32, origin: Point<Pixels>, color: Hsla) -> impl IntoElement {
    let glow = BoxShadow {
        color: color.opacity(0.55),
        offset: point(px(0.), px(0.)),
        blur_radius: px(6.),
        spread_radius: px(1.5),
        inset: false,
    };
    let point = div()
        .size(px(5.))
        .rounded_full()
        .bg(color)
        .shadow(vec![glow])
        .opacity(shows);
    div()
        .absolute()
        .left(px(at.x) - origin.x - px(2.5))
        .top(px(at.y) - origin.y - px(2.5))
        .child(measured("wire", point))
}

impl Render for Flights {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.launch(window, cx);
        let look = cx.look();
        let now = cx.background_executor().now();
        let color = look.accent_strong;
        let ms = move |began: Instant| now.saturating_duration_since(began).as_secs_f32() * 1000.;
        for at in 0..self.flights.len() {
            let flight = &mut self.flights[at];
            if !flight.landed && ms(flight.began) >= flight.wire.arrives {
                flight.landed = true;
                let message = flight.message;
                self.land(message, cx);
            }
        }
        self.flights
            .retain(|flight| ms(flight.began) < flight.wire.total);
        if !self.flights.is_empty() {
            window.request_animation_frame();
        }
        let heads: Vec<(At, f32)> = self
            .flights
            .iter()
            .filter_map(|flight| flight.wire.head(ms(flight.began)))
            .collect();
        let wires: Vec<(Wire, f32)> = self
            .flights
            .iter()
            .map(|flight| (flight.wire.clone(), ms(flight.began)))
            .collect();
        // Where the sidebar lies in the window: at its corner, where the wires are measured from.
        let origin = point(px(0.), px(0.));
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        for (wire, ms) in &wires {
                            draw(wire, *ms, color, window);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(
                heads
                    .into_iter()
                    .map(|(at, shows)| lead(at, shows, origin, color)),
            )
    }
}
