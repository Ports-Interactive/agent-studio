//! The projects whose chats have worktrees, each with whether they have them by turns, and its worktrees one by
//! one: who works there, or since when it is free, and what can be done with it.
use super::super::parts::then_in;
use super::{
    Worktrees,
    held::{Holds, Overview, Project, State, Tree, rests},
};
use crate::{
    desktop, format,
    kit::{Child, El, Press, el, folder_icon, ib_of, icon, item, menu, print, sure, tell},
    model::{HasModel, Location, Place},
    sidebar::used,
    work::doing_now,
    worktrees,
};
use gpui_kit::{App, Context, SharedString, WeakEntity, Window};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// The folder new chats of a project begin in.
pub(super) fn folder(project: &Project) -> Option<Location> {
    Some(Location {
        environment_id: project.environment_id.clone(),
        path: project.folder.clone()?,
        ..Location::default()
    })
}

/// The icon a model chose for the folder.
pub(super) fn icon_of(folder: Option<&Location>, size: f32, cx: &App) -> El {
    let settings = cx.model().workspace.read(cx).settings();
    let own = folder.and_then(|folder| {
        let mut icons = settings.folder_icons.iter();
        icons.find(|own| own.environment_id == folder.environment_id && own.path == folder.path)
    });
    folder_icon(own.map(|own| &own.icon), size)
}

/// Asks the core for something about them, and says why where it does not do it.
fn asks(request: Value, cx: &mut App) {
    let client = &cx.model().client;
    let asked = client.call::<Value>("manage_worktrees", json!({ "request": request }));
    cx.spawn(async move |cx| {
        if let Err(why) = asked.await {
            cx.update(|cx| tell(why, cx));
        }
    })
    .detach();
}

/// A free worktree its user removes.
#[derive(Clone)]
struct Free {
    slot: SharedString,
    number: Option<u32>,
    bytes: Option<u64>,
}

/// What became of it: it went, unless it holds this by now.
#[derive(Deserialize)]
struct Removed {
    #[serde(default)]
    holds: Option<Held>,
}

#[derive(Deserialize)]
struct Held {
    #[serde(flatten)]
    holds: Holds,
    /// What tells just this from anything that comes to it later.
    mark: SharedString,
}

/// Where this computer reaches the folder at `path`.
fn reached(project: &Project, path: &str) -> String {
    match &project.distribution {
        Some(distribution) => {
            format!(r"\\wsl.localhost\{distribution}{}", path.replace('/', "\\"))
        }
        None => path.into(),
    }
}

/// Begins a chat of the project in `folder`, whose worktree is to be the free one `slot`.
fn begins_in(slot: &SharedString, folder: Location, cx: &mut App) {
    let settings = cx.model().workspace.read(cx).settings();
    let place = settings.fleet.environments.iter();
    let computer = place
        .clone()
        .find(|own| own.id == folder.environment_id)
        .map(|own| own.computer_id.clone());
    let folder = Location {
        computer_id: computer.unwrap_or_default(),
        ..folder
    };
    worktrees::begin_in(slot, folder, cx);
}

/// What can be done with a worktree.
fn offers(
    (tree, project): (&Tree, &Arc<Project>),
    card: &WeakEntity<Worktrees>,
    press: &Press,
    window: &mut Window,
    cx: &mut App,
) {
    let (tree, project, card) = (tree.clone(), project.clone(), card.clone());
    let holds = move |_: &mut Window, _: &mut App| {
        let mut all: Vec<Child> = Vec::new();
        let slot = tree.slot.clone();
        let begins = slot.clone().filter(|_| tree.state == State::Free);
        if let Some((slot, folder)) = begins.zip(folder(&project)) {
            let begins = item("New chat in it").icon("plus");
            let begins = begins.press(move |_, cx| begins_in(&slot, folder.clone(), cx));
            all.push(begins.into());
        }
        if let Some(chat) = tree.chats.first().cloned() {
            let opens = item("Open the chat").icon("message-square");
            let opens = opens.press(move |_, cx| {
                let nav = cx.model().nav.clone();
                nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
            });
            all.push(opens.into());
        }
        let path = reached(&project, &tree.path);
        let shows = item("Show in the file manager").icon("folder");
        all.push(shows.press(move |_, cx| desktop::reveal(&path, cx)).into());
        let (own, id, kept) = (slot.clone(), tree.id.clone(), tree.kept);
        let environment = project.environment_id.clone();
        let keeps = item("Keep").icon("pin").on(kept).press(move |_, cx| {
            // A chat's own is told as such, and a free one by itself.
            match (&id, &own) {
                (Some(id), _) => worktrees::keep(&environment, id, !kept, cx),
                (None, Some(own)) => {
                    asks(json!({ "op": "keep", "slot": own, "kept": !kept }), cx);
                }
                _ => {}
            }
        });
        all.push(keeps.into());
        if let Some(slot) = slot.filter(|_| tree.is_free() && tree.state != State::Next) {
            let free = Free {
                slot,
                number: tree.number,
                bytes: tree.bytes,
            };
            let card = card.clone();
            let goes = item("Remove").icon("trash").danger();
            let goes = goes.press(move |window, cx| {
                let _ = card.update(cx, |card, cx| card.removes(&free, None, window, cx));
            });
            all.push(el("hr").into());
            all.push(goes.into());
        }
        all
    };
    menu("worktree", press)
        .ends()
        .label("This worktree")
        .open(holds, window, cx);
}

