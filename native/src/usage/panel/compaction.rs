//! CompactionControls.svelte and AutoCompactPicker.svelte: compacts the chat now, and chooses the
//! size its agent compacts it at by itself; with how long its prompt cache is kept, and when this
//! computer compacts it should it stay idle.
use super::{
    Shown,
    details::{card, card_heading, card_line},
};
use crate::{
    composer,
    format::{self, Look},
    model::{Chat, ChatSettings, HasModel, Provider, settings::Settings, started},
    ui::{Button, Choice, Hinted, field, measured, picker},
    usage::meter,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, IntoElement, ParentElement, SharedString, Styled,
    Window, base::input::InputState, div, px,
};
use std::rc::Rc;

/// The sizes offered beside the one a chat has.
const SIZES: [u64; 4] = [100_000, 200_000, 500_000, 1_000_000];

/// The choices of a size, `tokens` among them: one set some other way stays a choice.
pub fn sizes(tokens: Option<u64>) -> Vec<Choice> {
    let mut sizes: Vec<u64> = SIZES.into_iter().chain(tokens).collect();
    sizes.sort_unstable();
    sizes.dedup();
    let named = sizes.into_iter().map(|size| {
        let name = format!("{} tokens", format::count(size as i64));
        Choice::new(size.to_string(), name)
    });
    let automatic = std::iter::once(Choice::new("auto", "Automatic"));
    let custom = std::iter::once(Choice::new("custom", "Custom size…"));
    automatic.chain(named).chain(custom).collect()
}

/// A whole number of tokens as it was typed.
fn typed(text: &str) -> Option<u64> {
    text.trim().parse().ok().filter(|size| *size > 0)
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
fn size(shown: &Shown, disabled: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let tokens = shown.settings.auto_compact_tokens;
    let own = window.use_keyed_state("auto-compact", cx, |_, _| None::<Entity<InputState>>);
    let typing = own.read(cx).clone();
    let label = match shown.settings.provider {
        // Claude Code compacts below the window it is given, Codex at the limit it is given.
        Provider::Claude => "Claude auto-compaction window",
        _ => "Codex auto-compaction limit",
    };
    let value: SharedString = match (&typing, tokens) {
        (Some(_), _) => "custom".into(),
        (None, Some(tokens)) => tokens.to_string().into(),
        (None, None) => "auto".into(),
    };
    let chosen = own.clone();
    let choice = picker("auto-compact", label, Rc::new(sizes(tokens)), value)
        .field()
        .disabled(disabled)
        .on_change(move |id, window, cx| {
            let types = (id == "custom").then(|| {
                cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_value("200000", window, cx);
                    state
                })
            });
            let types_now = types.is_some();
            chosen.update(cx, |own, cx| {
                *own = types;
                cx.notify();
            });
            if !types_now {
                change(id.parse().ok(), cx);
            }
        });
    let custom = typing.map(|state| {
        let size = typed(&state.read(cx).value());
        let apply = Button::new("apply-size", "Apply")
            .small()
            .disabled(disabled || size.is_none())
            .on_click(move |_, _, cx| {
                change(size, cx);
                own.update(cx, |own, cx| {
                    *own = None;
                    cx.notify();
                });
            });
        div()
            .flex()
            .gap(px(6.))
            .child(field("custom-size", "Auto-compaction tokens", &state).disabled(disabled))
            .child(apply)
    });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(choice)
        .children(custom)
        .into_any_element()
}

pub fn compaction(shown: &Shown, window: &mut Window, cx: &mut App) -> AnyElement {
    let model = cx.model().clone();
    let runs = shown
        .chat
        .as_ref()
        .is_some_and(|chat| chat.read(cx).running().is_some());
    let own = shown.chat.as_ref().map(|chat| chat.read(cx).id.clone());
    let can = own.as_ref().is_some_and(|id| composer::can_compact(id, cx));
    let now = Button::new("compact-context", "Compact context")
        .small()
        .disabled(!can)
        .on_click(move |_, _, cx| {
            if let Some(chat) = &own {
                composer::compact(chat, cx);
            }
        });
    let size = size(shown, runs, window, cx);
    let chat = shown.chat.as_ref().map(|chat| chat.read(cx));
    let turns = chat.and_then(|chat| model.background.read(cx).own_turns(&chat.id));
    let cache = chat
        .and_then(|chat| meter::cache(chat, turns))
        .map(|cache| {
            let says = cache.label(shown.now);
            card_line("prompt-cache", says.clone(), cx)
                .hint(cache.kept())
                .child(says)
        });
    let settings = model.workspace.read(cx).settings();
    let idle = chat.and_then(|chat| {
        let tokens = idle_tokens(chat, settings, cx)?;
        let plan = meter::idle_plan(chat, tokens, turns)?;
        (shown.now < plan.until).then(|| {
            let due = format::time(plan.due, Look::Time);
            let says = format!("Compacts at {due} if idle");
            card_line("idle-compaction", says.clone(), cx).child(says)
        })
    });
    let controls = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().flex().child(now))
        .child(size);
    let card = card(cx)
        .child(card_heading(&"Compaction".into(), "Compaction", None, cx))
        .child(controls)
        .children(cache)
        .children(idle);
    measured("usage-details/compaction", card).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_set_some_other_way_stays_a_choice() {
        let ids = |tokens| {
            let ids = sizes(tokens)
                .into_iter()
                .map(|choice| choice.id.to_string());
            ids.collect::<Vec<_>>()
        };
        let usual = ["auto", "100000", "200000", "500000", "1000000", "custom"];
        assert_eq!(ids(None), usual);
        assert_eq!(ids(Some(200_000)), usual);
        assert_eq!(ids(Some(350_000))[3], "350000");
    }

    #[test]
    fn only_a_whole_number_of_tokens_is_a_size() {
        assert_eq!(typed(" 120000 "), Some(120_000));
        for text in ["", "0", "-4", "12.5", "lots"] {
            assert_eq!(typed(text), None, "{text}");
        }
    }
}
