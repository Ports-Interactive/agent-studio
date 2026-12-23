//! How full a chat's context is (`contextFor` in src/lib/usage.ts, `contextPace` in
//! src/lib/pace.ts, `chatCache` in src/lib/idle-compact.ts): what its latest reply measured against
//! the window its agent compacts in, how fast that grows, and how long the provider keeps the
//! chat's prompt cache. A draft is never counted: only what a provider measured is.
use super::{claude_costs::SYNTHETIC, pace::Tone};
use crate::{
    format::{self, Look, Millis},
    model::{Chat, ChatSettings, Message, Provider, Status, accounts::UsageContext},
};
use agent_studio_core::{background_work::OwnTurns, sends::idle};
use gpui_kit::SharedString;
use serde_json::json;

/// What a chat's context measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meter {
    /// The tokens its latest request carried, as its provider counted them.
    pub tokens: Option<f64>,
    /// The model that answered it.
    pub model: SharedString,
    /// Why there are none.
    pub missing: &'static str,
    /// The window they count against, and where it was read.
    pub capacity: Option<f64>,
    pub source: SharedString,
    /// Where the CLI compacts the conversation by itself, when it said so for this reading.
    pub compacts_at: Option<f64>,
    /// A reply runs, which may read it again.
    pub updating: bool,
}

impl Meter {
    /// How much of the window is used, in percent.
    pub fn percent(&self) -> Option<f64> {
        let capacity = self.capacity.filter(|capacity| *capacity > 0.)?;
        Some(self.tokens? / capacity * 100.)
    }
}

/// Whether a message was sent with the settings the next one goes with, as far as they decide what
/// a request carries.
fn alike(one: Option<&ChatSettings>, other: &ChatSettings) -> bool {
    one.is_some_and(|one| {
        one.provider == other.provider
            && one.model == other.model
            && one.reasoning == other.reasoning
            && one.instructions == other.instructions
    })
}

fn has_compacted(message: &Message) -> bool {
    message.compactions.iter().any(|c| c.status == "complete")
}

/// What is known of the model the next message goes to: the window its account's reading names, and
/// the one its catalog does.
#[derive(Clone, Copy, Debug, Default)]
pub struct Window<'a> {
    pub read: Option<&'a UsageContext>,
    pub listed: Option<f64>,
    pub listed_by: Option<&'a str>,
}

/// What the context of `messages` measured, for a next message that goes with `settings`.
pub fn meter(messages: &[Message], settings: &ChatSettings, window: Window) -> Meter {
    let replies = || messages.iter().rev().filter(|message| message.is_reply());
    // A pending reply keeps the last reading until it supplies a new one, or until a compaction
    // completes in it. A later finished reply with missing usage must not silently revive an older
    // reading.
    let measured = |message: &Message| {
        let usage = message.usage.as_ref();
        usage.is_some_and(|usage| usage.context_input.is_some())
    };
    let latest = replies().find(|message| {
        message.status != Status::Running || measured(message) || has_compacted(message)
    });
    let compatible = alike(
        latest.and_then(|latest| latest.settings.as_deref()),
        settings,
    );
    let usage = latest.and_then(|latest| latest.usage.as_ref());
    // A completed compaction leaves no reading until a later one: the next request's, or in a
    // /compact reply the CLI's count of what the compacted context holds.
    let revision = usage.and_then(|usage| usage.revision).unwrap_or(0);
    let compacted = latest.is_some_and(|latest| {
        latest.compactions.iter().any(|compaction| {
            compaction.status == "complete" && compaction.usage_revision.unwrap_or(0) >= revision
        })
    });
    // A reply saved before 2026-09-30 whose last message was Claude Code's own, such as its line
    // about a usage limit, reported that message's zero request as its context.
    let own_words = usage.is_some_and(|usage| usage.model.as_deref() == Some(SYNTHETIC));
    let usage = usage.filter(|_| compatible);
    let read = usage.filter(|_| !compacted && !own_words);
    let read = read.filter(|usage| usage.context_input.is_some());
    // Claude Code counts the context against a window of its own and compacts short of its end.
    let compact_window = read.and_then(|usage| usage.compact_window);
    let own_window = compact_window.or(read.and_then(|usage| usage.context_window));
    // A CLI asked before any request reports its model's window, which the session's first
    // requests lower: the chat's own last reading tells the next request's better.
    let previous = replies().find_map(|message| {
        let usage = message.usage.as_ref()?;
        let counted = usage.context_input.is_some() || usage.input.is_some();
        let known = counted && message.prompt_tokens_estimate.is_some();
        (known && alike(message.settings.as_deref(), settings)).then_some(usage)
    });
    let last_window = usage
        .and_then(|usage| usage.compact_window)
        .or(previous.and_then(|usage| usage.compact_window));
    let earlier_window = previous.and_then(|usage| usage.context_window);
    let next = last_window
        .or(window.read.map(|read| read.tokens))
        .or(window.listed)
        .or(earlier_window);
    let last_response = "Last provider response";
    let source: SharedString = if own_window.is_some_and(|window| window != 0.) {
        match compact_window {
            Some(_) => "Compaction window reported with this response".into(),
            None => "Window reported with this response".into(),
        }
    } else if last_window.is_some() {
        last_response.into()
    } else if let Some(read) = window.read {
        read.source.clone()
    } else if let Some(source) = window.listed_by {
        source.to_owned().into()
    } else if earlier_window.is_some() {
        last_response.into()
    } else {
        "Capacity not reported".into()
    };
    Meter {
        tokens: read.and_then(|usage| usage.context_input),
        model: match read {
            Some(usage) => usage.model.clone().unwrap_or(settings.model.clone()),
            None => SharedString::default(),
        },
        missing: match (latest, compatible) {
            (None, _) => "Send a message to get the first provider reading.",
            (_, false) => "Send a message with these settings to measure its context.",
            _ => "This reply did not include a request-level context reading.",
        },
        capacity: own_window.or(next),
        source,
        compacts_at: compact_window.and(read.and_then(|usage| usage.compact_at)),
        updating: replies().any(Message::is_running),
    }
}

