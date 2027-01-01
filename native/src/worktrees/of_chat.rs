//! The branch a chat works on, beside its name in the head: its worktree's, or the one its folder is on
//! where that is not the repository's main one. Its menu puts the folder on another branch or a new one,
//! and has the chat go on in a worktree of its own.
use super::{
    kept,
    repository::{self, Branch, Repository, Switched, worktree_name},
    switch::SwitchBranch,
};
use crate::{
    kit::{self, Child, El, Press, copy, el, field, icon, item, menu, name, scrolled},
    latest::{Latest, Now, Reads},
    model::{HasModel, Location, Row},
};
use futures::channel::oneshot;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, Global, SharedString, Task, Window,
    base::input::InputState,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::Arc};

/// A folder's repository, as it was after which message of which chat.
#[derive(Default)]
struct Known {
    repository: Latest<Arc<Repository>>,
    /// What the folder was looked at for.
    after: Stamp,
}

/// A chat with so many messages, whose reply runs or not: its agent may have put the folder on another
/// branch meanwhile.
type Stamp = (SharedString, usize, bool);

/// What the computer of a chat says of its worktree, by the chat (the core's worktrees/chats.rs).
#[derive(Clone, Copy, Debug, Deserialize)]
struct About {
    /// Its user keeps it for the chat, though that is closed.
    kept: bool,
    /// It goes to another chat or is removed once the chat is finished, unless it is kept.
    goes: bool,
}

/// What is known of the folders chats work in.
struct Folders(
    HashMap<SharedString, Known>,
    HashMap<SharedString, About>,
    /// Hears how far each is read, which only a list of its branches says: the head of a chat is not drawn for that.
    Entity<()>,
);

struct Shared(Entity<Folders>);

impl Global for Shared {}

fn folders(cx: &mut App) -> Entity<Folders> {
    if let Some(Shared(folders)) = cx.try_global::<Shared>() {
        return folders.clone();
    }
    let reads = cx.new(|_| ());
    let folders = cx.new(|_| Folders(HashMap::new(), HashMap::new(), reads));
    cx.set_global(Shared(folders.clone()));
    folders
}

fn folder(row: &Row) -> Option<Location> {
    row.location.clone().filter(Location::has_folder)
}

impl Folders {
    /// Reads the repository of `folder` anew, for `after`.
    fn read(&mut self, folder: Location, after: Stamp, cx: &mut Context<Self>) {
        let key = SharedString::from(folder.key());
        let known = self.0.entry(key.clone()).or_default();
        known.after = after;
        let question = known.repository.asks();
        self.2.update(cx, |_, cx| cx.notify());
        let asked = repository::read(&folder.environment_id, &folder.path, cx);
        cx.spawn(async move |this, cx| {
            let read = asked.await.ok().map(Arc::new);
            let _ = this.update(cx, |folders, cx| {
                let known = folders.0.get_mut(&key);
                let Some(known) = known else { return };
                if !known.repository.is_last(&question) {
                    return;
                }
                // One that cannot be read shows as it was, and no branch where that is not known.
                let before = known.repository.stands();
                let now = known.repository.answers(question, read);
                if known.repository.stands() != before {
                    cx.notify();
                }
                folders.2.update(cx, |_, cx| cx.notify());
                if let Some(now) = now {
                    kept::keep(&folder, &now, cx);
                }
            });
        })
        .detach();
    }
}

/// Asks whether the worktree of a chat is kept, as its menu opens.
fn ask_about(row: &Row, cx: &mut App) {
    let id = row
        .worktree
        .as_ref()
        .and_then(|worktree| worktree.id.clone());
    let (Some(id), Some(folder)) = (id, folder(row)) else {
        return;
    };
    let asked = repository::ask::<Option<About>>(
        &folder.environment_id,
        json!({ "op": "own", "id": id }),
        cx,
    );
    let (own, chat) = (folders(cx), row.id.clone());
    cx.spawn(async move |cx| {
        // A computer of before says nothing of it.
        let about = asked.await.ok().flatten();
        cx.update(|cx| {
            own.update(cx, |folders, cx| {
                match about {
                    Some(about) => drop(folders.1.insert(chat, about)),
                    None => drop(folders.1.remove(&chat)),
                }
                cx.notify();
            });
        });
    })
    .detach();
}

