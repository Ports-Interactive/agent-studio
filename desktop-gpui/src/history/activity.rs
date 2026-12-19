//! Work history is built only on expansion. Live rows and their historical
//! counterparts have independent disclosure state, scoped to each reply part.
use super::{
    Row, View,
    background::elapsed,
    field,
    groups::{self, Outcome},
    list, live,
    state::Flag,
    timeline::Group,
    tool_icon,
    ui::*,
};
use crate::{appearance::*, prose};
use gpui_kit::{component::tooltip::Tooltip, prelude::FluentBuilder as _, *};
use serde_json::Value;
use std::collections::HashMap;
use studio_domain::{Properties, Status, millis};
use studio_usage::tool_visual_with;

fn progress(call: &Value) -> Option<&'static str> {
    Some(match field(&call["progress"], "kind") {
        "heartbeat" => "Progress reported",
        "output" => "Output received",
        "terminal" => "Terminal interaction",
        _ => return None,
    })
}
fn edit<'a>(message: &'a studio_domain::Message, t: &Value) -> Option<&'a Value> {
    list(message.get("fileChanges"), "edits")
        .iter()
        .find(|e| e["id"] == t["id"])
}
fn new_file(message: &studio_domain::Message, call: &Value) -> bool {
    edit(message, call)
        .is_some_and(|edit| matches!(list(edit,"files"),[file] if file["kind"]=="added"))
}
pub(super) fn command_label(info: live::Label, verb: Option<AnyElement>, running: bool) -> Div {
    let mut content = row()
        .gap(zoom_px(6.))
        .min_w_0()
        .flex_1()
        .items_baseline()
        .text_color(rgb(if running {
            palette().sub
        } else {
            palette().muted
        }));
    if let Some(verb) = verb {
        content = content.child(verb);
    } else if !info.verb.is_empty() {
        content = content.child(line(info.verb).flex_none().max_w_full());
    }
    if let Some(target) = info.target {
        content = content.child(
            line(target)
                .text_color(rgb(if running {
                    palette().txt
                } else {
                    palette().sub
                }))
                .when(info.code, |d| {
                    d.font_family(code_font())
                        .font_features(code_features())
                        .text_size(code_px(12.))
                }),
        );
    }
    content
}
fn compaction_text(item: &Value, reply: Status) -> String {
    let busy = item["status"] == "running";
    let title = if busy {
        if reply == Status::Running {
            "Compacting context…"
        } else {
            "Compaction was not confirmed"
        }
    } else if item["trigger"] == "auto" {
        "Context compacted automatically"
    } else {
        "Context compacted"
    };
    let mut caption = title.to_owned();
    if let Some(n) = item["preTokens"].as_u64() {
        caption.push_str(&format!(" · {} tokens before", grouped(n)));
        if let Some(after) = item["postTokens"].as_u64() {
            caption.push_str(&format!(" → {} after", grouped(after)));
        }
    }
    caption
}

// Manual compactions are the entire reply. Automatic ones remain in the
// timeline, ordered between the other calls, notes and tools as they ran.
pub(super) fn manual_history(message: &studio_domain::Message) -> Option<Div> {
    let entries = message.list("compactions");
    if !message.flag("compact") || entries.is_empty() {
        return None;
    }
    Some(
        col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .py(zoom_px(4.))
            .children(entries.iter().enumerate().map(|(i, item)| {
                let caption = compaction_text(item, message.status);
                row()
                    .id(("manual-compaction", i))
                    .role(Role::Status)
                    .aria_label(caption.clone())
                    .w_full()
                    .min_w_0()
                    .gap(zoom_px(8.))
                    .child(
                        div()
                            .w(zoom_px(14.))
                            .flex_none()
                            .h(px(1.))
                            .bg(rgb(palette().strong)),
                    )
                    .child(note(caption))
                    .into_any_element()
            })),
    )
}

