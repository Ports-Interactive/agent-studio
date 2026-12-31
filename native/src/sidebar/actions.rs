//! What the user does with a chat from its row, its card or its toolbar: moving it to History,
//! snoozing it, pinning it, going on with it after a usage limit, and giving it a place of its own.
//! Each is asked for by the chat's id, and shows at once.
use super::{
    board::Board,
    lights,
    order::{self, Space},
    pins, sessions,
    snoozes::{self, Standing},
    state::{acts_on, board, lists},
};
use crate::{
    comparisons, composer,
    format::{self, Millis},
    kit,
    look::{self, arranged::Away},
    model::{HasModel, Location, Model, Place, Start, Ways, limits},
};
use gpui_kit::{App, AppContext as _, SharedString, Window};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// The chats that move with the chat `id`: every run of its comparison, and those their agents
/// started.
pub(super) fn with_theirs(id: &SharedString, cx: &mut App) -> Vec<SharedString> {
    let board = lists(cx).update(cx, |lists, cx| lists.board(cx));
    theirs(id, &board.borrow(), cx)
}

fn theirs(id: &SharedString, board: &Board, cx: &App) -> Vec<SharedString> {
    let runs: Vec<SharedString> = match board.compared.of(id) {
        Some(comparison) => {
            let runs = comparison.runs.iter();
            runs.map(|run| run.conversation_id.clone()).collect()
        }
        None => vec![id.clone()],
    };
    let started: Vec<SharedString> = runs
        .iter()
        .flat_map(|run| board.starters.from(run))
        .collect();
    let workspace = cx.model().workspace.read(cx);
    let mut all = runs;
    all.extend(started);
    all.retain(|id| workspace.row(id).is_some());
    all
}

/// Whether the chat's reply runs, wherever it does.
pub(super) fn is_running(id: &str, cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    workspace.row(id).is_some_and(|row| row.running().is_some())
}

/// Whether the chat `id` can be moved to History or snoozed now: nothing of it runs.
pub fn can_archive(id: &SharedString, cx: &mut App) -> bool {
    let away = |id: &str, cx: &App| {
        let workspace = cx.model().workspace.read(cx);
        workspace.row(id).is_none_or(|row| row.archived)
    };
    if away(id, cx) {
        return false;
    }
    let board = board(cx);
    let theirs = theirs(id, &board.borrow(), cx);
    let mut theirs = theirs.iter();
    theirs.all(|chat| away(chat, cx) || !is_running(chat, cx))
}

/// Where the window goes as the chat it shows leaves.
pub(super) enum Next {
    Chat(SharedString),
    /// A new chat in this folder.
    New(Option<Location>),
    Now,
}

/// Where the window goes as the chat `id` leaves Active, as its reader has that, with those of `gone`.
fn next_of(id: &SharedString, gone: &[SharedString], cx: &mut App) -> Next {
    match look::acts(cx).away {
        Away::New => Next::New(listed_at(id, cx)),
        Away::Now => Next::Now,
        Away::Next => next_after(id, gone, cx),
    }
}

/// The chat `gone` leaves the window, wherever it is or would come back to.
pub(super) fn give_way(gone: &Place, next: Next, cx: &mut App) {
    let to = match next {
        Next::New(folder) => return leave_for_new(gone, folder, cx),
        Next::Chat(chat) => {
            let workspace = cx.model().workspace.read(cx);
            let is_there = workspace.row(&chat).is_some();
            if is_there {
                Place::Chat(chat)
            } else {
                Place::Now
            }
        }
        Next::Now => Place::Now,
    };
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.replace(gone, to, cx));
}

/// Moves the chat to History, with the chats its agent started, and closes their agents' processes. An
/// open one gives way as its reader has that. Does nothing while a reply of theirs runs. Answers
/// whether it moved, which can be taken back.
pub fn archive(id: &SharedString, cx: &mut App) -> bool {
    let Some(moved) = put_away(id, cx) else {
        return false;
    };
    let undo = move |_: &mut Window, cx: &mut App| moved.take_back(cx);
    kit::tell_with("Moved to History.", "Undo", undo, cx);
    true
}