/// How much room a context has left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Room,
    Growing,
    Watch,
    Near,
    Full,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub fill: Fill,
    pub label: &'static str,
    pub advice: String,
    /// Tokens until the CLI compacts by itself, when it said where, else until the window ends.
    pub left: Option<f64>,
    /// Similar exchanges until the CLI compacts, when it said where, else until 80% of the window.
    pub exchanges: Option<u64>,
}

impl Room {
    pub fn tone(&self) -> Tone {
        match self.fill {
            Fill::Full | Fill::Near => Tone::Danger,
            Fill::Watch | Fill::Growing => Tone::Watch,
            Fill::Room => Tone::Good,
            Fill::Unknown => Tone::Muted,
        }
    }

    /// Whether how fast it fills is worth saying: soon enough to matter.
    pub fn soon(&self) -> Option<u64> {
        self.exchanges.filter(|count| (1..=20).contains(count))
    }

    /// Whether the panel says more of it than how much is left.
    pub fn is_guided(&self) -> bool {
        self.tone().warns() || self.soon().is_some()
    }
}

/// How many measured replies in a row tell how fast a context grows.
const SAMPLES: usize = 6;

/// The measured counts of the latest replies, the newest first: they stop at a gap, another model,
/// window or settings, a compaction and a decrease, which each start a new trend.
fn growth(messages: &[Message], settings: &ChatSettings, capacity: f64) -> Vec<f64> {
    let mut counts: Vec<f64> = Vec::new();
    let mut model = None;
    for message in messages.iter().rev().filter(|message| message.is_reply()) {
        if counts.len() == SAMPLES || message.compact || has_compacted(message) {
            break;
        }
        let usage = message.usage.as_ref();
        let count = usage.and_then(|usage| usage.context_input);
        if counts.is_empty() && message.is_running() && count.is_none() {
            continue;
        }
        let count = count.filter(|count| count.is_finite() && *count >= 0.);
        let (Some(count), Some(usage)) = (count, usage) else {
            break;
        };
        let window = usage.compact_window.or(usage.context_window);
        let fits = window.is_none_or(|window| window == capacity);
        if !fits || !alike(message.settings.as_deref(), settings) {
            break;
        }
        if let Some(last) = counts.last()
            && (usage.model != model || count > *last)
        {
            break;
        }
        model = usage.model.clone();
        counts.push(count);
    }
    counts
}