/// One worktree: its number, who works in it or since when it is free, and what it takes.
fn line(
    tree: &Tree,
    project: &Arc<Project>,
    (is_going, card): (bool, &WeakEntity<Worktrees>),
    window: &mut Window,
    cx: &mut App,
) -> El {
    let now = cx.now();
    let chat = tree.chats.first().cloned();
    let does = chat
        .as_ref()
        .filter(|_| tree.state == State::Used)
        .and_then(|chat| doing_now(chat, window, cx));
    let workspace = cx.model().workspace.read(cx);
    let row = chat.as_ref().and_then(|chat| workspace.row(chat));
    let title = |id: &SharedString| workspace.row(id).map(|row| row.title.clone());
    let rested = row.map(|row| rests(now - format::parse(&row.updated_at).unwrap_or(now)));
    let (name, says): (SharedString, String) = if is_going {
        ("Removes it…".into(), String::new())
    } else if let Some(holds) = tree.holds().filter(|_| tree.is_free()) {
        // The next chat passes it by, so it is none that is free.
        ("No chat".into(), holds)
    } else if tree.state == State::Next {
        ("New chat".into(), "Not sent yet".into())
    } else if tree.is_free() {
        let free = rests(now - tree.since.unwrap_or(now));
        let says = match tree.after.as_ref().and_then(title) {
            Some(after) => format!("for {free}, after {after}"),
            None => format!("for {free}"),
        };
        ("Free".into(), says)
    } else {
        let branch = || tree.branch.clone().unwrap_or("Deleted chat".into());
        let name = row.map_or_else(branch, |row| row.title.clone());
        let holds = tree.holds();
        let says = match (does, holds, tree.state) {
            (Some(does), ..) => does.to_string(),
            (_, Some(holds), _) => holds,
            (.., State::Used) => {
                rested.map_or(String::new(), |rested| format!("At rest for {rested}"))
            }
            (.., State::Finished) => "Finished".into(),
            _ => "In History".into(),
        };
        (name, says)
    };
    let mark = match row {
        Some(row) => {
            let used = used(row, row, cx);
            print(&used.mark, 17., used.account)
        }
        None if tree.state == State::Free => el("i.tree-free"),
        None if tree.state == State::Next => icon("plus", 17.),
        None => icon("folder-git-2", 17.),
    };
    // Where some have a number the others have room for one, so that all stand in line.
    let is_numbered = project.worktrees.iter().any(|own| own.number.is_some());
    let number = is_numbered.then(|| {
        let own = tree.number.map(|number| number.to_string());
        el("b.tree-n").child(own.unwrap_or_default())
    });
    let size = tree.bytes.map(format::bytes);
    let said = [
        tree.number.map(|number| number.to_string()),
        Some(name.to_string()),
        Some(says.clone()).filter(|says| !says.is_empty()),
        tree.kept.then(|| "Kept".to_owned()),
        size.clone(),
    ];
    let said: Vec<String> = said.into_iter().flatten().collect();
    let (own, of, card) = (tree.clone(), project.clone(), card.clone());
    let called = tree.number.map(|number| format!("worktree {number}"));
    let more = ib_of("ellipsis", 15., "More")
        .key(SharedString::from(format!("tree/{}/more", tree.path)))
        .says(format!("More of {}", called.unwrap_or(name.to_string())))
        .disabled(is_going)
        .press(move |press, window, cx| offers((&own, &of), &card, press, window, cx));
    el("div.line.tree-line")
        .key(SharedString::from(format!("tree/{}", tree.path)))
        .class_if(tree.is_free(), "is-free")
        .role("listitem")
        .says(said.join(", "))
        .children(number)
        // Prints are wider in some looks than in others, and what stands for a free one is no print.
        .child(el("span.tree-mark").child(mark))
        .child(
            el("span.name")
                .title(tree.path.clone())
                .child(el("span").child(name))
                .children((!says.is_empty()).then(|| el("small").child(says))),
        )
        .children(tree.kept.then(|| icon("pin", 13.).title("Kept")))
        .children(size.map(|size| el("small").child(size)))
        .child(more)
}

