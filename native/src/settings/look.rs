//! How the window looks and what it does, all of which Customize changes: the ways into it, the looks there
//! are, each drawn as a small window in its own colors, and keeping, copying and pasting one.
use super::parts::section;
use crate::{
    frame,
    kit::{
        self, El, area, cancel, dialog, el, go, ib_of, icon, open_dialog, shut_dialog, soft, tell,
    },
    look::{
        self, HasLook, Mine,
        arranged::{Arranged, LOOKS, Paint, SideKind},
        themes::Theme,
        vars,
    },
    model::new_id,
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, Focusable as _, IntoElement, Render,
    SharedString, Task, Window,
    base::input::{InputEvent, TextareaState},
};
use serde_json::{Value, json};
use std::{collections::HashMap, rc::Rc};

/// The values of a look its picture is drawn with.
const DRAWN: [&str; 11] = [
    "--bg",
    "--bg-sidebar",
    "--surface-2",
    "--surface-3",
    "--border-hover",
    "--border-strong",
    "--text-muted",
    "--text-faint",
    "--accent",
    "--accent-strong",
    "--r1",
];

/// A look as its picture has it.
struct Picture {
    own: Arranged,
    values: Vec<(String, String)>,
}

impl Picture {
    fn new(look: &Value, themes: &[Theme], cx: &App) -> Self {
        let own = Arranged::of(look);
        let mode = own.preference().mode(look::mode(cx));
        let mut values = vars::values(&own, mode, themes);
        values.retain(|(name, _)| DRAWN.contains(&name.as_str()));
        Self { own, values }
    }

    /// The look as a small window drawn in its own colors.
    fn draw(&self) -> El {
        let line = |wide: u32| el("b").style(format!("width:{wide}%"));
        let rail = self.own.side.kind == SideKind::Rail;
        let lines = [80, 60, 70, 50].into_iter().enumerate();
        let lines = lines.map(|(at, wide)| line(wide).class_if(at == 0, "a"));
        let side = el("i.lp-side").style(format!("width:{}%", if rail { 9 } else { 27 }));
        let side = side.children((!rail).then_some(lines).into_iter().flatten());
        let main = el("i.lp-main")
            .child(el("b.lp-me"))
            .child(line(78))
            .child(line(58))
            .child(el("b.lp-box").child(el("u")));
        let panel = self
            .own
            .panel
            .open
            .then(|| el("i.lp-panel").children([el("b"), el("b"), el("b")]));
        let whole = el("span.look-pic").class_if(self.own.is_pixels(), "px");
        let values = self.values.iter();
        let whole = values.fold(whole, |whole, (name, value)| whole.own(name, value));
        whole.child(side).child(main).children(panel)
    }
}

/// The looks there are, the reader's own after those the app has.
pub(super) struct Looks {
    pictures: HashMap<String, Rc<Picture>>,
    /// The reader's themes the pictures were made with.
    themes: Rc<Vec<Theme>>,
}

/// Whether the window looks as `look` has it, whatever it does.
fn wears(now: &Arranged, look: &Arranged) -> bool {
    let mut worn = look.clone();
    (worn.acts, worn.keys) = (now.acts.clone(), now.keys.clone());
    worn == *now
}

/// What of the look differs from the app's own, without what the window does.
fn worn(cx: &App) -> Value {
    let mut look = cx.own().kept().unwrap_or_else(|| json!({}));
    if let Some(look) = look.as_object_mut() {
        look.remove("do");
        look.remove("keys");
    }
    look
}

impl Looks {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        let themes = look::themes(cx);
        cx.new(|_| Self {
            pictures: HashMap::new(),
            themes,
        })
    }

    fn picture(&mut self, look: &Value, cx: &App) -> Rc<Picture> {
        let themes = look::themes(cx);
        if !Rc::ptr_eq(&themes, &self.themes) {
            self.pictures.clear();
            self.themes = themes;
        }
        let made = self.pictures.entry(look.to_string());
        let made = made.or_insert_with(|| Rc::new(Picture::new(look, &self.themes, cx)));
        made.clone()
    }

    fn card(&mut self, id: &str, name: &str, look: Value, mine: bool, cx: &App) -> El {
        let picture = self.picture(&look, cx);
        let chosen = wears(&cx.own(), &picture.own);
        let card = el("button.look")
            .key(SharedString::from(format!("look/{id}")))
            .pressed(chosen)
            .child(picture.draw())
            .child(el("span").child(name.to_owned()))
            .press(move |_, _, cx| look::wear(&look, cx));
        let id = id.to_owned();
        let goes = mine.then(|| {
            ib_of("x", 12., "Delete this look")
                .class("look-x")
                .key(SharedString::from(format!("look/{id}/delete")))
                .press(move |_, _, cx| {
                    look::change_mine(cx, |looks| looks.retain(|own| own.id != id));
                })
        });
        el("span.look-box").child(card).children(goes)
    }
}

