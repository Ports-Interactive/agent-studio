use super::*;
use ui::{px_of, text_px};

mod body;
mod brief;
pub(crate) use brief::reply_breakdown;
mod calls;
mod rows;
mod timeline;

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;

#[cfg(target_family = "wasm")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost,js_name=copy_theme,catch)]
    async fn write_report(text: &str) -> Result<JsValue, JsValue>;
}

#[derive(Default)]
pub(super) struct TimePane {
    pub chat: Option<Arc<Chat>>,
    pub scope: Option<String>,
    all: Option<Box<TimeReport>>,
    one: Option<Box<TimeReport>>,
    waiting_all: Option<u64>,
    waiting_one: Option<u64>,
    failed_all: Option<String>,
    failed_one: Option<String>,
    dirty: bool,
    pub by_note: bool,
    pub expanded: HashSet<(Option<String>, &'static str)>,
    pub copy_status: &'static str,
    copy_ticket: u64,
    pointer: Option<u64>,
    start: Option<Instant>,
}

impl TimePane {
    pub fn active(&self) -> Option<&TimeReport> {
        if self.scope.is_some() {
            self.one.as_deref()
        } else {
            self.all.as_deref()
        }
    }
    fn list(&self) -> &[ReplyTime] {
        self.all.as_ref().map_or(&[], |r| r.list.as_slice())
    }
    fn position(&self) -> Option<usize> {
        let id = self.scope.as_ref()?;
        self.list().iter().position(|r| r.id == *id)
    }
    fn reset(&mut self) {
        self.pointer = None;
        self.copy_status = "";
        self.copy_ticket = 0;
        self.start = None;
    }
    pub fn hide(&mut self) -> bool {
        self.pointer.take().is_some()
    }
    pub fn choose(&mut self, id: Option<String>, cx: &mut Context<Reports>) {
        self.reset();
        self.scope = id;
        self.waiting_one = None;
        self.failed_one = None;
        self.one = None;
        if self.scope.is_some() {
            self.query(true, cx);
        } else if self.all.is_some() {
            self.start = Some(Instant::now());
        }
    }
    fn query(&mut self, one: bool, cx: &mut Context<Reports>) {
        let Some(chat) = self.chat.clone() else {
            return;
        };
        let id = ticket();
        let reply_id = if one { self.scope.clone() } else { None };
        if one {
            self.waiting_one = Some(id)
        } else {
            self.waiting_all = Some(id)
        }
        cx.emit(Event::Time { id, chat, reply_id })
    }
    pub fn busy(&self) -> bool {
        self.waiting_all.is_some() || self.waiting_one.is_some()
    }
    pub fn pending(&self, id: u64) -> bool {
        self.waiting_one == Some(id) || self.waiting_all == Some(id)
    }
    // The whole-chat index and the active reply are independent requests. A
    // success must not hide the other request's failure and its retry action.
    pub fn outcome(&mut self, id: u64, error: Option<String>) {
        if self.waiting_one == Some(id) {
            self.failed_one = error;
        } else if self.waiting_all == Some(id) {
            self.failed_all = error;
        }
    }
    pub fn error(&self) -> Option<&str> {
        self.failed_one.as_deref().or(self.failed_all.as_deref())
    }
    pub fn retry(&mut self, cx: &mut Context<Reports>) {
        self.failed_all = None;
        self.failed_one = None;
        self.refresh(cx);
    }
    pub fn refresh(&mut self, cx: &mut Context<Reports>) {
        if self.chat.is_none() {
            return;
        }
        if self.busy() {
            if self.waiting_all.is_none() && self.all.is_none() {
                self.query(false, cx)
            } else {
                self.dirty = true
            }
            return;
        }
        self.query(false, cx);
        if self.scope.is_some() {
            self.query(true, cx)
        }
    }
    pub fn finished(&mut self, id: u64, cx: &mut Context<Reports>) {
        if self.waiting_all == Some(id) {
            self.waiting_all = None
        }
        if self.waiting_one == Some(id) {
            self.waiting_one = None
        }
        if !self.busy() && std::mem::take(&mut self.dirty) {
            self.refresh(cx)
        }
    }
    pub fn loaded(&mut self, id: u64, mut report: Box<TimeReport>, cx: &mut Context<Reports>) {
        // Notes are ranked independently of the canonical execution order of the plan.
        report.notes.sort_by_key(|n| std::cmp::Reverse(n.ms));
        if self.waiting_all == Some(id) {
            self.all = Some(report);
            if self.scope.is_some() && self.position().is_none() {
                self.choose(None, cx)
            }
        } else {
            self.one = Some(report);
        }
        if self.start.is_none() && self.active().is_some() {
            self.start = Some(Instant::now())
        }
        self.finished(id, cx);
    }
}

fn inactive(d: Stateful<Div>) -> Stateful<Div> {
    d.tab_stop(false)
        .cursor_default()
        .opacity(0.46)
        .aria_description("Unavailable")
}

fn ratio(n: u64, total: u64) -> f32 {
    (n as f64 / total.max(1) as f64).min(1.) as f32
}

fn color(f: TimeFamily) -> u32 {
    token(match f {
        TimeFamily::Model => "time-model",
        TimeFamily::Work => "time-work",
        TimeFamily::Hold => "time-hold",
        TimeFamily::Overhead => "time-overhead",
        TimeFamily::Unknown => "time-unknown",
    })
}
fn dot(f: TimeFamily) -> Div {
    div()
        .flex_none()
        .size(zoom_px(8.))
        .rounded_full()
        .bg(rgb(color(f)))
}

impl Reports {
    fn time_scope(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.time.scope != id {
            self.error = None;
            self.time.choose(id, cx);
            self.scroll.set_offset(Point::default());
            cx.notify();
        }
    }
    fn report_copied(&mut self, id: u64, ok: bool, cx: &mut Context<Self>) {
        if id != self.time.copy_ticket {
            return;
        }
        self.time.copy_status = if ok { "Copied" } else { "Not copied" };
        cx.notify();
        let timer = cx.background_executor().timer(Duration::from_millis(1500));
        cx.spawn(async move |weak, cx| {
            timer.await;
            let _ = weak.update(cx, |s, cx| {
                if id == s.time.copy_ticket {
                    s.time.copy_status = "";
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn copy_time(&mut self, cx: &mut Context<Self>) {
        let Some((r, chat)) = self.time.active().zip(self.time.chat.as_ref()) else {
            return;
        };
        if !r.has_details() {
            return;
        }
        let scope = if self.time.scope.is_none() {
            "Whole chat"
        } else {
            "This response"
        };
        let text = time_report_markdown(r, &chat.title, scope, Some(20));
        let id = ticket();
        self.time.copy_ticket = id;
        #[cfg(not(target_family = "wasm"))]
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.report_copied(id, true, cx);
        }
        #[cfg(target_family = "wasm")]
        cx.spawn(async move |weak, cx| {
            let ok = write_report(&text).await.is_ok();
            let _ = weak.update(cx, |s, cx| s.report_copied(id, ok, cx));
        })
        .detach();
    }
    fn time_header(&self, phone: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let copied = self.time.copy_status;
        let name = if copied.is_empty() {
            "Copy report"
        } else {
            copied
        };
        let chat = self
            .time
            .chat
            .as_ref()
            .map(|chat| chat.title.clone())
            .unwrap_or_default();
        let copy = command("time-copy", name, ButtonKind::Secondary)
            .relative()
            .flex_none()
            .gap(zoom_px(6.))
            .px(zoom_px(10.))
            .py(zoom_px(5.))
            .rounded(radius(6.))
            .text_size(ui_px(12.))
            .line_height(ui_px(16.))
            .text_color(rgb(p.sub))
            .child(icon(
                if copied == "Copied" { "check" } else { "copy" },
                13.,
                p.sub,
            ))
            .child(name)
            .children(self.at("copy"));
        let ready = self.time.active().is_some_and(TimeReport::has_details);
        row()
            .flex_none()
            .w_full()
            .gap(zoom_px(10.))
            .pt(zoom_px(if phone { 14. } else { 18. }))
            .pb(zoom_px(if phone { 10. } else { 12. }))
            .pl(zoom_px(if phone { 16. } else { 24. }))
            .pr(zoom_px(if phone { 12. } else { 20. }))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(zoom_px(2.))
                    .child(ui::small(chat).truncate())
                    .child(title("Time report", 18., p.txt).line_height(ui_px(23.))),
            )
            .child(if ready {
                copy.on_click(cx.listener(|s, _, _, cx| s.copy_time(cx)))
            } else {
                inactive(copy)
            })
            .child(
                command("time-close", "Close time report", ButtonKind::Quiet)
                    .relative()
                    .flex_none()
                    .size(control_px(32.))
                    .track_focus(&self.time_close)
                    .child(icon("x", 20., p.muted))
                    .children(self.at("close"))
                    .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
            )
    }
    fn stepper(&self, i: usize, cx: &Context<Self>) -> Div {
        let list = self.time.list();
        let previous = i.checked_sub(1).and_then(|i| list.get(i));
        let later = list.get(i + 1);
        let nav = |name: &'static str, earlier: bool, reply: Option<&ReplyTime>| {
            let key = if earlier { "earlier" } else { "later" };
            let d = glyph_button(
                key,
                name,
                if earlier {
                    "chevron-left"
                } else {
                    "chevron-right"
                },
            )
            .relative()
            .size(control_px(30.))
            .children(self.at(key));
            if let Some(reply) = reply {
                let id = reply.id.clone();
                d.on_click(cx.listener(move |s, _, _, cx| s.time_scope(Some(id.clone()), cx)))
            } else {
                inactive(d)
            }
        };
        let p = palette();
        let label_text = list[i].label.clone();
        row()
            .flex_1()
            .flex_basis(ui_px(240.))
            .min_w_0()
            .gap(zoom_px(4.))
            .child(nav("Earlier response", true, previous))
            .child(label(format!("{} of {}", i + 1, list.len()), 12., p.muted).flex_none())
            .child(ui::tip(
                "time-request",
                label_text.clone(),
                label(label_text, 12., p.txt).min_w_0().flex_1().truncate(),
            ))
            .child(nav("Later response", false, later))
    }
    fn tabs(&self, phone: bool, cx: &Context<Self>) -> Div {
        let whole = self.time.scope.is_none();
        let all = ui::toggle("time-all", "Whole chat", whole, false)
            .role(Role::Tab)
            .aria_selected(whole)
            .children(self.at("whole"))
            .on_click(cx.listener(|s, _, _, cx| s.time_scope(None, cx)));
        let one = ui::toggle("time-one", "One response", !whole, false)
            .role(Role::Tab)
            .aria_selected(!whole)
            .children(self.at("one"));
        let one = if let Some(last) = self.time.list().last() {
            let id = last.id.clone();
            one.on_click(cx.listener(move |s, _, _, cx| s.time_scope(Some(id.clone()), cx)))
        } else {
            inactive(one)
        };
        let tabs = ui::toggles("Time report scope")
            .role(Role::TabList)
            .child(all)
            .child(one)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let next = match e.keystroke.key.as_str() {
                    "left" | "home" => None,
                    "right" | "end" => s.time.list().last().map(|r| r.id.clone()),
                    _ => return,
                };
                s.time_scope(next, cx);
                w.prevent_default();
                cx.stop_propagation();
            }));
        row()
            .w_full()
            .flex_wrap()
            .gap_x(zoom_px(14.))
            .gap_y(zoom_px(8.))
            .flex_none()
            .px(zoom_px(if phone { 16. } else { 24. }))
            .pb(zoom_px(if phone { 12. } else { 14. }))
            .border_b_1()
            .border_color(rgba(token_rgba("border")))
            .child(tabs)
            .children(self.time.position().map(|i| self.stepper(i, cx)))
    }

