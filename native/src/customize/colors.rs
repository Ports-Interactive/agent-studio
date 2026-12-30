//! The themes, those of the app and the reader's own, and the colors of the one that shows: each can be
//! changed, by itself or all of them further apart, and what came of it be kept as a theme.
use super::{
    choices::{MORE_WELLS, WELLS},
    draw::choice,
    looks::{add_theme, paste},
};
use crate::{
    kit::{self, El, el, ib_of, icon, menu, slider, soft, tell},
    look::{
        self, Mode,
        arranged::{Arranged, Paint, Shade},
        colors::{ACCENTS, Rgb},
        themes::{PRESETS, Theme, default_theme},
    },
    model::new_id,
    ui,
};
use gpui_kit::{App, IntoElement as _, SharedString, Task, Window, px};
use std::{cell::Cell, rc::Rc};

/// The theme the look has for `mode` as it is, without the reader's changes to it.
fn first(own: &Arranged, mode: Mode, themes: &[Theme]) -> Theme {
    let bare = Arranged {
        dark: Paint::of(own.dark.theme.clone()),
        light: Paint::of(own.light.theme.clone()),
        ..Arranged::default()
    };
    bare.theme(mode, themes)
}

/// What a theme is called where there is little room.
fn short(name: &str) -> &str {
    let whole = ["Dark", "Light", "Mocha", "Latte"]
        .into_iter()
        .find_map(|end| name.strip_suffix(end)?.strip_suffix(' '));
    whole
        .filter(|name| name.chars().count() >= 9)
        .unwrap_or(name)
}

/// The themes for the dark, for the light, or for both under System.
pub(super) fn themes(name: &'static str, cx: &mut App) -> Vec<El> {
    let own = look::chosen(cx);
    match own.mode {
        Shade::System => vec![
            of_mode(&own, Mode::Dark, "In the dark", cx),
            of_mode(&own, Mode::Light, "In the light", cx),
        ],
        Shade::Dark => vec![of_mode(&own, Mode::Dark, name, cx)],
        Shade::Light => vec![of_mode(&own, Mode::Light, name, cx)],
    }
}

fn of_mode(own: &Arranged, mode: Mode, name: &'static str, cx: &mut App) -> El {
    let mine = look::themes(cx);
    let paint = own.paint(mode);
    let shown = first(own, mode, &mine).id;
    let card = |theme: &Theme, is_mine: bool| {
        let on = theme.id == shown;
        let color = |name: &str| {
            let own = theme.colors.get(name).unwrap_or(theme.colors.background);
            own.hex()
        };
        let swatch = el("span.swatch")
            .style(format!("background:{}", color("background")))
            .own("--ink", color("text"))
            .own("--acc", color("accent"))
            .own("--sb", color("sidebar"))
            .children([el("i"), el("i"), el("i")]);
        let changed = if on && paint.is_changed() { " *" } else { "" };
        let (id, goes) = (theme.id.clone(), theme.clone());
        let button = el("button")
            .key(SharedString::from(format!("theme/{}", theme.id)))
            .pressed(on)
            .child(swatch)
            .child(
                el("span")
                    .title(theme.name.clone())
                    .child(format!("{}{changed}", short(&theme.name))),
            )
            .press(move |_, _, cx| {
                look::change(cx, |own| *own.paint_mut(mode) = Paint::of(id.clone()));
            });
        let away = is_mine.then(|| {
            ib_of("x", 12., "Delete this theme")
                .class("look-x")
                .key(SharedString::from(format!("theme/{}/delete", theme.id)))
                .press(move |_, _, cx| {
                    // It lies on the theme, which is not what is pressed.
                    cx.stop_propagation();
                    forget(&goes, cx);
                })
        });
        el("span.look-box").child(button).children(away)
    };
    let presets = PRESETS
        .iter()
        .filter(|theme| theme.mode == mode)
        .map(|theme| card(theme, false));
    let own = mine
        .iter()
        .filter(|theme| theme.mode == mode)
        .map(|theme| card(theme, true));
    let cards: Vec<El> = presets.chain(own).collect();
    choice(name).child(el("div.themes").children(cards))
}

