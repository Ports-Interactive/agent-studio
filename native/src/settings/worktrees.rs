//! The worktrees of this computer's chats: where new ones are kept, on a disk with room for them, since each
//! is a whole checkout (WorktreeSettings.svelte, the core's worktrees.rs), and by project which there are,
//! whether its chats have them by turns, and what becomes of those of finished ones (docs/decisions/worktrees-by-turns.md; "1B"
//! of the ways its user picked from on 2026-12-29).
mod clean;
mod held;
mod list;

use super::parts::{alert, first, looks_again, section, then};
use crate::{
    chat::{FolderAsk, ask_for_folder},
    kit::{El, el, opt, soft, stepper},
    model::{HasModel, Location, Place, settings::Environment},
    ui::made_of,
    worktrees,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Task, Window,
};
use held::Overview;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, rc::Rc, time::Duration};

/// By how much each number goes up from another on: what stays free of a disk, in GB, and the days free ones stay.
/// Neither has an end.
const FREE: [(u64, u64); 3] = [(0, 5), (100, 25), (500, 100)];
const DAYS: [(u64, u64); 3] = [(1, 1), (30, 5), (60, 30)];
/// How often they are looked at while the page shows.
const LOOKS: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Folder {
    /// The one the user chose, or none for app data.
    #[serde(default)]
    chosen: Option<SharedString>,
    path: SharedString,
}

pub(super) struct Worktrees {
    folder: Option<Folder>,
    /// What there is, as the core told last, and the projects whose worktrees show one by one.
    told: Option<Overview>,
    open: HashSet<SharedString>,
    /// Free ones that are being removed, by what the core knows them by.
    going: HashSet<SharedString>,
    /// It is being asked for, and again once that came.
    reads: bool,
    again: bool,
    /// What shows of their chats, as a number (`of_chats`).
    chats: u64,
    busy: bool,
    error: Option<SharedString>,
    /// Why nothing is told of them.
    untold: Option<SharedString>,
    _looks: Task<()>,
}

/// Keeps new worktrees in `folder` from now on, or in app data.
fn save(folder: Option<SharedString>, cx: &mut App) -> Task<Result<Folder, String>> {
    let client = &cx.model().client;
    let saved = client.call("set_worktree_folder", json!({ "folder": folder }));
    cx.spawn(async move |cx| {
        let folder = saved.await?;
        cx.update(worktrees::moved);
        Ok(folder)
    })
}

/// The step down from `now`, unless it is the least there is, and the one up. A number between two steps goes to the
/// nearer of each side.
fn beside(steps: &[(u64, u64)], now: u64) -> (Option<u64>, u64) {
    let least = steps[0].0;
    let of = |at: u64| {
        let within = steps.iter().rev().find(|(from, _)| *from <= at);
        within.copied().unwrap_or(steps[0])
    };
    let less = (now > least).then(|| {
        let (from, by) = of(now - 1);
        from + (now - 1 - from) / by * by
    });
    let (from, by) = of(now);
    (less, from + (now.saturating_sub(from) / by + 1) * by)
}