/// Keeps the worktree `id` for its chat once that is finished, or no longer.
pub fn keep(environment: &str, id: &SharedString, kept: bool, cx: &mut App) {
    let request = json!({ "op": "keep", "id": id, "kept": kept });
    let saved = repository::ask::<Value>(environment, request, cx);
    cx.spawn(async move |cx| {
        if let Err(why) = saved.await {
            cx.update(|cx| kit::tell(why, cx));
        }
    })
    .detach();
}

/// The folder of the chat that shows as it was read last, where it lies in a repository. It is looked at once for each
/// message and as its reply ends.
fn look_at(row: &Row, cx: &mut App) -> Option<Arc<Repository>> {
    let known = known_at(row, cx)?.shown;
    known.filter(|known| known.repository)
}

/// A chat's folder as it was read last, how far that is read, and as it is now.
struct Folder {
    shown: Option<Arc<Repository>>,
    reads: Reads,
    now: Option<Now<Arc<Repository>>>,
}

/// The same, whether it lies in a repository or not: nothing for a chat without a folder.
fn known_at(row: &Row, cx: &mut App) -> Option<Folder> {
    let folder = folder(row)?;
    let after: Stamp = (row.id.clone(), row.messages, row.running().is_some());
    let own = folders(cx);
    let key = SharedString::from(folder.key());
    if !own.read(cx).0.contains_key(&key) {
        let known = Known {
            repository: Latest::known(kept::last(&key, cx)),
            ..Known::default()
        };
        own.update(cx, |folders, _| folders.0.insert(key.clone(), known));
    }
    let known = &own.read(cx).0[&key];
    let mut of = Folder {
        shown: known.repository.shown().cloned(),
        reads: known.repository.reads(),
        now: known.repository.now(),
    };
    if known.after != after && !known.repository.is_asked() {
        (of.reads, of.now) = (Reads::On, None);
        cx.defer(move |cx| own.update(cx, |folders, cx| folders.read(folder, after, cx)));
    }
    Some(of)
}

/// Whether the branch of the chat `id` is read for the first time.
pub(super) fn awaits(id: &str, cx: &mut App) -> bool {
    let row = cx.model().workspace.read(cx).row(id).cloned();
    let Some((row, folder)) = row.and_then(|row| Some((row.clone(), folder(&row)?))) else {
        return false;
    };
    // It is asked for as it is looked at.
    known_at(&row, cx);
    let known = folders(cx).read(cx).0.get(&*folder.key());
    known.is_some_and(|known| known.repository.is_awaited())
}

/// The branch of the chat's head, and a press on it opens what can be done with it. Nothing on the
/// repository's main branch.
pub fn chip(row: &Row, cx: &mut App) -> Option<El> {
    let repository = look_at(row, cx);
    let now = repository.as_ref().and_then(|own| own.current.clone());
    let made = row
        .worktree
        .as_ref()
        .map(|worktree| worktree.branch.clone());
    let apart = made.is_some();
    let branch = now.or(made)?;
    let main = repository
        .and_then(|own| own.default.clone())
        .unwrap_or("main".into());
    if branch == main && !apart {
        return None;
    }
    let title = match apart {
        true => format!("Worktree, on {branch}"),
        false => format!("On {branch}"),
    };
    let chat = row.id.clone();
    Some(
        el("button.branch-chip")
            .key("branch")
            .may_move("It goes with the name it stands behind")
            .title(title)
            .child(icon(if apart { "folder-git-2" } else { "git-branch" }, 13.))
            .child(el("span").child(branch))
            .press(move |press, window, cx| open(&chat, press, window, cx)),
    )
}

fn open(chat: &SharedString, press: &Press, window: &mut Window, cx: &mut App) {
    if let Some(row) = cx.model().workspace.read(cx).row(chat).cloned() {
        ask_about(&row, cx);
        if let Some(folder) = folder(&row) {
            again(chat, folder, cx);
        }
    }
    let finds = cx.new(|cx| InputState::new(window, cx).placeholder("Find a branch"));
    let first = finds.focus_handle(cx);
    let chat = chat.clone();
    let holds = move |window: &mut Window, cx: &mut App| listed(&chat, &finds, window, cx);
    menu("branch", press)
        .label("Branch")
        .first(&first)
        .open(holds, window, cx);
}

