//! What + holds: pictures, templates, commands and files for the message, and how it goes.
use super::{templates, view::Composer};
use crate::{
    comparisons,
    frame::keys::{self, Does},
    history,
    kit::{Child, Item, Press, el, item, menu},
    model::Provider,
    worktrees,
};
use gpui_kit::{App, Entity, Window};

fn entry(name: &'static str, glyph: &str) -> Item {
    item(name).icon(glyph)
}

fn line() -> Child {
    el("hr").into()
}

pub(super) fn open(own: &Entity<Composer>, press: &Press, window: &mut Window, cx: &mut App) {
    let own = own.clone();
    let holds = move |_: &mut Window, cx: &mut App| held(&own, cx);
    menu("plus", press).label("Add").open(holds, window, cx);
}

fn held(own: &Entity<Composer>, cx: &mut App) -> Vec<Child> {
    let composer = own.read(cx);
    let Some(standing) = composer.standing.clone() else {
        return Vec::new();
    };
    let can_compare = composer.can_compare();
    let writes = |text: fn(&str) -> String| {
        let own = own.clone();
        move |window: &mut Window, cx: &mut App| {
            own.update(cx, |composer, cx| composer.rewrite(text, window, cx));
        }
    };
    let place = standing.location.as_ref();
    let names_files = place.is_some_and(|place| place.has_folder())
        && standing.settings.provider != Provider::Gemini;
    let plans = standing.settings.plans();
    // A sub-agent reads what is written and its pictures, and nothing else.
    let talks = standing.talk.is_some();
    let mut all: Vec<Child> = vec![
        entry("Images", "image")
            .keys(if cfg!(target_os = "macos") {
                "\u{2318} V"
            } else {
                "Ctrl V"
            })
            .press(super::pictures::open)
            .into(),
        entry("Templates", "file-text")
            .press(templates::open)
            .into(),
    ];
    if talks {
        return all;
    }
    all.extend([
        entry("Skills and commands", "sparkles")
            .keys("/")
            .press(writes(|held| match held.starts_with('/') {
                true => held.to_owned(),
                false => format!("/{held}"),
            }))
            .into(),
        entry("A file of the project", "files")
            .keys("@")
            .off(!names_files)
            .press(writes(|held| {
                match held.is_empty() || held.ends_with(char::is_whitespace) {
                    true => format!("{held}@"),
                    false => format!("{held} @"),
                }
            }))
            .into(),
        line(),
    ]);
    let mode = own.clone();
    all.push(
        entry("Plan first", "list-checks")
            .on(plans)
            .keys(keys::of(Does::Plan, cx))
            .press(move |_, cx| mode.update(cx, |composer, cx| composer.plan(!plans, cx)))
            .into(),
    );
    if can_compare {
        all.push(
            entry("Compare models", "columns-3")
                .on(comparisons::comparing(cx))
                .press(|_, cx| comparisons::toggle(cx))
                .into(),
        );
    }
    if let Some(chat) = standing.chat.clone() {
        all.push(
            entry("Rewind", "undo-2")
                .off(standing.running.is_some())
                .press(move |_, cx| history::rewind(&chat, None, cx))
                .into(),
        );
    }
    if let Some(apart) = worktrees::apart(cx) {
        all.push(
            entry("Worktree", "folder-git-2")
                .on(apart)
                .press(move |_, cx| worktrees::choose_apart(!apart, cx))
                .into(),
        );
    }
    all
}