fn compaction(item: &Value, reply: Status, live: bool, motion: bool) -> Div {
    let p = palette();
    let mark = if live && item["status"] == "running" {
        spinning(motion, p.muted).size(control_px(16.))
    } else {
        icon("fold-vertical", 16., p.muted)
    };
    row()
        .min_w_0()
        .gap(zoom_px(8.))
        .py(zoom_px(4.))
        .child(mark)
        .child(note(compaction_text(item, reply)).text_size(ui_px(13.)))
}

impl View<'_, '_> {
    pub(super) fn activity(
        &mut self,
        groups: &[Group<'_>],
        last: bool,
        limited: bool,
        folded: bool,
    ) -> Vec<Row> {
        if groups.is_empty() && !folded {
            return Vec::new();
        }
        let mut rows = Vec::new();
        let history = self.scope.agent.is_none() && !self.scope.live;
        let p = palette();
        let mut summary_focus = None;
        if history {
            // A reply stopped at its usage limit starts with its history open.
            let open = self.opened(&Flag::History) ^ limited;
            let focus = self.w.use_keyed_state(
                SharedString::from(self.scope.id("summary-focus")),
                self.cx,
                |_, cx| cx.focus_handle(),
            );
            let focus = focus.read(self.cx).clone();
            let mut head = self
                .action(Flag::History, "Work history", open)
                .track_focus(&focus)
                .gap(zoom_px(7.))
                .ml(-zoom_px(6.))
                .font_weight(FontWeight::MEDIUM)
                .px(zoom_px(6.))
                .py(zoom_px(4.))
                .text_color(rgb(p.muted))
                .child(disclosure(open))
                .child("Work history");
            if last {
                if self.status == Status::Cancelled {
                    head = head.child(small("Stopped"));
                } else if limited {
                    head = head.child(small("Limit reached").text_color(rgb(p.orange)));
                } else if self.status == Status::Error {
                    head = head.child(small("Failed").text_color(rgb(token("danger"))));
                }
            }
            // Keep the full touch target. The adjacent 8px row gutters
            // absorb the extra height of a coarse-pointer disclosure.
            let touch = touch_controls();
            rows.push(Row::View(
                row()
                    .w_full()
                    .min_w_0()
                    .mt(-zoom_px(if touch { 8. } else { 4. }))
                    .when(!open, |r| r.mb(zoom_px(if touch { -2. } else { 5. })))
                    .child(head),
            ));
            if !open {
                return rows;
            }
            summary_focus = Some(focus);
        }
        let tail = if last {
            groups.iter().rposition(|g| match g {
                Group::Calls(calls) => calls.iter().any(|t| self.calls.top(t)),
                _ => true,
            })
        } else {
            None
        };
        for (index, g) in groups.iter().enumerate() {
            match g {
                Group::Calls(calls) => {
                    let visible = calls
                        .iter()
                        .copied()
                        .filter(|t| self.calls.top(t))
                        .collect::<Vec<_>>();
                    if visible.is_empty() {
                        continue;
                    }
                    let key = field(calls[0], "id");
                    if !self.scope.live {
                        rows.push(Row::View(self.group(key, &visible, calls)));
                        continue;
                    }
                    let items = self.live_rows(key, &visible, tail == Some(index));
                    let mut stack = Vec::new();
                    let mut piece = 0;
                    let waiting = self.waiting().map(str::to_owned);
                    for item in items {
                        match item {
                            live::Row::Summary(anchor, tools) => {
                                stack.push((
                                    format!("call:{anchor}"),
                                    self.group(key, &tools, &tools),
                                ));
                            }
                            live::Row::More(n) => {
                                let title = format!("{n} more running");
                                stack.push((
                                    "more".into(),
                                    row().child(
                                        self.action(Flag::More(key.into()), title.clone(), false)
                                            .pl(control_px(24.))
                                            .text_color(rgb(p.muted))
                                            .child(title),
                                    ),
                                ));
                            }
                            live::Row::Call { again, call } => {
                                if waiting.as_deref() == call["id"].as_str()
                                    && Outcome::tool(call, self.status) == Outcome::Running
                                {
                                    self.live_stack(key, piece, &mut stack, &visible, &mut rows);
                                    piece += 1;
                                    rows.push(Row::Reservation);
                                } else {
                                    let tag = if again { "again" } else { "call" };
                                    stack.push((
                                        format!("{tag}:{}", field(call, "id")),
                                        self.live_call(call),
                                    ));
                                }
                            }
                        }
                    }
                    self.live_stack(key, piece, &mut stack, &visible, &mut rows);
                    if self.opened(&Flag::More(key.into())) {
                        rows.push(Row::View(
                            row().child(
                                self.action(Flag::More(key.into()), "Show fewer", true)
                                    .child("Show fewer"),
                            ),
                        ));
                    }
                }
                Group::Thought {
                    id,
                    text,
                    truncated,
                } => {
                    let font_size = self.style.size * (13. / 14.);
                    let mark = div()
                        .id(SharedString::from(self.scope.id(&format!("thought:{id}"))))
                        .h(px(font_size * line_spacing()))
                        .flex()
                        .items_center()
                        .flex_none()
                        .role(Role::Group)
                        .aria_label("Reasoning")
                        .tooltip(|w, cx| {
                            Tooltip::new("Reasoning reported by the provider").build(w, cx)
                        })
                        .child(icon("brain", 16., p.dim));
                    let content = prose::muted(
                        self.scope.id(&format!("thinking:{id}")),
                        (*text).into(),
                        self.style.compact,
                        font_size,
                        self.scope.live,
                    );
                    rows.push(Row::View(row().items_start().min_w_0().w_full().gap(zoom_px(8.))
                        .child(mark).child(col().min_w_0().flex_1().child(content)
                        .when(*truncated,|d|d.child(note("Reasoning display limit reached. This section is incomplete."))))));
                }
                Group::Compaction(item) => rows.push(Row::View(compaction(
                    item,
                    self.status,
                    self.scope.live,
                    self.style.motion,
                ))),
                Group::Note {
                    index,
                    text,
                    progress,
                } => {
                    if *progress && self.scope.agent.is_none() {
                        rows.push(Row::Progress {
                            index: *index,
                            text: (*text).into(),
                        });
                    } else if *progress {
                        rows.push(Row::View(prose::markdown(
                            self.scope.id(&format!("child-note:{index}")),
                            (*text).into(),
                            self.style.compact,
                            self.style.size,
                            self.scope.live,
                        )));
                    } else {
                        rows.push(Row::View(
                            note((*text).to_owned())
                                .text_color(rgb(p.dim))
                                .my(zoom_px(2.)),
                        ));
                    }
                }
            }
        }
        if let Some(summary) = summary_focus {
            let scope = self.scope.clone();
            rows.push(Row::View(
                row()
                    .w_full()
                    .gap(zoom_px(8.))
                    .mb(zoom_px(4.))
                    .child(
                        button(
                            SharedString::from(scope.id("collapse")),
                            "Collapse Work history",
                        )
                        .relative()
                        .children(
                            self.history
                                .reading(&scope)
                                .map(|reader| reader.marks.part(scope.id("collapse"))),
                        )
                        .children(self.history.mark(&scope, "Collapse"))
                        .ml(-zoom_px(6.))
                        .font_weight(FontWeight::MEDIUM)
                        .flex_none()
                        .text_color(rgb(p.muted))
                        .child(icon("chevron-up", 14., p.muted))
                        .child("Collapse")
                        .on_click(self.cx.listener(
                            move |state, _, w, cx| {
                                cx.stop_propagation();
                                if let Some(reader) = state.reading(&scope) {
                                    reader.hold_from(Some((
                                        &scope.id("collapse"),
                                        Some(&scope.id("History")),
                                    )));
                                }
                                state.toggle(&scope, Flag::History, cx);
                                summary.focus(w, cx);
                            },
                        )),
                    )
                    .child(rule().flex_1().min_w_0()),
            ));
        }
        rows
    }

    fn group(&mut self, key: &str, visible: &[&Value], all: &[&Value]) -> Div {
        let p = palette();
        let flag = Flag::Group(key.to_owned());
        let open = self.opened(&flag);
        let summary = groups::summarize(visible, self.status, &self.calls);
        let title = summary.label();
        let mut spoken = String::new();
        let mut highlights = Vec::new();
        let mut offset = 0;
        for part in &summary.parts {
            spoken.push_str(&part.text);
            let end = offset + part.text.len();
            if summary.issue.is_some()
                && let Some(outcome) = part.failed
            {
                spoken.push_str(if outcome == Outcome::Blocked {
                    " blocked"
                } else {
                    " failed"
                });
                highlights.push((
                    offset..end,
                    HighlightStyle {
                        color: Some(rgb(token("danger")).into()),
                        ..Default::default()
                    },
                ));
            }
            offset = end;
        }
        if let Some(issue) = &summary.child_issue {
            spoken.push(' ');
            spoken.push_str(&issue.label());
        }
        if let Some(issue) = summary.unfinished {
            spoken.push(' ');
            spoken.push_str(issue.label());
        }
        let mut head = self
            .action(flag, spoken, open)
            .justify_start()
            .ml(-zoom_px(6.))
            .min_w_0()
            .max_w_full()
            .when(open, |d| d.w_full())
            .gap(zoom_px(8.))
            .py(zoom_px(4.))
            .text_size(ui_px(13.))
            .line_height(ui_px(19.))
            .child(if summary.running {
                spinning(self.style.motion, p.accent_strong)
            } else {
                tool_icon(&groups::icon(visible), 16., p.muted)
            })
            .child(super::motion::enter(
                div()
                    .min_w_0()
                    .child(StyledText::new(title).with_highlights(highlights)),
                SharedString::from(format!("count:{}", visible.len())),
                self.scope.live && self.style.motion,
                true,
            ));
        if summary.running {
            let mut progress_call = None;
            let mut ms = None;
            for call in all
                .iter()
                .filter(|t| t["status"] == "running" && t["background"] != true)
            {
                ms = ms.max(call["elapsedMs"].as_u64());
                if let Some(label) = progress(call) {
                    progress_call = Some(label);
                }
            }
            if let Some(ms) = ms {
                if !self.style.compact
                    && let Some(label) = progress_call
                {
                    head = head.child(small(label));
                }
                head = head.child(small(elapsed(ms)).flex_none());
            }
        }
        if let Some(outcome) = summary.unfinished {
            head = head.child(status(outcome, self.style.motion, false, None));
        } else if let Some(issue) = summary.child_issue {
            head = head.child(if issue.status.failure() {
                small(issue.label()).text_color(rgb(token("danger")))
            } else {
                status(issue.status, self.style.motion, false, Some(issue.label()))
            });
        }
        let mut group = body().items_start().child(head.child(disclosure(open)));
        if open {
            let mut inner = body()
                .gap(zoom_px(2.))
                .border_l_1()
                .border_color(rgb(p.strong))
                .pl(zoom_px(if self.style.compact { 5. } else { 14. }));
            for call in visible {
                if call["category"] == "agent" && !list(call, "agents").is_empty() {
                    inner = inner.child(self.agent_rows(call));
                    if let Some(detail) = call["detail"].as_str().filter(|s| !s.is_empty()) {
                        inner = inner.child(note(detail.to_owned()));
                    }
                } else {
                    inner = inner.child(self.call_card(call));
                }
            }
            group = group.child(
                body()
                    .mt(zoom_px(4.))
                    .mb(zoom_px(6.))
                    .pl(zoom_px(if self.style.compact { 0. } else { 8. }))
                    .child(inner),
            );
        }
        group
    }
    fn agent_rows(&self, call: &Value) -> Div {
        let p = palette();
        let agents = list(call, "agents");
        let names = agents
            .iter()
            .map(|a| (field(a, "id"), field(a, "name")))
            .collect::<HashMap<_, _>>();
        let mut rows = body().gap(zoom_px(2.));
        for agent in agents {
            let name = field(agent, "name");
            let parent = agent["parentId"].as_str().and_then(|id| names.get(id));
            let detail = parent
                .map(|name| format!("Delegated by {name}"))
                .or_else(|| {
                    agent["task"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                });
            let current = Outcome::item(
                agent,
                if self.carried {
                    Status::Running
                } else {
                    self.status
                },
            );
            let mut row = self
                .agent_button(&self.message.id, field(agent, "id"), name)
                .when(parent.is_some(), |d| {
                    d.pl(zoom_px(if self.style.compact { 13. } else { 24. }))
                })
                .child(icon("bot", 14., p.muted))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(line(name.to_owned()).text_color(rgb(p.txt)))
                        .when_some(detail, |d, s| d.child(small(s))),
                );
            row = row
                .child(status(current, self.style.motion, false, None))
                .child(icon("panel-right-open", 14., p.dim));
            rows = rows.child(row);
        }
        rows
    }
    fn call_card(&mut self, call: &Value) -> Div {
        let p = palette();
        let flag = Flag::Tool(field(call, "id").into());
        let expanded = self.opened(&flag);
        let visual = tool_visual_with(call, self.folder(), new_file(self.message, call));
        let current = Outcome::tool(
            call,
            if self.carried && call["background"] == true {
                Status::Running
            } else {
                self.status
            },
        );
        let mut head = self
            .action(
                flag,
                format!("{} {}", visual.title, current.label()),
                expanded,
            )
            .w_full()
            .justify_start()
            .gap(zoom_px(9.))
            .px(zoom_px(8.))
            .py(zoom_px(5.))
            .child(tool_icon(&visual.icon, 15., p.muted))
            .child(
                row()
                    .min_w_0()
                    .flex_1()
                    .gap(zoom_px(7.))
                    .child(
                        line(visual.title)
                            .text_color(rgb(p.sub))
                            .font_weight(FontWeight::MEDIUM)
                            .when(visual.code, |t| {
                                t.font_family(code_font()).text_size(code_px(11.))
                            }),
                    )
                    .when_some(visual.detail.clone(), |t, s| t.child(small(s).flex_1())),
            );
        if let Some(ms) = call["elapsedMs"].as_u64()
            && !matches!(current, Outcome::Background | Outcome::Left)
        {
            head = head.child(small(elapsed(ms)).flex_none());
        }
        head = head
            .child(status(current, self.style.motion, false, None))
            .child(disclosure(expanded));
        body()
            .child(show_hint(head, visual.hint.or(visual.detail)))
            .when(expanded, |d| d.child(self.call_details(call, false)))
    }
    fn live_call(&mut self, call: &Value) -> Div {
        let p = palette();
        let id = field(call, "id");
        let flag = Flag::Current(id.into());
        let open = self.opened(&flag);
        let current = Outcome::tool(call, self.status);
        let now = millis() as i64;
        let action = live::label(
            call,
            current,
            self.folder(),
            new_file(self.message, call),
            self.writing(id),
            now,
        );
        let icon = tool_icon(
            &action.icon,
            16.,
            if current == Outcome::Running {
                p.sub
            } else {
                p.muted
            },
        );
        let running = current == Outcome::Running;
        let shine = running
            && self.style.motion
            && !self.cx.reduce_motion()
            && super::grammar::Action::of(call) != super::grammar::Action::Rest
            && !action.verb.is_empty();
        let verb = shine.then(|| self.shimmer(id, &action.verb));
        let mut meta = row().min_w_0().ml_auto().gap(zoom_px(8.));
        if running && let Some(label) = progress(call) {
            meta = meta.child(small(label));
        }
        if let Some(ms) = call["elapsedMs"].as_u64().filter(|&ms| ms >= 1000)
            && !matches!(current, Outcome::Background | Outcome::Left)
        {
            meta = meta.child(small(elapsed(ms)).flex_none());
        }
        // Running calls reserve their space for progress and elapsed time.
        // A rest needs no animation, even with motion enabled.
        if !running {
            meta = meta.child(super::motion::enter(
                status(current, self.style.motion, true, None),
                SharedString::from(format!("mark:{current:?}")),
                self.style.motion,
                false,
            ));
        }
        meta = meta.child(disclosure(open));
        let next = if call["category"] == "agent" && current == Outcome::Running {
            self.calls.latest(call).map(|t| {
                command_label(
                    live::label(
                        t,
                        Outcome::tool(t, self.status),
                        self.folder(),
                        false,
                        false,
                        now,
                    ),
                    None,
                    false,
                )
            })
        } else {
            action.next.clone().map(small)
        };
        let title = format!(
            "{} {} {}",
            action.verb,
            action.target.as_deref().unwrap_or_default(),
            current.label()
        );
        let hint = action.hint.clone();
        let head = self
            .action(flag, title, open)
            .ml(-zoom_px(6.))
            .w_full()
            .flex_col()
            .items_start()
            .py(zoom_px(4.))
            .child(
                row()
                    .w_full()
                    .min_w_0()
                    .gap_x(zoom_px(8.))
                    .flex_wrap()
                    .child(icon)
                    .child(
                        command_label(action, verb, running)
                            .flex_basis(ui_px(64.))
                            .text_size(ui_px(13.)),
                    )
                    .child(meta),
            )
            .when_some(next, |d, next| {
                d.child(
                    row()
                        .w_full()
                        .pl(control_px(24.))
                        .gap(zoom_px(6.))
                        .text_color(rgb(p.muted))
                        .child(crate::appearance::icon("corner-down-right", 12., p.dim))
                        .child(next),
                )
            });
        body()
            .child(show_hint(head, hint))
            .when(open, |d| d.child(self.call_details(call, true)))
    }
}
impl View<'_, '_> {
    fn call_details(&mut self, call: &Value, live: bool) -> Div {
        let p = palette();
        let id = field(call, "id");
        let pad = if self.style.compact {
            8.
        } else if live {
            24.
        } else {
            32.
        };
        let mut rows = body()
            .pl(control_px(pad))
            .pr(zoom_px(8.))
            .pt(zoom_px(8.))
            .pb(zoom_px(10.))
            .gap(zoom_px(6.));
        let mut any = false;
        if let Some(signal) = progress(call) {
            let at = call["progress"]["atElapsedMs"].as_u64().unwrap_or_default();
            rows = rows.child(note(format!("{signal} at {}", elapsed(at))));
        }
        if let Some(parent) = call["parentId"].as_str().filter(|s| !s.is_empty())
            && Some(parent) != self.scope.agent.as_deref()
        {
            let who = self
                .tools
                .iter()
                .flat_map(|t| list(t, "agents"))
                .find(|a| a["id"] == parent)
                .and_then(|a| a["name"].as_str())
                .unwrap_or("sub-agent");
            rows = rows.child(note(format!("By {who}")));
        }
        let visual = tool_visual_with(call, self.folder(), new_file(self.message, call));
        if let Some(s) = call["detail"].as_str().filter(|s| !s.is_empty())
            && s != visual.title
            && Some(s) != visual.detail.as_deref()
        {
            rows = rows.child(plain(
                SharedString::from(format!("detail:{id}")),
                s.to_owned(),
            ));
            any = true;
        }
        if call["background"] == true {
            rows = rows.child(note(if call["status"] != "running" {
                "Ran in the background."
            } else if self.status == Status::Running || self.carried {
                "Running in the background."
            } else {
                "Left running; its outcome was not recorded."
            }));
            any = true;
        }
        let search = matches!(field(call, "operation"), "glob" | "grep");
        let mut facts = Vec::new();
        if let Some(query) = call["query"].as_str().filter(|s| !s.is_empty()) {
            facts.push((if search { "Pattern" } else { "Query" }, query, false));
        }
        if let Some(path) = call["path"].as_str().filter(|s| !s.is_empty()) {
            facts.push((if search { "Folder" } else { "Path" }, path, true));
        }
        facts.extend(
            list(call, "facts")
                .iter()
                .filter(|f| f["label"] != "Exit code" || !call["output"].is_object())
                .map(|f| (field(f, "label"), field(f, "value"), false)),
        );
        for (i, (label, value, code)) in facts.into_iter().enumerate() {
            let name =
                note(label.to_owned()).when(!self.style.compact, |d| d.flex_none().w(ui_px(110.)));
            let text = plain(
                SharedString::from(format!("fact:{id}:{i}")),
                value.to_owned(),
            )
            .when(code, |d| {
                d.font_family(code_font())
                    .font_features(code_features())
                    .text_size(code_px(12.))
            });
            rows = rows.child(
                row()
                    .w_full()
                    .gap(zoom_px(6.))
                    .items_start()
                    .when(self.style.compact, |d| d.flex_col().gap(zoom_px(1.)))
                    .child(name)
                    .child(text.when(!self.style.compact, |d| d.flex_1())),
            );
            any = true;
        }
        if let Some(edit) = edit(self.message, call) {
            for (i, file) in list(edit, "files").iter().enumerate() {
                let heading = list(edit, "files").len() > 1 || field(call, "path").is_empty();
                rows = rows.child(self.patch(file, &format!("call:{id}:{i}"), heading));
            }
            any = true;
        }
        if !field(call, "command").is_empty()
            || !field(call, "input").is_empty()
            || call["output"].is_object()
        {
            rows = rows.child(self.transcript(call, live));
            any = true;
        }
        if !any && list(call, "sources").is_empty() && list(call, "agents").is_empty() {
            rows = rows.child(note(
                if call["status"] == "running" && self.status == Status::Running {
                    "Waiting for tool details…"
                } else if call["commandRun"] == true || call["operation"] == "command" {
                    "Command not recorded."
                } else {
                    "No details recorded."
                },
            ));
        }
        let mut sources = false;
        for (i, source) in list(call, "sources").iter().enumerate() {
            let Some(url) = prose::web_link(field(source, "url")) else {
                continue;
            };
            let caption = source["title"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&url)
                .to_owned();
            let open = url.clone();
            rows = rows.child(
                button(
                    SharedString::from(format!("source:{id}:{i}")),
                    caption.clone(),
                )
                .justify_start()
                .w_full()
                .text_color(rgb(p.accent_text))
                .tooltip(move |w, cx| Tooltip::new(url.clone()).build(w, cx))
                .child(line(caption))
                .child(icon("external-link", 12., p.accent_text))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    prose::open_web_link(&open, cx);
                }),
            );
            sources = true;
        }
        if !sources && call["category"] == "search" && call["status"] == "complete" {
            rows = rows.child(note("No source links."));
        }
        if !list(call, "agents").is_empty() {
            rows = rows.child(self.agent_rows(call));
        }
        rows
    }
}

#[cfg(test)]
mod compaction_tests {
    use super::{Status, compaction_text};
    use serde_json::json;

    #[test]
    fn labels_distinguish_active_failed_and_completed_compaction() {
        let active = json!({"status":"running","preTokens":13406});
        assert_eq!(
            compaction_text(&active, Status::Running),
            "Compacting context… · 13,406 tokens before"
        );
        assert_eq!(
            compaction_text(&active, Status::Cancelled),
            "Compaction was not confirmed · 13,406 tokens before"
        );
        assert_eq!(
            compaction_text(
                &json!({"trigger":"auto","preTokens":13406,"postTokens":1498}),
                Status::Complete
            ),
            "Context compacted automatically · 13,406 tokens before → 1,498 after"
        );
        assert_eq!(
            compaction_text(&json!({"postTokens":10}), Status::Complete),
            "Context compacted"
        );
    }
}
