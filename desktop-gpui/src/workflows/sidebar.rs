use super::{Registry, Workflows, registry::dynamic};
use crate::{
    appearance::*,
    controls::{ButtonKind, command, glyph_button},
};
use gpui_kit::{
    component::{
        Sizable as _, Size as ControlSize,
        input::{Input, InputEvent, InputState},
        tooltip::Tooltip,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{ops::Range, sync::Arc, time::Duration};
use studio_workflow::WorkflowSummary;

pub fn sidebar(view: &Entity<Workflows>, cx: &App) -> Entity<Sidebar> {
    view.read(cx).sidebar.clone()
}
pub(super) struct Selected(pub String);
impl EventEmitter<Selected> for Sidebar {}
pub struct Sidebar {
    pub(super) marks: super::probe::Marks,
    source: Arc<Registry>,
    query: Entity<InputState>,
    ids: Vec<String>,
    owner: String,
    scroll: UniformListScrollHandle,
    ticking: bool,
}
pub fn elapsed(at: &str, now: u64) -> String {
    let Ok(stamp) = at.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    let seconds = now.saturating_sub(stamp.as_millisecond().max(0) as u64) / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {}m", seconds / 3600, seconds / 60 % 60)
    }
}
pub fn run_mark(summary: &WorkflowSummary, now: u64) -> AnyElement {
    let p = palette();
    if summary.questions > 0 {
        return icon("message-circle-question-mark", 14., p.orange).into_any_element();
    }
    if summary.status.as_deref() == Some("paused") {
        return icon("pause", 14., p.muted).into_any_element();
    }
    label(
        elapsed(summary.created_at.as_deref().unwrap_or_default(), now),
        11.,
        p.muted,
    )
    .flex_none()
    .into_any_element()
}
impl Sidebar {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("Search workflows"));
        cx.subscribe_in(&query, w, |s, q, e: &InputEvent, _, cx| match e {
            InputEvent::Change => s.filter(cx),
            InputEvent::PressEnter { .. } if !q.read(cx).is_composing() => {
                if let Some(id) = s.ids.first() {
                    cx.emit(Selected(id.clone()))
                }
            }
            _ => {}
        })
        .detach();
        Self {
            marks: super::probe::Marks::default(),
            source: Arc::default(),
            query,
            ids: vec![],
            owner: String::new(),
            scroll: UniformListScrollHandle::new(),
            ticking: false,
        }
    }
    pub fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.focus(w, cx));
    }
    pub fn set_query(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.query
            .update(cx, |q, cx| q.set_value(text.to_owned(), w, cx));
        self.filter(cx);
    }
    pub fn query(&self, cx: &App) -> SharedString {
        self.query.read(cx).value()
    }
    fn filter(&mut self, cx: &mut Context<Self>) {
        self.ids = self.source.search(&self.query(cx));
        self.scroll = UniformListScrollHandle::new();
        cx.notify()
    }
    pub(super) fn update(&mut self, source: Arc<Registry>, owner: String, cx: &mut Context<Self>) {
        self.owner = owner;
        if !Arc::ptr_eq(&self.source, &source) {
            self.source = source;
            self.ids = self.source.search(&self.query(cx));
        }
        cx.notify()
    }
    fn entry(&self, i: usize, now: u64, cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let id = &self.ids[i];
        let source = &self.source;
        let summary = &source.index.summaries[id];
        let current = id == &self.owner;
        let run = if summary.kind == "run" {
            Some(summary)
        } else {
            source
                .live
                .get(id)
                .and_then(|active| source.index.summaries.get(active))
        };
        let icon_key = if dynamic(summary) {
            "target"
        } else {
            "workflow"
        };
        let tint = if current { p.txt } else { p.sub };
        let hint = summary.title.clone();
        let selected = id.clone();
        command(("library", i), summary.title.clone(), ButtonKind::Quiet)
            .children(self.marks.item("item", i))
            .w_full()
            .relative()
            .h(control_px(if touch_controls() { 44. } else { 31. }))
            .justify_start()
            .gap(zoom_px(8.))
            .px(zoom_px(9.))
            .aria_selected(current)
            .when(current, |d| {
                d.bg(rgba(p.active)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top(zoom_px(7.))
                        .bottom(zoom_px(7.))
                        .w(zoom_px(3.))
                        .rounded_full()
                        .bg(rgb(p.accent_strong)),
                )
            })
            .child(icon(
                icon_key,
                13.,
                if current { p.accent_strong } else { p.muted },
            ))
            .child(
                label(summary.title.clone(), 13., tint)
                    .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .truncate()
                    .flex_1()
                    .min_w_0(),
            )
            .when_some(run.filter(|s| s.active()), |d, s| d.child(run_mark(s, now)))
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(Selected(selected.clone()))))
    }
}
impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        let query = self.query(cx);
        if !self.source.active.is_empty() && !self.ticking {
            self.ticking = true;
            cx.spawn(async move |weak, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = weak.update(cx, |s, cx| {
                    s.ticking = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let search = row()
            .relative()
            .children(self.marks.at("search"))
            .w_full()
            .min_h(control_px(if touch_controls() { 44. } else { 32. }))
            .gap(zoom_px(6.))
            .mx_0()
            .px(zoom_px(9.))
            .bg(rgba(token_rgba("input-bg")))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(radius(8.))
            .in_focus(|d| d.border_color(rgb(p.accent_strong)))
            .child(icon("search", 14., p.muted))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.query)
                        .appearance(false)
                        .bordered(false)
                        .with_size(ControlSize::Size(ui_px(13.) / 0.875))
                        .aria_label("Search workflows"),
                ),
            )
            .when(!query.is_empty(), |d| {
                d.child(
                    glyph_button("clear-flow-search", "Clear search", "x").on_click(cx.listener(
                        |s, _, w, cx| {
                            s.set_query("", w, cx);
                            s.focus(w, cx)
                        },
                    )),
                )
            });
        let mut body = col()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .id("workflow-browser")
            .role(Role::TabPanel)
            .aria_label("Workflows");
        if self.ids.is_empty() {
            body = body.child(
                center()
                    .w_full()
                    .py(zoom_px(26.))
                    .gap(zoom_px(8.))
                    .child(icon(
                        if query.is_empty() {
                            "workflow"
                        } else {
                            "search"
                        },
                        15.,
                        p.muted,
                    ))
                    .child(label(
                        if query.is_empty() {
                            "No workflows"
                        } else {
                            "No matches"
                        },
                        13.,
                        p.muted,
                    )),
            )
        } else {
            let now = studio_domain::millis();
            let rows = uniform_list(
                "library-rows",
                self.ids.len(),
                cx.processor(move |s, range: Range<usize>, _, cx| {
                    range.map(|i| s.entry(i, now, cx)).collect()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full();
            body = body
                .child(rows)
                .child(base::Scrollbar::vertical(&self.scroll))
        }
        col()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(zoom_px(10.))
            .px(zoom_px(10.))
            .child(search)
            .child(body)
    }
}
