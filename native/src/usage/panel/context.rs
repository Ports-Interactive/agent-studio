//! How full the chat's context is, where its agent compacts it by itself and what keeps its prompt cache
//! (CompactionControls.svelte, AutoCompactPicker.svelte), as the tab Context of the side panel shows them
//! (`panel/context`): there its reader drags the line it compacts at, or chooses a size here.
use super::Shown;
use crate::{
    composer,
    format::{self, Look},
    kit::{Choice, El, el, field, pick},
    model::{Chat, ChatSettings, HasModel, Message, Provider, settings::Settings, started},
    usage::{meter, pace::Tone as Pace},
};
use agent_studio_core::providers::codex_usage;
use gpui_kit::{App, AppContext as _, Entity, SharedString, base::input::InputState};

/// The sizes offered beside the one a chat has.
const SIZES: [u64; 4] = [100_000, 200_000, 500_000, 1_000_000];
/// How far short of the size it is given Claude Code compacts, until a reading says it.
const SHORT: f64 = 33_000.;
/// The least one can drag the line to, as a share of the window, and how near to where its agent compacts by
/// itself it is that again.
const LEAST: f64 = 0.05;
const NEAR: f64 = 0.008;

/// The field of a chat another size is typed in, while it is open.
pub type Typed = Option<Entity<InputState>>;

/// What is chosen of the size a chat is compacted at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Automatic,
    At(u64),
    Custom,
}

/// The choices of a size, `tokens` among them: one set some other way stays a choice.
fn sizes(tokens: Option<u64>) -> Vec<Choice<Size>> {
    let mut sizes: Vec<u64> = SIZES.into_iter().chain(tokens).collect();
    sizes.sort_unstable();
    sizes.dedup();
    let named = sizes
        .into_iter()
        .map(|size| Choice::new(Size::At(size), self::tokens(size)));
    let automatic = std::iter::once(Choice::new(Size::Automatic, "Automatic"));
    let custom = std::iter::once(Choice::new(Size::Custom, "Another size…"));
    automatic.chain(named).chain(custom).collect()
}

fn tokens(size: u64) -> String {
    match size % 1_000_000 {
        0 => format!("{}M", size / 1_000_000),
        _ => crate::kit::tokens(size as f64),
    }
}

/// A whole number of tokens as it was typed, `350K` too.
fn typed(text: &str) -> Option<u64> {
    let text = text.trim().to_lowercase().replace([',', ' '], "");
    let (text, by) = match text.strip_suffix('k') {
        Some(rest) => (rest.to_owned(), 1000),
        None => (text, 1),
    };
    text.parse::<u64>()
        .ok()
        .map(|size| size * by)
        .filter(|size| *size > 0)
}

/// From which context this computer compacts the chat while it is idle, when it runs the chat and
/// Settings turned that on (`compactsWhenIdle`).
fn idle_tokens(chat: &Chat, settings: &Settings, cx: &App) -> Option<u64> {
    let tokens = settings
        .preferences
        .idle_compact_tokens
        .filter(|tokens| *tokens > 0)?;
    let workspace = cx.model().workspace.read(cx);
    let mut runs = settings
        .comparisons
        .iter()
        .flat_map(|comparison| &comparison.runs);
    let compared = runs.any(|run| run.conversation_id == chat.id);
    let here = workspace.runs_here(chat.settings.connection_id.as_deref());
    // One that did its work for the chat that started it is seldom gone on with, and a workflow says itself when
    // one of its own does.
    let row = workspace.row(&chat.id);
    let for_starter = row.is_some_and(|row| started::works_for_starter(row, None));
    let driven = crate::workflows::owns(&chat.id, cx);
    (here && !compared && !for_starter && !driven).then_some(tokens)
}

/// Has the chat compact by itself at the size `tokens`, or where its agent does.
pub fn compact_at(tokens: Option<u64>, cx: &mut App) {
    let next = cx.model().next.clone();
    next.update(cx, |next, cx| {
        let settings = ChatSettings {
            auto_compact_tokens: tokens,
            ..next.settings(cx)
        };
        next.change(settings, None, cx);
    });
}

/// Where a chat is compacted by itself, in tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub at: f64,
    /// Where its agent does it, if nobody says otherwise.
    pub own: f64,
    /// All its model can hold.
    pub window: f64,
    /// How much larger than that the size is that is given for it, and the most of it that counts.
    gap: f64,
    most: f64,
}

