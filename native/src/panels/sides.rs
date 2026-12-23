//! What a chat shows beside its conversation (src/lib/side-panels.ts): an artifact, large over the
//! window or in the side panel, and the sub-agent whose conversation that panel shows. A side panel
//! belongs to its chat: another chat or a page hides it, and it is open again when its chat returns.
//! These stay in the window's memory, never saved or synced.
use gpui_kit::{Pixels, SharedString, px};

/// How a chat shows an artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Over the window.
    Large,
    /// In the side panel.
    Panel,
}

/// An artifact a chat shows, `what` being what draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Artifact<W> {
    /// What tells it from any other.
    pub id: SharedString,
    pub mode: Mode,
    /// Whether it takes the keyboard when it opens: only when the reader opened it in the chat.
    pub focus: bool,
    /// Its reply opened it by itself, and the reader has not opened it since: it shows only where a
    /// panel has room beside the chat, never over it.
    pub beside: bool,
    pub what: W,
}

/// The sub-agent whose conversation a chat's side panel shows, `what` being what draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Subagent<W> {
    pub focus: bool,
    pub what: W,
}

/// What a chat shows, one panel at a time beside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sides<A, S> {
    artifact: Option<Artifact<A>>,
    /// One a reply opened while the reader has another over the chat, which waits until that closes.
    behind: Option<Artifact<A>>,
    subagent: Option<Subagent<S>>,
}

impl<A, S> Default for Sides<A, S> {
    fn default() -> Self {
        Self {
            artifact: None,
            behind: None,
            subagent: None,
        }
    }
}

impl<A, S> Sides<A, S> {
    pub fn is_empty(&self) -> bool {
        self.artifact.is_none() && self.subagent.is_none()
    }

    pub fn artifact(&self) -> Option<&Artifact<A>> {
        self.artifact.as_ref()
    }

    pub fn subagent(&self) -> Option<&Subagent<S>> {
        self.subagent.as_ref()
    }

    /// Everything that is open, what waits included.
    pub fn artifacts(&self) -> impl Iterator<Item = &Artifact<A>> {
        self.artifact.iter().chain(&self.behind)
    }

    /// The reader opened an artifact.
    pub fn open(&mut self, opened: Artifact<A>) {
        // One panel at a time sits beside the chat.
        if opened.mode == Mode::Panel {
            self.subagent = None;
        }
        self.behind = None;
        self.artifact = Some(opened);
    }

    /// The reader opened the artifact `id` where the chat already has it: it stays as they left it,
    /// and only shows as `mode` says, if that says anything. Answers whether the chat has it.
    pub fn open_again(&mut self, id: &str, mode: Option<Mode>, focus: bool) -> bool {
        let Some(shown) = self.artifact.as_mut().filter(|shown| shown.id == id) else {
            return false;
        };
        shown.focus = focus;
        shown.beside = false;
        if let Some(mode) = mode {
            shown.mode = mode;
            self.behind = None;
            if mode == Mode::Panel {
                self.subagent = None;
            }
        }
        true
    }

    /// What opened with the keyboard has it.
    pub fn took_keyboard(&mut self) {
        if let Some(shown) = &mut self.artifact {
            shown.focus = false;
        }
        if let Some(shown) = &mut self.subagent {
            shown.focus = false;
        }
    }

    /// Shows an artifact the chat's reply opened: in the place of what is beside the chat, or behind
    /// what the reader has over the window, and behind a panel that `stays`, as one does that lies
    /// over the chat. One the chat already shows stays as it is and follows its newer versions.
    pub fn open_by_itself(&mut self, opened: Artifact<A>, stays: bool) {
        match &mut self.artifact {
            Some(shown) if shown.id == opened.id => {
                shown.beside &= opened.beside;
                return;
            }
            Some(shown) if stays || shown.mode == Mode::Large => self.behind = Some(opened),
            _ => self.artifact = Some(opened),
        }
        self.subagent = None;
    }

