//! The size from which chats compact by themselves, for new chats of each agent on every device of the
//! workspace (src/lib/auto-compact-defaults.ts), and from which context an idle Claude chat this
//! computer runs compacts before its prompt cache expires (src/lib/idle-compact.ts).
use super::parts::{Kept, alert, follow_settings, keep, section, then};
use crate::{
    format,
    kit::{Choice, El, el, field, go, opt, pick},
    model::{HasModel, Provider},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window,
    base::input::{InputEvent, InputState},
};
use serde_json::Value;

/// The sizes offered beside Automatic, and those of an idle chat.
const SIZES: [u64; 5] = [100_000, 200_000, 400_000, 500_000, 1_000_000];
const IDLE: [u64; 3] = [100_000, 200_000, 300_000];

/// Which size is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    New(Provider),
    Idle,
}

impl Of {
    fn id(self) -> &'static str {
        match self {
            Self::New(provider) => provider.id(),
            Self::Idle => "idle",
        }
    }

    fn path(self) -> &'static [&'static str] {
        match self {
            Self::New(Provider::Claude) => &["autoCompactDefaults", "claude"],
            Self::New(_) => &["autoCompactDefaults", "codex"],
            Self::Idle => &["preferences", "idleCompactTokens"],
        }
    }

    fn now(self, cx: &App) -> Option<u64> {
        let settings = cx.model().workspace.read(cx).settings();
        match self {
            Self::New(Provider::Claude) => settings.auto_compact_defaults.claude,
            Self::New(Provider::Codex) => settings.auto_compact_defaults.codex,
            Self::New(Provider::Gemini) => None,
            Self::Idle => settings.preferences.idle_compact_tokens,
        }
    }
}

/// What can be chosen: none, a size, or to type one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
    None,
    Tokens(u64),
    Other,
}

/// The size `text` says, a whole number of tokens.
fn size_of(text: &str) -> Option<u64> {
    text.trim().parse().ok().filter(|size| *size > 0)
}

/// The sizes to choose from. One set some other way stays a choice.
fn choices(of: Of, tokens: Option<u64>) -> Vec<Choice<Size>> {
    let (offered, none): (&[u64], _) = match of {
        Of::Idle => (&IDLE, "Never"),
        Of::New(_) => (&SIZES, "Automatic"),
    };
    let mut sizes = offered.to_vec();
    sizes.extend(tokens);
    sizes.sort_unstable();
    sizes.dedup();
    let size = |size: u64| {
        let compact = format::compact(size as f64);
        let name = match of {
            Of::Idle => format!("From {compact} tokens"),
            Of::New(_) => format!("{compact} tokens"),
        };
        Choice::new(Size::Tokens(size), name)
    };
    let other = (of != Of::Idle).then(|| Choice::new(Size::Other, "Another size…"));
    let sizes = sizes.into_iter().map(size);
    [Choice::new(Size::None, none)]
        .into_iter()
        .chain(sizes)
        .chain(other)
        .collect()
}

pub(super) struct Compaction {
    /// The one another size is typed for.
    types: Option<(Of, Entity<InputState>)>,
    busy: bool,
    error: Option<SharedString>,
}

