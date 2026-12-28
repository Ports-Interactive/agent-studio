//! How full the chat's context is, what of it is known, and its compaction (CompactionControls.svelte,
//! AutoCompactPicker.svelte): now, by itself at a size its reader chooses, and while the chat is idle;
//! with how long the provider keeps the chat's prompt cache.
use super::Shown;
use crate::{
    composer, context,
    format::{self, Look},
    kit::{Child, Choice, El, el, field, icon, opt, pick},
    model::{Chat, ChatSettings, HasModel, Provider, settings::Settings, started},
    usage::{meter, pace::Tone as Pace},
};
use gpui_kit::{App, AppContext as _, Entity, SharedString, Window, base::input::InputState};

/// The sizes offered beside the one a chat has.
const SIZES: [u64; 4] = [100_000, 200_000, 500_000, 1_000_000];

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
    // One that did its work for the chat that started it is seldom gone on with.
    let row = workspace.row(&chat.id);
    let for_starter = row.is_some_and(|row| started::works_for_starter(row, None));
    (here && !compared && !for_starter).then_some(tokens)
}

fn change(tokens: Option<u64>, cx: &mut App) {
    let next = cx.model().next.clone();
    next.update(cx, |next, cx| {
        let settings = ChatSettings {
            auto_compact_tokens: tokens,
            ..next.settings(cx)
        };
        next.change(settings, None, cx);
    });
}

/// The size chosen, and the field another is typed in.
fn size(shown: &Shown, off: bool, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let chosen = shown.settings.auto_compact_tokens;
    let own = window.use_keyed_state("auto-compact", cx, |_, _| None::<Entity<InputState>>);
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
                Size::Automatic => change(None, cx),
                Size::At(size) => change(Some(size), cx),
                Size::Custom => {}
            }
        },
    );
    let choice = opt(
        "Compact this chat at",
        None,
        vec![choice.off(off).draw().key("compact-at").into()],
    );
    let mut all: Vec<Child> = vec![choice.into()];
    if let Some(state) = typing {
        let size = typed(&state.read(cx).value());
        let apply = el("button.soft")
            .key("apply-size")
            .disabled(off || size.is_none())
            .child("Apply")
            .press(move |_, _, cx| {
                change(size, cx);
                own.update(cx, |own, cx| {
                    *own = None;
                    cx.notify();
                });
            });
        let field = field(&state, "Tokens to compact at").key("custom-size");
        all.push(
            el("div.acts")
                .child(field.style("flex:1;width:auto"))
                .child(apply)
                .into(),
        );
    }
    all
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

    /// What of it the instruction files and memories take, as far as they were measured.
    fn reads(&self, cx: &App) -> Option<f64> {
        let model = cx.model();
        let of = crate::model::sources::Selection::next(
            model.workspace.read(cx),
            model.next.read(cx),
            cx,
        )?;
        let known = model.sources.read(cx).measured(&of)?.clone();
        let read = context::tokens_of(&known);
        (read > 0.).then_some(read)
    }
}

/// What a row of a keyed list says.
fn keyed(class: Option<&'static str>, name: &str, value: String) -> El {
    let key = class.map(|class| el("i").class(class));
    el("div")
        .child(el("dt").children(key).child(name.to_owned()))
        .child(el("dd.nums").child(value))
}

