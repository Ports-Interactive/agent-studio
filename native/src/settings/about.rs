//! Which version runs, and what each release changed (changelog.rs).
use super::{
    changelog::{self, Release},
    parts::{alert, first, section},
};
use crate::{
    format::{self, Look},
    identity::{PRODUCT_NAME, VERSION},
    kit::{El, el, icon, rich, soft},
    sidebar::brand,
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window};
use std::{collections::HashMap, rc::Rc};

/// How many releases show until the rest are asked for.
const FIRST: usize = 5;

pub(super) struct About {
    /// None while the changelog is read.
    releases: Option<Rc<Vec<Release>>>,
    all: bool,
    /// The releases the reader opened or closed, by their version.
    open: HashMap<SharedString, bool>,
}

impl About {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let read = cx.background_spawn(async { changelog::read() });
            first(cx, read, |card: &mut Self, releases, _| {
                card.releases = Some(Rc::new(releases));
            });
            Self {
                releases: None,
                all: false,
                open: HashMap::new(),
            }
        })
    }

    /// The release open at first: the one that runs, or the newest where this build is not listed.
    fn first_open(releases: &[Release]) -> Option<&SharedString> {
        let mut versions = releases.iter().map(|release| &release.version);
        versions
            .find(|version| **version == VERSION)
            .or(releases.first().map(|release| &release.version))
    }

    fn release(&self, release: &Release, open_first: bool, cx: &Context<Self>) -> El {
        let version = release.version.clone();
        let open = self.open.get(&version).copied().unwrap_or(open_first);
        let day = format::parse(&format!("{}T12:00:00Z", release.date));
        let day = day
            .map(|at| format::time(at, Look::Date))
            .unwrap_or_default();
        let current = version == VERSION;
        let says = if current {
            "Current".to_owned()
        } else {
            day.clone()
        };
        let named = if current {
            format!("{version}, Current, {day}")
        } else {
            format!("{version}, {day}")
        };
        let (own, toggled) = (cx.weak_entity(), version.clone());
        let heading = el("button.file-sum")
            .key(SharedString::from(format!("release/{version}")))
            .expanded(open)
            .says(named)
            .title(day)
            .child(
                icon("chevron-right", 13.)
                    .class("turn")
                    .class_if(open, "down"),
            )
            .child(el("span").child(version))
            .child(el("small").child(says))
            .press(move |_, _, cx| {
                let _ = own.update(cx, |card, cx| {
                    card.open.insert(toggled.clone(), !open);
                    cx.notify();
                });
            });
        let file = el("div.file").class_if(open, "open").child(heading);
        file.children(open.then(|| body(release)).into_iter().flatten())
    }
}

/// What a release changed, in its groups.
fn body(release: &Release) -> Vec<El> {
    let mut said = Vec::new();
    if !release.summary.is_empty() {
        said.push(el("p.first").children(rich(&release.summary)));
    }
    for group in &release.groups {
        said.push(el("p.first").child(el("b").child(group.title.clone())));
        let changes = group
            .changes
            .iter()
            .map(|change| el("li").children(rich(change)));
        said.push(el("ul.news").children(changes));
    }
    said
}

impl Render for About {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = el("div.about")
            .child(brand(40.))
            .child(el("b").child(format!("{PRODUCT_NAME} {VERSION}")));
        let section = section("about").child(title);
        let Some(releases) = self.releases.clone() else {
            return section;
        };
        if releases.is_empty() {
            return section.child(alert("The changelog could not be loaded."));
        }
        let first_open = Self::first_open(&releases).cloned();
        let count = if self.all { releases.len() } else { FIRST };
        let rows: Vec<El> = releases
            .iter()
            .take(count)
            .map(|release| self.release(release, Some(&release.version) == first_open.as_ref(), cx))
            .collect();
        let rest = (releases.len() > FIRST).then(|| {
            let label = match self.all {
                true => "Show fewer".to_owned(),
                false => format!("Show all {}", releases.len()),
            };
            let own = cx.weak_entity();
            let more = soft(label)
                .class("small")
                .key("rest")
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |card, cx| {
                        card.all = !card.all;
                        cx.notify();
                    });
                });
            el("div.acts").child(more)
        });
        section.children(rows).children(rest)
    }
}
