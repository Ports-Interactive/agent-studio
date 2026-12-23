//! WorktreeSettings.svelte: where this computer keeps new worktrees of comparisons and chats, on a disk
//! with room for them, since each is a whole checkout (the core's worktrees.rs).
use super::parts::{alert, first, then};
use crate::{
    chat::{FolderAsk, ask_for_folder},
    look::HasLook,
    model::{HasModel, Location, settings::Environment},
    ui::{Button, Hinted, TextStyles, card},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement, Render, Role,
    SharedString, Styled, Task, Window, div, prelude::*, px,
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
fn save(
    folder: Option<SharedString>,
    cx: &App,
) -> impl Future<Output = Result<Folder, String>> + use<> {
    let client = &cx.model().client;
    client.call("set_worktree_folder", json!({ "folder": folder }))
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
            computer: here.name.clone(),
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
        let look = cx.look();
        let here = cx.model().workspace.read(cx).installation().is_some();
        let folder = self.folder.clone().map(|folder| {
            let change = Button::new("change-folder", "Change")
                .disabled(self.busy || !here)
                .on_click(cx.listener(|card, _, window, cx| card.choose(window, cx)));
            let default = folder.chosen.is_some().then(|| {
                Button::new("default-folder", "Default")
                    .disabled(self.busy)
                    .on_click(cx.listener(|card, _, _, cx| card.use_default(cx)))
            });
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(14.))
                .gap_y(px(10.))
                .mt(px(14.))
                .child(
                    div()
                        .id("path")
                        .role(Role::Label)
                        .aria_value(folder.path.clone())
                        .hint(folder.path.clone())
                        .one_line()
                        .flex_grow(1.)
                        .flex_shrink(1.)
                        .flex_basis(look.text_px(240.))
                        .text_color(look.text_secondary)
                        .font(look.code.font(FontWeight(400.)))
                        .text_size(look.text_sm)
                        .line_height(look.code.line(look.text_sm, look.scale))
                        .child(folder.path),
                )
                .child(div().flex().gap(px(8.)).child(change).children(default))
        });
        card("folder-git-2", "Worktrees")
            .children(folder)
            .children(self.error.clone().map(|error| alert(error, cx)))
    }
}
