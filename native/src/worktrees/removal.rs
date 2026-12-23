//! Letting go of a chat's worktree: WorktreeDialog.svelte, which removes the one of a chat that stays,
//! whose next message makes it again, and the ones deleted chats leave (`releaseWorktree`,
//! `dropWorktree` and `dropDeleted` in src/routes/+page.svelte).
use super::{
    path_in,
    repository::{self, Held},
    starts::{Starts, answers_about},
};
use crate::{
    client::Host,
    look::HasLook,
    model::{HasModel, Row, settings::Worktree},
    ui::{
        Button, Kind, TextStyles, Width, dialog, dialog_actions, dialog_error, dialog_room,
        dialog_text,
    },
};
use futures::future::BoxFuture;
use gpui_kit::{
    App, AppContext as _, Context, FontWeight, IntoElement, ParentElement, Render, Role,
    SharedString, Styled, Task, TextRun, Window, div, prelude::*, px,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// What the dialog is called among what lies over the window.
pub(super) const DIALOG: &str = "remove-worktree";

/// The chats that work in the worktree `id`: the one it was made for and its forks
/// (`worktreeChats`).
fn chats_in<'a>(id: &'a str, cx: &'a App) -> impl Iterator<Item = &'a Row> {
    let rows = cx.model().workspace.read(cx).rows();
    rows.filter(move |row| id_of(row).is_some_and(|own| own == id))
}

/// The worktree a chat works in that its computer made, and so can remove.
fn id_of(row: &Row) -> Option<&SharedString> {
    row.worktree.as_ref()?.id.as_ref()
}

/// Whether the worktree of `chat` can be removed now: not while a reply runs in it. None where the
/// chat has none that Agent Studio made, or its computer does not answer about it.
pub(super) fn removable(chat: &str, cx: &App) -> Option<bool> {
    let row = cx.model().workspace.read(cx).row(chat)?;
    let (id, location) = (id_of(row)?, row.location.as_ref()?);
    let answers = answers_about(&location.environment_id, cx);
    answers.then(|| !chats_in(id, cx).any(|row| row.running().is_some()))
}

/// Lets go of the parked CLIs whose folder is the worktree `id`, and of the prompt cache each held,
/// since compacting the idle chat for that would make the worktree again.
fn release(id: &str, cx: &mut Context<Removal>) -> Task<Result<(), String>> {
    if chats_in(id, cx).any(|row| row.running().is_some()) {
        return Task::ready(Err("A reply is running in it.".into()));
    }
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let released: Vec<(SharedString, bool, BoxFuture<'static, _>)> = chats_in(id, cx)
        .map(|row| {
            let connection = row.settings.connection_id.as_deref();
            let host = workspace.host_of(connection);
            let asked = json!({ "conversationId": row.id, "connectionId": connection });
            let call = model
                .client
                .at::<Value>(&host, "release_conversation", asked);
            let reply = row.tail().rev().find(|message| message.is_reply());
            let usage = reply.and_then(|reply| reply.usage.as_ref());
            let cached = usage.is_some_and(|usage| usage.cache.is_some());
            (row.id.clone(), cached, call)
        })
        .collect();
    cx.spawn(async move |_, cx| {
        for (chat, cached, released) in released {
            // One that cannot be reached is what the removal then says.
            let _ = released.await;
            if cached {
                model.workspace.update(cx, |workspace, _| {
                    drop(workspace.edit_chat(&chat, forget_cache))
                });
            }
        }
        Ok(())
    })
}

/// Takes the prompt cache out of what a saved chat's latest reply says it used.
fn forget_cache(chat: &mut Value) -> Result<(), String> {
    let messages = chat.get_mut("messages").and_then(Value::as_array_mut);
    let mut messages = messages.into_iter().flatten().rev();
    let reply = messages.find(|message| message["role"] == "assistant");
    let usage = reply.and_then(|reply| reply.get_mut("usage"));
    if let Some(usage) = usage.and_then(Value::as_object_mut) {
        usage.remove("cache");
    }
    Ok(())
}

/// Asks whether to remove the worktree of a chat that stays.
pub(super) struct Removal {
    chat: SharedString,
    environment: SharedString,
    id: SharedString,
    branch: SharedString,
    path: SharedString,
    held: Option<Held>,
    busy: bool,
    error: Option<SharedString>,
}

pub(super) fn ask(chat: &SharedString, cx: &mut App) {
    let row = cx.model().workspace.read(cx).row(chat).cloned();
    let Some(row) = row else { return };
    let (Some(location), Some(worktree)) = (row.location.clone(), row.worktree.clone()) else {
        return;
    };
    let Worktree { id: Some(id), .. } = &worktree else {
        return;
    };
    let id = id.clone();
    let dialog = cx.new(|cx: &mut Context<Removal>| {
        // The chat may be deleted elsewhere while this is open.
        let workspace = cx.model().workspace.clone();
        cx.observe(&workspace, |removal, workspace, cx| {
            if workspace.read(cx).row(&removal.chat).is_none() {
                close(cx);
            }
        })
        .detach();
        Removal {
            chat: chat.clone(),
            environment: location.environment_id,
            id,
            branch: worktree.branch.clone(),
            path: location.path,
            held: None,
            busy: false,
            error: None,
        }
    });
    dialog.update(cx, |removal, cx| removal.look(cx));
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(DIALOG, dialog, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(DIALOG, cx));
}

impl Removal {
    /// Reads what the worktree holds.
    fn look(&mut self, cx: &mut Context<Self>) {
        let held = repository::inspect(&self.environment, &self.id, cx);
        cx.spawn(async move |removal, cx| {
            let held = held.await;
            let _ = removal.update(cx, |removal, cx| {
                match held {
                    Ok(held) => removal.held = Some(held),
                    // Why it could not be removed says more.
                    Err(error) if removal.error.is_none() => removal.error = Some(error.into()),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(held) = self.held.filter(|_| !self.busy) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let released = release(&self.id, cx);
        let (environment, id) = (self.environment.clone(), self.id.clone());
        cx.spawn(async move |removal, cx| {
            let removed = match released.await {
                Ok(()) => {
                    let discard = held.lost().is_some();
                    let asked =
                        cx.update(|cx| repository::remove(&environment, &id, discard, false, cx));
                    asked.await
                }
                refused => refused,
            };
            let _ = removal.update(cx, |removal, cx| {
                removal.busy = false;
                match removed {
                    Ok(()) => close(cx),
                    Err(error) => {
                        removal.error = Some(error.into());
                        // What it holds may have changed since it was read.
                        removal.look(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Removal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let lost = self.held.as_ref().and_then(Held::lost);
        let said = match (&lost, self.held) {
            (Some(lost), _) => {
                let text = dialog_text(cx).id("lost").role(Role::Alert);
                let text = text.text_color(look.warning);
                Some(text.child(format!("{lost} will be lost.")))
            }
            (None, Some(_)) => Some(
                dialog_text(cx)
                    .id("again")
                    .child("The chat's next message makes it again."),
            ),
            (None, None) if self.error.is_none() => Some(
                dialog_text(cx)
                    .id("checking")
                    .role(Role::Status)
                    .child("Checking the worktree…"),
            ),
            _ => None,
        };
        // The names share one column, as wide as the wider of them.
        let size = look.text_sm;
        let wide = |name: &'static str| {
            let run = TextRun {
                len: name.len(),
                font: look.font(400.),
                color: look.text_muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_line(name.into(), size, &[run], None);
            shaped.width
        };
        let names = look.holding(wide("Branch").max(wide("Folder")));
        let room = dialog_room(Width::Form, window, cx) - names - px(14.);
        let [branch, path] =
            [&self.branch, &self.path].map(|value| path_in(value, room, size, window, cx));
        let fact = |name: &'static str, value: SharedString| {
            div()
                .flex()
                .gap(px(14.))
                .child(
                    div()
                        .flex_none()
                        .w(names)
                        .sized(size, &look)
                        .text_color(look.text_muted)
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .font(look.code.font(FontWeight(400.)))
                        .text_size(size)
                        .line_height(look.code.line(size, look.scale))
                        .child(value),
                )
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(fact("Branch", branch))
                    .child(fact("Folder", path)),
            )
            .children(said)
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(
                dialog_actions(cx)
                    .child(
                        Button::new("cancel", "Cancel")
                            .disabled(self.busy)
                            .on_click(|_, _, cx| close(cx)),
                    )
                    .child(
                        Button::new("remove", if self.busy { "Removing…" } else { "Remove" })
                            .kind(Kind::Danger)
                            .disabled(self.busy || self.held.is_none())
                            .on_click(cx.listener(|removal, _, _, cx| removal.confirm(cx))),
                    ),
            );
        dialog(DIALOG, "Remove worktree")
            .busy(self.busy)
            .on_close(|_, cx| close(cx))
            .child(content)
    }
}

/// A chat's worktree, for once the chat is gone.
struct Kept {
    title: SharedString,
    worktree: SharedString,
    environment: SharedString,
}

/// The worktrees of the chats there are: the one of a chat that is deleted goes with it, unless
/// another works in it.
#[derive(Default)]
pub(super) struct Leaving {
    kept: HashMap<SharedString, Kept>,
    /// The chats the user deletes here, each with whether they agreed to lose what its worktree
    /// holds.
    agreed: HashMap<SharedString, bool>,
}

impl Leaving {
    pub fn follow(&mut self, cx: &App) {
        let rows = cx.model().workspace.read(cx).rows();
        let kept = rows.filter_map(|row| {
            let kept = Kept {
                title: row.title.clone(),
                worktree: id_of(row)?.clone(),
                environment: row.location.as_ref()?.environment_id.clone(),
            };
            Some((row.id.clone(), kept))
        });
        self.kept = kept.collect();
    }

    pub fn agree(&mut self, chat: &SharedString, discard: bool) {
        self.agreed.insert(chat.clone(), discard);
    }

    pub fn stays(&mut self, chat: &SharedString) {
        self.agreed.remove(chat);
    }

    /// The chats `chats` are gone: what the user deleted here takes its worktree along with the work
    /// they saw named. One deleted elsewhere leaves a worktree of this computer only where that
    /// holds nothing, since nobody was asked about it.
    pub fn removed(&mut self, chats: &[SharedString], cx: &mut Context<Starts>) {
        let mut going: HashMap<SharedString, (Kept, Option<bool>)> = HashMap::new();
        for chat in chats {
            let agreed = self.agreed.remove(chat);
            let Some(kept) = self.kept.remove(chat) else {
                continue;
            };
            let known = going.entry(kept.worktree.clone()).or_insert((kept, agreed));
            known.1 = known.1.max(agreed);
        }
        let model = cx.model().clone();
        for (id, (kept, agreed)) in going {
            let host = model
                .workspace
                .read(cx)
                .host_of_environment(&kept.environment);
            let ours = agreed.is_some() || host == Host::Here;
            if !ours || chats_in(&id, cx).next().is_some() {
                continue;
            }
            let discard = agreed == Some(true);
            let asked = repository::remove(&kept.environment, &id, discard, true, cx);
            let nav = model.nav.clone();
            cx.spawn(async move |_, cx| {
                if let Err(error) = asked.await
                    && agreed.is_some()
                {
                    let title = kept.title;
                    let told = format!("The worktree of “{title}” was kept: {error}");
                    nav.update(cx, |nav, cx| nav.tell(told, cx));
                }
            })
            .detach();
        }
    }
}

/// What goes with the worktree of `chat` when it is deleted along with `others`: none where it has
/// none, or another chat goes on in it (`readDeletionWork`). The task answers none when its
/// computer cannot say.
pub(super) fn held_by(
    chat: &str,
    others: &[SharedString],
    cx: &mut App,
) -> Option<Task<Option<Held>>> {
    let row = cx.model().workspace.read(cx).row(chat)?;
    let (id, location) = (id_of(row)?, row.location.as_ref()?);
    let gone: HashSet<&str> = others.iter().map(|id| &**id).chain([chat]).collect();
    if chats_in(id, cx).any(|row| !gone.contains(&*row.id)) {
        return None;
    }
    let held = repository::inspect(&location.environment_id, id, cx);
    Some(cx.background_spawn(async move { held.await.ok() }))
}