impl Worktrees {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let client = cx.model().client.clone();
            let read = client.call::<Folder>("worktree_folder", json!({}));
            first(cx, read, Self::take);
            let told = Self::asked(cx);
            first(cx, told, Self::hears);
            cx.subscribe(client.events(), |card, _, told, cx| {
                if &*told.event == "studio-worktrees" && Self::shows(cx) {
                    card.reads(cx);
                }
            })
            .detach();
            // The page is not drawn again for them, whose changes are the only ones it shows (`Settings::slides`).
            let workspace = cx.model().workspace.clone();
            cx.observe(&workspace, |card, _, cx| card.follows(cx))
                .detach();
            Self {
                folder: None,
                told: None,
                open: HashSet::new(),
                going: HashSet::new(),
                reads: true,
                again: false,
                chats: 0,
                busy: false,
                error: None,
                untold: None,
                _looks: looks_again(LOOKS, Self::reads, window, cx),
            }
        })
    }

    /// Whether the page is the one that shows: what they hold is read for whoever looks at it alone.
    fn shows(cx: &App) -> bool {
        let model = cx.model();
        let is_there = *model.nav.read(cx).place() == Place::Settings;
        is_there && model.frame.read(cx).setting.as_ref() == "computer"
    }

    /// What shows of their chats beside what the core tells: what they are called, and whether they work.
    fn of_chats(&self, cx: &App) -> u64 {
        let workspace = cx.model().workspace.read(cx);
        let projects = self.told.iter().flat_map(|told| &told.projects);
        let trees = projects.flat_map(|project| &project.worktrees);
        let chats = trees.filter_map(|tree| tree.chats.first().or(tree.after.as_ref()));
        let rows = chats.filter_map(|chat| workspace.row(chat));
        let shown = rows.map(|row| (&row.title, row.running().is_some()));
        made_of(shown.collect::<Vec<_>>())
    }

    /// Goes by their chats, any of which may have changed, or none. That one was closed the core tells.
    fn follows(&mut self, cx: &mut Context<Self>) {
        if !Self::shows(cx) {
            return;
        }
        let now = self.of_chats(cx);
        if std::mem::replace(&mut self.chats, now) != now {
            cx.notify();
        }
    }

    fn asked(cx: &App) -> impl Future<Output = Result<Overview, String>> + use<> {
        let asked = json!({ "request": { "op": "look" } });
        cx.model().client.call("manage_worktrees", asked)
    }

    /// Reads what there is, once more after a reading that is under way.
    fn reads(&mut self, cx: &mut Context<Self>) {
        if self.reads {
            self.again = true;
            return;
        }
        self.reads = true;
        let told = Self::asked(cx);
        then(cx, told, Self::hears);
    }

    fn hears(&mut self, told: Result<Overview, String>, cx: &mut Context<Self>) {
        self.reads = false;
        self.untold = None;
        match told {
            Ok(told) => {
                self.told = Some(told);
                self.chats = self.of_chats(cx);
            }
            Err(why) => self.untold = Some(why.into()),
        }
        if std::mem::take(&mut self.again) {
            self.reads(cx);
        }
    }

    /// Waits for a change to be saved. One that is not is as it was.
    fn saves(
        &mut self,
        asked: impl Future<Output = Result<Value, String>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        then(cx, asked, |card, saved, cx| {
            card.error = saved.err().map(SharedString::from);
            card.reads(cx);
        });
    }

    fn limit(&mut self, keep_free: u64, days: u64, cx: &mut Context<Self>) {
        if let Some(told) = &mut self.told {
            (told.keep_free, told.days) = (keep_free, days);
        }
        let request = json!({ "op": "limits", "keepFree": keep_free, "days": days });
        let client = &cx.model().client;
        let asked = client.call::<Value>("manage_worktrees", json!({ "request": request }));
        self.saves(asked, cx);
        cx.notify();
    }

    /// How much of the disk stays free, and how long free ones stay.
    fn limits(&self, told: &Overview, cx: &mut Context<Self>) -> Vec<El> {
        let (free, days) = (told.keep_free, told.days);
        let step = |name: &str, says: String, steps: (Option<u64>, u64), of_free: bool| {
            let act = |to: Option<u64>| {
                let own = cx.weak_entity();
                to.map(|to| {
                    let (free, days) = if of_free { (to, days) } else { (free, to) };
                    move |_: &mut Window, cx: &mut App| {
                        let _ = own.update(cx, |card, cx| card.limit(free, days, cx));
                    }
                })
            };
            let name = SharedString::from(name.to_owned());
            let own = stepper(name.clone(), says, act(steps.0), act(Some(steps.1)));
            opt(name, None, vec![own.into()])
        };
        // A disk goes by its letter on Windows.
        let folder = self.folder.as_ref().map(|folder| folder.path.clone());
        let disk = folder.filter(|path| path.get(1..2) == Some(":"));
        let keeps = match disk {
            Some(path) => format!("Keep free on {}", &path[..2]),
            None => "Keep free".into(),
        };
        let many = |days: u64| match days {
            1 => "1 day".to_owned(),
            days => format!("{days} days"),
        };
        vec![
            step(&keeps, format!("{free} GB"), beside(&FREE, free), true),
            step("Free ones stay for", many(days), beside(&DAYS, days), false),
        ]
    }

    /// What a clean-up takes. Its line is there from the start, so that nothing moves as that is known.
    fn finished(told: &Overview) -> Option<El> {
        if told.projects.is_empty() {
            return None;
        }
        let (count, bytes) = told.finished();
        let named = match count {
            _ if !told.has_read => "Finished".into(),
            0 => "None finished".into(),
            count => format!("{count} finished"),
        };
        let says: Option<SharedString> = match () {
            () if told.cleans => Some("Removes them…".into()),
            () if !told.has_read => Some("Looks at them…".into()),
            () => (bytes > 0).then(|| crate::format::bytes(bytes).into()),
        };
        let asks = told.clone();
        let cleans = soft("Clean up")
            .key("clean-up")
            .disabled(count == 0 || told.cleans || !told.has_read)
            .press(move |_, window, cx| clean::ask(asks.clone(), window, cx));
        Some(opt(named, says, vec![cleans.into()]).class("clean-up"))
    }

    fn take(&mut self, came: Result<Folder, String>, _: &mut Context<Self>) {
        self.busy = false;
        match came {
            Ok(folder) => {
                self.folder = Some(folder);
                self.error = None;
            }
            Err(error) => self.error = Some(error.into()),
        }
    }

    fn use_default(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        let saved = save(None, cx);
        then(cx, saved, Self::take);
        cx.notify();
    }

    /// Asks for another folder of this computer's own system. One the app refuses keeps the dialog
    /// open, with why.
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(here) = cx.model().workspace.read(cx).installation().cloned() else {
            return;
        };
        let chosen = self
            .folder
            .as_ref()
            .and_then(|folder| folder.chosen.clone());
        let card = cx.weak_entity();
        let choose = move |location: Location, cx: &mut App| -> Task<Result<(), String>> {
            let saved = save(Some(location.path), cx);
            let card = card.clone();
            cx.spawn(async move |cx| {
                let folder = saved.await?;
                let _ = card.update(cx, |card, cx| {
                    card.take(Ok(folder), cx);
                    cx.notify();
                });
                Ok(())
            })
        };
        let from = chosen.map(|path| Location {
            computer_id: here.computer_id.clone(),
            environment_id: here.id.clone(),
            path,
            ..Location::default()
        });
        let ask = FolderAsk {
            environments: vec![Environment {
                id: here.id.clone(),
                computer_id: here.computer_id.clone(),
                name: here.name.clone(),
                platform: here.platform.clone(),
                ..Environment::default()
            }],
            from,
            choose: Rc::new(choose),
        };
        ask_for_folder(ask, window, cx);
    }
}

