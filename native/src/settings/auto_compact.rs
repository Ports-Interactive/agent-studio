//! AutoCompactSettings.svelte and AutoCompactPicker.svelte: the size from which chats compact by
//! themselves, for new chats of each agent on every device of the workspace, and, with the picker
//! alone, for one chat (src/lib/auto-compact-defaults.ts).
use super::parts::{alert, field as labelled, keep, then};
use crate::{
    format,
    look::HasLook,
    model::{HasModel, Provider},
    ui::{Button, Choice, card, field, part, picker},
};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, RenderOnce, SharedString, Styled, Window,
    base::input::InputState, div, px,
};
use serde_json::Value;
use std::rc::Rc;

/// The sizes offered beside Automatic.
const SIZES: [u64; 4] = [100_000, 200_000, 500_000, 1_000_000];
/// What the field for any other size holds as it opens.
const FIRST: &str = "200000";
const AUTOMATIC: &str = "auto";
const CUSTOM: &str = "custom";

type OnChange = Rc<dyn Fn(Option<u64>, &mut Window, &mut App)>;

/// A size chats compact at by themselves: Automatic, which leaves it to the CLI, one of a few, or any
/// other.
#[derive(IntoElement)]
pub struct AutoCompactPicker {
    id: ElementId,
    label: SharedString,
    tokens: Option<u64>,
    size_label: SharedString,
    disabled: bool,
    on_change: Option<OnChange>,
}

/// The picker of a size, `tokens` now, or none for Automatic. It is as wide as its form, with a field
/// below it while another size is typed.
pub fn auto_compact_picker(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tokens: Option<u64>,
) -> AutoCompactPicker {
    AutoCompactPicker {
        id: id.into(),
        label: label.into(),
        tokens,
        size_label: "Auto-compaction tokens".into(),
        disabled: false,
        on_change: None,
    }
}

impl AutoCompactPicker {
    /// The name of the field another size is typed in.
    pub fn size_label(mut self, label: impl Into<SharedString>) -> Self {
        self.size_label = label.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Told of the size chosen, or none for Automatic.
    pub fn on_change(
        mut self,
        on_change: impl Fn(Option<u64>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

/// Whether another size is typed, and what is.
struct Typing {
    open: bool,
    size: Entity<InputState>,
}

/// The size `text` says, a whole number of tokens.
fn size_of(text: &str) -> Option<u64> {
    text.trim().parse().ok().filter(|size| *size > 0)
}

/// The sizes to choose from. One set some other way stays a choice.
fn choices(tokens: Option<u64>) -> Vec<Choice> {
    let mut sizes = SIZES.to_vec();
    sizes.extend(tokens);
    sizes.sort_unstable();
    sizes.dedup();
    let size = |size: u64| {
        let name = format!("{} tokens", format::count(size as i64));
        Choice::new(size.to_string(), name)
    };
    let sizes = sizes.into_iter().map(size);
    let first = Choice::new(AUTOMATIC, "Automatic");
    let last = Choice::new(CUSTOM, "Custom size…");
    [first].into_iter().chain(sizes).chain([last]).collect()
}

impl RenderOnce for AutoCompactPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "typing");
        let typing = window.use_keyed_state(key, cx, |window, cx| Typing {
            open: false,
            size: cx.new(|cx| InputState::new(window, cx).default_value(FIRST)),
        });
        let (open, size) = {
            let typing = typing.read(cx);
            (typing.open, typing.size.clone())
        };
        let value = match self.tokens {
            _ if open => CUSTOM.to_owned(),
            Some(tokens) => tokens.to_string(),
            None => AUTOMATIC.to_owned(),
        };
        let on_change = self.on_change.unwrap_or_else(|| Rc::new(|_, _, _| {}));
        let set_open = {
            let typing = typing.clone();
            move |open: bool, cx: &mut App| {
                typing.update(cx, |typing, cx| {
                    typing.open = open;
                    cx.notify();
                })
            }
        };
        let (chosen, opens) = (on_change.clone(), set_open.clone());
        let sizes = picker(
            self.id.clone(),
            self.label,
            Rc::new(choices(self.tokens)),
            value,
        )
        .field()
        .disabled(self.disabled)
        .on_change(move |id, window, cx| {
            let custom = id == CUSTOM;
            opens(custom, cx);
            if !custom {
                chosen(id.parse().ok(), window, cx);
            }
        });
        let custom = open.then(|| {
            let typed = size_of(&size.read(cx).value());
            let keys = size.clone();
            let apply = Button::new(part(&self.id, "apply"), "Apply")
                .small()
                .disabled(self.disabled || typed.is_none())
                .on_click(move |_, window, cx| {
                    on_change(typed, window, cx);
                    set_open(false, cx);
                });
            div()
                .flex()
                .gap(px(6.))
                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    // A number's field steps with the arrows.
                    let step: i64 = match event.keystroke.key.as_str() {
                        "up" => 1,
                        "down" => -1,
                        _ => return,
                    };
                    let now = size_of(&keys.read(cx).value()).unwrap_or(0);
                    let next = now.saturating_add_signed(step).max(1).to_string();
                    keys.update(cx, |size, cx| size.set_value(next, window, cx));
                    cx.stop_propagation();
                })
                .child(div().flex_1().min_w(px(0.)).child(
                    field(part(&self.id, "size"), self.size_label, &size).disabled(self.disabled),
                ))
                .child(apply)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .min_w(px(0.))
            .child(sizes)
            .children(custom)
    }
}

pub(super) struct AutoCompact {
    busy: bool,
    error: Option<SharedString>,
}

impl AutoCompact {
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

