//! What can be done with a chat beside opening it: the one menu its row, its tab, the `⋯` of its head
//! and a right click anywhere on it open. And that of a draft.
use super::{
    actions, deletion, groups,
    lines::latest_first,
    list::List,
    state::{board, lists, under_key},
};
use crate::{
    chat, composer,
    frame::{self, At, Fit, keys},
    history,
    kit::{Child, Item, el, item, menu_here},
    look::{
        self, HasLook,
        arranged::{self, Subs},
    },
    model::{HasModel, Place, Row},
    panels, workflows, worktrees,
};
use gpui_kit::{App, Entity, Pixels, Point, SharedString, Window};
use std::rc::Rc;

/// Which row a menu is of.
#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    Chat(SharedString),
    /// A chat under the row of the one it was started for.
    Started(SharedString),
    /// A sub-agent under the row of its chat, by the key of its line.
    Agent {
        chat: SharedString,
        id: SharedString,
        line: SharedString,
    },
    Draft(SharedString),
}

/// Whether the chat has a finished reply, up to which a fork copies it.
fn forks(id: &str, cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    let Some(row) = workspace.row(id) else {
        return false;
    };
    match row.running() {
        None => row.latest_reply().is_some(),
        Some(running) => {
            let tail: Vec<_> = row.tail().collect();
            let at = tail.iter().position(|message| message.id == running.id);
            let before = row.messages - tail.len();
            // A message and its reply came before it, at least.
            before + at.unwrap_or(0) > 1
        }
    }
}

/// Whether something may lie under the row of the chat `id`: a sub-agent of it, or a chat it started.
fn has_below(id: &SharedString, row: &Row, cx: &mut App) -> bool {
    let started = board(cx)
        .borrow()
        .under
        .rows
        .get(id)
        .is_some_and(|own| !own.is_empty());
    started || !row.agents().is_empty()
}

type Act = Rc<dyn Fn(&SharedString, &mut App)>;