fn listed(
    chat: &SharedString,
    finds: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let Some(row) = cx.model().workspace.read(cx).row(chat).cloned() else {
        return Vec::new();
    };
    folders(cx).read(cx).2.clone().read(cx);
    let known = known_at(&row, cx);
    let (reads, now) = known.map_or((Reads::Failed, None), |own| (own.reads, own.now));
    let Some((folder, repository)) = folder(&row).zip(look_at(&row, cx)) else {
        let says = match reads {
            Reads::On => "Its branches are being read…",
            _ => "Its folder cannot be read now.",
        };
        return vec![el("p.none").role("status").child(says).into()];
    };
    let written = finds.read(cx).value().trim().to_owned();
    let sought = written.to_lowercase();
    let runs = row.running().is_some();
    let on = repository.current.clone();
    let found = repository.listed().into_iter();
    let found = found.filter(|branch| branch.name.to_lowercase().contains(&sought));
    let found: Vec<Child> = found
        .map(|branch| {
            let note = match () {
                () if branch.worktree.is_some() => "in a worktree",
                () if branch.remote.is_some() => "remote",
                () => "",
            };
            let entry = item(branch.name.clone())
                .icon("git-branch")
                .note(note)
                .off(runs);
            let is_on = on.as_ref() == Some(&branch.name);
            let entry = if is_on { entry.on(true) } else { entry };
            let (chat, folder, to) = (chat.clone(), folder.clone(), branch.name.clone());
            let from = on.clone().or(repository.commit.clone()).unwrap_or_default();
            entry
                .press(move |_, cx| {
                    if !is_on {
                        switch(&chat, folder.clone(), to.clone(), from.clone(), cx);
                    }
                })
                .into()
        })
        .collect();
    let new = {
        let (chat, folder) = (chat.clone(), folder.clone());
        makes(none_by(now, &written), move |named, cx| {
            begin(&chat, &folder, named, cx)
        })
        .off(runs)
    };
    let list = el("div.menu-list").children(found).children({
        let (chat, folder) = (chat.clone(), folder.clone());
        let is_part = repository.is_part;
        rest(reads, is_part, move |cx| again(&chat, folder.clone(), cx))
    });
    let list = scrolled("branches", list, window, cx);
    let find = field(finds, "Find a branch")
        .class("menu-find")
        .key("branch-find");
    let mut all: Vec<Child> = vec![find.into(), list.into(), el("hr").into(), new.into()];
    if let Some(on) = on {
        let copies = item("Copy the name").icon("copy");
        all.push(copies.press(move |_, cx| copy(on.to_string(), cx)).into());
    }
    let about = folders(cx).read(cx).1.get(&row.id).copied();
    let id = row
        .worktree
        .as_ref()
        .and_then(|worktree| worktree.id.clone());
    if let Some((about, id)) = about.zip(id).filter(|(own, _)| own.goes || own.kept) {
        let environment = folder.environment_id.clone();
        let keeps = item("Keep this worktree").icon("pin").on(about.kept);
        all.push(
            keeps
                .press(move |_, cx| keep(&environment, &id, !about.kept, cx))
                .into(),
        );
    }
    if row.worktree.is_none() && !runs {
        let chat = chat.clone();
        let moves = item("Move to a worktree").icon("folder-git-2");
        all.push(
            moves
                .press(move |_, cx| move_apart(&chat, &folder, cx))
                .into(),
        );
    }
    all
}

/// What was `written` to find a branch by, where there is none of it now.
pub(super) fn none_by(now: Option<Now<Arc<Repository>>>, written: &str) -> Option<String> {
    let sought = written.to_lowercase();
    let is_there = |branch: &Branch| branch.name.to_lowercase().contains(&sought);
    (!now?.branches.iter().any(is_there)).then(|| written.to_owned())
}

/// What stands at the end of a list of branches, of which only a part shows or all there were: that the others come, or
/// that they could not be read, and another try.
pub(super) fn rest(
    reads: Reads,
    is_part: bool,
    again: impl Fn(&mut App) + 'static,
) -> Option<Child> {
    match reads {
        Reads::Done => None,
        Reads::On if !is_part => None,
        Reads::On => {
            let says = el("p.none").key("branches/come").role("status");
            Some(says.child("The others are being read…").into())
        }
        Reads::Failed => {
            let own = item("Try again").keyed("again").icon("refresh-cw");
            let own = own.note(match is_part {
                true => "The others could not be read",
                false => "They could not be read again",
            });
            let own = own.stays();
            Some(own.press(move |_, cx| again(cx)).into())
        }
    }
}