/// All of it, as it stands inside the side panel.
pub fn context(shown: &Shown, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let model = cx.model().clone();
    let (own, room) = (&shown.context, &shown.room);
    let used = own.tokens;
    let whole = own.capacity.filter(|whole| *whole > 0.);
    let value = used.map_or("Not measured yet".into(), crate::kit::tokens);
    let of = match (used, whole) {
        (Some(_), Some(whole)) => format!(" of {}", crate::kit::tokens(whole)),
        (Some(_), None) => " tokens".into(),
        _ => String::new(),
    };
    let reads = shown
        .reads(cx)
        .filter(|reads| used.is_some_and(|used| used > *reads));
    let parts: Vec<(&str, f64, &'static str)> = match (used, reads) {
        (Some(used), Some(reads)) => vec![
            ("Conversation and tools", used - reads, "t1"),
            ("What it reads", reads, "t2"),
        ],
        (Some(used), None) => vec![("Conversation", used, "t1")],
        _ => Vec::new(),
    };
    let bar = own.percent().map(|percent| {
        let parts = parts.iter().map(|(name, value, class)| {
            el("i")
                .class(class)
                .title(format!("{name} {}", crate::kit::tokens(*value)))
                .style(format!("flex:{}", value.max(1.)))
        });
        el("div.split.tall")
            .style(format!("width:{}%", percent.clamp(12., 100.)))
            .children(parts)
    });
    let title = format!("{}. {}", own.source, own.model);
    let head = el("div.big-meter")
        .child(
            el("span")
                .title(title)
                .child(el("b").child(value))
                .child(of),
        )
        .children(bar);
    let mut all: Vec<Child> = vec![head.into()];
    if used.is_none() {
        all.push(el("p.none").child(own.missing).into());
    }
    if parts.len() > 1 {
        let rows = parts
            .iter()
            .map(|(name, value, class)| keyed(Some(class), name, crate::kit::tokens(*value)));
        all.push(el("dl.keyed").children(rows).into());
    }
    if room.is_guided() && room.tone().warns() {
        let soon = room.soon().map(|count| {
            let exchanges = if count == 1 { "exchange" } else { "exchanges" };
            let mark = if own.compacts_at.is_some() {
                "compaction"
            } else {
                "80%"
            };
            format!("About {count} more {exchanges} like the last to {mark}.")
        });
        let says: Vec<String> = [room.advice.clone()].into_iter().chain(soon).collect();
        all.push(el("p.none").child(says.join(" ")).into());
    }
    let compacts = matches!(shown.settings.provider, Provider::Claude | Provider::Codex);
    let chat = shown.chat.clone();
    if compacts {
        let runs = chat
            .as_ref()
            .is_some_and(|chat| chat.read(cx).running().is_some());
        let id = chat.as_ref().map(|chat| chat.read(cx).id.clone());
        let can = id.as_ref().is_some_and(|id| composer::can_compact(id, cx));
        let now = el("button.soft")
            .key("compact-now")
            .disabled(!can)
            .child(icon("fold-vertical", 14.))
            .child("Compact now")
            .press(move |_, _, cx| {
                if let Some(chat) = &id {
                    composer::compact(chat, cx);
                }
            });
        let by_itself = own
            .compacts_at
            .map(|at| el("small").child(format!("By itself at {}", crate::kit::tokens(at))));
        all.push(el("div.acts").child(now).children(by_itself).into());
        all.extend(size(shown, runs, window, cx));
    }
    if let Some(chat) = chat {
        let chat = chat.read(cx);
        let turns = model.background.read(cx).own_turns(&chat.id);
        let cache = meter::cache(chat, turns).map(|cache| {
            let said = cache.label(shown.now);
            let said = said.strip_prefix("Prompt cache ").unwrap_or(&said);
            let says: SharedString = match said {
                _ if chat.running().is_some() => "In use".into(),
                "expired" => "Expired".into(),
                said => said.to_owned().into(),
            };
            opt(
                "Cache of this chat",
                None,
                vec![el("small").title(cache.kept()).child(says).into()],
            )
        });
        let settings = model.workspace.read(cx).settings();
        let idle = idle_tokens(chat, settings, cx);
        let idle = idle.and_then(|tokens| meter::idle_plan(chat, tokens, turns));
        let idle = idle.filter(|plan| shown.now < plan.until).map(|plan| {
            let due = format::time(plan.due, Look::Time);
            opt(
                "Compacts if idle",
                None,
                vec![el("small").child(format!("at {due}")).into()],
            )
        });
        all.extend(cache.map(Child::from));
        all.extend(idle.map(Child::from));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
