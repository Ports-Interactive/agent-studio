//! The tab Context of Usage: all that the agents of a computer are told, in one place (asked for on
//! 2026-12-27: "manage all my claude.mds, projects claude.md, memories and skills in one place"). What a
//! chat of each project starts with, every file in a table, or all of it as a map; each file opened at the
//! side with what it says and how it came to be; and what there is to tidy up, by its reader or by an agent
//! that proposes it. The core finds, counts and changes the files (`context_files`), each computer its own.
mod data;
mod map;
mod opened;
mod proposal;
mod rows;
mod starts;
mod state;
mod table;
#[cfg(test)]
pub mod tests;
mod tidy;
mod web;
mod words;

pub use state::files;
#[cfg(test)]
pub use state::forget;

use super::{column_in, shows, while_shown, wide_in};
use crate::{
    format, frame,
    kit::{El, danger, el, slides, slides_in, tabs, tabs_within},
    model::{HasModel, nav::Awaited},
};
use data::Look;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    Pixels, Render, ScrollHandle, SharedString, Task, Window,
};
use state::{Files, View};
use std::time::Duration;

/// How often it looks whether anything is due to be asked again while it shows.
const EVERY: Duration = Duration::from_millis(1_200);

pub struct ContextView {
    files: Entity<Files>,
    /// Made as it is first looked at, and as its reader left it from then on.
    web: Option<Entity<web::Web>>,
    /// The page shows once what it is about is known, or after a moment.
    awaited: Option<Awaited>,
    _asks: Task<()>,
}

/// Unfolds a part of the page, or folds it.
fn toggle(files: &Entity<Files>, id: &str, cx: &mut App) {
    let id = SharedString::from(id.to_owned());
    files.update(cx, |files, cx| {
        if !files.open.remove(&id) {
            files.open.insert(id);
        }
        cx.notify();
    });
}