/// Chats that were moved to History, each as it was used before, and which of them showed.
#[derive(Clone)]
struct Moved {
    chats: Vec<(SharedString, SharedString)>,
    /// Those that were to go on by themselves after a usage limit.
    went_on: Vec<SharedString>,
    open: Option<SharedString>,
    /// Where what is open led back to before they went, and since.
    ways: [Ways; 2],
}

impl Moved {
    fn take_back(&self, cx: &mut App) {
        let ids: Vec<SharedString> = self.chats.iter().map(|own| own.0.clone()).collect();
        acts_on(&ids, cx);
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            for (chat, used) in &self.chats {
                let back = |raw: &mut Map<String, Value>| {
                    raw.insert("archived".into(), false.into());
                    raw.insert("updatedAt".into(), used.to_string().into());
                };
                workspace.change_chat(chat, back, cx);
            }
        });
        for chat in &self.went_on {
            change_plan(chat, |plan| _ = plan.remove("held"), cx);
        }
        // A page they were put away from stays.
        let [before, after] = &self.ways;
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, _| nav.take_back(before, after));
        if let Some(open) = &self.open {
            self::open(open, cx);
        }
    }
}

/// Moves the chat to History as `archive` says, or answers nothing.
fn put_away(id: &SharedString, cx: &mut App) -> Option<Moved> {
    if !can_archive(id, cx) {
        return None;
    }
    let model = cx.model().clone();
    let moved: Vec<SharedString> = with_theirs(id, cx)
        .into_iter()
        .filter(|chat| {
            let workspace = model.workspace.read(cx);
            workspace.row(chat).is_some_and(|row| !row.archived)
        })
        .collect();
    let open = moved
        .iter()
        .find(|chat| model.nav.read(cx).leads_to(&Place::Chat((*chat).clone())))
        .cloned();
    let next = open.is_some().then(|| next_of(id, &moved, cx));
    let shows = |chat: &SharedString| model.nav.read(cx).chat() == Some(chat);
    let shown = open.clone().filter(shows);
    let ways = model.nav.read(cx).ways_back();
    let mut before = {
        let workspace = model.workspace.read(cx);
        let rows = || moved.iter().filter_map(|chat| workspace.row(chat));
        Moved {
            chats: rows()
                .map(|row| (row.id.clone(), row.updated_at.clone()))
                .collect(),
            went_on: rows()
                .filter(|row| limits::goes_on(row))
                .map(|row| row.id.clone())
                .collect(),
            open: shown,
            ways: [ways.clone(), ways],
        }
    };
    let now = format::iso(cx.now());
    acts_on(&moved, cx);
    model.workspace.update(cx, |workspace, cx| {
        for chat in &moved {
            workspace.change_chat(
                chat,
                |raw| {
                    raw.insert("archived".into(), true.into());
                    raw.insert("updatedAt".into(), now.clone().into());
                },
                cx,
            );
        }
    });
    for chat in &moved {
        hold(chat, cx);
        close(chat, cx);
    }
    if let Some((open, next)) = open.zip(next) {
        give_way(&Place::Chat(open), next, cx);
    }
    // The tabs of those that did not show go too.
    let gone = |place: &Place| place.of_chat().is_some_and(|chat| moved.contains(chat));
    let nav = model.nav.clone();
    nav.update(cx, |nav, cx| nav.forget(gone, cx));
    before.ways[1] = nav.read(cx).ways_back();
    Some(before)
}

/// Brings a chat of History back to Active, with those its agent started.
pub fn bring_back(id: &SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let now = format::iso(cx.now());
    let back: Vec<SharedString> = with_theirs(id, cx);
    acts_on(&back, cx);
    model.workspace.update(cx, |workspace, cx| {
        for chat in &back {
            workspace.change_chat(
                chat,
                |raw| {
                    raw.insert("archived".into(), false.into());
                    raw.insert("updatedAt".into(), now.clone().into());
                },
                cx,
            );
        }
    });
    // One in use again waits for nothing.
    for chat in &back {
        if snoozed(chat, cx).is_some() {
            end_snooze(chat, cx);
        }
    }
    crate::kit::tell("Back in Chats.", cx);
}