/// What makes a branch: the one that was looked for and is none, under those words, or one its maker names.
pub(super) fn makes(
    sought: Option<String>,
    begin: impl Fn(&str, &mut App) -> Task<Result<(), SharedString>> + Clone + 'static,
) -> kit::Item {
    let sought = sought.filter(|named| !named.is_empty());
    let says = match &sought {
        Some(named) => format!("New branch “{named}”"),
        None => "New branch".to_owned(),
    };
    item(says).icon("plus").press(move |window, cx| {
        let Some(named) = &sought else {
            let begin = begin.clone();
            let run = move |named: SharedString, _: &mut Window, cx: &mut App| begin(&named, cx);
            return name("New branch", "Create").ask(run, window, cx);
        };
        let made = begin(named, cx);
        cx.spawn(async move |cx| {
            if let Err(why) = made.await {
                cx.update(|cx| kit::tell(why, cx));
            }
        })
        .detach();
    })
}

/// The name a branch gets from the words it was called by.
pub(super) fn called(named: &str) -> String {
    let words: Vec<&str> = named.split_whitespace().collect();
    words.join("-")
}

/// Has `chat` go on in a worktree of its own, on a new branch from where its folder is. What was not
/// committed stays in the folder, and its session goes along with its next message.
fn move_apart(chat: &SharedString, folder: &Location, cx: &mut App) {
    let title = {
        let workspace = cx.model().workspace.read(cx);
        workspace
            .row(chat)
            .map(|row| row.title.clone())
            .unwrap_or_default()
    };
    let name = worktree_name(&title);
    let made = repository::create(&folder.environment_id, &folder.path, chat, &name, None, cx);
    let (chat, from) = (chat.clone(), folder.path.clone());
    let workspace = cx.model().workspace.clone();
    cx.spawn(async move |cx| {
        let made = made.await;
        cx.update(|cx| {
            let made = match made {
                Ok(made) => made,
                Err(why) => return kit::tell(why, cx),
            };
            let change = |raw: &mut Map<String, Value>| {
                raw["location"]["path"] = json!(made.path);
                let mut worktree = json!({ "id": chat, "folder": from, "branch": made.branch });
                if let Some(base) = &made.base {
                    worktree["base"] = json!(base);
                }
                raw.insert("worktree".into(), worktree);
            };
            workspace.update(cx, |workspace, cx| workspace.change_chat(&chat, change, cx));
            kit::tell("The next message works in a worktree.", cx);
        });
    })
    .detach();
}

/// Looks at the folder of `chat` again, whose branch changed or is to be chosen.
fn again(chat: &SharedString, folder: Location, cx: &mut App) {
    let row = cx.model().workspace.read(cx).row(chat);
    let after = row.map_or((chat.clone(), 0, false), |row| {
        (chat.clone(), row.messages, row.running().is_some())
    });
    folders(cx).update(cx, |folders, cx| folders.read(folder, after, cx));
}

/// Has every chat in the folder work on another branch, once the reader agrees to that.
fn switch(
    chat: &SharedString,
    folder: Location,
    to: SharedString,
    from: SharedString,
    cx: &mut App,
) {
    let working = {
        let workspace = cx.model().workspace.read(cx);
        let here = |row: &&Row| row.location.as_ref() == Some(&folder) && row.id != *chat;
        let others = workspace.rows().filter(here);
        others.filter(|row| row.running().is_some()).count()
    };
    let (close, closed) = oneshot::channel();
    SwitchBranch::new(&folder, &to, from, working, None, close, cx).open(cx);
    let chat = chat.clone();
    cx.spawn(async move |cx| {
        let Ok(Some(switched)) = closed.await else {
            return;
        };
        cx.update(|cx| {
            let said = match switched {
                Switched::Elsewhere { path, .. } => format!("{to} is checked out in {path}."),
                _ => format!("On {to}."),
            };
            kit::tell(said, cx);
            again(&chat, folder, cx);
        });
    })
    .detach();
}

/// Makes a branch by the words `named` from where the folder is, and puts it on that.
fn begin(
    chat: &SharedString,
    folder: &Location,
    named: &str,
    cx: &mut App,
) -> Task<Result<(), SharedString>> {
    let branch = called(named);
    let made = repository::begin(&folder.environment_id, &folder.path, &branch, cx);
    let (chat, folder) = (chat.clone(), folder.clone());
    cx.spawn(async move |cx| {
        made.await.map_err(SharedString::from)?;
        cx.update(|cx| {
            kit::tell(format!("On {branch}."), cx);
            again(&chat, folder, cx);
        });
        Ok(())
    })
}