impl ContextView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = state::files(cx);
        let nav = cx.model().nav.clone();
        let known = files.read(cx).look(cx).is_some();
        let awaited = (!known).then(|| nav.update(cx, |nav, _| nav.awaits_first()));
        cx.observe(&files, |view: &mut Self, _, cx| {
            view.arrives(cx);
            cx.notify();
        })
        .detach();
        let shown = |cx: &App| shows("context", cx);
        let asks = while_shown(shown, EVERY, Self::turns, window, cx);
        files.update(cx, |files, cx| files.turns(cx));
        Self {
            files,
            web: None,
            awaited,
            _asks: asks,
        }
    }

    /// What the page waited for may have come.
    fn arrives(&mut self, cx: &mut Context<Self>) {
        let files = self.files.read(cx);
        let known = files.at(cx).and_then(|now| files.known(&now));
        let came = known.is_some_and(|known| known.look.is_some() || known.error.is_some());
        if let Some(awaited) = self.awaited.take_if(|_| came) {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.arrived(awaited, cx));
        }
    }

    fn turns(&mut self, cx: &mut Context<Self>) {
        self.files.update(cx, |files, cx| files.turns(cx));
    }

    /// Which computer's it is, how it shows, and what there is to tidy up.
    fn top(&self, window: &mut Window, cx: &mut App) -> El {
        let all = state::computers(cx);
        let now = self.files.read(cx).at(cx).unwrap_or_default();
        let own = self.files.clone();
        let computers = (all.len() > 1).then(|| {
            let list = all
                .into_iter()
                .map(|(id, name)| (id, name, None).into())
                .collect();
            let shows = move |id, _: &mut Window, cx: &mut App| {
                own.update(cx, |files, cx| files.show(id, cx));
            };
            let name = "context/computers";
            tabs_within(name, "Computer", &now, list, shows, window, cx).class("small")
        });
        let files = self.files.read(cx);
        let look = files.look(cx);
        let to_tidy = files.known(&now).map_or(0, |known| known.tidies);
        let reading = look.as_ref().and_then(|look| look.reading.clone());
        let reading = reading.map(|own| {
            let count = |count: usize| format::count(count as i64);
            let says = match own.done < own.of {
                true => format!("Reading {} of {} chats", count(own.done), count(own.of)),
                // The sessions' records come after them, and what Claude Code says it lists.
                false => "Reading\u{2026}".into(),
            };
            el("span.cx-reading").role("status").child(says)
        });
        let views = look.as_ref().map(|_| {
            let list = vec![
                (Some(View::Starts), "Starts".into(), None),
                (Some(View::Table), "Files".into(), None),
                (Some(View::Map), "Map".into(), None),
                (Some(View::Web), "Web".into(), None),
            ];
            let shown = (!files.tidies).then_some(files.view);
            let own = self.files.clone();
            tabs("Shown as", &shown, list, move |view, _, cx| {
                own.update(cx, |files, cx| {
                    if let Some(view) = view {
                        (files.view, files.tidies, files.into) = (view, false, None);
                        cx.notify();
                    }
                });
            })
            .class("small")
        });
        let tidies = look.as_ref().map(|_| {
            let (count, on) = (to_tidy, files.tidies);
            let own = self.files.clone();
            el("button.soft")
                .key("context/tidy")
                .class_if(on, "on")
                .pressed(on)
                .says(format!("To tidy up, {count}"))
                .child("To tidy up")
                .children((count > 0).then(|| el("b").child(count.to_string())))
                .press(move |_, _, cx| {
                    own.update(cx, |files, cx| {
                        (files.tidies, files.proposal) = (!on, None);
                        cx.notify();
                    });
                })
        });
        el("div.cx-top")
            .children(computers)
            .children(reading)
            .child(el("span.gap"))
            .children(views)
            .children(tidies)
    }

    fn drawn(&mut self, wide: Pixels, window: &mut Window, cx: &mut Context<Self>) -> El {
        let own = el("div.ctx").child(self.top(window, cx));
        let files = self.files.clone();
        let now = files.read(cx).at(cx).unwrap_or_default();
        let error = files
            .read(cx)
            .known(&now)
            .and_then(|known| known.error.clone());
        let Some(look) = files.read(cx).look(cx) else {
            return own.child(match error {
                Some(error) => danger(error),
                None => el("p.none").role("status").child("Reading\u{2026}"),
            });
        };
        let (view, tidies, proposal) = {
            let files = files.read(cx);
            (files.view, files.tidies, files.proposal.clone())
        };
        let body = match (tidies, proposal, view) {
            (true, Some(id), _) => proposal::draw(&files, &look, &id, window, cx),
            (true, None, _) => tidy::draw(&files, &look, window, cx),
            (_, _, View::Starts) => starts::draw(&files, &look, window, cx),
            (_, _, View::Table) => table::draw(&files, &look, window, cx),
            (_, _, View::Map) => map::draw(&files, &look, wide.as_f32(), window, cx),
            (_, _, View::Web) => {
                let web = self
                    .web
                    .get_or_insert_with(|| cx.new(|cx| web::Web::new(&files, cx)));
                web::draw(web)
            }
        };
        let drafts = drafts(&files, &look, cx);
        own.children(error.map(danger))
            .children(drafts)
            .children(body)
    }
}

/// The files whose text its reader changed and did not save, where they do not stand at the side: one that is there no
/// more is in no list.
fn drafts(files: &Entity<Files>, look: &Look, cx: &App) -> Option<El> {
    let own = files.read(cx);
    let paths = own.drafts(&own.at(cx)?, cx);
    let each = paths.iter().map(|path| {
        let name = match look.item(path) {
            Some(item) => item.name.clone(),
            None => path.rsplit('/').next().unwrap_or(path).to_owned().into(),
        };
        let (files, path) = (files.clone(), path.clone());
        el("button.link")
            .key(SharedString::from(format!("context/draft/{path}")))
            .title(words::native(&path))
            .child(name)
            .press(move |_, _, cx| files.update(cx, |files, cx| files.opens(&path, None, cx)))
    });
    let each: Vec<El> = each.collect();
    let says = el("span").child("Not saved");
    (!each.is_empty()).then(|| el("div.cx-legend").child(says).children(each))
}