impl Compaction {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            follow_settings(cx, |_, cx| cx.notify());
            Self {
                types: None,
                busy: false,
                error: None,
            }
        })
    }

    /// Keeps `tokens`. Chats that exist keep theirs.
    fn change(&mut self, of: Of, tokens: Option<u64>, cx: &mut Context<Self>) {
        let now = of.now(cx);
        self.types = None;
        cx.notify();
        if now == tokens {
            return;
        }
        self.busy = true;
        self.error = None;
        let setting: Kept = (of.path(), tokens.map(Value::from));
        let saved = keep(vec![setting], cx);
        then(cx, saved, move |card, saved, cx| {
            card.busy = false;
            match (saved, of) {
                (Ok(()), Of::New(provider)) => {
                    let next = cx.model().next.clone();
                    next.update(cx, |next, cx| next.follow_size(provider, now, tokens, cx));
                }
                (Ok(()), Of::Idle) => {}
                (Err(()), _) => card.error = Some("The setting could not be saved.".into()),
            }
        });
    }

    fn choose(&mut self, of: Of, size: Size, window: &mut Window, cx: &mut Context<Self>) {
        match size {
            Size::None => self.change(of, None, cx),
            Size::Tokens(tokens) => self.change(of, Some(tokens), cx),
            Size::Other => {
                let first = of.now(cx).unwrap_or(200_000).to_string();
                let field = cx.new(|cx| InputState::new(window, cx).default_value(first));
                cx.subscribe(&field, move |card: &mut Self, field, told, cx| match told {
                    InputEvent::PressEnter { .. } => {
                        if let Some(size) = size_of(&field.read(cx).value()) {
                            card.change(of, Some(size), cx);
                        }
                    }
                    _ => cx.notify(),
                })
                .detach();
                field.update(cx, |field, cx| field.focus(window, cx));
                self.types = Some((of, field));
                cx.notify();
            }
        }
    }

    fn line(
        &self,
        of: Of,
        name: &'static str,
        note: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> Vec<El> {
        let tokens = of.now(cx);
        let typed = self
            .types
            .as_ref()
            .filter(|(own, _)| *own == of)
            .map(|(_, field)| field.clone());
        let value = match (tokens, &typed) {
            (_, Some(_)) => Size::Other,
            (Some(tokens), None) => Size::Tokens(tokens),
            (None, None) => Size::None,
        };
        let choose = cx.processor(move |card: &mut Self, size, window, cx| {
            card.choose(of, size, window, cx);
        });
        let picks = pick(name, value, choices(of, tokens), choose)
            .off(self.busy)
            .draw();
        let key = SharedString::from(format!("compact-{}", of.id()));
        let line = opt(name, note.map(Into::into), vec![picks.key(key).into()]);
        let typing = typed.map(|typed| {
            let size = size_of(&typed.read(cx).value());
            let own = cx.weak_entity();
            let uses =
                go("Use it")
                    .key("use-size")
                    .disabled(size.is_none())
                    .press(move |_, _, cx| {
                        let _ = own.update(cx, |card, cx| card.change(of, size, cx));
                    });
            el("div.acts")
                .child(field(&typed, "Tokens").key("size"))
                .child(uses)
        });
        [line].into_iter().chain(typing).collect()
    }
}

impl Render for Compaction {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let claude = self.line(
            Of::New(Provider::Claude),
            "Compact Claude chats at",
            None,
            cx,
        );
        let codex = self.line(Of::New(Provider::Codex), "Compact Codex chats at", None, cx);
        let before = Some("Before their cache runs out");
        let idle = self.line(Of::Idle, "Compact idle chats", before, cx);
        section("compaction")
            .children(claude)
            .children(codex)
            .children(idle)
            .children(self.error.clone().map(alert))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stand_in_order_with_one_set_elsewhere_among_them() {
        let names = |of, tokens| {
            let choices = choices(of, tokens).into_iter();
            choices
                .map(|choice| choice.name.to_string())
                .collect::<Vec<_>>()
        };
        let claude = Of::New(Provider::Claude);
        assert_eq!(names(claude, None).len(), 7);
        assert_eq!(names(claude, Some(200_000)).len(), 7);
        assert_eq!(names(claude, Some(300_000))[3], "300K tokens");
        assert_eq!(
            names(claude, Some(300_000)).last().unwrap(),
            "Another size…"
        );
        let usual = [
            "Never",
            "From 100K tokens",
            "From 200K tokens",
            "From 300K tokens",
        ];
        assert_eq!(names(Of::Idle, None), usual);
        assert_eq!(names(Of::Idle, Some(150_000))[2], "From 150K tokens");
        assert_eq!(size_of(" 1200 "), Some(1200));
        assert!(
            [" ", "0", "-5", "1.5", "many"]
                .iter()
                .all(|it| size_of(it).is_none())
        );
    }
}