impl Render for Worktrees {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let here = cx.model().workspace.read(cx).installation().is_some();
        let folder = self.folder.clone().map(|folder| {
            let (own, default) = (cx.weak_entity(), cx.weak_entity());
            let change = soft("Change")
                .key("change-folder")
                .disabled(self.busy || !here);
            let change = change.press(move |_, window, cx| {
                let _ = own.update(cx, |card, cx| card.choose(window, cx));
            });
            let default = folder.chosen.is_some().then(|| {
                soft("Default")
                    .key("default-folder")
                    .disabled(self.busy)
                    .press(move |_, _, cx| {
                        let _ = default.update(cx, |card, cx| card.use_default(cx));
                    })
            });
            let does = el("div.acts").children(default).child(change);
            opt("Folder", Some(folder.path), vec![does.into()])
        });
        let told = self.told.clone();
        let stuck = told.as_ref().and_then(|told| told.stuck.clone());
        let limits = told.as_ref().filter(|told| told.is_reused());
        let limits = limits.map(|told| self.limits(told, cx)).unwrap_or_default();
        let finished = told.as_ref().and_then(Self::finished);
        let projects = told
            .as_ref()
            .and_then(|told| self.projects(told, window, cx));
        section("worktrees")
            .child(el("h4.trees-at").child("Worktrees"))
            .children(folder)
            .children(finished)
            .children(projects)
            // Beneath the switches they come and go with, which stay under the pointer.
            .children(limits)
            .children(
                self.error
                    .clone()
                    .or(self.untold.clone())
                    .or(stuck)
                    .map(alert),
            )
    }
}
