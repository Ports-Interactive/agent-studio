//! Deleting a chat (the page's `remove` and its dialog): it goes with the chats its agent started, the
//! runs of its comparison and its worktree, once their replies stopped and their agents' processes
//! closed. What a worktree holds that nothing else does is read and told first.
use super::{
    actions::{is_running, with_theirs},
    order::{self, Space},
    state::acts_on,
};
use crate::{
    comparisons, composer,
    look::{self, HasLook},
    model::{HasModel, Model, Place, Start},
    ui::{Button, Kind, TextStyles, Width, dialog, dialog_actions},
    worktrees::{self, Held},
};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, FocusHandle, IntoElement, ParentElement, Render,
    SharedString, Styled, Task, WeakEntity, Window, div, px,
};
use serde_json::{Value, json};

/// What a dialog is about.
#[derive(Clone, Debug, PartialEq)]
enum What {
    Chat(SharedString),
    /// A chat that was never sent.
    Draft(SharedString),
}

/// Where the reading of the chat's worktree stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Worktree {
    /// It has none that goes with it, or nothing could be read of it.
    None,
    Reading,
    Holds(Held),
}

pub struct Deletion {
    what: What,
    name: SharedString,
    worktree: Worktree,
    deleting: bool,
    error: Option<SharedString>,
    cancel: FocusHandle,
    focused: bool,
}

/// What the dialog lies over the window as.
const NAME: &str = "delete-chat";

/// Asks whether to delete the chat `id`, or deletes it at once for whom that was turned off: they are
/// asked only where work would be lost with its worktree.
pub fn ask_to_delete(id: &SharedString, cx: &mut App) {
    let workspace = cx.model().workspace.read(cx);
    if workspace.row(id).is_none() {
        return;
    }
    let gone = with_theirs(id, cx);
    let held = worktrees::held_by(id, &gone, cx);
    if look::acts(cx).ask {
        return ask(id, held, cx);
    }
    let id = id.clone();
    cx.spawn(async move |cx| {
        let held = match held {
            Some(held) => held.await,
            None => None,
        };
        if held.is_some_and(|held| held.lost().is_some()) {
            return cx.update(|cx| ask(&id, Some(Task::ready(held)), cx));
        }
        let deleted = cx.update(|cx| delete(&id, held, cx)).await;
        if let Err(error) = deleted {
            cx.update(|cx| {
                let nav = cx.model().nav.clone();
                let error = format!("Could not delete this conversation: {error}");
                nav.update(cx, |nav, cx| nav.tell(error, cx));
            });
        }
    })
    .detach();
}

fn ask(id: &SharedString, held: Option<Task<Option<Held>>>, cx: &mut App) {
    let workspace = cx.model().workspace.read(cx);
    let Some(title) = workspace.row(id).map(|row| row.title.clone()) else {
        return;
    };
    let deletion = cx.new(|cx| {
        let mut deletion = Deletion::new(What::Chat(id.clone()), title, cx);
        if let Some(held) = held {
            deletion.worktree = Worktree::Reading;
            cx.spawn(async move |this: WeakEntity<Deletion>, cx| {
                let held = held.await;
                let _ = this.update(cx, |this, cx| {
                    this.worktree = held.map_or(Worktree::None, Worktree::Holds);
                    cx.notify();
                });
            })
            .detach();
        }
        deletion
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, deletion, cx));
}

/// Asks whether to discard the draft `id`.
pub fn ask_to_discard(id: &SharedString, cx: &mut App) {
    let next = cx.model().next.read(cx);
    let mut drafts = next.scratches().iter();
    let Some(title) = drafts
        .find(|draft| draft.id == *id)
        .map(|draft| draft.title.clone())
    else {
        return;
    };
    let deletion = cx.new(|cx| Deletion::new(What::Draft(id.clone()), title, cx));
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, deletion, cx));
}

impl Deletion {
    fn new(what: What, name: SharedString, cx: &mut Context<Self>) -> Self {
        Self {
            what,
            name,
            worktree: Worktree::None,
            deleting: false,
            error: None,
            cancel: cx.focus_handle(),
            focused: false,
        }
    }

