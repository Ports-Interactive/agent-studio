//! The page Usage: what each account has left of its limits, what everything cost, where the time went,
//! what this computer is at and what its agents are told. One shows at a time, and each stays as it was left.
mod computer;
pub mod context;
mod limits;
#[cfg(test)]
mod tests;
pub mod time;

pub use limits::{limit_cards, purses, read_all};

use super::cost::page::CostPage;
use crate::{
    frame,
    kit::{self, el, scrolled_by, tabs, tabs_within},
    model::{HasModel, Place},
    ui::{container_width_of, draws},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _,
    IntoElement, KeyDownEvent, Pixels, Render, ScrollHandle, SharedString, Task, Window, point, px,
};
use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

pub const PAGES: [(&str, &str); 5] = [
    ("limits", "Limits"),
    ("costs", "Costs"),
    ("time", "Time"),
    ("computer", "Computer"),
    ("context", "Context"),
];

/// What a page keeps at its sides, and how wide what it holds is at most (`.page`, `.wide-ish`).
const SIDES: f32 = 40.;
const MOST: f32 = 880.;

pub struct UsagePage {
    /// Those that were shown, each with how far it is scrolled.
    shown: HashMap<&'static str, (AnyView, ScrollHandle)>,
    /// What stands at the side of Context.
    beside: Option<Entity<context::Beside>>,
}

/// Whether the page `name` of Usage is what the window shows.
pub fn shows(name: &str, cx: &App) -> bool {
    let nav = cx.model().nav.read(cx);
    *nav.place() == Place::Usage && nav.page(&Place::Usage) == name
}

/// Has the view do `act` at once as `shows` begins to answer yes and as the window comes to the front,
/// and each `every` while it does in a window that can be seen.
pub fn while_shown<T: 'static>(
    shows: fn(&App) -> bool,
    every: Duration,
    act: fn(&mut T, &mut Context<T>),
    window: &mut Window,
    cx: &mut Context<T>,
) -> Task<()> {
    let model = cx.model().clone();
    let shown = Rc::new(Cell::new(shows(cx)));
    let look = move |view: &mut T, cx: &mut Context<T>| {
        let was = shown.replace(shows(cx));
        if shown.get() && !was {
            act(view, cx);
        }
    };
    cx.observe(&model.nav, move |view, _, cx| look(view, cx))
        .detach();
    cx.observe_window_activation(window, move |view, window, cx| {
        if window.is_window_active() && shows(cx) {
            act(view, cx);
        }
    })
    .detach();
    cx.spawn_in(window, async move |view, cx| {
        loop {
            cx.background_executor().timer(every).await;
            let looked = view.update_in(cx, |view, window, cx| {
                if window.is_visible() && shows(cx) {
                    act(view, cx);
                }
            });
            if looked.is_err() {
                break;
            }
        }
    })
}

/// How wide what a page holds is, with what measures it as it is laid out.
pub fn wide_in(
    id: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> (Pixels, impl IntoElement + use<>) {
    let expected = px(frame::page_wide(window, cx) - SIDES);
    container_width_of(&ElementId::from(id), expected, window, cx)
}

/// How wide the column in the middle of a page is that holds `wide`.
pub fn column_in(wide: Pixels) -> Pixels {
    wide.min(px(MOST))
}

/// The page, as the window goes to it.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| UsagePage::new(window, cx)).into()
}

/// The window goes to a page of it again: what that shows is asked for before it does, as when it is made.
pub fn comes_back(page: &AnyView, window: &mut Window, cx: &mut App) {
    if let Ok(page) = page.clone().downcast::<UsagePage>() {
        page.update(cx, |page, cx| drop(page.view(window, cx)));
    }
}

impl UsagePage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (nav, mut shown) = (cx.model().nav.clone(), Self::now(cx));
        cx.observe(&nav, move |_, _, cx| {
            let before = std::mem::replace(&mut shown, Self::now(cx));
            if shown != before {
                cx.notify();
            }
        })
        .detach();
        let mut page = Self {
            shown: HashMap::new(),
            beside: None,
        };
        // What it shows first asks for that at once.
        page.view(window, cx);
        page
    }

    fn now(cx: &App) -> &'static str {
        let chosen = cx.model().nav.read(cx).page(&Place::Usage);
        let known = PAGES.iter().find(|(id, _)| *id == chosen.as_ref());
        known.map_or("limits", |(id, _)| id)
    }

    /// What stands at the side of Context, made as that shows for the first time.
    fn beside(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<context::Beside> {
        if let Some(own) = &self.beside {
            return own.clone();
        }
        let files = context::files(cx);
        cx.observe(&files, |_, _, cx| cx.notify()).detach();
        let own = cx.new(|cx| context::Beside::new(window, cx));
        self.beside = Some(own.clone());
        own
    }

    /// The page that shows, made as it does for the first time.
    fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyView, ScrollHandle) {
        let now = Self::now(cx);
        let known = self.shown.entry(now).or_insert_with(|| {
            let view: AnyView = match now {
                "costs" => CostPage::new(window, cx).into(),
                "time" => cx.new(|cx| time::TimeView::new(window, cx)).into(),
                "computer" => cx.new(|cx| computer::ComputerView::new(window, cx)).into(),
                "context" => cx.new(|cx| context::ContextView::new(window, cx)).into(),
                _ => cx.new(|cx| limits::LimitsView::new(window, cx)).into(),
            };
            (view, ScrollHandle::new())
        });
        known.clone()
    }
}

impl Render for UsagePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("usage");
        let now = Self::now(cx);
        let (view, scroll) = self.view(window, cx);
        let list = PAGES.map(|(id, name)| kit::Tab::from((id, name.into(), None)));
        let show = |page, _: &mut Window, cx: &mut App| frame::go_usage(page, cx);
        let choose = tabs_within("usage/tabs", "Usage", &now, list.into(), show, window, cx);
        let does = vec![choose, el("span.gap")];
        let beside = (now == "context").then(|| self.beside(window, cx));
        let side = beside.and_then(|beside| context::side(&beside, window, cx));
        if now == "context" && context::goes_up(cx) {
            scroll.set_offset(point(px(0.), px(0.)));
        }
        let glyph = Some("chart-column");
        // What lies over the end of the head ends with the window's own buttons itself.
        let head = match side.is_some() {
            true => frame::page_head_beneath("Usage", glyph, does, window, cx),
            false => frame::page_head("Usage", glyph, does, window, cx),
        };
        let page = el("div.page")
            .key(SharedString::from(format!("usage/{now}/page")))
            .put(view);
        let scrolls = SharedString::from(format!("usage/{now}/scroll"));
        el("div.view")
            .key("usage")
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let leaves = event.keystroke.key == "escape" && !crate::ui::typing(window);
                if now == "context" && leaves && context::escapes(cx) {
                    cx.stop_propagation();
                }
            })
            .child(head)
            .child(scrolled_by(scrolls, &scroll, page, window, cx))
            .children(side)
    }
}

/// The periods Costs and Time are read over, which both share.
pub fn periods(cx: &App) -> kit::El {
    use super::{cost::period::Range, state};
    let chosen = state::held(cx).map(|usage| usage.read(cx).choices.range);
    let list = Range::ALL.map(|range| (range, SharedString::from(range.name()), None));
    tabs(
        "Period",
        &chosen.unwrap_or_default(),
        list.into(),
        |range, _, cx| {
            state::state(cx).update(cx, |usage, cx| {
                usage.choices.range = range;
                cx.notify();
            });
        },
    )
    .class("small")
}
