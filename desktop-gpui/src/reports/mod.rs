//! Desktop and viewer Cost / Time reports. Queries, joins and cost attribution live in
//! studio-usage. The shell owns the report worker and the workspace it belongs to.

mod charts;
mod cost;
mod probe;
mod time;
pub(crate) use time::reply_breakdown;
mod ui;

use crate::{
    Instant,
    appearance::*,
    controls::{ButtonKind, command, glyph_button},
};
use gpui_kit::{component::tooltip::Tooltip, prelude::FluentBuilder as _, *};
use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use studio_domain::Chat;
use studio_usage::{
    CommandGroup, CostChoices, CostMeasure, CostRange, CostReport, CostRow, CostSplit, CostUnit,
    DateLabels, DateStyle, FamilyTime, ReplyTime, ReportEvent, TimeFamily, TimePart, TimeReport,
    TimeSlice, TimeSpan, TimeStep, TimedAgent, TimedCall, agent_outcome, axis_ticks, cost_mark,
    cost_text, format_reply_time, makeup_text, measurements_text, normal_mark, normal_text,
    normal_ticks, requests_text, time_mark, time_report_markdown, time_share, time_ticks,
    timed_call_count,
};

use charts::Charts;
use cost::CostPane;
use time::TimePane;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Closed,
    Cost,
    Time,
}

#[derive(Clone)]
pub enum Event {
    Cost {
        id: u64,
        choices: CostChoices,
        plot_width: usize,
    },
    Time {
        id: u64,
        chat: Arc<Chat>,
        reply_id: Option<String>,
    },
    Closed,
    Flash(String),
}

fn ticket() -> u64 {
    // Keep worker responses distinct from synchronization revisions even after reopening.
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    (1 << 63) | (NEXT.fetch_add(1, Ordering::Relaxed) as u64)
}

pub struct Reports {
    page: Page,
    focus: FocusHandle,
    time_close: FocusHandle,
    time_end: FocusHandle,
    previous: Option<FocusHandle>,
    scroll: ScrollHandle,
    width: f32,
    cost: CostPane,
    charts: Charts,
    time: TimePane,
    error: Option<String>,
    open: Instant,
    mark: Option<Rc<dyn Fn(String) -> AnyElement>>,
}

impl EventEmitter<Event> for Reports {}

impl Reports {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            page: Page::Closed,
            focus: cx.focus_handle(),
            time_close: cx.focus_handle(),
            time_end: cx.focus_handle(),
            previous: None,
            scroll: ScrollHandle::new(),
            width: w.fully_visible_bounds().size.width.into(),
            cost: CostPane::default(),
            charts: Charts::new(w, cx),
            time: TimePane::default(),
            error: None,
            open: Instant::now(),
            mark: None,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    fn change(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Closed && page != Page::Closed {
            self.previous = w.focused(cx);
        }
        self.time = TimePane::default();
        self.cost.clear();
        self.charts.clear();
        self.scroll = ScrollHandle::new();
        self.open = Instant::now();
        self.error = None;
        self.page = page;
        if page == Page::Closed {
            if let Some(h) = self.previous.take() {
                h.focus(w, cx);
            }
        } else if page == Page::Time {
            self.time_close.focus(w, cx);
        } else {
            self.focus.focus(w, cx);
        }
        cx.notify();
    }

    pub fn show_cost(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Cost {
            self.change(Page::Cost, w, cx);
        }
        self.refresh(cx);
    }

