//! The text the workspace adds to every Claude or Codex chat, one field with a tab for each, kept once it
//! is saved (src/lib/claude-instructions.ts and codex-instructions.ts).
use super::parts::{alert, keep, section, then_in};
use crate::{
    format,
    kit::{El, el, go, soft, tabs, tell, typed_area},
    model::{HasModel, Told},
};
use agent_studio_core::sends::CLAUDE_INSTRUCTIONS as CLAUDE_DEFAULT;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    MouseButton, Render, SharedString, Window,
    base::input::{InputEvent, TextareaState},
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

    /// How long the text is, as JavaScript counts that.
    fn count(text: &str) -> String {
        match text.encode_utf16().count() {
            1 => "1 character".into(),
            count => format!("{} characters", format::count(count as i64)),
        }
    }
}

/// The instructions of both agents, one at a time.
pub(super) struct Both {
    now: Of,
    claude: Entity<Instructions>,
    codex: Entity<Instructions>,
}

impl Both {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let claude = Instructions::new(Of::Claude, window, cx);
        let codex = Instructions::new(Of::Codex, window, cx);
        cx.new(|_| Self {
            now: Of::Claude,
            claude,
            codex,
        })
    }
}

impl Render for Both {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = [Of::Claude, Of::Codex].map(|of| (of, SharedString::from(of.agent()), None));
        let choose = cx.processor(|own: &mut Self, now, _, cx| {
            own.now = now;
            cx.notify();
        });
        let shown = match self.now {
            Of::Claude => self.claude.clone(),
            Of::Codex => self.codex.clone(),
        };
        section("instructions")
            .child(el("h4").child("Instructions for every chat"))
            .child(tabs("Agent", &self.now, list.into(), choose))
            .put(shown)
    }
}

pub(super) struct Instructions {
    of: Of,
    field: Entity<TextareaState>,
    /// What was kept as this draft began. A change on another device replaces a draft nobody edited,
    /// and has the next save of an edited one refused once.
    base: Option<SharedString>,
    busy: bool,
    error: Option<&'static str>,
}

impl Instructions {
    pub(super) fn new(of: Of, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let workspace = cx.model().workspace.clone();
        let base = of.kept(cx);
        let text = of.text(base.as_ref());
        cx.new(|cx| {
            let field = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder("None")
                    .default_value(text)
            });
            cx.subscribe(&field, |_: &mut Self, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            cx.subscribe_in(
                &workspace,
                window,
                |card: &mut Self, _, told, window, cx| {
                    if !matches!(told, Told::Settings | Told::Opened) {
                        return;
                    }
                    let kept = card.of.kept(cx);
                    if card.busy || kept == card.base || card.is_dirty(cx) {
                        return;
                    }
                    card.show(kept, window, cx);
                },
            )
            .detach();
            Self {
                of,
                field,
                base,
                busy: false,
                error: None,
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

    fn store(&mut self, next: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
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
            tell("Saved for the next reply.", cx);
            card.show(next, window, cx);
        });
        cx.notify();
    }
}

impl Render for Instructions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agent = self.of.agent();
        let id = |part: &str| SharedString::from(format!("{part}-{}", agent.to_lowercase()));
        let (draft, dirty) = (self.draft(cx), self.is_dirty(cx));
        let own = cx.weak_entity();
        let save = go(if self.busy { "Saves…" } else { "Save" })
            .key(id("save"))
            .disabled(self.busy || !dirty)
            .press(move |_, window, cx| {
                let _ = own.update(cx, |card, cx| {
                    let draft = card.draft(cx);
                    card.store(card.of.stored(&draft), window, cx);
                });
            });
        let (name, nothing) = match self.of {
            Of::Claude => (
                "Back to the default",
                draft == CLAUDE_DEFAULT && self.base.is_none(),
            ),
            Of::Codex => ("Clear", self.base.is_none() && draft.is_empty()),
        };
        let own = cx.weak_entity();
        let reset = (!nothing).then(|| {
            soft(name)
                .key(id("reset"))
                .disabled(self.busy)
                .press(move |_, window, cx| {
                    let _ = own.update(cx, |card, cx| card.store(None, window, cx));
                })
        });
        let focuses = self.field.clone();
        let label = format!("Instructions for {agent}");
        let field: El = el("textarea.field")
            .key(id("text"))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focuses.focus_handle(cx).focus(window, cx);
            })
            .child(
                typed_area(&self.field, label)
                    .rows(5)
                    .grows(gpui_kit::px(320.))
                    .spelled(),
            );
        section("text")
            .child(field)
            .child(
                el("div.acts")
                    .child(save)
                    .children(reset)
                    .child(el("small").child(Of::count(&draft))),
            )
            .children(self.error.map(alert))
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
        assert_eq!(Of::count("Run it 🦀"), "9 characters");
        assert_eq!(Of::count("a"), "1 character");
    }
}