    pub(super) fn time_dialog(&self, w: &mut Window, cx: &Context<Self>) -> AnyElement {
        let p = palette();
        let bounds = w.fully_visible_bounds().size;
        let (width, height) = (f32::from(bounds.width), f32::from(bounds.height));
        let phone = width <= px_of(640.);
        let width = if phone {
            width
        } else {
            (width - px_of(32.)).min(text_px(940.).max(px_of(940.)))
        };
        let height = if phone {
            height
        } else {
            (height * 0.92).min(text_px(980.).max(px_of(980.)))
        };
        let body_width = width - if phone { px_of(32.) } else { px_of(48.) + 2. };
        let header = self.time_header(phone, cx);
        let tabs = self.tabs(phone, cx);
        let backdrop = div()
            .id("reports-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .on_click(cx.listener(|s, _, w, cx| {
                s.close(w, cx);
                cx.stop_propagation();
            }));
        let frame = col()
            .id("time-dialog")
            .role(Role::Dialog)
            .aria_label("Time report")
            .tab_group()
            .relative()
            .occlude()
            .bg(rgb(p.overlay))
            .w(px(width))
            .max_h(px(height))
            .min_h_0()
            .overflow_hidden()
            .when(phone, |d| d.h(px(height)))
            .when(!phone, |d| {
                d.rounded(radius(16.))
                    .shadow_lg()
                    .border_1()
                    .border_color(rgba(token_rgba("border-strong")))
            })
            .children(self.at("time"))
            .child(header)
            .child(tabs)
            .children(self.problem(cx));
        let frame = if let Some(r) = self.time.active() {
            let progress = self.time.start.map_or(1., |s| ui::fade(s, 240., w, cx));
            let body = self.time_body(r, body_width, phone, progress, w, cx);
            let scroll = div()
                .id("time-scroll")
                .role(Role::TabPanel)
                .w_full()
                .min_h_0()
                .flex_shrink(1.)
                .track_scroll(&self.scroll)
                .overflow_y_scroll()
                .when(phone, |d| d.h_full())
                .child(body);
            frame.child(
                col()
                    .relative()
                    .min_h_0()
                    .flex_shrink(1.)
                    .w_full()
                    .when(phone, |d| d.flex_1())
                    .child(scroll)
                    .child(base::Scrollbar::vertical(&self.scroll)),
            )
        } else {
            frame.when(self.time.error().is_none(), |d| d.child(ui::busy(cx)))
        };
        center()
            .size_full()
            .relative()
            .child(backdrop)
            .child(frame)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::TimePane;
    #[test]
    fn a_missing_time_response_retains_its_retry_when_the_other_result_arrives() {
        let mut pane = TimePane {
            waiting_one: Some(5),
            waiting_all: Some(6),
            ..Default::default()
        };
        pane.outcome(5, Some("No response".into()));
        pane.outcome(6, None);
        assert_eq!(pane.error(), Some("No response"));
        pane.outcome(6, Some("No list".into()));
        pane.outcome(5, None);
        assert_eq!(pane.error(), Some("No list"));
        pane.outcome(4, None);
        assert_eq!(pane.error(), Some("No list"));
        pane.outcome(6, None);
        assert_eq!(pane.error(), None);
    }
}