/// Shows a new chat in `folder` where `gone` was shown, or would be once a page is left.
fn leave_for_new(gone: &Place, folder: Option<Location>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    let page = nav.read(cx).place().clone();
    let start = Start {
        location: folder,
        quiet: true,
        ..Start::default()
    };
    composer::new_chat(start, cx);
    nav.update(cx, |nav, cx| {
        nav.replace(gone, Place::NewChat, cx);
        // A page that was shown stays.
        if page != *gone {
            nav.go(page, cx);
        }
    });
}

/// Where the lists show the chat, whose folder a new one takes its place in.
fn listed_at(id: &str, cx: &App) -> Option<Location> {
    let workspace = cx.model().workspace.read(cx);
    let fleet = &workspace.settings().fleet;
    workspace
        .row(id)?
        .listed_at(fleet, workspace.installation())
}

/// What to open as `id` leaves with `gone`: the chat it was started for, else the next one listed in its
/// folder, else the first there is, and Now once there is none.
pub(super) fn next_after(id: &SharedString, gone: &[SharedString], cx: &mut App) -> Next {
    let next = {
        let board = lists(cx).update(cx, |lists, cx| lists.board(cx));
        let board = board.borrow();
        let host = board.under.hosts.get(id);
        host.or_else(|| board.groups.next_active(id)).cloned()
    };
    let is_left = |chat: &SharedString| !gone.contains(chat);
    let next = next.filter(is_left);
    let next = next.or_else(|| lights::active_chats(cx).into_iter().find(is_left));
    next.map_or(Next::Now, Next::Chat)
}

/// Closes the process its agent keeps for the chat: putting a chat away is the user's to do.
fn close(id: &SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let connection = workspace
        .row(id)
        .and_then(|row| row.settings.connection_id.clone());
    let host = workspace.host_of(connection.as_deref());
    let closed = model.client.at::<Value>(
        &host,
        "release_conversation",
        json!({ "conversationId": id, "closed": true }),
    );
    cx.background_spawn(async move {
        // One that has none, or whose computer is off, is closed already.
        let _ = closed.await;
    })
    .detach();
}

/// Changes the plan of a chat's last reply, which a usage limit stopped, and has the other computers
/// hear of it at once: the one that runs the chat may be about to send it on.
fn change_plan(
    id: &SharedString,
    change: impl FnOnce(&mut Map<String, Value>) + Send + 'static,
    cx: &mut App,
) {
    let workspace = cx.model().workspace.clone();
    let changed = workspace.update(cx, |workspace, _| {
        workspace.edit_chat(id, move |chat| {
            let messages = chat["messages"].as_array_mut();
            let last = messages.and_then(|messages| messages.last_mut());
            let plan = last.and_then(|last| last.get_mut("autoContinue"));
            if let Some(plan) = plan.and_then(Value::as_object_mut) {
                change(plan);
            }
            Ok(())
        })
    });
    cx.spawn(async move |cx| match changed.await {
        Ok(()) => cx.update(composer::sync_now),
        Err(error) => cx.update(|cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.tell(error, cx));
        }),
    })
    .detach();
}

/// A chat put away while it waits to go on after a usage limit waits for its user instead: once the
/// limit resets, it waits atop Active to be continued or dismissed.
fn hold(id: &SharedString, cx: &mut App) {
    let workspace = cx.model().workspace.read(cx);
    if workspace.row(id).is_some_and(limits::goes_on) {
        change_plan(
            id,
            |plan| {
                plan.insert("held".into(), true.into());
            },
            cx,
        );
    }
}

