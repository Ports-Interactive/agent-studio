//! Where a new chat in a git repository starts: its branch, a button that opens the others, and whether
//! it gets a worktree of its own, a switch beside that.
use super::{
    of_chat::{called, makes, rest},
    repository,
    starts::{Starts, leave_last},
};
use crate::{
    composer,
    kit::{Child, El, Press, el, field, icon, item, menu, scrolled, switch, tell},
    latest::Reads,
    model::{Location, new_id, next::Start},
};
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, SharedString, Task, Window,
    base::input::InputState,
};

/// Whether the new chat the window shows can start from a branch: its folder is a git repository.
pub fn has_branches(cx: &mut App) -> bool {
    Starts::of(cx).read(cx).repository(cx).is_some()
}

/// Whether that chat gets a worktree of its own, none where there is no repository.
pub fn apart(cx: &mut App) -> Option<bool> {
    let (folder, _) = Starts::of(cx).read(cx).repository(cx)?;
    Some(Starts::apart(&folder, cx))
}

pub fn choose_apart(apart: bool, cx: &mut App) {
    Starts::choose_worktree(apart, cx);
}

/// Begins a chat in `folder` that has the free worktree `slot`, which nobody else gets meanwhile. Where that is gone or
/// taken by now it says so, and begins none.
pub fn begin_in(slot: &SharedString, folder: Location, cx: &mut App) {
    let (slot, chat) = (slot.clone(), new_id());
    let waits = super::starts::waits(&slot, &chat, true, cx);
    cx.spawn(async move |cx| {
        let answer = waits.await;
        cx.update(|cx| {
            if let Err(why) = answer {
                return tell(why, cx);
            }
            let of = folder.key();
            let start = Start {
                location: Some(folder),
                ..Start::default()
            };
            composer::new_chat(start, cx);
            Starts::begins_in((slot, of), chat, cx);
        });
    })
    .detach();
}

/// Reads the repository of the folder shown again: it may have become one, or been put on another
/// branch while its user was elsewhere.
pub fn look_again(cx: &mut App) {
    Starts::of(cx).update(cx, |starts, cx| starts.read_shown(cx));
}

/// The branch and the switch, under the message box of a new chat.
pub fn starts(cx: &mut App) -> Vec<El> {
    let starts = Starts::of(cx);
    let Some((folder, repository)) = starts.read(cx).repository(cx) else {
        return Vec::new();
    };
    let asked = starts.read(cx).branch(&folder, cx);
    let branch = repository.starting(asked.as_deref()).cloned();
    let apart = Starts::apart(&folder, cx);
    let usable = Starts::preparing(cx).is_none();
    // A folder on no branch goes by its commit.
    let name = branch
        .clone()
        .or_else(|| repository.commit.clone())
        .unwrap_or_default();
    let title = match (apart, branch.is_some()) {
        (true, _) => format!("A worktree from {name}"),
        (false, true) => format!("On {name}"),
        (false, false) => format!("At {name}"),
    };
    let button = el("button.soft.small")
        .key("start/branch")
        .title(title)
        .says(format!("Branch: {name}"))
        .attr("aria-haspopup", "menu")
        .disabled(!usable)
        .child(icon("git-branch", 13.))
        .child(name)
        .child(icon("chevron-down", 12.))
        .press(branches);
    let own = switch("Worktree", None, apart, usable, |on, _, cx| {
        Starts::choose_worktree(on, cx)
    });
    vec![button, own.key("start/worktree")]
}

/// Opens the branches a new chat can start from, with a field to find one by.
pub fn branches(press: &Press, window: &mut Window, cx: &mut App) {
    look_again(cx);
    let finds = cx.new(|cx| InputState::new(window, cx).placeholder("Find a branch"));
    let first = finds.focus_handle(cx);
    let holds = move |window: &mut Window, cx: &mut App| listed(&finds, window, cx);
    menu("branch", press)
        .label("Branch")
        .first(&first)
        .open(holds, window, cx);
}

fn listed(finds: &Entity<InputState>, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let starts = Starts::of(cx);
    let Some((folder, repository)) = starts.read(cx).repository(cx) else {
        return Vec::new();
    };
    let reads = starts.read(cx).lists(&folder);
    let written = finds.read(cx).value().trim().to_owned();
    let sought = written.to_lowercase();
    let asked = starts.read(cx).branch(&folder, cx);
    let chosen = repository.starting(asked.as_deref()).cloned();
    let found: Vec<Child> = repository
        .listed()
        .into_iter()
        .filter(|branch| branch.name.to_lowercase().contains(&sought))
        .map(|branch| {
            let name = branch.name.clone();
            let note: SharedString = match () {
                () if branch.worktree.is_some() => "in a worktree".into(),
                () if branch.remote.is_some() => "remote".into(),
                () => SharedString::default(),
            };
            let entry = item(name.clone())
                .icon("git-branch")
                .note(note)
                .on(chosen.as_ref() == Some(&name));
            let entry = match branch.worktree.clone() {
                Some(worktree) => entry.title(worktree),
                None => entry,
            };
            entry
                .press(move |_, cx| Starts::choose_branch(name.clone(), cx))
                .into()
        })
        .collect();
    let new = {
        let folder = folder.clone();
        // Only a list of all there are says that there is none by that name.
        let named = (found.is_empty() && reads == Reads::Done).then_some(written);
        makes(named, move |named, cx| begin(&folder, named, cx))
    };
    let list = el("div.menu-list").children(found);
    let list = list.children(rest(reads, look_again));
    let list = scrolled("branches", list, window, cx);
    let apart = Starts::apart(&folder, cx);
    let own = item("Worktree")
        .icon("folder-git-2")
        .on(apart)
        .press(move |_, cx| Starts::choose_worktree(!apart, cx));
    let find = field(finds, "Find a branch")
        .class("menu-find")
        .key("branch-find");
    vec![
        find.into(),
        list.into(),
        el("hr").into(),
        new.into(),
        own.into(),
    ]
}

/// Makes a branch by the words `named` from where the folder is, which the new chat then starts from.
fn begin(folder: &Location, named: &str, cx: &mut App) -> Task<Result<(), SharedString>> {
    let branch = called(named);
    let made = repository::begin(&folder.environment_id, &folder.path, &branch, cx);
    let folder = folder.clone();
    cx.spawn(async move |cx| {
        made.await.map_err(SharedString::from)?;
        cx.update(|cx| {
            let starts = Starts::of(cx);
            starts.update(cx, |starts, _| starts.changed(&folder));
            let shown = starts.read(cx).repository(cx);
            if shown.is_some_and(|(shown, _)| shown.key() == folder.key()) {
                Starts::choose_made(&folder, branch.into(), cx);
                look_again(cx);
            }
            leave_last(&folder, cx);
        });
        Ok(())
    })
}
