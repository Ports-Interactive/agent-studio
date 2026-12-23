//! A message of the chat as pieces of its column (MessageView.svelte): the day it begins, then what
//! its kind shows. Each other area gives the pieces of its part, and the room around them is here.
use super::{
    Of, Piece, bubble,
    days::{Day, day_at},
    notes, reply,
};
use crate::{
    format::{self, Millis},
    look::HasLook,
    model::{HasModel, Role},
    motion::entering,
    ui::{Hinted, TextStyles, faded, made_of, measured},
};
use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

/// The side of an avatar, and the room between it and what a message says.
pub const AVATAR: f32 = 28.;
const GAP: f32 = 14.;
/// Where what a message says begins.
pub const BESIDE: f32 = AVATAR + GAP;
/// What was written this lately fades in. What a chat already holds as it opens shows at once, and
/// so does a message of a computer whose clock is far from this one's.
const FRESH: Millis = 1500;

/// The room a piece has around what it draws.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub before: f32,
    pub above: f32,
    pub below: f32,
}

impl Piece {
    /// The piece with room around it.
    pub(super) fn within(self, room: Room) -> Self {
        let draw = self.draw;
        let around = [room.before, room.above, room.below].map(f32::to_bits);
        Self {
            made: made_of((self.made, around)),
            draw: std::rc::Rc::new(move |window, cx| {
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .pl(px(room.before))
                    .mt(px(room.above.min(0.)))
                    .pt(px(room.above.max(0.)))
                    // Less than none draws the next piece nearer.
                    .mb(px(room.below.min(0.)))
                    .pb(px(room.below.max(0.)))
                    .child(draw(window, cx))
                    .into_any_element()
            }),
            ..self
        }
    }

    /// The piece beside a message's avatar, where what it says stands.
    pub(super) fn beside(self) -> Self {
        self.within(Room {
            before: BESIDE,
            ..Room::default()
        })
    }

    /// The piece as it fades in, opacity alone, over `--duration`.
    pub(super) fn entering(self) -> Self {
        let (draw, key) = (self.draw, self.key.clone());
        Self {
            made: made_of((self.made, "enters")),
            draw: std::rc::Rc::new(move |window, cx| {
                let over = cx.look().duration;
                let id = ElementId::from(SharedString::from(format!("{key}/enters")));
                let shown = entering(&id, over, window, cx);
                faded(draw(window, cx), shown).into_any_element()
            }),
            ..self
        }
    }
}

/// The room above each of the blocks whose `margins` these are, then the one below the last: the
/// larger of two that meet, less what one of them takes back.
fn rooms(margins: &[[f32; 2]]) -> Vec<f32> {
    let met = |at: usize| {
        let above = at.checked_sub(1).map_or(0., |above| margins[above][1]);
        let below = margins.get(at).map_or(0., |margins| margins[0]);
        above.max(below).max(0.) + above.min(below).min(0.)
    };
    (0..=margins.len()).map(met).collect()
}

/// `pieces`, which stand one below the other in one block, with the room their margins come to.
pub fn collapsed(pieces: Vec<Piece>) -> Vec<Piece> {
    let margins: Vec<[f32; 2]> = pieces.iter().map(|piece| piece.margins).collect();
    let rooms = rooms(&margins);
    let count = pieces.len();
    let pieces = pieces.into_iter().enumerate().map(|(at, piece)| {
        let below = if at + 1 == count { rooms[count] } else { 0. };
        match (rooms[at], below) {
            (0., 0.) => piece,
            (above, below) => piece.margins(0., 0.).within(Room {
                above,
                below,
                ..Room::default()
            }),
        }
    });
    pieces.collect()
}

/// The pieces of a message with the room it has above its first and below its last.
pub fn padded(mut pieces: Vec<Piece>, above: f32, below: f32) -> Vec<Piece> {
    if pieces.is_empty() {
        return pieces;
    }
    let first = pieces.remove(0).within(Room {
        above,
        ..Room::default()
    });
    pieces.insert(0, first);
    let last = pieces.pop().expect("it has a piece").within(Room {
        below,
        ..Room::default()
    });
    pieces.push(last);
    pieces
}

/// Whether what was written at `at` was written just now.
pub fn is_fresh(at: &str, cx: &App) -> bool {
    let now = cx.model().clock.read(cx).now();
    format::parse(at).is_some_and(|at| (now - at).abs() < FRESH)
}

/// The pieces of the message `of`, which is the chat's at `at`. Its days are named from `today`, and
/// left out without it.
pub fn pieces(of: &Of, at: usize, today: Option<Millis>, cx: &mut App) -> Vec<Piece> {
    let chat = of.chat.read(cx);
    let Some(message) = chat.messages.get(at) else {
        return Vec::new();
    };
    let day = today.and_then(|today| day_at(&chat.messages, at, today));
    let (role, fresh) = (message.role, message.created_at.clone());
    let fresh = is_fresh(&fresh, cx);
    let mut pieces = match role {
        Role::Assistant => reply::pieces(of, at, cx),
        Role::User => notes::pieces(of, cx).unwrap_or_else(|| bubble::pieces(of, cx)),
    };
    if fresh {
        pieces = pieces.into_iter().map(Piece::entering).collect();
    }
    if let Some(day) = day {
        pieces.insert(0, division(of, day));
    }
    pieces
}

/// The day a chat goes on, above that day's first message: its name between hairlines
/// (`.message-day`).
fn division(of: &Of, day: Day) -> Piece {
    let key = of.key("day");
    let name = key.clone();
    Piece::new(key, 0, move |_, cx| {
        let look = cx.look();
        let line = || div().flex_1().h(px(1.)).bg(look.border);
        let line_of = |height: Pixels| div().flex().flex_1().h(height).items_center();
        let height = look.line(look.text_xs);
        let row = div()
            .id(name.clone())
            .role(gpui_kit::Role::Splitter)
            .aria_label(day.name.clone())
            .flex()
            .items_center()
            .gap(px(12.))
            .mt(px(12.))
            .mb(px(2.))
            .text_color(look.text_muted)
            .sized(look.text_xs, &look)
            .weight(500.)
            .child(line_of(height).child(line()))
            .child(
                div()
                    .id("name")
                    .flex_none()
                    .hint(day.date.clone())
                    .child(day.name.clone()),
            )
            .child(line_of(height).child(line()));
        measured("day", row).into_any_element()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_larger_of_two_margins_that_meet_is_the_room_between() {
        assert_eq!(rooms(&[[0., 4.], [0., 0.]]), [0., 4., 0.]);
        // Two cards share what each asks for, and the ends keep their own.
        assert_eq!(
            rooms(&[[14., 14.], [14., 14.], [16., 4.]]),
            [14., 14., 16., 4.]
        );
        assert_eq!(rooms(&[[0., 14.], [-6., 0.]]), [0., 8., 0.]);
        assert_eq!(rooms(&[]), [0.]);
    }
}
