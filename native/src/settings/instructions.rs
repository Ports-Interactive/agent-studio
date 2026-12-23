//! ClaudeInstructions.svelte and CodexInstructions.svelte: the text the workspace adds to every Claude
//! or Codex chat, edited here and kept once it is saved (src/lib/claude-instructions.ts and
//! codex-instructions.ts).
use super::parts::{actions, alert, keep, paragraph, status, then_in};
use crate::{
    format,
    look::HasLook,
    model::HasModel,
    ui::{Button, Kind, card, text_area},
};
use agent_studio_core::sends::CLAUDE_INSTRUCTIONS as CLAUDE_DEFAULT;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Styled, Window,
    base::input::{InputEvent, TextareaState},
    div, px,
};
use serde_json::Value;

const CHANGED: &str =
    "These instructions changed on another device. Save again to replace them with your text.";
const UNSAVED: &str = "The instructions could not be saved. Your text is still here; try again.";

/// Whose instructions a card edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    Claude,
    Codex,
}

impl Of {
    fn agent(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }

    fn path(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["claudeInstructions"],
            Self::Codex => &["codexInstructions"],
        }
    }

    /// What the workspace keeps.
    fn kept(self, cx: &App) -> Option<SharedString> {
        let settings = cx.model().workspace.read(cx).settings();
        match self {
            Self::Claude => settings.claude_instructions.clone(),
            Self::Codex => settings.codex_instructions.clone(),
        }
    }

    /// The text kept as `kept`: Claude chats have a text of the app's own until they get another.
    fn text(self, kept: Option<&SharedString>) -> SharedString {
        match (self, kept) {
            (_, Some(text)) => text.clone(),
            (Self::Claude, None) => CLAUDE_DEFAULT.into(),
            (Self::Codex, None) => SharedString::default(),
        }
    }

    /// How `text` is kept: Claude's own goes on following the app's, and none of Codex's is nothing.
    fn stored(self, text: &str) -> Option<SharedString> {
        let nothing = match self {
            Self::Claude => text == CLAUDE_DEFAULT,
            Self::Codex => text.trim().is_empty(),
        };
        (!nothing).then(|| text.to_owned().into())
    }

    /// How the text stands.
    fn summary(self, text: &str, dirty: bool) -> String {
        let kind = match () {
            () if self == Self::Claude && text == CLAUDE_DEFAULT => "Default instructions".into(),
            () if !text.trim().is_empty() => "Custom instructions".into(),
            () => format!("Off: {} chats get no added instructions", self.agent()),
        };
        // As JavaScript counts a text's length.
        let count = format::count(text.encode_utf16().count() as i64);
        let unsaved = if dirty { " · Unsaved changes" } else { "" };
        format!("{kind} · {count} characters{unsaved}")
    }

    /// What is said once `text` was saved.
    fn saved(self, text: &str) -> &'static str {
        match self {
            Self::Claude => "Saved for the next Claude reply.",
            Self::Codex if text.trim().is_empty() => CLEARED,
            Self::Codex => "Saved for the next Codex reply.",
        }
    }
}

const CLEARED: &str = "Codex chats get no added instructions.";

pub(super) struct Instructions {
    of: Of,
    field: Entity<TextareaState>,
    /// What was kept as this draft began. A change on another device replaces a draft nobody edited,
    /// and has the next save of an edited one refused once.
    base: Option<SharedString>,
    busy: bool,
    error: Option<&'static str>,
    said: Option<&'static str>,
}