/// How much room is left in the context `meter` measured (`contextPace`).
pub fn room(messages: &[Message], settings: &ChatSettings, meter: &Meter) -> Room {
    let known = meter.capacity.filter(|capacity| *capacity > 0.);
    let (Some(tokens), Some(capacity)) = (meter.tokens, known) else {
        return Room {
            fill: Fill::Unknown,
            label: "Status unavailable",
            advice: "Measured context and a known window are needed to assess room.".into(),
            left: None,
            exchanges: None,
        };
    };
    let counts = growth(messages, settings, capacity);
    let steps = counts.len().saturating_sub(1);
    let grows = (steps >= 2).then(|| (counts[0] - counts[steps]) / steps as f64);
    // The room ends where the CLI compacts by itself, when it said where.
    let end = meter.compacts_at.unwrap_or(capacity);
    let mark = meter.compacts_at.unwrap_or(capacity * 0.8);
    let exchanges = grows
        .filter(|grows| *grows > 0.)
        .map(|grows| ((mark - tokens) / grows).ceil().max(0.) as u64);
    let used = tokens / end * 100.;
    let fill = match () {
        () if used >= 100. => Fill::Full,
        () if used >= 90. => Fill::Near,
        () if used >= 80. => Fill::Watch,
        () if exchanges.is_some_and(|count| count <= 3) => Fill::Growing,
        () => Fill::Room,
    };
    // Past that point the CLI compacts before its next request, rather than running out of room.
    let compacts = meter.compacts_at.is_some();
    let agent = if settings.provider == Provider::Codex {
        "Codex"
    } else {
        "Claude"
    };
    let advice = match (fill, compacts) {
        (Fill::Full, true) => format!("{agent} compacts this chat at its next request."),
        (Fill::Full, false) => "Start a new chat with a summary before continuing.".into(),
        (Fill::Room | Fill::Unknown, _) => "There is room to continue this chat.".into(),
        (_, true) => format!("{agent} compacts this chat soon."),
        (Fill::Near, false) => "Start a new chat soon; carry over a short summary.".into(),
        _ => "Summarize and start a new chat soon.".into(),
    };
    Room {
        fill,
        label: match fill {
            Fill::Growing => "Growing quickly",
            Fill::Watch => "Watch context",
            Fill::Near => "Nearly full",
            Fill::Full if compacts => "Compacts next",
            Fill::Full => "At capacity",
            _ => "Room available",
        },
        advice,
        left: Some((end - tokens).max(0.)),
        exchanges,
    }
}

/// The prompt cache of a chat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cache {
    /// How long it lasts from the latest request, in seconds.
    pub ttl: u64,
    /// When it lapses unless another request reads it first.
    pub expires: Millis,
}

impl Cache {
    /// How long it is kept, in words.
    pub fn kept(&self) -> String {
        match self.ttl {
            3600.. => "Kept an hour from the latest request".into(),
            ttl => {
                let minutes = super::words::round(ttl as f64 / 60.);
                format!("Kept {minutes} minutes from the latest request")
            }
        }
    }

    /// When it lapses, or that it did (`cacheLabel`).
    pub fn label(&self, now: Millis) -> String {
        match self.expires <= now {
            true => "Prompt cache expired".into(),
            false => format!(
                "Prompt cache until {}",
                format::time(self.expires, Look::Time)
            ),
        }
    }
}

/// The prompt cache of a Claude chat as its last reply left it, or as the turns its CLI began by
/// itself since then did (`chatCache`). A compaction replaced whatever was cached before it.
pub fn cache(chat: &Chat, own: Option<&OwnTurns>) -> Option<Cache> {
    if chat.settings.provider != Provider::Claude {
        return None;
    }
    let reply = chat.latest_reply()?;
    let cached = reply.usage.as_ref().and_then(|usage| usage.cache.as_ref());
    let left = cached
        .filter(|cache| cache.ttl > 0)
        .and_then(|cache| Some((format::parse(&cache.at)?, cache.ttl)))
        .filter(|_| !reply.compact && !own.is_some_and(|own| own.compacted));
    let requested = own.and_then(|own| format::parse(own.requested.as_deref()?));
    let ttl = own
        .and_then(|own| own.ttl)
        .filter(|ttl| *ttl > 0)
        .or(left.map(|(_, ttl)| ttl));
    // Only a request after the reply's: its computer forgets those turns as a reply begins.
    let since = left
        .map(|(at, _)| at)
        .or_else(|| format::parse(&reply.created_at));
    let (at, ttl) = match (requested, ttl) {
        (Some(at), Some(ttl)) if since.is_some_and(|since| at > since) => (at, ttl),
        _ => left?,
    };
    Some(Cache {
        ttl,
        expires: at + ttl as Millis * 1000,
    })
}

/// When this computer compacts the chat should nothing else happen first, by the rules of the core
/// that does (`idleCompactPlan`), from `tokens` of context on.
pub fn idle_plan(chat: &Chat, tokens: u64, own: Option<&OwnTurns>) -> Option<idle::Plan> {
    let last = chat.messages.last()?;
    let usage = last.usage.as_ref();
    let cache = usage.and_then(|usage| usage.cache.as_ref());
    let said = json!({
        "role": last.role, "status": last.status, "compact": last.compact,
        "createdAt": last.created_at, "settings": last.settings,
        "usage": {
            "contextInput": usage.and_then(|usage| usage.context_input),
            "cache": cache,
        },
    });
    let settings = serde_json::to_value(&chat.settings).ok()?;
    let chat = idle::Chat {
        archived: chat.archived,
        rewound: chat.rewind.is_some(),
        settings: &settings,
        last: &said,
    };
    idle::plan(&chat, tokens as f64, own)
}