/// Deletes a theme of the reader's own, which can be taken back.
fn forget(theme: &Theme, cx: &mut App) {
    let (id, mode) = (theme.id.clone(), theme.mode);
    let known = look::themes(cx);
    let Some(at) = known.iter().position(|own| own.id == id) else {
        return;
    };
    // Its colors that were changed go with it, and come back with it.
    let paint = look::chosen(cx).paint(mode).clone();
    let paint = Some(paint).filter(|paint| paint.theme == id);
    let shows = paint.is_some();
    look::change_as_one(cx, |cx| {
        look::change_themes(cx, |themes| themes.retain(|own| own.id != id));
        if shows {
            look::change(cx, |own| {
                *own.paint_mut(mode) = Paint::of(default_theme(mode))
            });
        }
    });
    let says = format!("\u{201c}{}\u{201d} is gone.", theme.name);
    let gone = theme.clone();
    let back = move |cx: &mut App| {
        look::change_as_one(cx, |cx| {
            look::change_themes(cx, |themes| {
                if themes.iter().all(|own| own.id != gone.id) {
                    themes.insert(at.min(themes.len()), gone.clone());
                }
            });
            // Unless something else was chosen since.
            let now = look::chosen(cx);
            if let Some(paint) = &paint
                && *now.paint(mode) == Paint::of(default_theme(mode))
            {
                look::change(cx, |own| own.paint_mut(mode).clone_from(paint));
            }
        });
    };
    kit::tell_undo(says, look::way_back(back, cx), cx);
}

/// One color: what it is now, changed where that is pressed. One that was changed can go back.
fn well(id: &'static str, name: &'static str, cx: &mut App) -> El {
    let (own, mode) = (look::chosen(cx), look::mode(cx));
    let shown = own
        .theme(mode, &look::themes(cx))
        .look()
        .shown
        .get(id)
        .copied();
    let now = shown.unwrap_or(Rgb::new(136., 136., 136.));
    let changed = own.paint(mode).colors.contains_key(id);
    let key = |part: &str| SharedString::from(format!("color/{id}{part}"));
    let back = changed.then(|| {
        let own = ib_of("rotate-ccw", 13., "As the theme has it").key(key("/back"));
        own.press(move |_, _, cx| {
            look::change(cx, |own| _ = own.paint_mut(mode).colors.remove(id));
        })
    });
    let label = el("label")
        .key(key(""))
        .role("button")
        .says(format!("{name}, {}", now.hex()))
        .child(el("i").style(format!("background:{}", now.hex())))
        .child(el("span").child(name).child(el("small").child(now.hex())))
        .press(move |press, window, cx| {
            // All that is chosen until it closes is one step to take back.
            let began: Rc<Cell<bool>> = Rc::default();
            let holds = move |_: &mut Window, cx: &mut App| {
                let own = look::chosen(cx).theme(mode, &look::themes(cx)).look();
                let now = own.shown.get(id).copied().unwrap_or(now);
                let began = began.clone();
                let picks = ui::color_body("picked", name, now, move |to, _, cx| {
                    if !began.replace(true) {
                        look::begin(cx);
                    }
                    look::drift(cx, |own| {
                        own.paint_mut(mode).colors.insert(id.into(), to.to_owned());
                    });
                });
                vec![kit::Child::Any(picks.into_any_element())]
            };
            menu("color", press)
                .label(name)
                .ends()
                .wide(px(264.))
                .open(holds, window, cx);
        });
    el("div.well").child(label).children(back)
}

pub(super) fn wells(name: &'static str, cx: &mut App) -> El {
    let mode = look::mode(cx);
    let now = look::chosen(cx).paint(mode).colors.get("accent").cloned();
    let all: Vec<El> = WELLS.iter().map(|(id, name)| well(id, name, cx)).collect();
    let dots = ACCENTS.iter().map(|(name, colors)| {
        let color = colors[usize::from(mode == Mode::Light)];
        let name = if color == "#33363d" { "Ink" } else { name };
        el("button")
            .key(SharedString::from(format!("accent/{name}")))
            .title(name)
            .says(name)
            .pressed(now.as_deref() == Some(color))
            .style(format!("background:{color}"))
            .press(move |_, _, cx| {
                look::change(cx, |own| {
                    own.paint_mut(mode)
                        .colors
                        .insert("accent".into(), color.into());
                });
            })
    });
    choice(name)
        .child(el("div.wells").children(all))
        .child(el("div.dots").children(dots))
}

pub(super) fn more(cx: &mut App) -> Vec<El> {
    let groups = MORE_WELLS.iter().map(|(name, wells)| {
        let all: Vec<El> = wells.iter().map(|(id, name)| well(id, name, cx)).collect();
        choice(name).child(el("div.wells").children(all))
    });
    groups.collect()
}

pub(super) fn contrast(name: &'static str, window: &mut Window, cx: &mut App) -> El {
    let mode = look::mode(cx);
    let now = look::chosen(cx).paint(mode).contrast;
    let says = match now {
        0. => "Normal".to_owned(),
        now => format!(
            "{}{}%",
            if now > 0. { "+" } else { "\u{2212}" },
            (now.abs() * 100.).round()
        ),
    };
    let put = move |to: f64, cx: &mut App| {
        look::drift(cx, |own| own.paint_mut(mode).contrast = to);
    };
    let range = [-1., 1., 0.1];
    el("label.slide")
        .child(el("span").child(name).child(el("b").child(says)))
        .child(slider("choice/contrast", name, now, range, put, window, cx))
}