/// What can be done with the chat `id`. `list` is the one its row leaves, where that opened it; the
/// others are for a row alone (`aside`) or for what a part of the window is.
pub fn of_chat(
    id: &SharedString,
    list: Option<&Entity<List>>,
    part: Option<&'static str>,
    window: &Window,
    cx: &mut App,
) -> Vec<Child> {
    let model = cx.model().clone();
    let Some(row) = model.workspace.read(cx).row(id).cloned() else {
        return Vec::new();
    };
    let here = model.nav.read(cx).chat() == Some(id);
    let tabbed = frame::tabbed(window, cx);
    let running = actions::is_running(id, cx);
    let (away, pinned) = (row.archived, actions::pinned(id, cx));
    let snoozed = actions::snoozed(id, cx).is_some();
    let does = |act: fn(&SharedString, &mut App)| {
        let id = id.clone();
        move |_: &mut Window, cx: &mut App| act(&id, cx)
    };
    // Shows the chat first, where another does.
    let shows = |act: fn(&SharedString, &mut Window, &mut App)| {
        let id = id.clone();
        move |window: &mut Window, cx: &mut App| {
            actions::open(&id, cx);
            act(&id, window, cx);
        }
    };
    // One that leaves its place gives the keyboard to what is there then.
    let leaves = |act: fn(&SharedString, &mut App)| {
        let (id, list, act): (_, _, Act) = (id.clone(), list.cloned(), Rc::new(act));
        move |_: &mut Window, cx: &mut App| match &list {
            Some(list) => {
                let act = act.clone();
                list.update(cx, |list, cx| {
                    list.leave(&id, cx, move |id, cx| act(id, cx))
                });
            }
            None => act(&id, cx),
        }
    };
    let line = || -> Child { el("hr").into() };
    let mut all: Vec<Child> = Vec::new();
    if !here && tabbed {
        let own = id.clone();
        let apart = item("Open in a tab").icon("app-window");
        all.push(
            apart
                .press(move |_, cx| frame::go(Place::Chat(own.clone()), true, cx))
                .into(),
        );
        all.push(line());
    }
    let rename = shows(|_, _, cx| {
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, cx| {
            frame.naming = true;
            cx.notify();
        });
    });
    all.push(
        item("Rename")
            .icon("pencil")
            .keys("F2")
            .press(rename)
            .into(),
    );
    let pins = {
        let (id, list) = (id.clone(), list.cloned());
        move |window: &mut Window, cx: &mut App| {
            actions::pin(&id, cx);
            if let Some(list) = &list {
                list.update(cx, |list, cx| list.follow(&id, window, cx));
            }
        }
    };
    all.push(
        item(if pinned { "Unpin" } else { "Pin" })
            .icon("pin")
            .press(pins)
            .into(),
    );
    all.push(
        match snoozed {
            true => item("Do not snooze")
                .icon("alarm-clock")
                .press(leaves(actions::end_snooze)),
            false => item("Snooze")
                .icon("alarm-clock")
                .off(running)
                .press(leaves(|id, cx| _ = actions::snooze(id, cx))),
        }
        .into(),
    );
    all.push(
        match away {
            true => item("Back to Chats")
                .icon("inbox")
                .press(does(actions::bring_back)),
            false => item("Move to history")
                .icon("archive")
                .off(!actions::can_archive(id, cx))
                .keys(keys::of(keys::Does::Away, cx))
                .press(leaves(|id, cx| _ = actions::archive(id, cx))),
        }
        .into(),
    );
    let entry = |name: &'static str, icon: &str| -> Item { item(name).icon(icon) };
    let (key, below) = (under_key(id), has_below(id, &row, cx));
    let folded = lists(cx).read(cx).is_folded(&key);
    if folded || below && cx.own().row.subs != Subs::Off {
        let own = entry("Sub-chats", "list-tree").on(!folded);
        let folds = move |_: &mut Window, cx: &mut App| {
            lists(cx).update(cx, |lists, cx| lists.fold(&key, !folded, cx));
        };
        all.push(own.press(folds).into());
    }
    all.push(line());
    all.push(
        entry("Fork", "git-fork")
            .off(!forks(id, cx))
            .press(does(|id, cx| history::fork(id, None, cx)))
            .into(),
    );
    all.push(
        entry("Make a workflow", "workflow")
            .off(!workflows::can_convert(id, cx))
            .press(shows(|_, window, cx| workflows::make_of_shown(window, cx)))
            .into(),
    );
    all.push(
        entry("Rewind", "undo-2")
            .off(running)
            .press(shows(|id, _, cx| history::rewind(id, None, cx)))
            .into(),
    );
    all.push(line());
    let panel = |tab: arranged::Tab, kind: &'static str| {
        let id = id.clone();
        move |_: &mut Window, cx: &mut App| {
            actions::open(&id, cx);
            let at = (!kind.is_empty()).then(|| At::new(kind));
            frame::show_in_panel(tab, at, cx);
        }
    };
    all.push(
        entry("Find in chat", "search")
            .keys(keys::of(keys::Does::Find, cx))
            .press(shows(|_, _, cx| chat::open_find(cx)))
            .into(),
    );
    let work = arranged::Tab::Work;
    all.push(
        entry("Time and cost", "clock")
            .press(panel(work, "time"))
            .into(),
    );
    all.push(
        entry("What the model reads", "book-open")
            .press(panel(arranged::Tab::Context, ""))
            .into(),
    );
    let details = panel(arranged::Tab::Details, "");
    all.push(
        entry("Instructions", "sliders-horizontal")
            .press(details)
            .into(),
    );
    if composer::can_compact(id, cx) {
        all.push(
            entry("Compact", "fold-vertical")
                .press(does(composer::compact))
                .into(),
        );
    }
    if here {
        let reads = cx.own().chat.work == arranged::Work::Read;
        let to = if reads { "steps" } else { "read" };
        let own = entry("Its work to read", "list-checks");
        let own = if reads { own.on(true) } else { own };
        all.push(
            own.press(move |_, cx| look::set("chat.work", to, cx))
                .into(),
        );
    }
    all.push(line());
    if let Some(removable) = worktrees::removable(id, cx) {
        all.push(
            entry("Remove worktree", "folder-git-2")
                .off(!removable)
                .press(does(worktrees::ask_to_remove))
                .into(),
        );
    }
    all.push(
        entry("Delete", "trash")
            .danger()
            .press(does(deletion::ask_to_delete))
            .into(),
    );
    if let Some(part) = part {
        all.push(line());
        all.push(
            entry("Customize this", "paintbrush")
                .press(move |_, cx| frame::customize(part, cx))
                .into(),
        );
    }
    let _ = Fit::of(window);
    all
}

