//! IdleCompactSettings.svelte: from which context an idle Claude chat this computer runs compacts before
//! its prompt cache expires (src/lib/idle-compact.ts, the core's sends/idle.rs), or never.
use super::parts::{alert, field, keep, then};
use crate::{
    format,
    look::HasLook,
    model::HasModel,
    ui::{Choice, card, picker},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, px,
};
use serde_json::Value;
use std::rc::Rc;

/// The sizes offered.
const SIZES: [u64; 3] = [100_000, 200_000, 300_000];
const LABEL: &str = "Compact idle Claude chats before their cache expires";
const OFF: &str = "off";

pub(super) struct IdleCompact {
    busy: bool,
    error: Option<SharedString>,
}

/// Off and the sizes. One set some other way stays a choice.
fn choices(tokens: Option<u64>) -> Vec<Choice> {
    let mut sizes = SIZES.to_vec();
    sizes.extend(tokens);
    sizes.sort_unstable();
    sizes.dedup();
    let size = |size: u64| {
        let name = format!("From {} tokens", format::compact(size as f64));
        Choice::new(size.to_string(), name)
    };
    let sizes = sizes.into_iter().map(size);
    [Choice::new(OFF, "Off")].into_iter().chain(sizes).collect()
}

impl IdleCompact {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        let workspace = cx.model().workspace.clone();
        cx.new(|cx| {
            cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
            Self {
                busy: false,
                error: None,
            }
        })
    }

    fn change(&mut self, tokens: Option<u64>, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        let setting = (
            &["preferences", "idleCompactTokens"][..],
            tokens.map(Value::from),
        );
        let saved = keep(vec![setting], cx);
        then(cx, saved, |card, saved, _| {
            card.busy = false;
            card.error = saved
                .err()
                .map(|()| "The setting could not be saved.".into());
        });
        cx.notify();
    }
}

impl Render for IdleCompact {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.model().workspace.read(cx).settings();
        let tokens = settings.preferences.idle_compact_tokens;
        let value = tokens.map_or(OFF.to_owned(), |tokens| tokens.to_string());
        let change = cx.processor(|card: &mut Self, id: SharedString, _, cx| {
            card.change(id.parse().ok(), cx);
        });
        let sizes = picker("idle-size", LABEL, Rc::new(choices(tokens)), value)
            .field()
            .disabled(self.busy)
            .on_change(move |id, window, cx| change(id.clone(), window, cx));
        let wide = cx.look().text_px(360.);
        card("fold-vertical", "Idle compaction")
            .child(field(LABEL, Some(wide), sizes, cx).mt(px(14.)))
            .children(self.error.clone().map(|error| alert(error, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_set_some_other_way_stays_a_choice() {
        let names = |tokens| {
            let choices = choices(tokens).into_iter();
            choices
                .map(|choice| choice.name.to_string())
                .collect::<Vec<_>>()
        };
        let usual = [
            "Off",
            "From 100K tokens",
            "From 200K tokens",
            "From 300K tokens",
        ];
        assert_eq!(names(None), usual);
        assert_eq!(names(Some(150_000))[2], "From 150K tokens");
    }
}