impl Worktrees {
    /// Removes a free one, with what it holds only where that is what its user was `told` of: the core looks at it
    /// now, and asks again where there is more.
    fn removes(
        &mut self,
        free: &Free,
        told: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.going.insert(free.slot.clone()) {
            return;
        }
        cx.notify();
        let request = json!({ "op": "remove", "slot": free.slot, "told": told });
        let client = &cx.model().client;
        let asked = client.call::<Removed>("manage_worktrees", json!({ "request": request }));
        let free = free.clone();
        then_in(window, cx, asked, move |card, came, window, cx| {
            card.going.remove(&free.slot);
            match came.map(|came| came.holds) {
                Err(why) => tell(why, cx),
                Ok(Some(held)) => card.asks_first(free, held, window, cx),
                Ok(None) => {
                    let all = card.told.iter_mut().flat_map(|told| &mut told.projects);
                    for project in all.filter(|own| own.has(&free.slot)) {
                        let trees = &mut Arc::make_mut(project).worktrees;
                        trees.retain(|tree| tree.slot.as_ref() != Some(&free.slot));
                    }
                    let freed = free.bytes.map(format::bytes);
                    let freed = freed.map(|bytes| format!("{bytes} are free again."));
                    tell(freed.unwrap_or("The worktree was removed.".into()), cx);
                }
            }
        });
    }

    fn asks_first(&self, free: Free, held: Held, window: &mut Window, cx: &mut Context<Self>) {
        let title = match free.number {
            Some(number) => format!("Remove worktree {number}?"),
            None => "Remove the worktree?".into(),
        };
        let says = held.holds.says();
        let card = cx.weak_entity();
        let goes = move |window: &mut Window, cx: &mut App| {
            let told = Some(held.mark.clone());
            let _ = card.update(cx, |card, cx| card.removes(&free, told, window, cx));
        };
        let asks = sure(title, "Remove").text(format!("{says}."));
        asks.danger().ask(goes, window, cx);
    }

    /// Has the chats of a project have worktrees by turns, or each its own.
    fn turn(&mut self, project: &Project, on: bool, cx: &mut Context<Self>) {
        let key = project.key();
        let own = self.told.iter_mut().flat_map(|told| &mut told.projects);
        for own in own.filter(|own| own.key() == key) {
            Arc::make_mut(own).reuses = on;
        }
        let request = json!({
            "op": "reuse", "environmentId": project.environment_id,
            "repository": project.repository, "on": on,
        });
        let client = &cx.model().client;
        let asked = client.call::<Value>("manage_worktrees", json!({ "request": request }));
        self.saves(asked, cx);
        cx.notify();
    }

    /// The projects, each with its worktrees where it is open.
    pub(super) fn projects(
        &self,
        told: &Overview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<El> {
        if told.projects.is_empty() {
            return None;
        }
        let mut plots = Vec::new();
        for project in &told.projects {
            let key = project.key();
            let count = project.worktrees.len();
            let open = count > 0 && self.open.contains(&key);
            let words = el("span.name")
                .child(el("span").child(project.name.clone()))
                .child(el("small").child(project.in_short()));
            let (own, of) = (cx.weak_entity(), key.clone());
            let name = el("button.plot-name")
                .key(SharedString::from(format!("plot/{}", project.name)))
                .expanded(open)
                .says(format!("{}, {}", project.name, project.in_short()))
                .disabled(count == 0)
                .child(icon_of(folder(project).as_ref(), 17., cx))
                .child(words)
                .children((count > 0).then(|| {
                    icon("chevron-right", 13.)
                        .class("turn")
                        .class_if(open, "down")
                }))
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |card, cx| {
                        if !card.open.remove(&of) {
                            card.open.insert(of.clone());
                        }
                        cx.notify();
                    });
                });
            let (own, of, on) = (cx.weak_entity(), project.clone(), project.reuses);
            let reuses = el("input")
                .attr("type", "checkbox")
                .role("checkbox")
                .key(SharedString::from(format!("reuse/{}", project.name)))
                .checked(on)
                .aria(on)
                .says(format!("Reuse worktrees of {}", project.name))
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |card, cx| card.turn(&of, !on, cx));
                });
            let head = el("div.plot-head").child(name).child(reuses);
            let lines = open.then(|| {
                let card = cx.weak_entity();
                let trees = project.worktrees.iter();
                let lines = trees.map(|tree| {
                    let slot = tree.slot.as_ref();
                    let is_going = slot.is_some_and(|slot| self.going.contains(slot));
                    line(tree, project, (is_going, &card), window, cx)
                });
                let lines: Vec<El> = lines.collect();
                el("div.plot-list").role("list").children(lines)
            });
            plots.push(el("div.plot").key(key).child(head).children(lines));
        }
        let head = el("div.trees-head").child(el("small").child("Reuse"));
        Some(el("div.trees").child(head).children(plots))
    }
}
