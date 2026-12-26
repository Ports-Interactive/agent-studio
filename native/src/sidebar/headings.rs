//! What stands above the rows of the lists: the field that finds in History, the heading of a folder, of
//! a session, of the pinned chats or of those that do the same, and what is said of an empty list.
use super::{
    actions,
    groups::{Folder, Section},
    lines::{Empty, Standing},
    list::List,
    rows::Drawing,
    state::lists,
};
use crate::{
    kit::{Child, El, el, folder_icon, ib, icon, typed},
    model::{HasModel, Location, folder_icons::FolderIcons},
};
use gpui_kit::{
    App, Entity, FocusHandle, InteractiveElement as _, KeyDownEvent, MouseButton, MouseDownEvent,
    SharedString, StatefulInteractiveElement as _, base::input::InputState,
};
use std::rc::Rc;

/// The field that finds in History.
pub(super) fn seek(field: &Entity<InputState>) -> El {
    el("label.seek")
        .key("seek")
        .child(icon("search", 14.))
        .child(
            el("input")
                .key("find-in-history")
                .child(typed(field, "Find in history")),
        )
}

type Begins = Rc<dyn Fn(&mut App)>;

/// A heading: what folds what is under it, and what can be done with that.
pub(super) struct Heading {
    pub icon: Option<Child>,
    pub name: SharedString,
    pub note: Option<SharedString>,
    /// How many chats it stands over, beside where they are.
    pub count: Option<usize>,
    /// Where or when that is in full, as the pointer rests on it.
    pub detail: SharedString,
    pub folded: bool,
    /// Begins a chat there.
    pub plus: Option<Begins>,
}

impl Heading {
    pub fn new(name: impl Into<SharedString>, folded: bool) -> Self {
        Self {
            icon: None,
            name: name.into(),
            note: None,
            count: None,
            detail: SharedString::default(),
            folded,
            plus: None,
        }
    }

    pub fn icon(mut self, name: &str) -> Self {
        self.icon = Some(icon(name, 15.).into());
        self
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into()).filter(|note: &SharedString| !note.is_empty());
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    /// Draws it, `fold` told whether to fold what is under it.
    pub fn draw(
        self,
        key: &SharedString,
        held: &FocusHandle,
        fold: impl Fn(bool, &mut App) + 'static,
    ) -> El {
        let folded = self.folded;
        let turn = icon("chevron-right", 13.)
            .class("turn")
            .class_if(!folded, "down");
        let face = el("button.fold")
            .key(key.clone())
            .focused_by(&held.clone().tab_stop(true))
            .expanded(!folded)
            .children(self.icon)
            .child(el("span").child(self.name.clone()))
            .children(self.note.map(|note| el("small").child(note)))
            .children(self.count.map(|count| el("small").child(count.to_string())))
            .child(turn)
            .press(move |_, _, cx| fold(!folded, cx));
        let face = match self.detail.is_empty() {
            true => face,
            false => face.title(self.detail),
        };
        let plus = self.plus.map(|plus| {
            let name = format!("New chat in {}", self.name);
            ib("plus", name.clone())
                .key(SharedString::from(format!("{key}/new")))
                .class("act")
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .press(move |_, _, cx| plus(cx))
        });
        el("header").child(face).children(plus)
    }
}

/// Folds what `key` stands for, or opens it.
pub(super) fn folds(key: SharedString) -> impl Fn(bool, &mut App) + 'static {
    move |folded, cx| {
        let key = key.clone();
        lists(cx).update(cx, |lists, cx| lists.fold(&key, folded, cx));
    }
}

/// A heading with nothing above it that its look goes by.
pub(super) fn group(heading: El) -> El {
    el("section.group").child(heading)
}

/// The heading of a session or day of History, a line over it but for the first.
pub(super) fn day(first: bool, heading: El) -> El {
    let own = el("section.group.by-day");
    // The line it has where another stands above it, which is a line of its own here.
    let own = match first {
        true => own,
        false => own.style("box-shadow: 0 -1px 0 var(--line)"),
    };
    own.child(heading)
}

/// How many chats a section holds.
pub(super) fn count(section: &Section) -> usize {
    section
        .folders
        .iter()
        .map(|folder| folder.chats.len())
        .sum()
}

/// The icon of a folder: the one chosen for it, or a bubble for the chats that have none.
pub(super) fn glyph(location: Option<&Location>, icons: &FolderIcons, size: f32) -> El {
    match location.filter(|location| location.has_folder()) {
        Some(location) => folder_icon(icons.of(location), size),
        None => icon("message-circle", size),
    }
}

/// The heading of a folder: its icon, its name, and the computer it is on where that is not this one,
/// with what begins a chat there.
pub(super) fn folder(
    folder: &Folder,
    folded: bool,
    of: &Drawing,
    count: Option<usize>,
    cx: &App,
) -> Heading {
    let here = cx.model().workspace.read(cx).installation();
    let here = here.map(|own| own.computer_id.clone());
    let glyph = {
        let board = of.shown.board.borrow();
        glyph(folder.location.as_ref(), &board.icons, 15.)
    };
    let elsewhere = folder.location.as_ref();
    let elsewhere = elsewhere.filter(|_| Some(&folder.computer) != here.as_ref());
    let note = elsewhere.map(|location| {
        let accounts = cx.model().accounts.read(cx);
        match accounts.is_online(&location.environment_id, cx) {
            true => folder.computer_name.clone(),
            false => format!("{}, offline", folder.computer_name).into(),
        }
    });
    let (computer, location): (SharedString, Option<Location>) =
        (folder.computer.clone(), folder.location.clone());
    let begins: Begins = Rc::new(move |cx| {
        actions::new_chat_in(computer.clone(), location.clone(), cx);
    });
    Heading {
        icon: Some(glyph.into()),
        note,
        count,
        plus: Some(begins),
        ..Heading::new(folder.name.clone(), folded).detail(folder.detail.clone())
    }
}

/// Has a press on a folder's heading become a drag, and Alt with the arrows move it.
pub(super) fn moves(heading: El, key: &SharedString, list: &Entity<List>) -> El {
    let (pressed, key_of) = (list.clone(), key.clone());
    let (list, key) = (list.clone(), key.clone());
    heading
        .aria_keyshortcuts("Alt+ArrowUp Alt+ArrowDown")
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            pressed.update(cx, |list, _| list.press(&key_of, event));
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if list.update(cx, |list, cx| list.key_moves(&key, event, cx)) {
                cx.stop_propagation();
            }
        })
}

/// The icon and the name of the chats that do the same.
pub(super) fn doing(what: Option<Standing>) -> (&'static str, &'static str) {
    match what {
        Some(Standing::Needs) => ("message-circle-question-mark", "Needs you"),
        Some(Standing::Works) => ("activity", "Working"),
        Some(Standing::Waits) => ("hourglass", "Waiting"),
        Some(Standing::Done) => ("circle-check", "Finished"),
        None => ("message-circle", "Quiet"),
    }
}

/// What stands in an empty list's place.
pub(super) fn empty(what: Empty) -> El {
    let (glyph, says) = match what {
        Empty::Unmatched => ("search", "Nothing found"),
        Empty::Active => ("message-square", "No chats"),
        Empty::History => ("rotate-ccw-clock", "No chats"),
        Empty::Workflows => ("workflow", "No workflows"),
    };
    el("div.empty")
        .key("empty")
        .child(icon(glyph, 20.))
        .child(el("p").child(says))
}