    /// Has new chats of `provider` compact at `tokens`. Chats that exist keep theirs.
    fn change(&mut self, provider: Provider, tokens: Option<u64>, cx: &mut Context<Self>) {
        let now = tokens_of(provider, cx);
        if now == tokens {
            return;
        }
        self.busy = true;
        self.error = None;
        let path: &'static [&'static str] = match provider {
            Provider::Claude => &["autoCompactDefaults", "claude"],
            _ => &["autoCompactDefaults", "codex"],
        };
        let saved = keep(vec![(path, tokens.map(Value::from))], cx);
        then(cx, saved, move |card, saved, cx| {
            card.busy = false;
            match saved {
                Ok(()) => {
                    let next = cx.model().next.clone();
                    next.update(cx, |next, cx| next.follow_size(provider, now, tokens, cx));
                }
                Err(()) => card.error = Some("The setting could not be saved.".into()),
            }
        });
        cx.notify();
    }
}

/// The size new chats of `provider` start with.
fn tokens_of(provider: Provider, cx: &App) -> Option<u64> {
    let settings = cx.model().workspace.read(cx).settings();
    let sizes = &settings.auto_compact_defaults;
    match provider {
        Provider::Claude => sizes.claude,
        Provider::Codex => sizes.codex,
        Provider::Gemini => None,
    }
}

impl Render for AutoCompact {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let agents = [Provider::Claude, Provider::Codex].map(|provider| {
            let id = SharedString::from(format!("compact-{}", provider.id()));
            let label = format!("New {} chats", provider.name());
            let change = cx.processor(move |card: &mut Self, tokens, _, cx| {
                card.change(provider, tokens, cx);
            });
            let sizes = auto_compact_picker(id, label.clone(), tokens_of(provider, cx))
                .size_label(format!("{} auto-compaction tokens", provider.name()))
                .disabled(self.busy)
                .on_change(change);
            // Side by side while both have room.
            labelled(label, None, sizes, cx)
                .flex_grow(1.)
                .flex_shrink(1.)
                .flex_basis(look.text_px(220.))
        });
        card("fold-vertical", "Auto-compaction")
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(14.))
                    .max_w(look.text_px(560.))
                    .mt(px(14.))
                    .children(agents),
            )
            .children(self.error.clone().map(|error| alert(error, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stand_in_order_with_one_set_elsewhere_among_them() {
        format::set_locale("en-US");
        let names = |tokens| {
            let choices = choices(tokens).into_iter();
            choices
                .map(|choice| choice.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(None).len(), 6);
        assert_eq!(names(Some(200_000)).len(), 6);
        assert_eq!(names(Some(300_000))[3], "300,000 tokens");
        assert_eq!(names(Some(300_000)).last().unwrap(), "Custom size…");
        assert_eq!(size_of(" 1200 "), Some(1200));
        assert!(
            [" ", "0", "-5", "1.5", "many"]
                .iter()
                .all(|it| size_of(it).is_none())
        );
    }
}
