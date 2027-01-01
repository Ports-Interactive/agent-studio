//! How full a chat's context is and how an account's limits stand, each in a name, a share and a color,
//! as the message box, its menu of accounts and any other small place shows them.
use super::{
    limits::{Slot, reset_time},
    meter, readings,
    shown::{Limit, of_chat},
    stand::{Stand, filled, percent},
    state,
};
use crate::{
    kit::{El, Tone, el, tokens},
    model::{ChatSettings, HasModel, Message, Reading, accounts::UsageKey},
};
use gpui_kit::{App, SharedString};

/// How a limit of an account stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub slot: Slot,
    pub name: SharedString,
    /// Its name, where the place it stands in is called otherwise.
    pub own_name: Option<SharedString>,
    pub stand: Stand,
    /// All of it in words.
    pub says: SharedString,
    /// When there is more again, while nothing is left.
    pub back: Option<SharedString>,
}

/// How full a chat's context is, of which nothing is expected.
#[derive(Clone, Debug, PartialEq)]
pub struct Filled {
    /// In percent.
    used: Option<f64>,
    tone: Tone,
    /// All of it in words.
    pub says: SharedString,
}

impl Filled {
    pub fn new(used: Option<f64>, tone: Tone, says: impl Into<SharedString>) -> Self {
        let says = says.into();
        Self { used, tone, says }
    }

    /// In one line, as a limit beside it stands.
    pub fn line(&self) -> El {
        let bar = filled(self.used.unwrap_or(0.), self.tone);
        line("Context".into(), self.tone, bar, percent(self.used))
    }
}

/// A name, a bar and a share in one line.
fn line(name: SharedString, tone: Tone, bar: El, share: String) -> El {
    el("span")
        .attr("data-tone", tone.word())
        .child(el("small").child(name))
        .child(bar)
        .child(el("b").child(share))
}

impl Share {
    /// Of a made-up account: `used` of the limit `slot`, of which so much is expected by now.
    pub fn sample(slot: Slot, used: f64, expected: f64) -> Self {
        Self {
            slot,
            name: slot.label().into(),
            own_name: None,
            stand: Stand::sample(used, expected),
            says: SharedString::default(),
            back: None,
        }
    }

    /// In one line: its name, its bar, its share and how far off that is.
    pub fn line(&self) -> El {
        let (name, stand) = (self.name.clone(), &self.stand);
        let line = line(name, stand.tone(), stand.bar(), stand.percent());
        line.class("paced").children(stand.words())
    }
}

/// The limits of the account `settings` go with, as far as its reading reports them. Fable's own week
/// shows for its models alone, or with `fable` for every one of Claude's.
pub fn limits_of(settings: &ChatSettings, fable: bool, cx: &mut App) -> Vec<Share> {
    let now = state::now(cx);
    let stands = readings::of(settings, cx);
    if stands.reading.snapshot.is_none() && !stands.ready && !stands.awaiting {
        return Vec::new();
    }
    let share = |limit: Limit| {
        let name = limit.name();
        let back = reset_time(&limit.window.resets_at);
        let back = back.filter(|at| limit.is_full() && *at > now);
        Share {
            slot: limit.slot,
            says: format!("{name}: {}", limit.says(now)).into(),
            back: back.and(limit.resets(now)).map(Into::into),
            stand: limit.stand(),
            own_name: limit.own_name(),
            name,
        }
    };
    let limits = of_chat(settings, &stands, fable, now).into_iter();
    limits.map(share).collect()
}

/// The limit that would stop a chat of `settings` first.
pub fn tightest(settings: &ChatSettings, cx: &mut App) -> Option<Share> {
    let known = limits_of(settings, false, cx).into_iter();
    let known = known.filter_map(|own| Some((own.stand.used?, own)));
    let first = known.max_by(|one, other| one.0.total_cmp(&other.0));
    first.map(|(_, own)| own)
}

/// How much of its context the chat `chat` uses, once one of its replies told.
pub fn context_of(chat: &SharedString, settings: &ChatSettings, cx: &mut App) -> Option<Filled> {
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
    let tone = match room.tone().shown() {
        warns @ (Tone::Warn | Tone::Bad) => warns,
        _ => Tone::Plain,
    };
    let says = format!("Context {} of {}", tokens(used), tokens(whole));
    Some(Filled::new(context.percent(), tone, says))
}
