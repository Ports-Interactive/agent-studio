//! Where the keyboard goes in the list as the row or the card it was on leaves, or moves elsewhere.
use super::{List, Shown};
use crate::sidebar::{
    lines::{Line, chat_key},
    state::acts_on,
};
use agent_studio_markup::stays_out_of_view;
use gpui_kit::{App, Context, SharedString, Window};
use std::{mem::discriminant, rc::Rc};

/// Where the keyboard goes once the lines are laid out again.
pub(super) enum Wanted {
    /// The row that took the place of one that left, which is the next one of the list as it was; the
    /// open chat's row where the one that left was open.
    Row {
        key: SharedString,
        before: Rc<Shown>,
    },
    /// The chat that is back which took the place of `chat` among those.
    Card {
        chat: SharedString,
        at: usize,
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

    /// The chats that are back, and the line they are in.
    fn cards(&self) -> Option<(usize, Vec<SharedString>)> {
        let mut lines = self.lines.iter().enumerate();
        lines.find_map(|(at, placed)| match &placed.line {
            Line::Backs(projects) => {
                let chats = projects.iter().flatten();
                Some((at, chats.map(|own| own.0.clone()).collect()))
            }
            _ => None,
        })
    }
}

impl List {
    /// Does what was wanted of the keyboard, now that the lines are where they are.
    pub(super) fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        let shows = self.shows_keyboard(window);
        let mut card = None;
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
            Wanted::Card { chat, at } => {
                // It opened its chat instead, whose composer took the keyboard.
                if !self.panel.contains_focused(window, cx) {
                    return;
                }
                let (line, cards) = self.shown.cards().unwrap_or_default();
                // What was done to it is still being saved.
                if cards.contains(&chat) {
                    self.wanted = Some(Wanted::Card { chat, at });
                    return;
                }
                let next = cards.get(at).or_else(|| cards.get(at.checked_sub(1)?));
                card = next.map(|next| card_focus(&format!("card:{next}")));
                let first = self.shown.rows().first().copied();
                (next.map(|_| line).or(first), shows)
            }
        };
        let handle = match at {
            Some(at) => {
                if reveal {
                    self.reveal(at, window);
                }
                let key = card.unwrap_or_else(|| self.shown.key(at));
                self.handle(&key, cx)
            }
            None => self.tab.clone(),
        };
        window.defer(cx, move |window, cx| {
            if !reveal {
                stays_out_of_view(&handle, window, cx);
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
            self.puts_away = Some(discriminant(&self.shown.lines[at].line));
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

    /// As `leave`, for one of the chats that are back.
    pub fn leave_card(
        &mut self,
        id: &SharedString,
        act: fn(&SharedString, &mut App),
        cx: &mut Context<Self>,
    ) {
        let (line, cards) = self.shown.cards().unwrap_or_default();
        if let Some(at) = cards.iter().position(|own| own == id) {
            self.puts_away = Some(discriminant(&self.shown.lines[line].line));
            let chat = id.clone();
            self.wanted = Some(Wanted::Card { chat, at });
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
