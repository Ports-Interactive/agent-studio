//! Where the keyboard goes in the list as the row or the card it was on leaves, or moves elsewhere.
use super::{List, Shown};
use crate::{
    sidebar::{
        lines::{Line, chat_key},
        state::acts_on,
    },
    ui::stays_out_of_view,
};
use gpui_kit::{App, Context, SharedString, Window};
use std::rc::Rc;

/// Where the keyboard goes once the lines are laid out again.
pub(super) enum Wanted {
    /// The row that took the place of one that left, which is the next one of the list as it was; the
    /// open chat's row where the one that left was open.
    Row {
        key: SharedString,
        before: Rc<Shown>,
    },
    /// A card that took the place of the one of `chat`.
    Card {
        chat: SharedString,
        at: usize,
        reset: bool,
    },
    Line {
        key: SharedString,
        reveal: bool,
    },
}

impl Shown {
    /// The rows of chats and drafts, which the keyboard goes on to as one leaves.
    fn rows(&self) -> Vec<usize> {
        let row = |line: &Line| matches!(line, Line::Chat { .. } | Line::Draft(_));
        let lines = self.lines.iter().enumerate();
        lines
            .filter(|(_, placed)| row(&placed.line))
            .map(|(at, _)| at)
            .collect()
    }

    fn cards(&self, of_reset: bool) -> Vec<usize> {
        let card = |line: &Line| matches!(line, Line::Card { reset, .. } if *reset == of_reset);
        let lines = self.lines.iter().enumerate();
        lines
            .filter(|(_, placed)| card(&placed.line))
            .map(|(at, _)| at)
            .collect()
    }
}

impl List {
    /// Does what was wanted of the keyboard, now that the lines are where they are.
    pub(super) fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        let shows = self.shows_keyboard(window);
        let (at, reveal) = match wanted {
            Wanted::Line { key, reveal } => (self.shown.find(&key), reveal),
            Wanted::Row { key, before } => {
                let rows = before.rows();
                let own = rows.iter().position(|at| before.key(*at) == key);
                let (above, below) = rows.split_at(own.unwrap_or(0));
                // From itself on, then up from it.
                let mut rows = below.iter().chain(above.iter().rev());
                let next = rows.find_map(|at| self.shown.find(&before.key(*at)));
                (next, shows)
            }
            Wanted::Card { chat, at, reset } => {
                // It opened its chat instead, whose composer took the keyboard.
                if !self.panel.contains_focused(window, cx) {
                    return;
                }
                let cards = self.shown.cards(reset);
                let stays = |at: &usize| {
                    let line = &self.shown.lines[*at].line;
                    matches!(line, Line::Card { chat: own, .. } if *own == chat)
                };
                // What was done to it is still being saved.
                if cards.iter().any(stays) {
                    self.wanted = Some(Wanted::Card { chat, at, reset });
                    return;
                }
                let next = cards.get(at).or_else(|| cards.get(at.checked_sub(1)?));
                let first = self.shown.rows().first().copied();
                (next.copied().or(first), shows)
            }
        };
        let handle = match at {
            Some(at) => {
                if reveal {
                    self.reveal(at);
                }
                let mut key = self.shown.key(at);
                if matches!(self.shown.lines[at].line, Line::Card { .. }) {
                    key = card_focus(&key);
                }
                self.handle(&key, cx)
            }
            None => self.tab.clone(),
        };
        window.defer(cx, move |window, cx| {
            if !reveal {
                stays_out_of_view(&handle, cx);
            }
            handle.focus(window, cx);
        });
    }

    /// Does `act` to the chat or draft `id`, which may leave the list: the keyboard goes on to what is
    /// in its place then.
    pub fn leave(
        &mut self,
        id: &SharedString,
        cx: &mut Context<Self>,
        act: impl FnOnce(&SharedString, &mut App) + 'static,
    ) {
        let own = |line: &Line| match line {
            Line::Chat { id: own, .. } | Line::Draft(own) => own == id,
            _ => false,
        };
        if let Some(at) = self.shown.lines.iter().position(|placed| own(&placed.line)) {
            self.wanted = Some(Wanted::Row {
                key: self.shown.key(at),
                before: self.shown.clone(),
            });
        }
        let id = id.clone();
        // Acting reads and changes what this list is made of.
        cx.defer(move |cx| {
            acts_on(std::slice::from_ref(&id), cx);
            act(&id, cx);
        });
        cx.notify();
    }

    /// As `leave`, for a card atop Active.
    pub fn leave_card(
        &mut self,
        id: &SharedString,
        act: fn(&SharedString, &mut App),
        cx: &mut Context<Self>,
    ) {
        let found = self
            .shown
            .lines
            .iter()
            .find_map(|placed| match &placed.line {
                Line::Card { chat, reset } if chat == id => Some(*reset),
                _ => None,
            });
        if let Some(reset) = found {
            let cards = self.shown.cards(reset);
            let own = |at: &usize| {
                let line = &self.shown.lines[*at].line;
                matches!(line, Line::Card { chat, .. } if chat == id)
            };
            let at = cards.iter().position(own).unwrap_or(0);
            let chat = id.clone();
            self.wanted = Some(Wanted::Card { chat, at, reset });
        }
        let id = id.clone();
        cx.defer(move |cx| act(&id, cx));
        cx.notify();
    }

    /// The keyboard follows the chat to where its row is now.
    pub fn follow(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted = Some(Wanted::Line {
            key: chat_key(id),
            reveal: self.shows_keyboard(window),
        });
        cx.notify();
    }

    /// Whether what takes the keyboard comes into view for it. Who pressed with the pointer sees the
    /// list as it is under that, and assistive technology presses without having moved it there.
    fn shows_keyboard(&self, window: &Window) -> bool {
        let by_hand = window.is_a11y_active() && !self.is_pointed(window);
        window.last_input_was_keyboard() || by_hand
    }
}

/// The place for the keyboard of a card's first button.
pub(super) fn card_focus(card: &str) -> SharedString {
    format!("{card}/open").into()
}
