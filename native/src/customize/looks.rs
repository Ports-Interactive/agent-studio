//! Whole looks: what of the one the window has is its reader's, and how it goes to another device and back as text.
use crate::{
    kit::{self, area, cancel, dialog, el, go, open_dialog, shut_dialog, tell},
    look::{
        self, Mode,
        arranged::{Arranged, Paint, with_ways},
        themes::Theme,
    },
    model::new_id,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, Render, Window,
    base::input::{InputEvent, TextareaState},
};
use serde_json::{Value, json};

/// What of the look differs from the app's own, without what the window does.
pub(super) fn worn(cx: &App) -> Value {
    let mut look = look::chosen(cx).kept().unwrap_or_else(|| json!({}));
    if let Some(look) = look.as_object_mut() {
        look.remove("do");
        look.remove("keys");
    }
    look
}

/// Deletes a look of the reader's own, which can be taken back.
pub(super) fn forget_look(id: &str, cx: &mut App) {
    let before = look::mine(cx);
    let Some(at) = before.iter().position(|own| own.id == id) else {
        return;
    };
    let gone = before[at].clone();
    let says = format!("\u{201c}{}\u{201d} is gone.", gone.name);
    look::change_mine(cx, |looks| looks.retain(|own| own.id != id));
    // Nothing else that was done to the others since is taken back with it.
    let back = move |cx: &mut App| {
        look::change_mine(cx, |looks| {
            if looks.iter().all(|own| own.id != gone.id) {
                looks.insert(at.min(looks.len()), gone.clone());
            }
        });
    };
    kit::tell_undo(says, look::way_back(back, cx), cx);
}

/// Copies how the window looks and what it does, as far as that is the reader's own, as text.
pub fn copy_look(cx: &mut App) {
    let text = look::chosen(cx)
        .kept()
        .unwrap_or_else(|| json!({}))
        .to_string();
    kit::copy(text, cx);
}

const PASTE: &str = "paste-look";

/// Takes a look from text, or a theme, which 1.x copies as text too.
struct Paste {
    text: Entity<TextareaState>,
    /// A theme was asked for.
    theme: bool,
    bad: bool,
}

/// What a pasted text holds.
#[derive(Debug, PartialEq)]
enum Pasted {
    Look(Value),
    Theme(Box<Theme>),
}

fn pasted(text: &str) -> Option<Pasted> {
    if let Some(theme) = Theme::from_text(text, new_id().to_string()) {
        return Some(Pasted::Theme(Box::new(theme)));
    }
    // One copied from a chat may come in its code fence.
    let look = &text[text.find('{')?..=text.rfind('}')?];
    let look: Value = serde_json::from_str(look).ok()?;
    let look = look.is_object().then_some(look)?;
    Some(Pasted::Look(with_ways(look)))
}

/// The look a text has, taken on by a window that has `own`: of what that does and of its keys as much as the text says.
fn taken_on(look: &Value, own: &Arranged) -> Arranged {
    let (mut look, now) = (look.clone(), own.value());
    for part in ["do", "keys"] {
        let mut kept = now[part].clone();
        if let (Some(kept), Some(says)) = (kept.as_object_mut(), look[part].as_object()) {
            kept.extend(says.clone());
        }
        look[part] = kept;
    }
    Arranged::of(&look)
}

/// Opens where a look is pasted, or with `theme` a theme.
pub fn paste(theme: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let text = cx.new(|cx| TextareaState::new(window, cx));
        cx.subscribe(&text, |own: &mut Paste, _, told, cx| {
            if matches!(told, InputEvent::Change) {
                own.bad = false;
                cx.notify();
            }
        })
        .detach();
        Paste {
            text,
            theme,
            bad: false,
        }
    });
    open_dialog(PASTE, view, window, cx);
}

/// Adds a theme of the reader's own and shows it.
pub(super) fn add_theme(mut theme: Theme, cx: &mut App) {
    // No two are called the same.
    let known = look::themes(cx);
    let taken = |name: &str| known.iter().any(|own| own.name == name);
    let first = theme.name.clone();
    let mut count = 2;
    while taken(&theme.name) {
        theme.name = format!("{first} {count}");
        count += 1;
    }
    let (id, name, mode) = (theme.id.clone(), theme.name.clone(), theme.mode);
    look::change_as_one(cx, |cx| {
        look::change_themes(cx, |themes| themes.push(theme));
        look::change(cx, |own| {
            *own.paint_mut(mode) = Paint::of(id);
            if own.mode != look::arranged::Shade::System {
                own.mode = match mode {
                    Mode::Dark => look::arranged::Shade::Dark,
                    Mode::Light => look::arranged::Shade::Light,
                };
            }
        });
    });
    tell(format!("\u{201c}{name}\u{201d} is kept."), cx);
}

impl Paste {
    fn wear(&mut self, cx: &mut Context<Self>) {
        match pasted(&self.text.read(cx).value()) {
            Some(Pasted::Theme(theme)) => add_theme(*theme, cx),
            Some(Pasted::Look(look)) if !self.theme => {
                look::change(cx, |own| *own = taken_on(&look, own));
            }
            _ => {
                self.bad = true;
                return cx.notify();
            }
        }
        shut_dialog(PASTE, cx);
    }
}

impl Render for Paste {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| shut_dialog(PASTE, cx);
        let empty = self.text.read(cx).value().trim().is_empty();
        let own = cx.weak_entity();
        let (title, label, yes, bad) = match self.theme {
            true => (
                "Bring in a theme",
                "Theme",
                "Keep it",
                "This is not a theme.",
            ),
            false => ("Paste a look", "Look", "Use it", "This is not a look."),
        };
        let uses = go(yes)
            .key("look-use")
            .disabled(empty)
            .press(move |_, _, cx| {
                let _ = own.update(cx, |own, cx| own.wear(cx));
            });
        let bad = self
            .bad
            .then(|| el("p.error").key("look-bad").role("alert").child(bad));
        dialog(PASTE, title)
            .size("small")
            .on_close(close)
            .first(&self.text.focus_handle(cx))
            .child(area(&self.text, label, 5).key("look-text"))
            .children(bad)
            .foot(cancel("Cancel", close))
            .foot(uses)
            .draw(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_and_a_theme_are_told_apart_in_what_is_pasted() {
        let look = pasted("Try this:\n```json\n{\"text\": 15}\n```");
        assert_eq!(look, Some(Pasted::Look(json!({ "text": 15 }))));
        let theme = crate::look::themes::preset("midnight").unwrap().text();
        assert!(matches!(pasted(&theme), Some(Pasted::Theme(_))));
        for text in ["", "A look", "{ \"text\": ", "[1]"] {
            assert_eq!(pasted(text), None, "{text}");
        }
    }

    #[test]
    fn a_look_that_is_pasted_leaves_what_it_does_not_name() {
        let own = Arranged::of(&json!({
            "corners": "soft", "do": {"alerts": false, "enter": "line"}, "keys": {"search": "Ctrl P"},
        }));
        let to = taken_on(&json!({"text": 15}), &own);
        assert_eq!((to.text, to.corners), (15., Arranged::default().corners));
        assert_eq!((&to.acts, &to.keys), (&own.acts, &own.keys));
        let to = taken_on(&json!({"do": {"enter": "send"}}), &own);
        assert!(!to.acts.alerts && to.acts.enter != own.acts.enter);
        assert_eq!(to.keys, own.keys);
    }
}
