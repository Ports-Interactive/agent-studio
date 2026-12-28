//! A file as a list has it, and lists that show a part of what they hold until more is asked for.
use super::{
    data::{Item, Loads, Look},
    state::{Beside, Column, Files},
    words::{self, icon_of, size, spark, used_cell, used_says},
};
use crate::{
    kit::{El, el, icon},
    model::HasModel,
};
use gpui_kit::{App, Entity, SharedString};
use std::cmp::Ordering;

/// What a row shows beside its name.
#[derive(Clone, Copy, Default)]
pub struct Shows {
    /// Which project it is for.
    pub project: bool,
    /// Without what a narrow column has no room for.
    pub slim: bool,
    /// What it is about, below its name.
    pub about: bool,
}

pub fn row(files: &Entity<Files>, look: &Look, item: &Item, shows: Shows, cx: &App) -> El {
    let now = cx.now() / 1000;
    let on = files.read(cx).beside == Some(Beside::File(item.path.clone()));
    let project = shows.project.then(|| words::of(item, look));
    let mut says = vec![item.name.to_string()];
    says.extend(project.as_ref().map(|name| name.to_string()));
    says.push(used_says(item, look.counted, now));
    says.push(words::tokens(item.size()));
    let about = item.about.clone().filter(|_| shows.about);
    let name = el("span")
        .child(item.name.clone())
        .children(project.map(|name| el("em").child(name)));
    let bars = !shows.slim && item.loads != Loads::Start && !item.used.weeks.is_empty();
    let (own, path) = (files.clone(), item.path.clone());
    el("button.cx-row")
        .key(SharedString::from(format!("context/{}", item.path)))
        .class_if(on, "on")
        .class_if(item.off.is_some(), "off")
        .says(says.join(", "))
        .child(icon(icon_of(item.kind), 15.))
        .child(
            el("span.name")
                .child(name)
                .children(about.map(|about| el("small").child(about))),
        )
        .children(bars.then(|| spark(&item.used.weeks)))
        .child(used_cell(item, look.counted, now))
        .child(el("span.cx-size").child(size(item.size())))
        .press(move |_, _, cx| {
            own.update(cx, |files, cx| {
                let from = files
                    .beside
                    .clone()
                    .filter(|own| matches!(own, Beside::Some { .. }));
                files.opens(&path, from, cx);
            });
        })
}

/// What tells which of two files comes first in a list sorted by `column`, the largest or the last first.
pub fn by(column: Column, a: &Item, b: &Item, look: &Look) -> Ordering {
    let name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
    let writer = |item: &Item| item.writer.as_ref().map(|own| own.title.to_lowercase());
    let own = match column {
        Column::Name => name(),
        Column::Project => words::of(a, look)
            .to_lowercase()
            .cmp(&words::of(b, look).to_lowercase()),
        Column::Size => a.size().cmp(&b.size()),
        Column::Loads => words::loaded(a.loads).cmp(words::loaded(b.loads)),
        Column::Used => a.used.chats.cmp(&b.used.chats),
        Column::Last => a.used.last.cmp(&b.used.last),
        Column::Writer => writer(a).cmp(&writer(b)),
    };
    own.then_with(name)
}

/// How many of a list show: `few` at first, and as many as its reader asked for since.
pub fn shown(files: &Files, id: &str, few: usize) -> usize {
    files.shown.get(id).copied().unwrap_or(few)
}

/// The button that has more of a list show, where it holds more.
pub fn more(
    files: &Entity<Files>,
    id: &str,
    (shown, all): (usize, usize),
    by: usize,
    what: &str,
) -> Option<El> {
    let left = all.checked_sub(shown).filter(|left| *left > 0)?;
    let (own, id) = (files.clone(), SharedString::from(id.to_owned()));
    let says = format!("Show {} more{what}", left.min(by));
    Some(
        el("button.cx-more")
            .key(SharedString::from(format!("context/more/{id}")))
            .child(says)
            .press(move |_, _, cx| {
                own.update(cx, |files, cx| {
                    files.shown.insert(id.clone(), shown + by);
                    cx.notify();
                });
            }),
    )
}

/// Files in a list, `few` of them at first.
pub fn list(
    files: &Entity<Files>,
    look: &Look,
    id: &str,
    (items, few): (&[&Item], usize),
    shows: Shows,
    cx: &App,
) -> Vec<El> {
    let count = shown(files.read(cx), id, few);
    let rows = items
        .iter()
        .take(count)
        .map(|item| row(files, look, item, shows, cx));
    let own = el("div.cx-list").children(rows.collect::<Vec<_>>());
    let more = more(files, id, (count.min(items.len()), items.len()), 50, "");
    [Some(own), more].into_iter().flatten().collect()
}
