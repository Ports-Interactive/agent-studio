//! How full a chat's context is and how an account's limits stand, each in a name, a share and a color,
//! as the message box, its menu of accounts and any other small place shows them.
use super::{
    limits::{Shows, Slot, reset_label, reset_time, soon, visible_limits},
    meter,
    pace::{self, Standing, State},
    readings,
    shown::Limit,
    state,
};
use crate::{
    kit::{self, Tone, tokens},
    model::{ChatSettings, HasModel, Message, Provider, Reading, accounts::UsageKey},
};
use gpui_kit::{App, SharedString};

/// A share of something that runs out.
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    /// Which limit it is of, none for the context.
    pub slot: Option<Slot>,
    pub name: SharedString,
    /// In percent, none while that is not known yet.
    pub used: Option<f64>,
    /// Where even use would be by now.
    pub even: Option<f64>,
    pub tone: Tone,
    /// All of it in words.
    pub says: SharedString,
    /// When there is more again, while nothing is left.
    pub back: Option<SharedString>,
}

impl Share {
    /// Its share as it is written: `63%`.
    pub fn percent(&self) -> String {
        self.used
            .map_or("–".into(), |used| format!("{}%", used.round()))
    }

    pub fn is_full(&self) -> bool {
        self.used.is_some_and(|used| used >= 100.)
    }
}

fn tone(limit: &Limit) -> Tone {
    let used = limit.used().unwrap_or(0.);
    match limit.pace.state {
        _ if used >= 100. => Tone::Bad,
        State::Unknown => kit::tone(used, limit.pace.recommended()),
        _ => tone_of(limit.pace.tone()),
    }
}

fn tone_of(tone: pace::Tone) -> Tone {
    match tone {
        pace::Tone::Good => Tone::Good,
        pace::Tone::Steady => Tone::Even,
        pace::Tone::Watch => Tone::Warn,
        pace::Tone::Danger => Tone::Bad,
        pace::Tone::Muted => Tone::Plain,
    }
}

/// The limits of the account `settings` go with, as far as its reading reports them. Fable's own week
/// shows for its models alone, or with `fable` for every one of Claude's.
pub fn limits_of(settings: &ChatSettings, fable: bool, cx: &mut App) -> Vec<Share> {
    let now = state::now(cx);
    let provider = settings.provider;
    let stands = match &settings.connection_id {
        Some(connection) => readings::reading(provider, connection, cx),
        None => {
            let accounts = cx.model().accounts.read(cx);
            let held = accounts.usage(&UsageKey::of(settings));
            let ready = accounts.can_ask(provider, None, cx);
            readings::Stands {
                reading: super::pool::Reading {
                    snapshot: held.value,
                    loading: held.loading,
                    failed: held.error.is_some(),
                    ..Default::default()
                },
                ready,
                awaiting: false,
            }
        }
    };
    let reading = stands.reading;
    if reading.snapshot.is_none() && !stands.ready && !stands.awaiting {
        return Vec::new();
    }
    let shows = Shows {
        provider,
        model: match fable && provider == Provider::Claude {
            true => "fable",
            false => &settings.model,
        },
        checking: reading.loading && !reading.failed,
        expected: reading.expected.as_deref(),
    };
    let standing = Standing {
        failed: reading.failed,
        renewing: !reading.failed,
    };
    let snapshot = reading.snapshot.as_ref();
    let windows = visible_limits(snapshot, shows).into_iter();
    let share = |window| {
        let limit = Limit::new(window, snapshot, now, standing);
        let used = limit.used();
        let name = SharedString::from(limit.slot.label());
        let share = used.map_or("–".into(), |used| format!("{}%", used.round()));
        let resets = reset_label(&limit.window.resets_at, now);
        let resets = match resets.strip_prefix('R') {
            Some(rest) => format!("r{rest}"),
            None => resets,
        };
        let last = if limit.old { ", last reported" } else { "" };
        let full = used.is_some_and(|used| used >= 100.);
        let back = reset_time(&limit.window.resets_at).filter(|at| full && *at > now);
        Share {
            slot: Some(limit.slot),
            says: format!("{name} {share}, {resets}{last}").into(),
            back: back.map(|at| soon(at, now).replace(", ", " ").into()),
            even: limit.pace.recommended(),
            tone: tone(&limit),
            name,
            used,
        }
    };
    windows.map(share).collect()
}

/// How much of its context the chat `chat` uses, once one of its replies told.
pub fn context_of(chat: &SharedString, settings: &ChatSettings, cx: &mut App) -> Option<Share> {
    let model = cx.model().clone();
    let models = model.accounts.update(cx, |accounts, cx| {
        accounts.models(settings.provider, settings.connection_id.as_ref(), cx)
    });
    let listed = models.iter().find(|listed| listed.id == settings.model);
    let snapshot = model.accounts.read(cx).usage(&UsageKey::of(settings)).value;
    let window = meter::Window {
        read: snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.context.as_ref()),
        listed: listed.and_then(|listed| Some(listed.context_window? as f64)),
        listed_by: listed.and_then(|listed| listed.context_source.as_deref()),
    };
    let workspace = model.workspace.read(cx);
    let held = workspace.held(chat);
    let tail: Vec<Message>;
    let messages = match &held {
        Some(held) if held.read(cx).reading == Reading::Whole => &held.read(cx).messages[..],
        _ => {
            // What the lists hold of it stands for a chat that is being read.
            let row = workspace.row(chat);
            tail = row.map_or(Vec::new(), |row| row.tail().cloned().collect());
            &tail
        }
    };
    let context = meter::meter(messages, settings, window);
    let room = meter::room(messages, settings, &context);
    let (used, whole) = (context.tokens?, context.capacity?);
    let tone = match tone_of(room.tone()) {
        warns @ (Tone::Warn | Tone::Bad) => warns,
        _ => Tone::Plain,
    };
    Some(Share {
        slot: None,
        name: "Context".into(),
        used: context.percent(),
        even: None,
        tone,
        says: format!("Context {} of {}", tokens(used), tokens(whole)).into(),
        back: None,
    })
}