impl Instructions {
    pub(super) fn new(of: Of, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let workspace = cx.model().workspace.clone();
        let base = of.kept(cx);
        let text = of.text(base.as_ref());
        cx.new(|cx| {
            let nothing = format!("No instructions are added to {} chats.", of.agent());
            let field = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(nothing)
                    .default_value(text)
            });
            cx.subscribe(&field, |card: &mut Self, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    card.said = None;
                    cx.notify();
                }
            })
            .detach();
            cx.observe_in(&workspace, window, |card: &mut Self, _, window, cx| {
                let kept = card.of.kept(cx);
                if card.busy || kept == card.base || card.is_dirty(cx) {
                    return;
                }
                card.show(kept, window, cx);
            })
            .detach();
            Self {
                of,
                field,
                base,
                busy: false,
                error: None,
                said: None,
            }
        })
    }

    fn draft(&self, cx: &App) -> SharedString {
        self.field.read(cx).value()
    }

    fn is_dirty(&self, cx: &App) -> bool {
        self.draft(cx) != self.of.text(self.base.as_ref())
    }

    /// Goes on from what is kept.
    fn show(&mut self, kept: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.of.text(kept.as_ref());
        self.base = kept;
        self.field
            .update(cx, |field, cx| field.set_value(text, window, cx));
        cx.notify();
    }

    fn store(
        &mut self,
        next: Option<SharedString>,
        said: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        (self.error, self.said) = (None, None);
        let kept = self.of.kept(cx);
        if kept != self.base {
            self.error = Some(CHANGED);
            // Saving again replaces the newer text on purpose.
            self.base = kept;
            return cx.notify();
        }
        self.busy = true;
        self.field
            .update(cx, |field, cx| field.set_disabled(true, cx));
        let value = next.as_ref().map(|text| Value::from(text.to_string()));
        let saved = keep(vec![(self.of.path(), value)], cx);
        then_in(window, cx, saved, move |card, saved, window, cx| {
            card.busy = false;
            card.field
                .update(cx, |field, cx| field.set_disabled(false, cx));
            if saved.is_err() {
                card.error = Some(UNSAVED);
                return;
            }
            card.said = Some(said);
            card.show(next, window, cx);
        });
        cx.notify();
    }
}

impl Render for Instructions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let agent = self.of.agent();
        let id = |part: &str| SharedString::from(format!("{part}-{}", agent.to_lowercase()));
        let (draft, dirty) = (self.draft(cx), self.is_dirty(cx));
        let label = if self.busy {
            "Saving…".into()
        } else {
            format!("Save {agent} instructions")
        };
        let save = Button::new(id("save"), label)
            .disabled(self.busy || !dirty)
            .on_click(cx.listener(|card, _, window, cx| {
                let draft = card.draft(cx);
                let said = card.of.saved(&draft);
                card.store(card.of.stored(&draft), said, window, cx);
            }));
        let (reset, nothing, said) = match self.of {
            Of::Claude => (
                "Reset to default",
                self.base.is_none() && !dirty,
                "Restored the default instructions.",
            ),
            Of::Codex => ("Clear", self.base.is_none() && draft.is_empty(), CLEARED),
        };
        let reset = Button::new(id("reset"), reset)
            .kind(Kind::Text)
            .disabled(self.busy || nothing)
            .on_click(cx.listener(move |card, _, window, cx| card.store(None, said, window, cx)));
        let title = format!("{agent} chat instructions");
        card("scroll-text", title.clone())
            .child(
                div()
                    .mt(px(12.))
                    .child(text_area(id("text"), title, &self.field).rows(6).spelled()),
            )
            .child(paragraph(self.of.summary(&draft, dirty), cx).text_size(look.text_sm))
            .child(actions(12.).child(save).child(reset))
            .children(self.error.map(|error| alert(error, cx)))
            .children(self.said.map(|said| status(said, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_kept_and_told_as_1_x_does() {
        format::set_locale("en-US");
        assert_eq!(Of::Claude.stored(CLAUDE_DEFAULT), None);
        assert_eq!(Of::Claude.stored(""), Some("".into()));
        assert_eq!(Of::Codex.stored("  "), None);
        assert_eq!(Of::Codex.stored(" a "), Some(" a ".into()));
        assert_eq!(Of::Claude.text(None), CLAUDE_DEFAULT);
        assert_eq!(Of::Claude.text(Some(&"".into())), "");
        assert_eq!(
            Of::Claude.summary("", false),
            "Off: Claude chats get no added instructions · 0 characters"
        );
        assert_eq!(
            Of::Codex.summary("Run it 🦀", true),
            "Custom instructions · 9 characters · Unsaved changes"
        );
    }
}
