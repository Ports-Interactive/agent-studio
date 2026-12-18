//! Run history is a virtualized, variable-height list. Only the currently
//! open run owns interview entities. Expensive source chats are requested for
//! live agents and references that actually enter the viewport.
use super::*;
use crate::appearance::title as heading;
use gpui_kit::base::SelectableText;
use history::{Entry, Source};
use interview::{Response, Target};
use labels::{join, local_time, nonempty, string};
use studio_workflow::{RunQuestion, question_request};

pub(super) struct Data {
    pub run: WorkflowRun,
    pub open: Arc<OpenDoc>,
    pub entries: Vec<Entry>,
    by_card: HashMap<String, Vec<usize>>,
}
impl Data {
    pub fn new(run: WorkflowRun, open: Arc<OpenDoc>) -> Self {
        let entries = history::timeline(&run, &open.events);
        let mut by_card: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, item) in entries.iter().enumerate() {
            if let Some(id) = &item.card {
                by_card.entry(id.clone()).or_default().push(index)
            }
        }
        Self {
            run,
            open,
            entries,
            by_card,
        }
    }
    fn count(&self, filter: Option<&str>) -> usize {
        filter.map_or(self.entries.len(), |id| {
            self.by_card.get(id).map_or(0, Vec::len)
        })
    }
    fn get(&self, filter: Option<&str>, i: usize) -> Option<(usize, &Entry)> {
        let index = if let Some(key) = filter {
            *self.by_card.get(key)?.get(i)?
        } else {
            i
        };
        Some((index, self.entries.get(index)?))
    }
}
enum Waiting {
    Confirmation(usize),
    Form(String),
    Agent(String, String),
}
pub(super) struct Playback {
    pub sync: bool,
    pub redraw_pending: bool,
    pub scroll: ListState,
    pub unavailable: HashSet<String>,
    pub deciding: HashSet<String>,
    waiting: Vec<Waiting>,
    forms: HashMap<String, Entity<Interview>>,
    opened: HashSet<String>,
    expanded: HashSet<String>,
    filter: Option<String>,
    notes: bool,
    seen: u64,
    at: ScrollHandle,
    tick: Option<Task<()>>,
}
impl Default for Playback {
    fn default() -> Self {
        let scroll = ListState::new(0, ListAlignment::Top, ui_px(280.));
        scroll.set_follow_mode(FollowMode::Tail);
        Self {
            scroll,
            sync: true,
            redraw_pending: false,
            unavailable: HashSet::new(),
            deciding: HashSet::new(),
            waiting: vec![],
            forms: HashMap::new(),
            opened: HashSet::new(),
            expanded: HashSet::new(),
            filter: None,
            notes: false,
            seen: 0,
            at: ScrollHandle::new(),
            tick: None,
        }
    }
}
impl Playback {
    pub fn hide(&self, cx: &mut App) {
        for e in self.forms.values() {
            e.update(cx, |v, cx| v.close(cx))
        }
    }
    fn count(&mut self, total: usize, filter: Option<&str>) {
        let before = self.scroll.item_count();
        if self.filter.as_deref() != filter {
            self.filter = filter.map(str::to_owned);
            self.scroll.reset(total);
            self.scroll.scroll_to_end()
        } else if total != before {
            let follow = before == 0 || self.scroll.is_following_tail();
            self.scroll
                .splice(total.min(before)..before, total.saturating_sub(before));
            if follow {
                self.scroll.scroll_to_end()
            }
        }
    }
    fn ensure_form(
        &mut self,
        key: String,
        target: Target,
        request: Value,
        marks: &probe::Marks,
        w: &mut Window,
        cx: &mut Context<Workflows>,
    ) {
        self.waiting.push(Waiting::Form(key.clone()));
        if let Some(existing) = self.forms.get(&key) {
            existing.update(cx, |v, cx| v.set_request(target, request, w, cx));
            return;
        }
        let in_workflow = matches!(target, Target::Workflow { .. });
        let form = cx.new(|cx| {
            marks
                .form(Interview::new(target, request, w, cx))
                .motion(!cx.reduce_motion())
                .track_parent(self.at.clone())
        });
        cx.subscribe_in(&form, w, move |s, form, response: &Response, _, cx| {
            let ticket = response.ticket();
            if s.playback.forms.get(&key) != Some(form) || !form.read(cx).current(ticket) {
                return;
            }
            if in_workflow {
                if let Response::AnswerChat {
                    ticket,
                    answers,
                    skipped,
                } = response
                    && s.page.id == ticket.run_id
                    && s.data.as_ref().is_some_and(|d| {
                        d.run.active()
                            && d.run
                                .questions
                                .iter()
                                .any(|q| q.id == ticket.request_id && q.status == "pending")
                    })
                {
                    let action = WorkflowAction::Answer {
                        id: s.page.id.clone(),
                        request_id: ticket.request_id.clone(),
                        answers: answers.clone(),
                        skipped: *skipped,
                    };
                    s.issue(
                        s.page.id.clone(),
                        action,
                        Pending::Answer(form.downgrade(), ticket.clone()),
                        cx,
                    )
                }
            } else {
                cx.emit(Event::Interview {
                    form: form.downgrade(),
                    response: response.clone(),
                });
            }
        })
        .detach();
        if let Some(Waiting::Form(id)) = self.waiting.last() {
            self.forms.insert(id.clone(), form);
        }
    }
    fn sync(
        &mut self,
        data: &Data,
        chats: &HashMap<String, Arc<Chat>>,
        marks: &probe::Marks,
        w: &mut Window,
        cx: &mut Context<Workflows>,
    ) {
        self.sync = false;
        self.waiting.clear();
        for (index, q) in data
            .run
            .questions
            .iter()
            .enumerate()
            .filter(|(_, q)| q.status == "pending")
        {
            if q.confirm.is_some() {
                self.waiting.push(Waiting::Confirmation(index));
            } else {
                let target = if data.run.active() {
                    Target::workflow(&data.open.doc.id)
                } else {
                    Target::History
                };
                self.ensure_form(
                    format!("run:{}", q.id),
                    target,
                    question_request(q),
                    marks,
                    w,
                    cx,
                );
            }
        }
        let mut seen = HashSet::new();
        for agent in data
            .run
            .agents
            .iter()
            .filter(|a| matches!(a.status.as_str(), "running" | "waiting"))
        {
            if !seen.insert(&agent.conversation_id) {
                continue;
            }
            let Some(chat) = chats.get(&agent.conversation_id) else {
                continue;
            };
            let Some(reply) = chat.messages.last().filter(|m| m.running()) else {
                continue;
            };
            let Some(run) = reply.run_id.as_deref() else {
                continue;
            };
            let connection = reply
                .settings
                .as_ref()
                .and_then(|s| s.connection_id.as_deref())
                .or(chat.settings.connection_id.as_deref());
            let target = Target::chat(&chat.id, run, connection);
            let mut named = false;
            for kind in ["questions", "elicitations"] {
                let Some(values) = reply.extra.get(kind).and_then(Value::as_array) else {
                    continue;
                };
                for q in values.iter().filter(|q| q["status"] == "pending") {
                    if !named {
                        self.waiting.push(Waiting::Agent(
                            chat.id.clone(),
                            nonempty(&agent.title, &chat.title).to_owned(),
                        ));
                        named = true;
                    }
                    let key = format!("{}:{run}:{kind}:{}", chat.id, string(&q["id"]));
                    self.ensure_form(key, target.clone(), q.clone(), marks, w, cx);
                }
            }
        }
        let left: HashSet<_> = self
            .waiting
            .iter()
            .filter_map(|s| {
                if let Waiting::Form(id) = s {
                    Some(id)
                } else {
                    None
                }
            })
            .collect();
        self.forms.retain(|k, v| {
            if left.contains(k) {
                true
            } else {
                v.update(cx, |v, cx| v.close(cx));
                false
            }
        });
    }
}
fn span(start: &str, end: Option<&str>) -> String {
    let now = end
        .and_then(|e| e.parse::<jiff::Timestamp>().ok())
        .map_or_else(millis, |t| t.as_millisecond().max(0) as u64);
    elapsed(start, now)
}
fn heading_bar(name: &str) -> Div {
    row()
        .w_full()
        .gap(zoom_px(8.))
        .child(heading(name.to_owned(), 13., palette().txt))
        .child(fill_space())
}
impl Workflows {
    pub(super) fn update_playback(
        &mut self,
        data: Arc<Data>,
        _first: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self.current().map_or(0, |s| s.questions).max(
            data.run
                .questions
                .iter()
                .filter(|q| q.status == "pending")
                .count() as u64,
        );
        if pending > self.playback.seen && !matches!(self.page.pane, Pane::History(_)) {
            self.panel(Pane::History(None), cx);
        }
        self.playback.seen = pending;
        self.playback.deciding.retain(|id| {
            data.run
                .questions
                .iter()
                .any(|q| q.id == *id && q.status == "pending")
        });
        for agent in data
            .run
            .agents
            .iter()
            .filter(|a| matches!(a.status.as_str(), "running" | "waiting"))
        {
            self.need_chat(&agent.conversation_id, cx);
        }
        self.playback.sync(&data, &self.chats, &self.marks, w, cx);
        self.playback.scroll.remeasure();
        self.live_tick(cx);
    }
    fn live_tick(&mut self, cx: &mut Context<Self>) {
        if self.playback.tick.is_some() || !self.data.as_ref().is_some_and(|d| d.run.active()) {
            return;
        }
        let timer = cx.background_executor().timer(Duration::from_secs(1));
        self.playback.tick = Some(cx.spawn(async move |weak, cx| {
            timer.await;
            let _ = weak.update(cx, |s, cx| {
                s.playback.tick = None;
                if std::mem::take(&mut s.playback.redraw_pending) {
                    s.redraw(false, cx);
                }
                s.live_tick(cx);
                if matches!(s.page.pane, Pane::History(_)) {
                    cx.notify()
                }
            });
        }));
    }
    fn decision(&self, q: &RunQuestion, active: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let Some(confirm) = &q.confirm else {
            return div();
        };
        let question = q.questions.first().unwrap_or(&Value::Null);
        let caption = string(&question["header"]);
        let mut buttons = row().justify_end().gap(zoom_px(8.)).flex_wrap();
        for (text, kind) in [
            (&confirm.reject, ButtonKind::Secondary),
            (&confirm.approve, ButtonKind::Primary),
        ] {
            let id = q.id.clone();
            let choice = text.clone();
            let unique = SharedString::from(format!("decision-{}-{kind:?}", id));
            let button = text_button(unique, text.clone(), kind).children(self.marks.at(
                if matches!(kind, ButtonKind::Primary) {
                    "approve"
                } else {
                    "reject"
                },
            ));
            buttons = buttons.child(if !active || self.playback.deciding.contains(&id) {
                inert(button)
            } else {
                button.on_click(cx.listener(move |s, _, _, cx| {
                    if s.playback.deciding.insert(id.clone()) {
                        let answers = vec![json!({"id":"answer","values":[choice]})];
                        s.issue(
                            s.page.id.clone(),
                            WorkflowAction::Answer {
                                id: s.page.id.clone(),
                                request_id: id.clone(),
                                answers,
                                skipped: false,
                            },
                            Pending::Decision(id.clone()),
                            cx,
                        );
                    }
                }))
            });
        }
        col()
            .w_full()
            .p(zoom_px(12.))
            .gap(zoom_px(8.))
            .rounded(radius(10.))
            .border_1()
            .border_color(rgb(p.strong))
            .bg(rgb(p.layer))
            .when(!caption.is_empty(), |d| {
                d.child(heading(caption.to_owned(), 13., p.txt))
            })
            .child(label(
                string(&question["question"]).to_owned(),
                14.,
                p.prose,
            ))
            .child(buttons)
    }
    fn waiting(&self, data: &Data, cx: &Context<Self>) -> Option<Stateful<Div>> {
        if self.playback.waiting.is_empty() {
            return None;
        }
        let mut body = col().w_full().gap(zoom_px(9.)).p(zoom_px(10.));
        for item in &self.playback.waiting {
            match item {
                Waiting::Form(key) => {
                    if let Some(form) = self.playback.forms.get(key) {
                        body = body.child(form.clone())
                    }
                }
                Waiting::Agent(id, name) => {
                    let key = id.clone();
                    body =
                        body.child(
                            heading_bar(name).child(
                                glyph_button(
                                    SharedString::from(format!("asks-{key}")),
                                    "Open chat",
                                    "message-square",
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, cx| cx.emit(Event::OpenChat(key.clone())),
                                )),
                            ),
                        );
                }
                Waiting::Confirmation(i) => {
                    if let Some(q) = data.run.questions.get(*i) {
                        body = body.child(self.decision(q, data.run.active(), cx))
                    }
                }
            }
        }
        Some(
            col()
                .id("workflow-waiting")
                .role(Role::Group)
                .aria_label("Waiting for you")
                .relative()
                .w_full()
                // A typical three-option question with free text and actions
                // fills most of a short desktop panel as well as a phone.
                // Keep the remaining history independently scrollable.
                .max_h(relative(0.8))
                .flex_none()
                .border_b_1()
                .border_color(rgb(palette().line))
                .child(
                    div()
                        .id("workflow-response-scroll")
                        .w_full()
                        .min_h_0()
                        .track_scroll(&self.playback.at)
                        .overflow_y_scroll()
                        .child(body),
                )
                .child(base::Scrollbar::vertical(&self.playback.at)),
        )
    }
    pub(super) fn history_panel(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let data = self.data.clone()?;
        if self.playback.sync {
            self.playback.sync(&data, &self.chats, &self.marks, w, cx);
        }
        let p = palette();
        let filter = self.page.pane.selected();
        self.playback.count(1 + data.count(filter), filter);
        let mut header = heading_bar("History")
            .px(zoom_px(12.))
            .py(zoom_px(8.))
            .flex_none();
        if let Some(key) = filter {
            let name = data
                .run
                .graph
                .nodes
                .iter()
                .find(|n| n.id == key)
                .map(|n| n.label())
                .or_else(|| {
                    data.run
                        .tasks
                        .iter()
                        .find(|t| key.strip_prefix("task:") == Some(&t.id))
                        .map(|t| t.title.as_str())
                })
                .unwrap_or("All steps");
            header = header.child(
                command(
                    "clear-filter",
                    "Clear history filter",
                    ButtonKind::Secondary,
                )
                .gap(zoom_px(5.))
                .min_h(control_px(28.))
                .px(zoom_px(7.))
                .child(label(name.to_owned(), 12., p.sub).truncate())
                .child(icon("x", 13., p.sub))
                .on_click(cx.listener(|s, _, _, cx| s.panel(Pane::History(None), cx))),
            );
        }
        let header = header.child(
            glyph_button("close-history", "Close the history", "x")
                .children(self.marks.at("close-history"))
                .on_click(cx.listener(|s, _, _, cx| s.panel(Pane::Closed, cx))),
        );
        let entity = cx.entity();
        let rows = gpui_kit::list(self.playback.scroll.clone(), move |index, _, cx| {
            entity.update(cx, |s, cx| s.history_row(index, cx).into_any_element())
        })
        .size_full();
        let history = div()
            .relative()
            .min_h_0()
            .w_full()
            .flex_1()
            .child(rows)
            .child(base::Scrollbar::vertical(&self.playback.scroll));
        Some(
            col()
                .size_full()
                .min_h_0()
                .overflow_hidden()
                .bg(rgb(p.sheet))
                .rounded(radius(11.))
                .border_1()
                .border_color(rgb(p.line))
                .child(header)
                .child(rule())
                .children(self.waiting(&data, cx))
                .child(history)
                .into_any_element(),
        )
    }
    fn history_row(&mut self, index: usize, cx: &mut Context<Self>) -> Div {
        let Some(data) = self.data.clone() else {
            return div();
        };
        if index == 0 {
            return self.overview(&data, cx);
        }
        let Some((number, entry)) = data.get(self.page.pane.selected(), index - 1) else {
            return div();
        };
        let p = palette();
        let expanded = self.playback.opened.contains(&entry.id);
        let id = entry.id.clone();
        let card = entry.card.clone();
        let entry_time = local_time(&entry.at, millis(), self.catalog.timezone());
        if let Some(step) = entry.activation(&data.run) {
            for output in [step.input.as_ref(), step.output.as_ref()]
                .into_iter()
                .flatten()
            {
                if let Some(reference) = &output.reference {
                    self.need_chat(&reference.conversation_id, cx);
                }
            }
        }
        if expanded && let Some(chat) = entry.chat.as_deref() {
            self.need_chat(chat, cx);
        }
        let detail = entry.line(&data.run, |id| self.chats.get(id).map(AsRef::as_ref));
        let mut description = col().min_w_0().flex_1().gap(zoom_px(2.)).child(
            row()
                .gap(zoom_px(5.))
                .child(icon(glyph(&entry.icon), 13., p.sub))
                .child(
                    label(entry.title.clone(), 13., p.txt)
                        .font_weight(FontWeight::MEDIUM)
                        .min_w_0()
                        .truncate(),
                )
                .when_some(entry.item, |d, item| {
                    d.child(label(format!("Item {item}"), 11., p.muted))
                })
                .when(entry.again > 0, |d| d.child(label("Again", 11., p.muted))),
        );
        if !detail.is_empty() {
            description = description.child(label(detail.into_owned(), 12., p.sub).truncate());
        }
        let button = command(("timeline", number), entry.title.clone(), ButtonKind::Quiet)
            .w_full()
            .aria_expanded(expanded)
            .gap(zoom_px(7.))
            .p(zoom_px(8.))
            .justify_start()
            .child(
                label((number + 1).to_string(), 11., p.muted)
                    .min_w(ui_px(20.))
                    .flex_none(),
            )
            .child(description)
            .child(label(entry_time, 11., p.muted).flex_none())
            .child(ui::status_mark(
                entry.state,
                control_px(14.),
                !cx.reduce_motion(),
            ))
            .child(icon(
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
                p.muted,
            ))
            .on_click(cx.listener(move |s, _, _, cx| {
                if !s.playback.opened.remove(&id) {
                    s.playback.opened.insert(id.clone());
                }
                s.surface.update(cx, |surface, cx| {
                    surface.highlight(card.as_deref(), true, cx)
                });
                s.playback.scroll.remeasure();
                cx.notify();
            }));
        let mut body = col().w_full().px(zoom_px(7.)).pb(zoom_px(4.)).child(button);
        if expanded {
            body = body.child(self.details(&data, entry, cx))
        }
        body
    }
    fn long(&self, id: String, text: &str, goal: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let limit = if goal { 240 } else { 600 };
        let long = text.chars().nth(limit).is_some() || goal && text.lines().nth(4).is_some();
        let expanded = self.playback.expanded.contains(&id);
        let visible = if !long || expanded {
            text.to_owned()
        } else {
            let short = text.chars().take(limit).collect::<String>();
            let part = if goal {
                short.lines().take(4).collect::<Vec<_>>().join("\n")
            } else {
                short
            };
            format!("{part}…")
        };
        let body = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .text_color(rgb(p.prose))
            .text_size(ui_px(13.))
            .line_height(ui_px(19.))
            .child(SelectableText::new(
                SharedString::from(format!("history-body-{id}")),
                visible,
            ));
        if !long {
            return body;
        }
        body.child(
            text_button(
                SharedString::from(format!("show-{id}")),
                if expanded { "Show less" } else { "Show more" },
                ButtonKind::Quiet,
            )
            .self_start()
            .on_click(cx.listener(move |s, _, _, cx| {
                if !s.playback.expanded.remove(&id) {
                    s.playback.expanded.insert(id.clone());
                }
                s.playback.scroll.remeasure();
                cx.notify()
            })),
        )
    }
    fn overview(&self, data: &Data, cx: &Context<Self>) -> Div {
        let run = &data.run;
        let p = palette();
        let mut body = col().gap(zoom_px(9.)).w_full().min_w_0().p(zoom_px(13.));
        if let Some(mission) = &run.mission {
            body = body.child(self.long("goal".into(), &mission.text, true, cx));
        }
        for (i, (name, value)) in run.inputs.iter().enumerate() {
            body = body.child(fields::group(
                name,
                self.long(format!("input-{i}"), value, false, cx),
            ));
        }
        if !run.active()
            && let Some(output) = &run.output
            && !output.is_empty()
        {
            body = body.child(heading("Result", 13., p.txt)).child(self.long(
                "output".into(),
                output,
                false,
                cx,
            ));
        }
        let start = local_time(&run.started_at, millis(), self.catalog.timezone());
        let duration = span(&run.started_at, run.ended_at.as_deref());
        let driver = dialog::driver_summary(&self.catalog, &run.driver);
        let mut meta = row().w_full().gap(zoom_px(7.)).child(
            label(
                join([start.as_str(), duration.as_str(), driver.as_str()]),
                12.,
                p.muted,
            )
            .flex_1()
            .min_w_0(),
        );
        if run.active() && self.catalog.drivers().next().is_some() {
            meta = meta.child(
                glyph_button("run-driver", "Where it runs", "laptop").on_click(cx.listener(
                    |s, _, w, cx| {
                        if let Some(data) = &s.data {
                            s.dialog(Dialog::RunDriver(data.run.driver.clone()), w, cx)
                        }
                    },
                )),
            );
        }
        body = body.child(meta);
        let notes = run.notes.iter().filter(|n| n.deleted != Some(true));
        let count = notes.clone().count();
        if run.mode == "dynamic" || count > 0 {
            body = body.child(
                row()
                    .child(
                        command("notes", "Notes", ButtonKind::Quiet)
                            .children(self.marks.at("notes"))
                            .min_h(controls::button_height())
                            .gap(zoom_px(6.))
                            .aria_expanded(self.playback.notes)
                            .child(icon(
                                if self.playback.notes {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                13.,
                                p.muted,
                            ))
                            .child(icon("sticky-note", 14., p.sub))
                            .child(heading("Notes", 13., p.txt))
                            .when(count > 0, |d| {
                                d.child(label(count.to_string(), 12., p.muted))
                            })
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.playback.notes = !s.playback.notes;
                                s.playback.scroll.remeasure();
                                cx.notify()
                            })),
                    )
                    .child(fill_space())
                    .child(
                        glyph_button("add-note", "New note", "plus").on_click(cx.listener(
                            |s, _, w, cx| {
                                s.dialog(
                                    Dialog::Note {
                                        id: None,
                                        title: String::new(),
                                        text: String::new(),
                                    },
                                    w,
                                    cx,
                                )
                            },
                        )),
                    ),
            );
            if self.playback.notes {
                for (i, note) in notes.enumerate() {
                    let id = note.id.clone();
                    let erase = id.clone();
                    let meta = row()
                        .gap(zoom_px(5.))
                        .child(
                            heading(nonempty(&note.title, "Note").to_owned(), 13., p.txt)
                                .flex_1()
                                .min_w_0()
                                .truncate(),
                        )
                        .child(label(
                            local_time(&note.updated_at, millis(), self.catalog.timezone()),
                            11.,
                            p.muted,
                        ))
                        .child(
                            glyph_button(("edit-note", i), "Edit note", "pencil").on_click(
                                cx.listener(move |s, _, w, cx| {
                                    if let Some(n) = s
                                        .data
                                        .as_ref()
                                        .and_then(|d| d.run.notes.iter().find(|n| n.id == id))
                                    {
                                        s.dialog(
                                            Dialog::Note {
                                                id: Some(id.clone()),
                                                title: n.title.clone(),
                                                text: n.text.clone(),
                                            },
                                            w,
                                            cx,
                                        )
                                    }
                                }),
                            ),
                        )
                        .child(
                            glyph_button(("delete-note", i), "Delete note", "trash").on_click(
                                cx.listener(move |s, _, w, cx| {
                                    s.dialog(Dialog::EraseNote(erase.clone()), w, cx)
                                }),
                            ),
                        );
                    body = body.child(
                        col()
                            .rounded(radius(7.))
                            .bg(rgb(p.layer))
                            .p(zoom_px(9.))
                            .child(meta)
                            .child(self.long(format!("note-{}", note.id), &note.text, false, cx)),
                    );
                }
            }
        }
        if data.count(self.page.pane.selected()) == 0 {
            body = body.child(label(
                if self.page.pane.selected().is_some() {
                    "No history for this step."
                } else {
                    "No history yet."
                },
                13.,
                p.muted,
            ));
        }
        body.child(rule())
    }
    fn details(&self, data: &Data, entry: &Entry, cx: &Context<Self>) -> Div {
        let p = palette();
        let run = &data.run;
        let mut body = col()
            .gap(zoom_px(7.))
            .min_w_0()
            .px(zoom_px(12.))
            .py(zoom_px(8.))
            .rounded(radius(8.))
            .bg(rgb(p.nav));
        let mut buttons = row().w_full().flex_wrap().gap(zoom_px(5.));
        let key = |part: &str| format!("detail-{}-{part}", entry.id);
        if let Some(step) = entry.activation(run) {
            let duration = span(
                step.started_at.as_deref().unwrap_or(&step.created_at),
                step.ended_at.as_deref(),
            );
            let attempts = if step.attempts > 1 {
                format!("try {}", step.attempts)
            } else {
                String::new()
            };
            body = body.child(label(
                join([step.status.as_str(), duration.as_str(), attempts.as_str()]),
                12.,
                p.muted,
            ));
            if let Some(text) = &step.wait
                && matches!(step.status.as_str(), "waiting" | "running")
            {
                body = body.child(label(text.clone(), 13., p.orange));
            }
            if let Some(error) = &step.error {
                body = body.child(label(error.clone(), 13., p.alert));
            }
            for (label, source) in [
                ("Input", step.input.as_ref()),
                (
                    "Output",
                    step.output.as_ref().filter(|_| step.status == "done"),
                ),
            ] {
                let Some(output) = source else {
                    continue;
                };
                let text = history::output_text(output, |id| self.chats.get(id).map(AsRef::as_ref));
                if !text.is_empty() {
                    body = body.child(fields::group(
                        label,
                        self.long(key(label), &text, false, cx),
                    ));
                }
            }
            if run.active() {
                for (kind, name, states) in [
                    ("retry", "Retry", ["failed", "stopped"]),
                    ("skip", "Skip", ["failed", "waiting"]),
                ] {
                    if states.contains(&step.status.as_str()) {
                        let id = step.id.clone();
                        buttons = buttons.child(
                            text_button(SharedString::from(key(kind)), name, ButtonKind::Secondary)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.command(kind, Some(id.clone()), None, cx)
                                })),
                        );
                    }
                }
            }
        } else if let Source::Event(i) = entry.source
            && let Some(event) = data.open.events.get(i)
        {
            body = body.child(self.long(key("event"), &event.text, false, cx));
            if let Some(chat) = entry.chat.as_ref().and_then(|id| self.chats.get(id))
                && let Some(reply) = entry
                    .message
                    .as_ref()
                    .and_then(|id| chat.messages.iter().find(|m| m.id == *id))
            {
                body = body.child(fields::group(
                    "Reply",
                    self.long(key("reply"), &reply.text(), false, cx),
                ))
            }
            if let Some(child) = entry
                .child
                .as_ref()
                .and_then(|id| run.children.iter().find(|c| c.run_id == *id))
            {
                body = body.child(label(
                    join([child.title.as_str(), labels::run_status(&child.status)]),
                    12.,
                    p.muted,
                ));
                if let Some(output) = &child.output {
                    body = body.child(self.long(key("child"), output, false, cx))
                }
            }
        }
        if let Some(id) = entry
            .chat
            .as_ref()
            .filter(|id| !self.playback.unavailable.contains(*id))
        {
            let id = id.clone();
            buttons = buttons.child(
                text_button(
                    SharedString::from(key("chat")),
                    "Open chat",
                    ButtonKind::Secondary,
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::OpenChat(id.clone())))),
            );
        }
        if let Some(id) = &entry.child {
            let id = id.clone();
            buttons = buttons.child(
                text_button(
                    SharedString::from(key("run")),
                    "Open run",
                    ButtonKind::Secondary,
                )
                .on_click(cx.listener(move |s, _, w, cx| s.open(&id, w, cx))),
            );
        }
        body.child(buttons)
    }
}