    /// Closes the artifact, and shows what waited behind it.
    pub fn close_artifact(&mut self) {
        self.artifact = self.behind.take();
    }

    /// The reader has the artifact shown the other way.
    pub fn show_as(&mut self, mode: Mode) {
        let Some(shown) = &mut self.artifact else {
            return;
        };
        shown.mode = mode;
        shown.focus = true;
        shown.beside = false;
        if mode == Mode::Panel {
            // It takes the place of what waited behind it, and of a sub-agent.
            self.behind = None;
            self.subagent = None;
        }
    }

    /// The reader opened a sub-agent, in the place of an artifact beside the chat.
    pub fn open_subagent(&mut self, opened: Subagent<S>) {
        if self
            .artifact
            .as_ref()
            .is_some_and(|shown| shown.mode == Mode::Panel)
        {
            self.artifact = None;
            self.behind = None;
        }
        self.subagent = Some(opened);
    }

    pub fn close_subagent(&mut self) {
        self.subagent = None;
    }

    /// A rewind closes the artifact, and what waits behind it.
    pub fn drop_artifacts(&mut self) {
        self.artifact = None;
        self.behind = None;
    }

    /// The chat is no longer on screen: what lies over the window closes, and its side panel, shown
    /// again with its chat, leaves the keyboard where it is.
    pub fn leave(&mut self) {
        match &mut self.artifact {
            Some(shown) if shown.mode == Mode::Large => self.close_artifact(),
            Some(shown) => shown.focus = false,
            None => {}
        }
        if let Some(shown) = &mut self.subagent {
            shown.focus = false;
        }
    }

    /// The artifact as it shows now: one its reply opened beside the chat shows only there, where
    /// there is room, until the reader opens it.
    pub fn shown_artifact(&self, room_beside: bool) -> Option<&Artifact<A>> {
        let shown = self.artifact.as_ref();
        shown.filter(|shown| room_beside || !shown.beside)
    }
}

