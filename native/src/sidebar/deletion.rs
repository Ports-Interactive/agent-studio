//! Deleting a chat (the page's `remove` and its dialog): it goes with the chats its agent started, the
//! runs of its comparison and its worktree, once their replies stopped and their agents' processes
//! closed. What a worktree holds that nothing else does is read and told first.
use super::{
    actions::{give_way, is_running, next_after, with_theirs},
    order::{self, Space},
    state::acts_on,
};
use crate::{
    comparisons, composer,
    kit::{self, cancel, dialog, el, go, many},
    look,
    model::{HasModel, Model, Place},
    worktrees::{self, Held},
};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, FocusHandle, IntoElement, Render, SharedString, Task,
    WeakEntity, Window,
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
#[derive(Clone, Debug, PartialEq)]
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
    /// It asked again, which it does once: something may go on writing there.
    has_asked: bool,
    error: Option<SharedString>,
    cancel: FocusHandle,
}

/// What the dialog lies over the window as.
const NAME: &str = "delete-chat";

/// Why it asks again.
const MORE: &str = "Its worktree holds more than when you were asked.";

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
        if held.as_ref().is_some_and(|held| held.lost().is_some()) {
            return cx.update(|cx| ask(&id, Some(Task::ready(held)), cx));
        }
        match cx.update(|cx| delete(&id, held, false, cx)).await {
            Ok(None) => {}
            Ok(more) => cx.update(|cx| ask(&id, Some(Task::ready(more)), cx)),
            Err(error) => {
                let error = format!("Could not delete this conversation: {error}");
                cx.update(|cx| kit::tell(error, cx));
            }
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
            has_asked: false,
            error: None,
            cancel: cx.focus_handle().tab_stop(true),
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
            1 => said.push("1 chat it started goes with it.".to_owned()),
            several => said.push(format!(
                "{} it started go with it.",
                many(several, "chat", "chats")
            )),
        }
        if is_running(&id, cx) || compared.iter().any(|run| is_running(run, cx)) {
            said.push("Its reply is stopped first.".to_owned());
        } else if started.iter().any(|chat| is_running(chat, cx)) {
            said.push("Their replies are stopped first.".to_owned());
        }
        said
    }

    fn worktree_said(&self) -> Option<String> {
        match &self.worktree {
            Worktree::None => None,
            Worktree::Reading => Some("Checking its worktree…".into()),
            Worktree::Holds(held) => {
                let lost = held.lost().map(|lost| format!(", with {lost}"));
                let kept = if held.kept { " The branch stays." } else { "" };
                let lost = lost.unwrap_or_default();
                Some(format!("Its worktree is removed{lost}.{kept}"))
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
                let seen = match &self.worktree {
                    Worktree::Holds(held) => Some(held.clone()),
                    _ => None,
                };
                let deleted = delete(&id, seen, self.has_asked, cx);
                cx.spawn(async move |this, cx| {
                    let deleted = deleted.await;
                    let _ = this.update(cx, |this, cx| {
                        this.deleting = false;
                        match deleted {
                            Ok(None) => {
                                Self::close(cx);
                                // The row it was asked from is gone.
                                composer::focus(cx);
                            }
                            Ok(Some(held)) => {
                                this.worktree = Worktree::Holds(held);
                                this.has_asked = true;
                                this.error = Some(MORE.into());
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

/// Deletes the chat `id` as the dialog has it, once nothing of it works in its worktree any more. `seen` is what its user
/// was told that this holds. Where that is something else by then, nothing is deleted, and this answers what, unless it
/// `has_asked` again before: what is written there since then keeps the worktree.
fn delete(
    id: &SharedString,
    seen: Option<Held>,
    has_asked: bool,
    cx: &mut App,
) -> Task<Result<Option<Held>, String>> {
    let all = with_theirs(id, cx);
    let (runs, started) = split(id, all.clone(), cx);
    let id = id.clone();
    cx.spawn(async move |cx| {
        for chat in &started {
            let _ = stop(chat, cx).await;
        }
        stop(&id, cx).await?;
        // The programs an agent left at work there end with its CLI.
        let has_one = cx.update(|cx| worktrees::has_one(&id, &all, cx));
        for chat in started.iter().chain([&id]).filter(|_| has_one) {
            let _ = release(chat, false, cx).await;
        }
        let now = match cx.update(|cx| worktrees::held_by(&id, &all, cx)) {
            Some(held) => held.await,
            None => None,
        };
        let is_more = now != seen && now.as_ref().is_some_and(|now| now.lost().is_some());
        if is_more && !has_asked {
            return Ok(now);
        }
        // The chats agents started for it go first, then the other runs of its comparison.
        remove_each(&started, &all, cx).await?;
        for run in runs.iter().filter(|run| **run != id) {
            stop(run, cx).await?;
            remove(run, None, &all, cx).await?;
        }
        // What nobody was told of keeps the worktree.
        let seen = if is_more { seen } else { now.or(seen) };
        remove(&id, seen, &all, cx).await?;
        // No agent's process of a run holds its worktree any more.
        cx.update(|cx| comparisons::deleted(&id, cx));
        Ok(None)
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
        if let Err(error) = remove_each(&all, &all, cx).await {
            let nav = cx.update(|cx| cx.model().nav.clone());
            let told = format!("Could not delete the conversations: {error}");
            nav.update(cx, |nav, cx| nav.tell(told, cx));
        }
    })
    .detach();
}

/// Removes chats that go along with something else, one after another: a reply that cannot be stopped,
/// as on a computer that is off, keeps none of them, and a worktree that holds work of its own stays,
/// as nobody was asked about it. `gone` go along with them.
async fn remove_each(
    chats: &[SharedString],
    gone: &[SharedString],
    cx: &mut AsyncApp,
) -> Result<(), String> {
    for chat in chats {
        let _ = stop(chat, cx).await;
        remove(chat, None, gone, cx).await?;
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

/// Ends the CLI kept for a chat, and with `closed` lets go of what its work held.
async fn release(id: &SharedString, closed: bool, cx: &mut AsyncApp) -> Result<Value, String> {
    let released = cx.update(|cx| {
        let Model {
            client, workspace, ..
        } = cx.model().clone();
        let workspace = workspace.read(cx);
        let row = workspace.row(id)?;
        let host = workspace.host_of(row.settings.connection_id.as_deref());
        let named = json!({ "conversationId": id, "closed": closed });
        Some(client.at::<Value>(&host, "release_conversation", named))
    });
    match released {
        Some(released) => released.await,
        None => Ok(Value::Null),
    }
}

/// Lets go of everything the chat held, and of the chat once that is saved. One whose deletion could
/// not be saved stays, with its worktree and what is kept of it. The window never goes on to one of
/// `gone`, which are deleted with it.
async fn remove(
    id: &SharedString,
    seen: Option<Held>,
    gone: &[SharedString],
    cx: &mut AsyncApp,
) -> Result<(), String> {
    // Neither keeps the chat: its process ends with the app at the latest.
    let _ = release(id, true, cx).await;
    let titled = cx.update(|cx| {
        let client = cx.model().client.clone();
        client.call::<Value>("cancel_title", json!({ "conversationId": id }))
    });
    let _ = titled.await;
    let (deleted, next) = cx.update(|cx| {
        worktrees::deleting(id, seen, cx);
        acts_on(std::slice::from_ref(id), cx);
        let next = next_after(id, gone, cx);
        let workspace = cx.model().workspace.read(cx);
        let gone = id.clone();
        let forgets = move |raw: &mut serde_json::Map<String, Value>| forget(raw, &gone);
        (
            workspace.delete_chats(std::slice::from_ref(id), forgets),
            next,
        )
    });
    let deleted = deleted.await;
    cx.update(|cx| {
        if deleted.is_err() {
            return worktrees::stays(id, cx);
        }
        give_way(&Place::Chat(id.clone()), next, cx);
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
        let close = |_: &mut Window, cx: &mut App| Self::close(cx);
        let (title, said, act) = match self.what {
            What::Draft(_) => {
                let said = format!("“{}” cannot be brought back.", self.name);
                ("Discard this draft?", said, "Discard")
            }
            What::Chat(_) => {
                let said = format!(
                    "“{}” goes from every device. This cannot be undone.",
                    self.name
                );
                ("Delete this chat?", said, "Delete")
            }
        };
        let mut along = self.along(cx);
        along.extend(self.worktree_said());
        let along = (!along.is_empty()).then(|| {
            let along = along.into_iter().map(|line| el("li").child(line));
            el("ul.d-list").children(along)
        });
        let error = self
            .error
            .clone()
            .map(|error| el("p.aside.is-bad").role("alert").child(error));
        let waits = self.deleting || self.worktree == Worktree::Reading;
        let own = cx.entity();
        let yes = go(if self.deleting { "Deleting…" } else { act })
            .class("danger")
            .key("delete-confirm")
            .disabled(waits)
            .press(move |_, _, cx| own.update(cx, |own, cx| own.go(cx)));
        // It has the keyboard, so that a key pressed by chance keeps the chat.
        let no = cancel("Cancel", close)
            .key("delete-cancel")
            .focused_by(&self.cancel)
            .disabled(self.deleting);
        dialog(NAME, title)
            .size("small")
            .busy(self.deleting)
            .first(&self.cancel)
            .on_close(close)
            .child(el("p").child(said))
            .children(along)
            .children(error)
            .foot(no)
            .foot(yes)
            .draw(window, cx)
    }
}