/// Where the snooze of the chat stands, if it has one.
pub fn snoozed(id: &str, cx: &App) -> Option<Standing> {
    let workspace = cx.model().workspace.read(cx);
    let settings = workspace.settings();
    let mut snoozes = settings.snoozes.iter();
    let snooze = snoozes.find(|snooze| snooze.conversation_id == id)?;
    let last = workspace.row(id)?.last().map(|last| last.id.as_ref());
    snoozes::standing(snooze, last, sessions::latest(&settings.app_sessions))
}

/// Changes the snoozes, which go by each chat's newest message.
fn change_snoozes(
    id: &SharedString,
    change: impl FnOnce(&mut Map<String, Value>, &dyn Fn(&str) -> Option<Option<String>>),
    cx: &mut App,
) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        let snoozes = &workspace.settings().snoozes;
        let named = snoozes.iter().map(|snooze| &snooze.conversation_id);
        let last: HashMap<String, Option<String>> = named
            .chain([id])
            .filter_map(|id| {
                let row = workspace.row(id)?;
                let last = row.last().map(|last| last.id.to_string());
                Some((id.to_string(), last))
            })
            .collect();
        workspace.change_settings(|raw| change(raw, &|id| last.get(id).cloned()), cx);
    });
}

/// Snoozes the chat until the app starts again: one of Active moves to History as Move to history
/// moves it, and from the next start it waits atop Active. Does nothing while its reply runs. Answers
/// whether it left Active.
pub fn snooze(id: &SharedString, cx: &mut App) -> bool {
    let workspace = cx.model().workspace.clone();
    let Some(away) = workspace.read(cx).row(id).map(|row| row.archived) else {
        return false;
    };
    let moved = match away {
        _ if is_running(id, cx) => return false,
        true => None,
        false => match put_away(id, cx) {
            Some(moved) => Some(moved),
            None => return false,
        },
    };
    // One snoozed where it is, in History, is put away as much as one moved there.
    hold(id, cx);
    let before = snoozed_at(id, cx);
    snooze_from(id, cx.now(), cx);
    let own = id.clone();
    let undo = move |_: &mut Window, cx: &mut App| {
        match before {
            // One that was back is so again.
            Some(at) => snooze_from(&own, at, cx),
            None => end_snooze(&own, cx),
        }
        if let Some(moved) = &moved {
            moved.take_back(cx);
        }
    };
    kit::tell_with("Put away until the app starts again.", "Undo", undo, cx);
    !away
}

/// Since when the chat is snoozed, if it is.
fn snoozed_at(id: &str, cx: &App) -> Option<Millis> {
    snoozed(id, cx)?;
    let settings = cx.model().workspace.read(cx).settings();
    let mut snoozes = settings.snoozes.iter();
    let snooze = snoozes.find(|snooze| snooze.conversation_id == id)?;
    format::parse(&snooze.at)
}

/// Snoozes the chat where it is, as it was used last, since `at`.
fn snooze_from(id: &SharedString, at: Millis, cx: &mut App) {
    acts_on(std::slice::from_ref(id), cx);
    change_snoozes(id, |raw, last| snoozes::put(raw, id, at, last), cx);
}

/// Ends the snooze of the chat, which stays where it is.
pub fn end_snooze(id: &SharedString, cx: &mut App) {
    acts_on(std::slice::from_ref(id), cx);
    change_snoozes(id, |raw, last| snoozes::end(raw, id, last), cx);
}

/// Whether the chat is pinned to the top of the tab it is in.
pub fn pinned(id: &str, cx: &App) -> bool {
    let settings = cx.model().workspace.read(cx).settings();
    settings.pins.iter().any(|pin| pin.conversation_id == id)
}

/// Pins the chat to the top of the tab it is in, or unpins it. One pinned anew leads the pinned
/// chats, wherever it was placed among them before.
pub fn pin(id: &SharedString, cx: &mut App) {
    acts_on(std::slice::from_ref(id), cx);
    let on = !pinned(id, cx);
    let model = cx.model().clone();
    let now = cx.now();
    model.workspace.update(cx, |workspace, cx| {
        workspace.change_settings(
            |raw| {
                if on {
                    pins::put(raw, id, now);
                } else {
                    pins::end(raw, id);
                }
                order::forget(raw, Space::Pinned, std::slice::from_ref(id));
            },
            cx,
        );
    });
}

