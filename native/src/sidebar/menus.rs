//! What a row of the sidebar can do beside opening (`ConversationContextMenu.svelte`): its menu, which
//! opens at the pointer, or under the row from the keyboard.
use super::{actions, deletion, list::List};
use crate::{
    history,
    model::HasModel,
    ui::{self, Item, Menu},
    worktrees,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Pixels, Point, SharedString, Window,
};

/// Which row a menu is of.
#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    Chat(SharedString),
    /// A chat under the row of the one it was started for.
    Started(SharedString),
    Draft(SharedString),
}

/// A menu that is open.
pub struct RowMenu {
    of: Of,
    menu: Entity<Menu>,
}

/// Whether the chat has a finished reply, up to which a fork copies it.
fn forks(id: &str, cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    let Some(row) = workspace.row(id) else {
        return false;
    };
    match row.running() {
        None => row.latest_reply().is_some(),
        Some(running) => {
            let tail: Vec<_> = row.tail().collect();
            let at = tail.iter().position(|message| message.id == running.id);
            let before = row.messages - tail.len();
            // A message and its reply came before it, at least.
            before + at.unwrap_or(0) > 1
        }
    }
}

impl RowMenu {
    pub fn open(of: Of, at: Point<Pixels>, window: &mut Window, cx: &mut Context<List>) -> Self {
        let menu = Menu::open(at, window, cx);
        Self {
            of,
            menu: cx.new(|_| menu),
        }
    }

    fn items(&self, list: &Entity<List>, cx: &mut App) -> (String, Vec<Item>) {
        let id = match &self.of {
            Of::Draft(id) => return self.of_draft(id, cx),
            Of::Chat(id) | Of::Started(id) => id.clone(),
        };
        let workspace = cx.model().workspace.read(cx);
        let title = workspace
            .row(&id)
            .map(|row| row.title.clone())
            .unwrap_or_default();
        let (forks, running) = (forks(&id, cx), actions::is_running(&id, cx));
        let (snoozed, pinned) = (
            actions::snoozed(&id, cx).is_some(),
            actions::pinned(&id, cx),
        );
        let act = |act: fn(&SharedString, &mut App)| {
            let id = id.clone();
            move |_: &mut Window, cx: &mut App| act(&id, cx)
        };
        // A dialog opens once the menu gave the keyboard back, which the dialog then does in turn.
        let asks = |ask: fn(&SharedString, &mut App)| {
            let id = id.clone();
            move |window: &mut Window, _: &mut App| {
                let id = id.clone();
                window.on_next_frame(move |_, cx| ask(&id, cx));
            }
        };
        // One that leaves its place gives the keyboard to what is there then.
        let leaves = |act: fn(&SharedString, &mut App)| {
            let (id, list) = (id.clone(), list.clone());
            move |_: &mut Window, cx: &mut App| {
                list.update(cx, |list, cx| list.leave(&id, cx, act));
            }
        };
        let mut items = vec![
            Item::new(
                "fork",
                "Fork conversation",
                "git-fork",
                act(|id, cx| history::fork(id, None, cx)),
            )
            .disabled(!forks)
            .hint(if forks {
                "Start a separate chat from the finished replies"
            } else {
                "A finished reply is needed to fork this conversation"
            }),
        ];
        items.push(if snoozed {
            let end = act(actions::end_snooze);
            Item::new("snooze", "Cancel snooze", "alarm-clock-off", end)
        } else {
            let snooze = leaves(|id, cx| _ = actions::snooze(id, cx));
            Item::new("snooze", "Snooze", "alarm-clock", snooze)
                .disabled(running)
                .hint("Until the app restarts")
        });
        let follows = {
            let (id, list) = (id.clone(), list.clone());
            move |window: &mut Window, cx: &mut App| {
                actions::pin(&id, cx);
                list.update(cx, |list, cx| list.follow(&id, window, cx));
            }
        };
        items.push(if pinned {
            Item::new("pin", "Unpin", "pin-off", follows)
        } else {
            Item::new("pin", "Pin", "pin", follows)
        });
        if let Some(removable) = worktrees::removable(&id, cx) {
            let remove = asks(worktrees::ask_to_remove);
            let item = Item::new("worktree", "Remove worktree", "folder-minus", remove);
            items.push(if removable {
                item
            } else {
                item.disabled(true).hint("A reply is running in it")
            });
        }
        let delete = asks(deletion::ask_to_delete);
        items.push(Item::new("delete", "Delete conversation", "trash", delete).danger());
        (format!("Actions for {title}"), items)
    }

    fn of_draft(&self, id: &SharedString, cx: &App) -> (String, Vec<Item>) {
        let mut drafts = cx.model().next.read(cx).scratches().iter();
        let draft = drafts.find(|draft| draft.id == *id);
        let title = draft.map(|draft| draft.title.clone()).unwrap_or_default();
        let id = id.clone();
        let discard = move |window: &mut Window, _: &mut App| {
            let id = id.clone();
            window.on_next_frame(move |_, cx| deletion::ask_to_discard(&id, cx));
        };
        let item = Item::new("discard", "Discard draft", "trash", discard).danger();
        (format!("Actions for Unsent draft: {title}"), vec![item])
    }

    pub fn draw(&self, list: &Entity<List>, cx: &mut App) -> impl IntoElement + use<> {
        let (label, items) = self.items(list, cx);
        let closes = list.clone();
        ui::menu("chat-menu", label, &self.menu, items, move |_, cx| {
            closes.update(cx, |list, cx| list.close_menu(cx));
        })
    }
}