    pub fn show_time(
        &mut self,
        chat: Arc<Chat>,
        reply_id: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change(Page::Time, w, cx);
        self.time.chat = Some(chat);
        self.time.choose(reply_id, cx);
        self.time.refresh(cx);
    }

    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Closed {
            self.change(Page::Closed, w, cx);
            cx.emit(Event::Closed);
        }
    }

    /// After a successful Sync or account color change. While typing/streaming, collapse
    /// all changes since the last query into a single follow-up for the visible report.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Cost {
            self.cost.refresh(cx);
        }
    }

    /// Supply a replacement for an open time report when its source changes.
    pub fn update_chat(&mut self, chat: Arc<Chat>, cx: &mut Context<Self>) {
        if self
            .time
            .chat
            .as_ref()
            .is_some_and(|old| old.id == chat.id && !Arc::ptr_eq(old, &chat))
        {
            self.time.chat = Some(chat);
            self.time.refresh(cx);
        }
    }

    pub fn accept(&mut self, event: ReportEvent, cx: &mut Context<Self>) {
        match event {
            ReportEvent::Cost { id, report } if self.cost.pending == Some(id) => {
                self.cost.loaded(report, &mut self.charts, cx);
                self.error = None;
            }
            ReportEvent::Time { id, report } if self.time.pending(id) => {
                self.time.outcome(id, None);
                self.time.loaded(id, report, cx);
            }
            ReportEvent::Error { id, message } if self.time.pending(id) => {
                self.time.outcome(id, Some(message));
                self.time.finished(id, cx);
            }
            ReportEvent::Error { id, message } if self.cost.pending == Some(id) => {
                self.cost.finished(id, cx);
                self.error = Some(message);
            }
            _ => return,
        }
        cx.notify();
    }

    fn measure(&self, cx: &Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let last = self.width;
        canvas(
            move |b, w, _| {
                let width = f32::from(b.size.width);
                if width > 0. && (last - width).abs() > 0.2 {
                    w.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |s, cx| {
                            s.width = width;
                            cx.notify()
                        });
                    });
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Time && e.keystroke.key == "tab" {
            let reverse = e.keystroke.modifiers.shift;
            let advance = if reverse {
                Window::focus_prev
            } else {
                Window::focus_next
            };
            advance(w, cx);
            if !self.focus.contains_focused(w, cx) {
                let boundary = if reverse { &self.time_end } else { &self.focus };
                boundary.focus(w, cx);
                advance(w, cx);
                if !self.focus.contains_focused(w, cx) {
                    self.time_close.focus(w, cx)
                }
            }
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if e.keystroke.key == "escape" {
            if self.charts.hide() || self.time.hide() {
                cx.notify()
            } else {
                self.close(w, cx)
            }
            cx.stop_propagation();
            w.prevent_default();
        }
    }

    fn problem(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let message = self.error.as_deref().or(self.time.error())?.to_owned();
        Some(
            row()
                .w_full()
                .flex_none()
                .gap(zoom_px(8.))
                .child(label(message, 13., token("danger")).flex_1().min_w_0())
                .child(
                    command("reports-retry", "Try again", ButtonKind::Secondary)
                        .px(zoom_px(8.))
                        .py(zoom_px(4.))
                        .child("Try again")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.error = None;
                            s.refresh(cx);
                            s.time.retry(cx);
                            cx.notify();
                        })),
                ),
        )
    }
}

impl Render for Reports {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.page {
            Page::Cost => self.cost_page(w, cx),
            Page::Time => self.time_dialog(w, cx),
            Page::Closed => return div().into_any_element(),
        };
        let progress = ui::fade(self.open, 150., w, cx);
        col()
            .id("reports")
            .size_full()
            .relative()
            .min_w_0()
            .min_h_0()
            .font_family(interface_font())
            .text_size(ui_px(12.))
            .text_color(rgb(palette().sub))
            .line_height(ui_px(16.))
            .opacity(progress)
            .track_focus(&self.focus)
            .tab_index(0)
            .tab_stop(false)
            .on_key_down(cx.listener(Self::key))
            .child(self.measure(cx))
            .child(body)
            .when(self.page == Page::Time, |d| {
                d.child(
                    div()
                        .id("time-end")
                        .absolute()
                        .size(px(0.))
                        .track_focus(&self.time_end)
                        .tab_index(0)
                        .tab_stop(false),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::ticket;
    #[test]
    fn view_ids_are_distinct_from_sync_revisions() {
        let a = ticket();
        let b = ticket();
        assert_ne!(a, b);
        for v in [a, b] {
            assert_ne!(v & (1 << 63), 0)
        }
    }
}
