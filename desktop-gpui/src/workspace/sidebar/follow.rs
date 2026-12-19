//! After a sidebar archive, discard or reminder dismissal, Tab must
//! continue on the actual replacement control. A new heading or a removed
//! folder changes list indices without changing the user's ordinal.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Chat,
    Reminder(bool),
}

impl Kind {
    fn of(row: &Entry) -> Option<Self> {
        match row {
            Entry::Conversation { .. } | Entry::Scratch(_) => Some(Self::Chat),
            Entry::Reminder { reset, .. } => Some(Self::Reminder(*reset)),
            _ => None,
        }
    }
}

pub(super) struct RowFocus {
    target: Option<(String, Kind)>,
    handle: FocusHandle,
}

impl RowFocus {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            target: None,
            handle: cx.focus_handle().tab_stop(true),
        }
    }

    /// Only the nominated row tracks this handle. No per-row focus map,
    /// even if the user has opened several thousand chats.
    pub(super) fn track(
        &self,
        row: Stateful<Div>,
        id: &str,
        reminder: Option<bool>,
    ) -> Stateful<Div> {
        if self.target.as_ref().is_some_and(|(key, kind)| {
            key == id && *kind == reminder.map_or(Kind::Chat, Kind::Reminder)
        }) {
            row.track_focus(&self.handle)
        } else {
            row
        }
    }
}

pub(super) struct Departure {
    id: String,
    kind: Kind,
    ordinal: usize,
    open: bool,
}

#[derive(PartialEq, Eq, Debug)]
enum Destination {
    Keep,
    Row(usize),
    Tab,
}

impl Departure {
    fn from(rows: &[Entry], index: usize, active: &str) -> Option<Self> {
        let row = rows.get(index)?;
        let kind = Kind::of(row)?;
        Some(Self {
            id: row.id().to_owned(),
            kind,
            ordinal: rows[..index]
                .iter()
                .filter(|r| Kind::of(r) == Some(kind))
                .count(),
            open: kind == Kind::Chat && row.id() == active,
        })
    }

    fn next(&self, rows: &[Entry], active: &str) -> Destination {
        let mut ordinal = 0;
        let mut neighbor = None;
        let mut current = None;
        let mut first_chat = None;
        for (index, row) in rows.iter().enumerate() {
            let Some(kind) = Kind::of(row) else {
                continue;
            };
            if kind == Kind::Chat && first_chat.is_none() {
                first_chat = Some(index);
            }
            if kind != self.kind {
                continue;
            }
            if row.id() == self.id {
                // A guard rejected the action (e.g. a new reply began).
                return Destination::Keep;
            }
            if self.open && row.id() == active {
                current = Some(index);
            }
            if ordinal <= self.ordinal {
                neighbor = Some(index);
            }
            ordinal += 1;
        }
        current
            .or(neighbor)
            .or(first_chat)
            .map_or(Destination::Tab, Destination::Row)
    }
}

impl Studio {
    pub(super) fn leaving_row(&self, index: usize, id: &str, cx: &App) -> Option<Departure> {
        if self.history {
            return None;
        }
        let ws = self.ws();
        Departure::from(
            &ws.navigation_rows(false, cx).rows,
            index,
            ws.repos.index.lead(&ws.active),
        )
        .filter(|departed| departed.id == id)
    }

    /// A context menu opened on a specific focused chat belongs to that
    /// chat even if its pin or snooze state changed while the menu was up.
    pub(super) fn restore_menu_row(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws();
        if !ws.nav.menu.return_to_row || ws.panel.is_some() {
            return false;
        }
        let rows = ws.navigation_rows(self.history, cx);
        let Some(index) = rows
            .rows
            .iter()
            .position(|row| Kind::of(row) == Some(Kind::Chat) && row.id() == id)
        else {
            return false;
        };
        self.focus_navigation_row(index, id, Kind::Chat, w, cx);
        true
    }

    fn focus_navigation_row(
        &mut self,
        index: usize,
        id: &str,
        kind: Kind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let history = self.history as usize;
        let nav = &mut self.ws_mut().nav;
        nav.keyboard = false;
        nav.index = index;
        nav.row_focus.target = Some((id.to_owned(), kind));
        nav.scroll[history].scroll_to_item(index, ScrollStrategy::Nearest);
        nav.row_focus.handle.focus(w, cx);
        cx.notify();
    }

    pub(super) fn follow_row(
        &mut self,
        departed: Option<Departure>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(departed) = departed else {
            return;
        };
        let ws = self.ws();
        if self.history || ws.panel.is_some() || ws.workflow_mode() || ws.shelf_tab().is_some() {
            return;
        }
        let rows = ws.navigation_rows(false, cx);
        let next = departed.next(&rows.rows, ws.repos.index.lead(&ws.active));
        match next {
            Destination::Keep => {}
            Destination::Tab => {
                let nav = &mut self.ws_mut().nav;
                nav.keyboard = false;
                nav.row_focus.target = None;
                nav.index = 0;
                nav.tab.focus(w, cx);
                cx.notify();
            }
            Destination::Row(index) => {
                let row = &rows.rows[index];
                let Some(kind) = Kind::of(row) else {
                    return;
                };
                self.focus_navigation_row(index, row.id(), kind, w, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Departure, Destination::*, Entry};
    fn chat(s: &str) -> Entry {
        Entry::Conversation {
            id: s.into(),
            pinned: None,
            scope: String::new(),
        }
    }
    fn due(s: &str, reset: bool) -> Entry {
        Entry::Reminder {
            id: s.into(),
            reset,
        }
    }
    #[test]
    fn keyboard_archive_keeps_ordinal_across_sections_and_prefers_the_open_successor() {
        let before = [
            Entry::Heading("A"),
            chat("a"),
            chat("b"),
            Entry::Heading("C"),
            chat("c"),
        ];
        let closed = Departure::from(&before, 2, "a").unwrap();
        let open = Departure::from(&before, 2, "b").unwrap();
        assert_eq!(closed.next(&before, "a"), Keep);
        let after = [
            Entry::Heading("A"),
            chat("a"),
            Entry::Heading("C"),
            chat("c"),
        ];
        assert_eq!(closed.next(&after, "a"), Row(3));
        assert_eq!(open.next(&after, "a"), Row(1));
        assert_eq!(closed.next(&[Entry::Scratch("s".into())], ""), Row(0));
        assert_eq!(open.next(&[], ""), Tab);
        assert_eq!(open.next(&[due("due", true)], ""), Tab);
        assert!(Departure::from(&before, 0, "").is_none());
        assert!(Departure::from(&before, 7, "").is_none());
    }
    #[test]
    fn snoozes_and_resets_have_separate_replacement_lists() {
        let before = [due("a", false), due("b", false), due("c", true)];
        let next = Departure::from(&before, 0, "a").unwrap();
        let reset = Departure::from(&before, 2, "c").unwrap();
        assert_eq!(next.next(&[due("b", false), due("c", true)], "a"), Row(0));
        assert_eq!(next.next(&[due("c", true), chat("d")], "a"), Row(1));
        assert_eq!(next.next(&[due("c", true)], "a"), Tab);
        assert_eq!(reset.next(&[due("a", false), due("d", true)], ""), Row(1));
        assert_eq!(reset.next(&[due("a", false)], ""), Tab);
    }
}