    fn close(cx: &mut App) {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.close(NAME, cx));
    }

    /// What else goes, and what is stopped first.
    fn along(&self, cx: &mut Context<Self>) -> Vec<String> {
        let What::Chat(id) = &self.what else {
            return Vec::new();
        };
        let id = id.clone();
        let own = with_theirs(&id, cx);
        let (compared, started) = split(&id, own, cx);
        let mut said = Vec::new();
        match started.len() {
            0 => {}
            1 => said.push("Its sub-chat goes with it.".to_owned()),
            several => said.push(format!("Its {several} sub-chats go with it.")),
        }
        if is_running(&id, cx) || compared.iter().any(|run| is_running(run, cx)) {
            said.push("Its running reply will be stopped first.".to_owned());
        } else if started.iter().any(|chat| is_running(chat, cx)) {
            said.push("Running replies will be stopped first.".to_owned());
        }
        said
    }

    fn worktree_said(&self) -> Option<String> {
        match self.worktree {
            Worktree::None => None,
            Worktree::Reading => Some("Checking its worktree…".into()),
            Worktree::Holds(held) => {
                let lost = held.lost().map(|lost| format!(", with {lost}"));
                let kept = if held.kept {
                    " Its branch is kept."
                } else {
                    ""
                };
                let lost = lost.unwrap_or_default();
                Some(format!("Its worktree will be removed{lost}.{kept}"))
            }
        }
    }

    fn go(&mut self, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        match self.what.clone() {
            What::Draft(id) => {
                cx.defer(move |cx| {
                    acts_on(std::slice::from_ref(&id), cx);
                    composer::discard(&id, cx);
                    Self::close(cx);
                    composer::focus(cx);
                });
            }
            What::Chat(id) => {
                self.deleting = true;
                self.error = None;
                cx.notify();
                // Work done in its worktree since this was read keeps it.
                let seen = match self.worktree {
                    Worktree::Holds(held) => Some(held),
                    _ => None,
                };
                let deleted = delete(&id, seen, cx);
                cx.spawn(async move |this, cx| {
                    let deleted = deleted.await;
                    let _ = this.update(cx, |this, cx| {
                        this.deleting = false;
                        match deleted {
                            Ok(()) => {
                                Self::close(cx);
                                // The row it was asked from is gone.
                                composer::focus(cx);
                            }
                            Err(error) => {
                                let error = format!("Could not delete this conversation: {error}");
                                this.error = Some(error.into());
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
}

/// The runs of the chat's comparison among `chats`, itself included, and the chats started for them.
fn split(
    id: &SharedString,
    chats: Vec<SharedString>,
    cx: &App,
) -> (Vec<SharedString>, Vec<SharedString>) {
    let settings = cx.model().workspace.read(cx).settings();
    let comparison = settings.comparisons.iter().find(|comparison| {
        let mut runs = comparison.runs.iter();
        runs.any(|run| run.conversation_id == *id)
    });
    chats.into_iter().partition(|chat| {
        let of_run = comparison.is_some_and(|comparison| {
            let mut runs = comparison.runs.iter();
            runs.any(|run| run.conversation_id == *chat)
        });
        chat == id || of_run
    })
}

/// Deletes the chat `id` as the dialog has it, answering once it is gone. `seen` is what the dialog
/// said its worktree holds.
fn delete(id: &SharedString, seen: Option<Held>, cx: &mut App) -> Task<Result<(), String>> {
    let all = with_theirs(id, cx);
    let (runs, started) = split(id, all, cx);
    let id = id.clone();
    cx.spawn(async move |cx| {
        // The chats agents started for it go first, then the other runs of its comparison.
        remove_each(&started, cx).await?;
        for run in runs.iter().filter(|run| **run != id) {
            stop(run, cx).await?;
            remove(run, None, cx).await?;
        }
        stop(&id, cx).await?;
        remove(&id, seen, cx).await?;
        // No agent's process of a run holds its worktree any more.
        cx.update(|cx| comparisons::deleted(&id, cx));
        Ok(())
    })
}

/// Deletes these chats and those their agents started, without asking: a run or a workflow the user
/// deletes takes its own chats along.
pub fn delete_chats(chats: &[SharedString], cx: &mut App) {
    let mut all: Vec<SharedString> = Vec::new();
    for chat in chats.iter().flat_map(|chat| with_theirs(chat, cx)) {
        if !all.contains(&chat) {
            all.push(chat);
        }
    }
    cx.spawn(async move |cx| {
        if let Err(error) = remove_each(&all, cx).await {
            let nav = cx.update(|cx| cx.model().nav.clone());
            let told = format!("Could not delete the conversations: {error}");
            nav.update(cx, |nav, cx| nav.tell(told, cx));
        }
    })
    .detach();
}

/// Removes chats that go along with something else, one after another: a reply that cannot be stopped,
/// as on a computer that is off, keeps none of them, and a worktree that holds work of its own stays,
/// as nobody was asked about it.
async fn remove_each(chats: &[SharedString], cx: &mut AsyncApp) -> Result<(), String> {
    for chat in chats {
        let _ = stop(chat, cx).await;
        remove(chat, None, cx).await?;
    }
    Ok(())
}

/// Stops the chat's reply and waits for its end, so that nothing of it goes on once it is gone.
async fn stop(id: &SharedString, cx: &mut AsyncApp) -> Result<(), String> {
    let running = cx.update(|cx| is_running(id, cx));
    if !running {
        return Ok(());
    }
    let stopped = cx.update(|cx| {
        let replies = cx.model().replies.clone();
        replies.update(cx, |replies, cx| replies.stop(id, cx))
    });
    stopped.await?;
    // The app gives an agent's process 20 seconds to end.
    for _ in 0..200 {
        if !cx.update(|cx| is_running(id, cx)) {
            return Ok(());
        }
        let wait = std::time::Duration::from_millis(100);
        cx.background_executor().timer(wait).await;
    }
    Err("Its reply did not stop.".into())
}

/// Lets go of everything the chat held, and of the chat once that is saved. One whose deletion could
/// not be saved stays, with its worktree and what is kept of it.
async fn remove(id: &SharedString, seen: Option<Held>, cx: &mut AsyncApp) -> Result<(), String> {
    let asked = cx.update(|cx| {
        let Model {
            client, workspace, ..
        } = cx.model().clone();
        let workspace = workspace.read(cx);
        let row = workspace.row(id)?;
        let host = workspace.host_of(row.settings.connection_id.as_deref());
        let named = json!({ "conversationId": id, "closed": true });
        let released = client.at::<Value>(&host, "release_conversation", named);
        let titled = client.call::<Value>("cancel_title", json!({ "conversationId": id }));
        Some((released, titled))
    });
    if let Some((released, titled)) = asked {
        // Neither keeps the chat: its process ends with the app at the latest.
        let _ = released.await;
        let _ = titled.await;
    }
    let deleted = cx.update(|cx| {
        worktrees::deleting(id, seen, cx);
        acts_on(std::slice::from_ref(id), cx);
        let workspace = cx.model().workspace.read(cx);
        let gone = id.clone();
        workspace.delete_chats(std::slice::from_ref(id), move |raw| forget(raw, &gone))
    });
    let deleted = deleted.await;
    cx.update(|cx| {
        if deleted.is_err() {
            return worktrees::stays(id, cx);
        }
        let nav = cx.model().nav.clone();
        if nav.read(cx).leads_to(&Place::Chat(id.clone())) {
            composer::new_chat(Start::default(), cx);
            nav.update(cx, |nav, cx| {
                nav.replace(&Place::Chat(id.clone()), Place::NewChat, cx);
            });
        }
    });
    deleted
}

/// Forgets a deleted chat's queued messages, its snooze, its pin and its places.
fn forget(raw: &mut serde_json::Map<String, Value>, id: &SharedString) {
    for name in ["queuedMessages", "snoozes", "pins"] {
        if let Some(list) = raw.get_mut(name).and_then(Value::as_array_mut) {
            list.retain(|item| item["conversationId"] != id.as_ref());
        }
    }
    let ids = std::slice::from_ref(id);
    order::forget(raw, Space::Chats, ids);
    order::forget(raw, Space::Pinned, ids);
}

impl Render for Deletion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        if !std::mem::replace(&mut self.focused, true) {
            let cancel = self.cancel.clone();
            window.on_next_frame(move |window, cx| cancel.focus(window, cx));
        }
        let draft = matches!(self.what, What::Draft(_));
        let (title, said, act) = if draft {
            let said = format!("“{}” will be discarded. This cannot be undone.", self.name);
            ("Discard draft?", said, "Discard draft")
        } else {
            let said = format!(
                "“{}” will be removed from this workspace. This cannot be undone.",
                self.name
            );
            ("Delete conversation?", said, "Delete conversation")
        };
        let mut lines = vec![said];
        lines.extend(self.along(cx));
        lines.extend(self.worktree_said());
        let line = |text: SharedString| {
            div()
                .sized(look.text_base, &look)
                .leading(look.leading_normal)
                .text_color(look.text_secondary)
                .child(text)
        };
        let act = if self.deleting { "Deleting…" } else { act };
        let waits = self.deleting || self.worktree == Worktree::Reading;
        let deletes = cx.listener(|this, _, _, cx| this.go(cx));
        dialog("delete-chat", title)
            .width(Width::Small)
            .question()
            .busy(self.deleting)
            .on_close(|_, cx| Self::close(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(lines.into_iter().map(|text| line(text.into())))
                    .children(self.error.clone().map(line)),
            )
            .child(
                dialog_actions(cx)
                    .mt(px(22.))
                    .child(
                        Button::new("delete-cancel", "Cancel")
                            .track_focus(&self.cancel)
                            .disabled(self.deleting)
                            .on_click(|_, _, cx| Self::close(cx)),
                    )
                    .child(
                        Button::new("delete-confirm", act)
                            .kind(Kind::Danger)
                            .disabled(waits)
                            .on_click(move |event, window, cx| deletes(event, window, cx)),
                    ),
            )
    }
}