/// A chat of History in the rail's menu, with the folder it works in.
fn past_chat(id: &SharedString, cx: &App) -> Option<Child> {
    let row = cx.model().workspace.read(cx).row(id)?;
    let used = super::rows::used(row, row, cx);
    let opened = id.clone();
    let entry = item(row.title.clone())
        .keyed(id.clone())
        .note(groups::called(row.project().as_ref()))
        .before(crate::kit::print(&used.mark, 16., used.account));
    Some(entry.press(move |_, cx| actions::open(&opened, cx)).into())
}

/// What leads History and its last sessions, from the rail.
pub(super) fn past(press: &crate::kit::Press, window: &mut Window, cx: &mut App) {
    const SESSIONS: usize = 3;
    crate::kit::menu("raillist", press).label("History").open(
        move |_, cx| {
            let board = super::state::lists(cx).update(cx, |lists, cx| lists.board(cx));
            let board = board.borrow();
            let history = &board.groups.history;
            let pinned = history.pinned.iter().map(|chat| chat.id.clone());
            let atop: [(SharedString, Vec<_>); 2] = [
                ("Snoozed".into(), history.snoozed.concat()),
                ("Pinned".into(), pinned.collect()),
            ];
            let workspace = cx.model().workspace.read(cx);
            let sessions = history.sections.iter().take(SESSIONS).map(|section| {
                let chats = section.folders.iter().flat_map(|folder| &folder.chats);
                let mut chats: Vec<_> = chats.cloned().collect();
                latest_first(&mut chats, |id| workspace.row(id));
                (section.name.clone(), chats)
            });
            let groups = atop.into_iter().chain(sessions);
            let groups = groups.filter(|(_, chats)| !chats.is_empty());
            let all = groups.flat_map(|(name, chats)| {
                let heading: Child = el("h5").child(name).into();
                let chats = chats.iter().filter_map(|id| past_chat(id, cx));
                [heading].into_iter().chain(chats).collect::<Vec<_>>()
            });
            vec![el("div.menu-list.wide").children(all).into()]
        },
        window,
        cx,
    );
}

/// Opens the menu of a row where the pointer is.
pub(super) fn open_menu(
    of: &Of,
    at: Point<Pixels>,
    list: &Entity<List>,
    window: &mut Window,
    cx: &mut App,
) {
    let (own, list) = (of.clone(), list.clone());
    let opened = own.clone();
    let of_list = list.clone();
    window.defer(cx, move |_, cx| {
        of_list.update(cx, |list, cx| list.menu_opened(&opened, cx));
    });
    // What a sub-agent was given to do is in its chat, which is read for that.
    let held = match of {
        Of::Agent { chat, .. } => panels::whole(chat, cx),
        _ => None,
    };
    let (kind, label) = match of {
        Of::Agent { .. } => ("agent", "Sub-agent"),
        _ => ("chat", "Chat"),
    };
    menu_here(kind, at).label(label).open(
        move |window, cx| match &own {
            Of::Chat(id) | Of::Started(id) => of_chat(id, Some(&list), Some("row"), window, cx),
            Of::Agent { chat, id, .. } => {
                let _ = held.as_ref().map(|held| held.read(cx));
                chat::agent_menu(chat, id, Some("row"), window, cx)
            }
            Of::Draft(id) => {
                let id = id.clone();
                let discard = item("Discard draft").icon("trash").danger();
                let discard = discard.press(move |_, cx| deletion::ask_to_discard(&id, cx));
                vec![discard.into()]
            }
        },
        window,
        cx,
    );
}