impl Line {
    /// The one of a chat that goes on with `settings`, by what its replies measured.
    fn of(messages: &[Message], settings: &ChatSettings, window: Option<f64>) -> Option<Self> {
        let is_codex = settings.provider == Provider::Codex;
        if !is_codex && settings.provider != Provider::Claude {
            return None;
        }
        let window = window.filter(|window| *window > 0.)?;
        // Each with the size it went with, the newest first. Another model has its own.
        let replies = messages.iter().rev().filter(|own| own.is_reply());
        let read = replies.filter_map(|own| {
            let (with, usage) = (own.settings.as_ref()?, own.usage.as_ref()?);
            let same = with.provider == settings.provider && with.model == settings.model;
            let at = usage.compact_at.filter(|_| same)?;
            Some((with.auto_compact_tokens, usage.compact_window, at))
        });
        let read: Vec<(Option<u64>, Option<f64>, f64)> = read.collect();
        // How far short of the size it had it was told to compact.
        let short = |(_, whole, at): &(Option<u64>, Option<f64>, f64)| {
            let gap = (*whole)? - at;
            (gap >= 0. && gap < at / 2.).then_some(gap)
        };
        let gap = match is_codex {
            true => 0.,
            false => read.iter().find_map(short).unwrap_or(SHORT),
        };
        // What Codex says its window is, its requests may use of a larger one, by which it compacts.
        let most = match is_codex {
            true => codex_usage::compacts_at(window as u64, None) as f64,
            false => window,
        };
        let measured = |size: Option<u64>| {
            let own = read.iter().find(|(own, ..)| *own == size);
            own.map(|(_, _, at)| *at)
        };
        let own = measured(None).unwrap_or(most - gap);
        let at = match settings.auto_compact_tokens {
            None => own,
            size @ Some(tokens) => measured(size).unwrap_or((tokens as f64).min(most) - gap),
        };
        let within = |at: f64| at.clamp(0., window);
        Some(Self {
            at: within(at),
            own: within(own),
            window,
            gap,
            most,
        })
    }

    /// By how much the line goes at once.
    pub fn step(&self) -> f64 {
        (self.window / 100.).max(1000.)
    }

    /// Where the line stands that is dragged to `at`, with the size its agent is given for that.
    pub fn moved(&self, at: f64) -> (f64, Option<u64>) {
        if (at - self.own).abs() < self.window * NEAR {
            return (self.own, None);
        }
        let steps = |size: f64| size / self.step();
        let least = steps(self.window * LEAST + self.gap).ceil();
        let size = steps(at + self.gap).round().max(least) * self.step();
        let size = size.min(self.most).round();
        (size - self.gap, Some(size as u64))
    }
}

/// How full the context is, and what becomes of it by itself.
pub struct Fill {
    pub tokens: Option<f64>,
    /// What they count against: where its agent compacts it, or its model's window.
    pub whole: Option<f64>,
    /// Who counted them, and where that window was read.
    pub read: SharedString,
    /// Why there are none.
    pub missing: &'static str,
    pub limit: Option<Line>,
    /// Its agent can compact it, and it can be asked to now.
    pub compacts: bool,
    pub can_compact: bool,
    pub runs: bool,
    /// What is to be said of how little room is left.
    pub advice: Option<String>,
    /// How long its prompt cache is kept, and all that is known of that.
    pub cache: Option<(SharedString, SharedString)>,
    /// When it is compacted if nobody goes on with it.
    pub idle: Option<SharedString>,
}

impl Shown {
    /// How full the context is, as its bar shows it.
    pub fn context_tone(&self) -> crate::kit::Tone {
        match self.room.tone() {
            Pace::Watch => crate::kit::Tone::Warn,
            Pace::Danger => crate::kit::Tone::Bad,
            _ => crate::kit::Tone::Plain,
        }
    }

    /// How much of the context is full, in percent.
    pub fn percent(&self) -> Option<f64> {
        self.context.percent()
    }