fn keeps(_: &kit::Press, window: &mut Window, cx: &mut App) {
    let keep = |name: SharedString, _: &mut Window, cx: &mut App| {
        let look = Mine {
            id: new_id().to_string(),
            name: name.to_string(),
            look: worn(cx),
        };
        look::change_mine(cx, |looks| looks.push(look));
        tell(format!("“{name}” is kept."), cx);
        Task::ready(Ok(()))
    };
    kit::name("Keep this look", "Keep")
        .value("My look")
        .ask(keep, window, cx);
}

fn copies(_: &kit::Press, _: &mut Window, cx: &mut App) {
    let text = cx.own().kept().unwrap_or_else(|| json!({})).to_string();
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    tell("Copied.", cx);
}

impl Render for Looks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let customize = el("button.go")
            .key("customize")
            .child(icon("paintbrush", 16.))
            .child("Customize")
            .press(|_, _, cx| frame::customize("", cx));
        let behavior = el("button.soft")
            .key("behavior")
            .child(icon("mouse-pointer-2", 16.))
            .child("Behavior")
            .press(|_, _, cx| frame::customize("do", cx));
        let mut cards: Vec<El> = Vec::new();
        for own in &LOOKS {
            cards.push(self.card(own.id, own.name, (own.own)(), false, cx));
        }
        for own in look::mine(cx).iter() {
            cards.push(self.card(&own.id, &own.name, own.look.clone(), true, cx));
        }
        section("look")
            .child(el("div.acts").child(customize).child(behavior))
            .child(el("h4").child("Looks"))
            .child(el("div.gallery").children(cards))
            .child(
                el("div.acts")
                    .child(soft("Keep this look").key("look-keep").press(keeps))
                    .child(soft("Copy as text").key("look-copy").press(copies))
                    .child(
                        soft("Paste a look")
                            .key("look-paste")
                            .press(|_, window, cx| {
                                Paste::open(window, cx);
                            }),
                    ),
            )
    }
}

const PASTE: &str = "paste-look";

/// Takes a look from text, or a theme, which 1.x copies as text too.
struct Paste {
    text: Entity<TextareaState>,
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
    look.is_object().then_some(Pasted::Look(look))
}

impl Paste {
    fn open(window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let text = cx.new(|cx| TextareaState::new(window, cx));
            cx.subscribe(&text, |own: &mut Self, _, told, cx| {
                if matches!(told, InputEvent::Change) {
                    own.bad = false;
                    cx.notify();
                }
            })
            .detach();
            Self { text, bad: false }
        });
        open_dialog(PASTE, view, window, cx);
    }

    fn wear(&mut self, cx: &mut Context<Self>) {
        match pasted(&self.text.read(cx).value()) {
            None => {
                self.bad = true;
                return cx.notify();
            }
            Some(Pasted::Look(look)) => look::change(cx, |own| *own = Arranged::of(&look)),
            Some(Pasted::Theme(theme)) => {
                let (id, mode) = (theme.id.clone(), theme.mode);
                look::change_themes(cx, |themes| themes.push(*theme));
                look::change(cx, |own| {
                    let paint = Paint {
                        theme: id,
                        ..Paint::default()
                    };
                    match mode {
                        look::Mode::Dark => own.dark = paint,
                        look::Mode::Light => own.light = paint,
                    }
                });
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
        let uses = go("Use it")
            .key("look-use")
            .disabled(empty)
            .press(move |_, _, cx| {
                let _ = own.update(cx, |own, cx| own.wear(cx));
            });
        let bad = self
            .bad
            .then(|| el("p.error").role("alert").child("This is not a look."));
        dialog(PASTE, "Paste a look")
            .size("small")
            .on_close(close)
            .first(&self.text.focus_handle(cx))
            .child(area(&self.text, "Look", 5).key("look-text"))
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
}
