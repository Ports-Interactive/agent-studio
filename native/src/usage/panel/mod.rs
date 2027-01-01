//! UsagePanel.svelte: how full the chat's context is and how much of each limit its account used: in the
//! line under the composer, in the small instruments of the side panel (tiles.rs), and there,
//! once one of these is pressed, all that is known of the context with its compaction (context.rs) and of
//! the limits with the account's credits and the other accounts (limits.rs).
mod context;
mod limits;
#[cfg(test)]
mod tests;
mod tiles;

pub use context::{Fill, Line, Typed, compact_at};
pub use limits::limits;
pub use tiles::{context as context_tile, limits as limits_tile, limits_told};

use super::{
    estimate::{AccountKeys, window_share},
    meter::{self, Meter, Room},
    readings,
    shown::{Limit, of_chat},
    state,
};
use crate::{
    format::Millis,
    look::{HasLook, arranged::Fable},
    model::{
        Chat, ChatSettings, HasModel, Message, Reading,
        accounts::{UsageKey, UsageSnapshot},
    },
};
use gpui_kit::{App, Entity, SharedString};

/// What the panel shows of the chat the window shows, or of a new one.
pub struct Shown {
    settings: ChatSettings,
    chat: Option<Entity<Chat>>,
    snapshot: Option<UsageSnapshot>,
    /// Why the account's last reading failed.
    error: Option<SharedString>,
    /// Its first reading is under way or due.
    checking: bool,
    now: Millis,
    context: Meter,
    room: Room,
    /// All the model of the next message can hold.
    window: Option<f64>,
    /// The limits its account reports, which wait as Checking… while a first reading is under way.
    limits: Vec<Limit>,
    /// The account can be asked now.
    ready: bool,
    /// It could not be read, so its last reading is only what it was.
    failed: bool,
}

impl Shown {
    pub fn now(cx: &mut App) -> Option<Self> {
        let model = cx.model().clone();
        if !model.workspace.read(cx).is_ready() {
            return None;
        }
        let now = state::now(cx);
        let usage = state::state(cx);
        let settings = model.next.read(cx).settings(cx);
        let id = model.nav.read(cx).of_chat().cloned();
        let chat = id.as_ref().and_then(|id| model.workspace.read(cx).held(id));
        let models = model.accounts.update(cx, |accounts, cx| {
            accounts.models(settings.provider, settings.connection_id.as_ref(), cx)
        });
        let listed = models.iter().find(|listed| listed.id == settings.model);

        // Its limits are the account's, however they were read, and what fits into its model is that one's.
        let stands = readings::of(&settings, cx);
        let held = model.accounts.read(cx).usage(&UsageKey::of(&settings));
        let of_model = held.value.as_ref();
        let window = meter::Window {
            read: of_model.and_then(|snapshot| snapshot.context.as_ref()),
            listed: listed.and_then(|listed| Some(listed.context_window? as f64)),
            listed_by: listed.and_then(|listed| listed.context_source.as_deref()),
        };
        // What the lists hold of it stands for a chat that is being read.
        let row = model.workspace.read(cx);
        let row = id.as_ref().and_then(|id| row.row(id));
        let tail: Vec<Message>;
        let messages = match &chat {
            Some(chat) if chat.read(cx).reading == Reading::Whole => &chat.read(cx).messages[..],
            _ => {
                tail = row.map_or(Vec::new(), |row| row.tail().cloned().collect());
                &tail
            }
        };
        let context = meter::meter(messages, &settings, window);
        let room = meter::room(messages, &settings, &context);
        // As its last reply had it, whose agent may count against less.
        let replies = messages.iter().rev().filter(|own| own.is_reply());
        let mut replies = replies.filter(|own| {
            let with = own.settings.as_ref();
            with.is_some_and(|with| with.model == settings.model)
        });
        let said = replies.find_map(|own| own.usage.as_ref()?.context_window);
        let window = said.or(window.listed).or(context.capacity);

        let usage = usage.read(cx);
        let uses = id.as_ref().and_then(|id| usage.estimate().by_chat.get(id));
        let keys = AccountKeys::new(&model.workspace.read(cx).settings().fleet);
        let account = keys
            .of(settings.connection_id.as_ref(), settings.provider, None)
            .key;
        // As the line under the message box has them.
        let fable = cx.own().fable == Fable::Always;
        let limits = of_chat(&settings, &stands, fable, now).into_iter();
        let limits = limits.map(|mut limit| {
            let share = window_share(uses, &account, &limit.window);
            // Within what its bar shows used.
            limit.share = limit.used().map_or(0., |used| used.min(share));
            limit
        });
        Some(Self {
            limits: limits.collect(),
            error: held.error,
            settings,
            chat,
            checking: stands.is_checking(),
            failed: stands.reading.failed,
            ready: stands.ready,
            snapshot: stands.reading.snapshot,
            now,
            context,
            room,
            window,
        })
    }

    /// What it shows is only what the account last reported.
    fn is_stale(&self) -> bool {
        let old = |limit: &Limit| limit.old;
        self.snapshot.is_some() && (self.failed || self.limits.iter().any(old))
    }
}