    fn advice(&self) -> Option<String> {
        let (own, room) = (&self.context, &self.room);
        if !room.is_guided() || !room.tone().warns() {
            return None;
        }
        let soon = room.soon().map(|count| {
            let exchanges = if count == 1 { "exchange" } else { "exchanges" };
            let mark = match own.compacts_at {
                Some(_) => "compaction",
                None => "80%",
            };
            format!("About {count} more {exchanges} like the last to {mark}.")
        });
        let says: Vec<String> = [room.advice.clone()].into_iter().chain(soon).collect();
        Some(says.join(" "))
    }

    pub fn fill(&self, cx: &App) -> Fill {
        let model = cx.model();
        let own = &self.context;
        let chat = self.chat.as_ref().map(|chat| chat.read(cx));
        let messages = chat.map_or(&[][..], |chat| &chat.messages);
        let runs = chat.is_some_and(|chat| chat.running().is_some());
        let turns = chat.and_then(|chat| model.background.read(cx).own_turns(&chat.id));
        let cache = chat.and_then(|chat| {
            let cache = meter::cache(chat, turns)?;
            let said = cache.label(self.now);
            let says: SharedString = match said.strip_prefix("Prompt cache ").unwrap_or(&said) {
                _ if runs => "In use".into(),
                "expired" => "Expired".into(),
                said => said.to_owned().into(),
            };
            Some((says, format!("Prompt cache. {}", cache.kept()).into()))
        });
        let idle = chat.and_then(|chat| {
            let settings = model.workspace.read(cx).settings();
            let tokens = idle_tokens(chat, settings, cx)?;
            let plan = meter::idle_plan(chat, tokens, turns)?;
            let due = || format::time(plan.due, Look::Time);
            (self.now < plan.until).then(|| due().into())
        });
        Fill {
            tokens: own.tokens,
            whole: own.capacity.filter(|whole| *whole > 0.),
            read: format!("{}. {}", own.source, own.model).into(),
            missing: own.missing,
            limit: Line::of(messages, &self.settings, self.window),
            compacts: matches!(self.settings.provider, Provider::Claude | Provider::Codex),
            can_compact: chat.is_some_and(|chat| composer::can_compact(&chat.id, cx)),
            runs,
            advice: self.advice(),
            cache,
            idle,
        }
    }