/// Whether a side panel docks beside the chat rather than open as a drawer over it, in a window
/// `window` wide in which the two have `room` pixels.
pub fn docks(window: Pixels, room: Pixels) -> bool {
    window >= px(1100.) && room >= px(780.)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Shown = Sides<u32, &'static str>;

    fn artifact(id: &str, mode: Mode) -> Artifact<u32> {
        Artifact {
            id: id.to_owned().into(),
            mode,
            focus: true,
            beside: false,
            what: 0,
        }
    }

    fn opened(id: &str, over: bool) -> Artifact<u32> {
        Artifact {
            focus: false,
            beside: !over,
            ..artifact(id, Mode::Panel)
        }
    }

    fn of(artifact: Artifact<u32>) -> Shown {
        Sides {
            artifact: Some(artifact),
            ..Sides::default()
        }
    }

    fn subagent(what: &'static str) -> Subagent<&'static str> {
        Subagent { focus: true, what }
    }

    #[test]
    fn a_chat_left_behind_keeps_its_panels_without_the_keyboard() {
        let mut chat = of(artifact("a", Mode::Panel));
        chat.leave();
        assert!(!chat.artifact().unwrap().focus);
        let mut chat = Shown::default();
        chat.open_subagent(subagent("reader"));
        chat.leave();
        assert_eq!(chat.subagent().unwrap().what, "reader");
        assert!(!chat.subagent().unwrap().focus);
    }

    #[test]
    fn what_lies_over_the_window_closes_with_its_chat() {
        let mut chat = of(artifact("a", Mode::Large));
        chat.open_subagent(subagent("reader"));
        assert!(chat.artifact().is_some(), "it opened beneath it");
        chat.leave();
        assert!(chat.artifact().is_none());
        // Its sub-agent stays beside the chat beneath it.
        assert!(!chat.subagent().unwrap().focus);
        // What waited behind it is there once the chat returns.
        let mut chat = of(artifact("a", Mode::Large));
        chat.open_by_itself(opened("b", false), false);
        chat.leave();
        assert_eq!(chat.artifact(), Some(&opened("b", false)));
    }

    #[test]
    fn one_its_reply_opens_takes_the_place_of_what_is_beside_the_chat() {
        let mut chat = Shown::default();
        chat.open_subagent(subagent("reader"));
        chat.open_by_itself(opened("first", false), false);
        assert_eq!(chat.artifact(), Some(&opened("first", false)));
        assert!(chat.subagent().is_none());
        chat.open_by_itself(opened("second", false), false);
        assert_eq!(chat.artifact(), Some(&opened("second", false)));
    }

    #[test]
    fn one_the_chat_already_shows_stays_as_the_reader_has_it() {
        let mut chat = of(artifact("page", Mode::Large));
        let again = Artifact {
            what: 1,
            ..opened("page", false)
        };
        chat.open_by_itself(again, false);
        assert_eq!(chat.artifact(), Some(&artifact("page", Mode::Large)));
        // One with no room beside the chat shows over it once its reply opens it there.
        let mut chat = of(opened("page", false));
        chat.open_by_itself(opened("page", true), false);
        assert_eq!(chat.artifact(), Some(&opened("page", true)));
        // The reader's own opening keeps what it loaded too.
        assert!(chat.open_again("page", None, true));
        assert_eq!(chat.artifact(), Some(&artifact("page", Mode::Panel)));
        assert!(chat.open_again("page", Some(Mode::Large), true));
        assert_eq!(chat.artifact(), Some(&artifact("page", Mode::Large)));
        assert!(!chat.open_again("another", None, true));
    }

    #[test]
    fn what_opened_takes_the_keyboard_once() {
        let mut chat = of(artifact("page", Mode::Panel));
        chat.took_keyboard();
        assert!(!chat.artifact().unwrap().focus);
        chat.show_as(Mode::Large);
        assert!(chat.artifact().unwrap().focus);
    }

    #[test]
    fn it_waits_behind_what_lies_over_the_chat_the_latest_alone() {
        let mut chat = of(artifact("read", Mode::Large));
        chat.open_by_itself(opened("first", false), false);
        chat.open_by_itself(opened("second", false), false);
        assert_eq!(chat.artifact(), Some(&artifact("read", Mode::Large)));
        chat.close_artifact();
        assert_eq!(chat.artifact(), Some(&opened("second", false)));
        chat.close_artifact();
        assert!(chat.is_empty());
        // A panel stays too where the window has no room beside the chat.
        let mut chat = of(artifact("read", Mode::Panel));
        chat.open_by_itself(opened("third", true), true);
        assert_eq!(chat.artifact(), Some(&artifact("read", Mode::Panel)));
        chat.close_artifact();
        assert_eq!(chat.artifact(), Some(&opened("third", true)));
        // Docked, what the reader has takes the place of what waited.
        let mut chat = of(artifact("read", Mode::Large));
        chat.open_by_itself(opened("fourth", false), false);
        chat.show_as(Mode::Panel);
        chat.close_artifact();
        assert!(chat.is_empty());
    }

    #[test]
    fn one_panel_at_a_time_sits_beside_the_chat() {
        let mut chat = of(artifact("page", Mode::Panel));
        chat.open_subagent(subagent("reader"));
        assert!(chat.artifact().is_none());
        chat.open(artifact("page", Mode::Large));
        assert!(chat.subagent().is_some());
        chat.show_as(Mode::Panel);
        assert!(chat.subagent().is_none());
    }

    #[test]
    fn one_its_reply_opened_shows_only_where_it_has_room() {
        let chat = of(opened("page", false));
        assert!(chat.shown_artifact(false).is_none());
        assert!(chat.shown_artifact(true).is_some());
        assert!(of(opened("page", true)).shown_artifact(false).is_some());
    }

    #[test]
    fn a_panel_docks_only_with_room_for_it_and_the_chat() {
        assert!(docks(px(1100.), px(780.)));
        assert!(!docks(px(1099.), px(780.)));
        assert!(!docks(px(1100.), px(779.)));
    }
}