/// Opens the chat, which the lists then show in its place: a comparison by the row of its first run, as it was left, or
/// whole where that run shows by itself already.
pub fn open(id: &SharedString, cx: &mut App) {
    let nav = cx.model().nav.clone();
    if nav.read(cx).chat() == Some(id) {
        comparisons::show(id, cx);
    }
    nav.update(cx, |nav, cx| nav.go(Place::Chat(id.clone()), cx));
}

/// Opens the chat and leaves the lists as they are.
pub(super) fn open_in_place(id: &SharedString, cx: &mut App) {
    // One that shows already goes nowhere, and the next one to open would keep them instead.
    if cx.model().nav.read(cx).chat() != Some(id) {
        lists(cx).update(cx, |lists, _| lists.keep());
    }
    open(id, cx);
}

/// Opens the chat of a card atop Active where it is, in History, and changes nothing else: the card
/// stays, marked as the open chat's, and so do the lists. What is sent there brings the chat back, so
/// its composer takes the keyboard.
pub(super) fn open_card(id: &SharedString, cx: &mut App) {
    open_in_place(id, cx);
    composer::focus(cx);
}

/// Sends a chat held for its user on, as its plan would have once its usage limit reset, and shows it
/// in the lists (`continueHeld`). One that cannot take a message now opens instead, its composer
/// saying why.
pub fn go_on(id: &SharedString, cx: &mut App) {
    let row = cx.model().workspace.read(cx).row(id);
    if row.and_then(limits::held_until).is_none() {
        return;
    }
    if !composer::can_send(id, cx) {
        return open_card(id, cx);
    }
    acts_on(std::slice::from_ref(id), cx);
    composer::continue_after_limit(id, cx);
    lists(cx).update(cx, |lists, cx| lists.reveal(id, cx));
}

/// Keeps the chat from going on by itself after the limit that stopped its last reply
/// (`cancelContinue`).
pub fn stay(id: &SharedString, cx: &mut App) {
    acts_on(std::slice::from_ref(id), cx);
    let now = format::iso(cx.now());
    let off = move |plan: &mut Map<String, Value>| {
        if plan.get("off") != Some(&true.into()) {
            plan.insert("off".into(), true.into());
            plan.insert("changedAt".into(), now.into());
        }
    };
    change_plan(id, off, cx);
}

/// Leaves a chat held for its user where it is, which goes on no more (`dismissHeld`).
pub fn dismiss(id: &SharedString, cx: &mut App) {
    stay(id, cx);
    // Its card took the place of the snooze that brought it back.
    if snoozed(id, cx) == Some(Standing::Due) {
        end_snooze(id, cx);
    }
}

/// Moves `id` to position `to` of a list the sidebar shows as `ids`, on every device.
pub(super) fn place(
    space: Space,
    ids: &[SharedString],
    id: &SharedString,
    to: usize,
    cx: &mut App,
) {
    let model = cx.model().clone();
    let now: Millis = cx.now();
    model.workspace.update(cx, |workspace, cx| {
        workspace.change_settings(
            |raw| {
                order::put(raw, space, ids, id, to, now);
            },
            cx,
        );
    });
}

/// Starts a chat on a computer or in a folder of the lists.
pub(super) fn new_chat_in(computer: SharedString, location: Option<Location>, cx: &mut App) {
    let start = Start {
        computer: location.is_none().then_some(computer),
        location,
        ..Start::default()
    };
    composer::new_chat(start, cx);
}

/// Opens the draft `id`, which was never sent, to go on writing it.
pub fn open_draft(id: &SharedString, cx: &mut App) {
    let Model { next, .. } = cx.model().clone();
    next.update(cx, |next, cx| next.open(id, cx));
    composer::focus(cx);
}