    /// What says where the chat is compacted by itself, and opens the sizes one can have it at, with the field
    /// another is typed in below. `own` holds that field while it is open.
    pub fn compacts_at(
        &self,
        at: f64,
        off: bool,
        own: Entity<Typed>,
        cx: &mut App,
    ) -> (El, Option<El>) {
        let chosen = self.settings.auto_compact_tokens;
        let typing = own.read(cx).clone();
        let value = match (&typing, chosen) {
            (Some(_), _) => Size::Custom,
            (None, Some(size)) => Size::At(size),
            (None, None) => Size::Automatic,
        };
        let kept = own.clone();
        let choice = pick(
            "Compact this chat at",
            value,
            sizes(chosen),
            move |size, window, cx| {
                let types = (size == Size::Custom).then(|| {
                    cx.new(|cx| {
                        let mut state = InputState::new(window, cx);
                        state.set_value("200K", window, cx);
                        state
                    })
                });
                if let Some(state) = &types {
                    let state = state.clone();
                    window.defer(cx, move |window, cx| {
                        gpui_kit::Focusable::focus_handle(&state, cx).focus(window, cx);
                    });
                }
                kept.update(cx, |own, cx| {
                    *own = types;
                    cx.notify();
                });
                match size {
                    Size::Automatic => compact_at(None, cx),
                    Size::At(size) => compact_at(Some(size), cx),
                    Size::Custom => {}
                }
            },
        );
        let says = format!("Compacts at {}", crate::kit::tokens(at));
        let button = el("button.ct-at").key("compact-at").child(says);
        let button = choice.off(off).draw_as(button);
        let field = typing.map(|state| {
            let size = typed(&state.read(cx).value());
            let apply = el("button.soft")
                .key("apply-size")
                .disabled(off || size.is_none())
                .child("Apply")
                .press(move |_, _, cx| {
                    compact_at(size, cx);
                    own.update(cx, |own, cx| {
                        *own = None;
                        cx.notify();
                    });
                });
            let field = field(&state, "Tokens to compact at").key("custom-size");
            el("div.acts")
                .child(field.style("flex:1;width:auto"))
                .child(apply)
        });
        (button, field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_size_set_some_other_way_stays_a_choice() {
        let own = |tokens| {
            let own = sizes(tokens).into_iter().map(|choice| choice.own);
            own.collect::<Vec<_>>()
        };
        let usual = [
            Size::Automatic,
            Size::At(100_000),
            Size::At(200_000),
            Size::At(500_000),
            Size::At(1_000_000),
            Size::Custom,
        ];
        assert_eq!(own(None), usual);
        assert_eq!(own(Some(200_000)), usual);
        assert_eq!(own(Some(350_000))[3], Size::At(350_000));
    }

    #[test]
    fn only_a_whole_number_of_tokens_is_a_size() {
        assert_eq!(typed(" 120000 "), Some(120_000));
        assert_eq!(typed("350K"), Some(350_000));
        assert_eq!(typed("1,000,000"), Some(1_000_000));
        for text in ["", "0", "-4", "12.5", "lots"] {
            assert_eq!(typed(text), None, "{text}");
        }
    }

    /// A chat whose replies went with these sizes, and what each was told of where it is compacted.
    fn limit(provider: &str, replies: &[(Option<u64>, Value)], size: Option<u64>) -> Option<Line> {
        let settings = |size: Option<u64>| {
            json!({ "provider": provider, "model": "x", "reasoning": "", "instructions": "",
                "autoCompactTokens": size })
        };
        let replies = replies.iter().map(|(size, usage)| {
            serde_json::from_value(
                json!({ "id": "r", "role": "assistant", "status": "complete",
                "createdAt": "2026-12-27T10:00:00.000Z", "blocks": [], "usage": usage,
                "settings": settings(*size) }),
            )
            .unwrap()
        });
        let replies: Vec<Message> = replies.collect();
        let next = serde_json::from_value(settings(size)).unwrap();
        Line::of(&replies, &next, Some(1_000_000.))
    }

    #[test]
    fn the_line_stands_where_its_agent_said_it_compacts() {
        let at = |whole: f64, at: f64| json!({ "compactWindow": whole, "compactAt": at });
        // Claude Code told where it compacts by itself, a little short of the size it has.
        let own = [(None, at(1e6, 967_000.))];
        let told = limit("claude", &own, None).unwrap();
        assert_eq!((told.at, told.own), (967_000., 967_000.));
        // Another size since is as far short of itself.
        let told = limit("claude", &own, Some(500_000)).unwrap();
        assert_eq!((told.at, told.own), (467_000., 967_000.));
        // Nobody measured it yet, or Claude Code chose a window of its own.
        assert_eq!(limit("claude", &[], None).unwrap().at, 967_000.);
        let less = [
            (None, at(4e5, 367_000.)),
            (Some(200_000), at(2e5, 170_000.)),
        ];
        let told = limit("claude", &less, None).unwrap();
        assert_eq!((told.at, told.own), (367_000., 367_000.));
        assert_eq!(limit("claude", &less, Some(200_000)).unwrap().at, 170_000.);
        // Codex compacts at the very size, and never past nine tenths of all its model has, of which it says 95%.
        assert_eq!(limit("codex", &[], None).unwrap().at, 947_368.);
        assert_eq!(limit("codex", &[], Some(300_000)).unwrap().at, 300_000.);
        assert_eq!(limit("codex", &[], Some(990_000)).unwrap().at, 947_368.);
        assert_eq!(limit("gemini", &[], None), None);
    }

    #[test]
    fn a_line_that_is_dragged_gives_a_round_size_and_goes_back_to_automatic() {
        let own = limit("claude", &[], None).unwrap();
        assert_eq!(own.moved(512_300.), (517_000., Some(550_000)));
        assert_eq!(own.moved(970_000.), (967_000., None));
        assert_eq!(own.moved(2_000.), (57_000., Some(90_000)));
        // As far as its agent takes it.
        let own = limit("codex", &[(None, json!({ "compactAt": 5e5 }))], None).unwrap();
        assert_eq!(own.moved(990_000.), (947_368., Some(947_368)));
        assert_eq!(own.moved(503_000.), (500_000., None));
        // A step up from where it does it by itself is never one down.
        let own = limit("codex", &[], None).unwrap();
        assert!(own.moved(own.at + own.step()).0 >= own.at);
    }
}
