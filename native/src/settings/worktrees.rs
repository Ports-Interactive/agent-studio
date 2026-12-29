//! WorktreeSettings.svelte: where this computer keeps new worktrees of comparisons and chats, on a disk
//! with room for them, since each is a whole checkout (the core's worktrees.rs).
use super::parts::{alert, first, section, then};
use crate::{
    chat::{FolderAsk, ask_for_folder},
    kit::{el, opt, soft},
    model::{HasModel, Location, settings::Environment},
    worktrees,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Task, Window,
};
use serde::Deserialize;
use serde_json::json;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Folder {
    /// The one the user chose, or none for app data.
    #[serde(default)]
    chosen: Option<SharedString>,
    path: SharedString,
}

pub(super) struct Worktrees {
    folder: Option<Folder>,
    busy: bool,
    error: Option<SharedString>,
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

impl Worktrees {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = &cx.model().client;
            let read = client.call::<Folder>("worktree_folder", json!({}));
            first(cx, read, Self::take);
            Self {
                folder: None,
                busy: false,
                error: None,
            }
        })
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            let does = el("span.acts").children(default).child(change);
            opt("Worktrees", Some(folder.path), vec![does.into()])
        });
        section("worktrees")
            .children(folder)
            .children(self.error.clone().map(alert))
    }
}