/// What a theme would be called that is made of `name`.
fn my(name: &str) -> String {
    format!("My {}", name.strip_prefix("My ").unwrap_or(name))
}

/// Keeps the colors that show as the theme `name` of the reader's own.
fn keep(name: &str, mode: Mode, cx: &mut App) {
    let own = look::chosen(cx);
    let theme = own.theme(mode, &look::themes(cx));
    let from = first(&own, mode, &look::themes(cx));
    let from = from.from.clone().unwrap_or(from.id);
    let kept = Theme {
        id: new_id().to_string(),
        name: name.to_owned(),
        from: Some(from),
        ..theme
    };
    add_theme(kept, cx);
}

/// Has the reader's own theme `id` be what shows now.
fn save(id: &str, mode: Mode, cx: &mut App) {
    let now = look::chosen(cx).theme(mode, &look::themes(cx));
    let mut name = String::new();
    look::change_as_one(cx, |cx| {
        look::change_themes(cx, |themes| {
            if let Some(own) = themes.iter_mut().find(|own| own.id == id) {
                (own.colors, own.contrast) = (now.colors, now.contrast);
                name.clone_from(&own.name);
            }
        });
        look::change(cx, |own| *own.paint_mut(mode) = Paint::of(id));
    });
    tell(format!("\u{201c}{name}\u{201d} is saved."), cx);
}

/// What can be done with the theme that shows.
pub(super) fn acts(cx: &mut App) -> El {
    let (own, mode) = (look::chosen(cx), look::mode(cx));
    let mine = look::themes(cx);
    let base = first(&own, mode, &mine);
    let is_mine = mine.iter().any(|own| own.id == base.id);
    let changed = own.paint(mode).is_changed();
    let small = |own: El, key: &'static str| own.class("small").key(key);
    let mut all: Vec<El> = Vec::new();
    if changed {
        if is_mine {
            let id = base.id.clone();
            let own = small(kit::go(format!("Save {}", base.name)), "theme-save");
            all.push(own.press(move |_, _, cx| save(&id, mode, cx)));
        }
        let names = my(&base.name);
        let keeps = match is_mine {
            true => soft("Save as another"),
            false => kit::go("Keep as a theme"),
        };
        all.push(small(keeps, "theme-keep").press(move |_, window, cx| {
            let run = move |name: SharedString, _: &mut Window, cx: &mut App| {
                keep(&name, mode, cx);
                Task::ready(Ok(()))
            };
            kit::name("Keep as a theme", "Keep")
                .value(names.clone())
                .ask(run, window, cx);
        }));
        let back = small(soft(format!("Back to {}", base.name)), "theme-back");
        all.push(back.press(move |_, _, cx| {
            look::change(cx, |own| {
                let theme = own.paint(mode).theme.clone();
                *own.paint_mut(mode) = Paint::of(theme);
            });
        }));
    } else if is_mine {
        let (id, name) = (base.id.clone(), base.name.clone());
        let own = el("button.soft").child(icon("pencil", 13.)).child("Rename");
        all.push(small(own, "theme-rename").press(move |_, window, cx| {
            let id = id.clone();
            let run = move |name: SharedString, _: &mut Window, cx: &mut App| {
                look::change_themes(cx, |themes| {
                    if let Some(own) = themes.iter_mut().find(|own| own.id == id) {
                        own.name = name.to_string();
                    }
                });
                Task::ready(Ok(()))
            };
            kit::name("Rename the theme", "Rename")
                .value(name.clone())
                .ask(run, window, cx);
        }));
    }
    let copies = el("button.soft")
        .child(icon("copy", 13.))
        .child("Copy as text");
    all.push(small(copies, "theme-copy").press(move |_, _, cx| {
        let own = look::chosen(cx);
        let themes = look::themes(cx);
        let mut theme = own.theme(mode, &themes);
        if own.paint(mode).is_changed() {
            theme.name = my(&first(&own, mode, &themes).name);
        }
        kit::copy(theme.text(), cx);
    }));
    let brings = el("button.soft").child(icon("import", 13.)).child("Import");
    all.push(small(brings, "theme-import").press(|_, window, cx| paste(true, window, cx)));
    el("div.theme-acts").children(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_goes_without_what_its_mode_says() {
        assert_eq!(short("Catppuccin Mocha"), "Catppuccin");
        assert_eq!(short("Gruvbox Dark"), "Gruvbox Dark");
        assert_eq!(short("GitHub Dark"), "GitHub Dark");
        assert_eq!(my("Nord"), "My Nord");
        assert_eq!(my("My Nord"), "My Nord");
    }
}