impl Render for ContextView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("usage/context");
        let (wide, measures) = wide_in("usage/context", window, cx);
        let wide = column_in(wide);
        let draw = move |view: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            view.drawn(wide, window, cx)
        };
        let part = slides(
            "usage/context/part",
            "context/part",
            wide,
            0,
            draw,
            window,
            cx,
        );
        el("div")
            .key("context")
            .put(measures)
            .child(el("div.narrow.wide-ish").child(part))
    }
}

/// What stands at the side of the page: a view of its own, which is not drawn again as the page scrolls.
pub struct Beside {
    files: Entity<Files>,
    scroll: ScrollHandle,
    /// What shows, which is scrolled from its beginning.
    of: Option<state::Beside>,
    /// The keyboard goes there with what is opened, and back to what it was opened from.
    focus: FocusHandle,
    before: Option<FocusHandle>,
}

impl Beside {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = state::files(cx);
        cx.observe_in(&files, window, |beside, _, window, cx| {
            beside.follows(window, cx);
        })
        .detach();
        Self {
            scroll: ScrollHandle::new(),
            of: files.read(cx).beside.clone(),
            focus: cx.focus_handle(),
            before: None,
            files,
        }
    }

    /// Another stands there now, or none.
    fn follows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let beside = self.files.read(cx).beside.clone();
        if self.of == beside {
            return;
        }
        let was = std::mem::replace(&mut self.of, beside);
        self.scroll = ScrollHandle::new();
        if !shows("context", cx) {
            return;
        }
        if self.of.is_some() {
            if was.is_none() {
                self.before = window.focused(cx);
            }
            self.focus.focus(window, cx);
        } else if let Some(before) = self.before.take()
            && self.focus.contains_focused(window, cx)
        {
            before.focus(window, cx);
        }
    }

    fn drawn(&mut self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let files = self.files.clone();
        let own = opened::draw(&files, &self.scroll, window, cx);
        own.unwrap_or_else(|| el("aside.panel.cx-side"))
    }
}

/// The file that is open, over the end of the page, where one is.
pub fn side(beside: &Entity<Beside>, window: &mut Window, cx: &mut App) -> Option<El> {
    let files = state::files(cx);
    let stands = files.read(cx).beside.is_some() && files.read(cx).look(cx).is_some();
    if !stands {
        return None;
    }
    let of = (
        window.viewport_size().width.as_f32().to_bits(),
        window.is_maximized(),
        frame::tabbed(window, cx),
    );
    let (part, focus) = beside.update(cx, |beside, cx| {
        let name = "usage/context/side";
        let part = slides_in(name, "context/side/part", of, Beside::drawn, cx);
        (part, beside.focus.clone())
    });
    // What drags the window lies beneath its head.
    Some(
        el("div.panel-box.over.cx-box")
            .key("context/side")
            .occlude()
            .focused_by(&focus)
            .child(part),
    )
}

/// Goes back in what stands at the side, or closes it, as Escape does. Nothing where none stands there.
pub fn escapes(cx: &mut App) -> bool {
    state::files(cx).update(cx, |files, cx| {
        match (&files.beside, files.can_go_back()) {
            (None, _) => return false,
            (_, true) => files.goes_back(cx),
            _ => files.closes(cx),
        }
        true
    })
}

/// Whether the page is to show from its top now, once.
pub fn goes_up(cx: &mut App) -> bool {
    let files = state::files(cx);
    files.read(cx).goes_up && files.update(cx, |files, _| std::mem::take(&mut files.goes_up))
}
