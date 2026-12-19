//! One footer panel at a time, sharing the parent's timing action.
use super::{
    Reply, View, agents,
    background::elapsed,
    field,
    groups::Outcome,
    list, live,
    state::{Flag, Section},
    ui::*,
};
use crate::appearance::*;
use gpui_kit::{prelude::FluentBuilder as _, *};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use studio_domain::{Message, Properties, Status, millis};
use studio_usage::format_reply_time;

/// On a short zoomed desktop large interface text can push the last
/// action onto its own line, leaving a single icon visible at the tail.
/// Give compact actions their full 26px at the window zoom. Keep at
/// least a 44px hit target when reducing the extra text-scale padding.
pub(crate) fn reply_button_side(short: bool) -> Pixels {
    let side = control_px(26.);
    if short {
        side.min(zoom_px(26.).max(px(44.)))
    } else {
        side
    }
}

pub struct PlanProgress<'a> {
    pub title: &'a str,
    pub count: usize,
    pub complete: usize,
    pub total: usize,
    pub current: Option<&'a str>,
}
impl PlanProgress<'_> {
    pub fn hint(&self) -> String {
        if self.count > self.complete {
            let mut label = format!("Step {} of {}", self.count, self.total);
            if let Some(step) = self.current {
                label.push_str(": ");
                label.push_str(step);
            }
            label
        } else {
            format!("{} of {} steps complete", self.complete, self.total)
        }
    }
}
pub fn plan_progress(message: &Message) -> Option<PlanProgress<'_>> {
    let workflow = message.get("workflow");
    let steps = workflow["steps"]
        .as_array()
        .or_else(|| message.get("plan")["steps"].as_array())?;
    let mut complete = 0;
    let mut started = 0;
    let mut current = None;
    for step in steps {
        if step["status"] == "complete" {
            complete += 1;
        }
        if message.running() && step["status"] == "running" {
            started += 1;
            current.get_or_insert_with(|| {
                step["activeForm"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| field(step, "title"))
            });
        }
    }
    Some(PlanProgress {
        title: workflow["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("Plan"),
        count: complete + started,
        complete,
        total: steps.len(),
        current,
    })
}
fn step_label(state: &str, reply: Status) -> &'static str {
    match state {
        "complete" => "Complete",
        "error" => "Failed",
        "cancelled" => "Stopped",
        _ if reply == Status::Cancelled => "Stopped",
        _ if reply == Status::Error => "Unfinished",
        _ if reply == Status::Complete => "Not confirmed complete",
        "running" => "In progress",
        _ => "Pending",
    }
}
fn workflow_status(state: &str, reply: Status) -> &'static str {
    if matches!(state, "pending" | "running" | "paused") && reply != Status::Running {
        return if reply == Status::Cancelled {
            "Stopped"
        } else {
            "Unconfirmed"
        };
    }
    match state {
        "pending" => "Pending",
        "running" => "Running",
        "complete" => "Complete",
        "paused" => "Paused",
        "error" => "Failed",
        "cancelled" => "Stopped",
        _ => "Unknown",
    }
}
fn info(mut row: Div, item: &Value) -> Div {
    if let Some(tokens) = item["tokens"].as_u64() {
        row = row.child(small(format!("{} tokens", grouped(tokens))));
    }
    if let Some(ms) = item["durationMs"].as_u64() {
        row = row.child(small(format_reply_time(ms)));
    }
    row
}
fn panel() -> Div {
    body()
        .gap(zoom_px(8.))
        .p(zoom_px(if touch_controls() { 10. } else { 14. }))
        .bg(rgb(palette().sheet))
        .border_1()
        .border_color(rgb(palette().line))
        .rounded(radius(10.))
}
fn step_icon(label: &str, motion: bool) -> Svg {
    let p = palette();
    match label {
        "Complete" => icon("check", 15., p.green),
        "Running" | "In progress" => spinning(motion, p.accent_strong),
        "Stopped" => icon("square", 13., p.muted),
        "Failed" => icon("circle-alert", 15., token("danger")),
        _ => icon("circle", 14., p.muted),
    }
}
impl View<'_, '_> {
    pub(super) fn footer(&mut self, reply: &mut Reply) {
        let selected = self.selected().cloned();
        let mut valid = selected.is_none();
        if !self.message.running() {
            let files = matches!(selected, Some(Section::Files | Section::Memory));
            let (counts, details) = self.changes(false, files);
            let count = match counts {
                Some(c) if c.recorded || c.files > 0 => c.files.to_string(),
                Some(_) => "—".to_owned(),
                None => "…".to_owned(),
            };
            reply.usage_open = selected == Some(Section::Usage);
            reply.toggles.push(self.tab(
                Section::Files,
                "file-code-corner",
                "Files edited",
                count,
                None,
                None,
            ));
            if Some(Section::Files) == selected || reply.usage_open {
                valid = true;
            }
            if let Some(c) = counts.filter(|c| c.memory > 0) {
                reply.toggles.push(self.tab(
                    Section::Memory,
                    "brain",
                    "Memories",
                    c.memory.to_string(),
                    None,
                    None,
                ));
            }
            if Some(Section::Memory) == selected && counts.is_none_or(|c| c.memory != 0) {
                valid = true;
            }
            if files && valid {
                reply.panel = Some(
                    panel()
                        .p_0()
                        .overflow_hidden()
                        .child(self.file_panel(details, selected == Some(Section::Memory))),
                );
            }
        }
        if let Some(plan) = plan_progress(self.message) {
            reply.toggles.push(self.tab(
                Section::Plan,
                "list-checks",
                plan.title,
                format!("{}/{}", plan.count, plan.total),
                plan.current,
                Some(plan.hint()),
            ));
            if selected == Some(Section::Plan) {
                valid = true;
                reply.panel = Some(self.plan_panel());
            }
        }
        for run in list(self.message.get("nativeWorkflows"), "runs") {
            let key = Section::Workflow(field(run, "id").to_owned());
            let name = run["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("Claude workflow");
            let status = workflow_status(field(run, "status"), self.status);
            reply.toggles.push(self.tab(
                key.clone(),
                "workflow",
                name,
                status.to_owned(),
                None,
                Some("Native Claude workflow".into()),
            ));
            if selected.as_ref() == Some(&key) {
                valid = true;
                reply.panel = Some(self.workflow(run));
            }
        }
        let previous = self.handovers.earlier(self.index, &self.chat.messages);
        let agents = agents::running(self.message, &previous);
        if !agents.is_empty() {
            let hint = if agents.len() == 1 {
                "1 sub-agent running".to_owned()
            } else {
                format!("{} sub-agents running", agents.len())
            };
            reply.toggles.push(self.tab(
                Section::Agents,
                "bot",
                "Sub-agents",
                agents.len().to_string(),
                None,
                Some(hint),
            ));
            if selected == Some(Section::Agents) {
                valid = true;
                let mut panel = panel().gap(zoom_px(2.));
                for agent in agents {
                    let mut title = col()
                        .flex_1()
                        .min_w_0()
                        .child(line(agent.name.to_owned()).text_color(rgb(palette().txt)));
                    if let Some(call) = agent.latest {
                        let action = live::label(
                            call,
                            Outcome::tool(call, Status::Running),
                            self.folder(),
                            false,
                            false,
                            millis() as i64,
                        );
                        let mut doing = row().min_w_0().gap(zoom_px(5.)).child(small(action.verb));
                        if let Some(target) = action.target {
                            doing = doing.child(
                                small(target).when(action.code, |d| d.font_family(code_font())),
                            );
                        }
                        title = title.child(doing);
                    }
                    let mut count = col().items_end();
                    if agent.background {
                        count = count.child(small("In background"));
                    }
                    count = count.child(small(if agent.calls == 1 {
                        "1 call".to_owned()
                    } else {
                        format!("{} calls", agent.calls)
                    }));
                    panel = panel.child(
                        self.agent_button(agent.message, agent.id, agent.name)
                            .child(spinning(self.style.motion, palette().accent_strong))
                            .child(title)
                            .child(count)
                            .child(icon("panel-right-open", 13., palette().dim)),
                    );
                }
                reply.panel = Some(panel);
            }
        }
        let runs = self.background(&previous);
        let mut clock = false;
        if !runs.is_empty() {
            reply.toggles.push(self.tab(
                Section::Background,
                "layers",
                "Background work",
                runs.len().to_string(),
                None,
                Some(format!("{} running in the background", runs.len())),
            ));
            if selected == Some(Section::Background) {
                valid = true;
                let mut panel = panel();
                for run in runs {
                    clock |= run.live;
                    let title = run.label.to_owned();
                    panel = panel.child(
                        row()
                            .id(SharedString::from(format!("run:{}", run.id)))
                            .w_full()
                            .gap(zoom_px(9.))
                            .child(spinning(self.style.motion, palette().accent_strong))
                            .child(line(title.clone()).flex_1())
                            .child(small(if run.monitor { "Monitor" } else { "Command" }))
                            .when_some(run.elapsed, |r, ms| r.child(small(elapsed(ms))))
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(title.clone())
                                    .build(w, cx)
                            }),
                    );
                }
                reply.panel = Some(panel);
            }
        }
        if clock && !self.history.clock {
            self.history.clock = true;
            let timer = self.cx.background_executor().timer(Duration::from_secs(1));
            self.cx
                .spawn(async move |weak, cx| {
                    timer.await;
                    let _ = weak.update(cx, |state, cx| {
                        state.clock = false;
                        cx.notify();
                    });
                })
                .detach();
        }
        if !valid {
            self.expire_tab();
        }
    }
    fn tab(
        &self,
        key: Section,
        glyph: &str,
        title: &str,
        count: String,
        current: Option<&str>,
        tip: Option<String>,
    ) -> AnyElement {
        let p = palette();
        let scope = self.scope.clone();
        let open = self.selected() == Some(&key);
        let name = format!("{title} {count}");
        let short = self.style.short_footer;
        let side = reply_button_side(short);
        let tip = if short {
            Some(tip.map_or_else(|| name.clone(), |tip| format!("{name}\n{tip}")))
        } else {
            tip
        };
        let head = button(SharedString::from(scope.id(&format!("tab:{key:?}"))), name)
            .aria_expanded(open)
            .children(self.history.mark(&scope, &key))
            .max_w_full()
            .justify_start()
            .pl(zoom_px(6.))
            .pr(zoom_px(8.))
            .py(zoom_px(3.))
            .min_h(control_px(if touch_controls() { 30. } else { 26. }))
            .gap(zoom_px(6.))
            .rounded(radius(6.))
            .text_size(ui_px(11.))
            .line_height(ui_px(16.))
            .text_color(rgb(if open { p.txt } else { p.muted }))
            .when(open, |d| d.bg(rgba(p.hover)))
            .when(side < control_px(26.), |d| {
                d.min_h(side).py_0().px(zoom_px(3.)).gap(zoom_px(3.))
            })
            .when(!short, |d| d.child(disclosure(open)))
            .child(icon(glyph, 13., p.muted))
            .when(!short, |d| d.child(line(title.to_owned())))
            .child(line(count).text_color(rgb(p.sub)).flex_none())
            .when_some(
                current.filter(|_| !self.style.compact && !short),
                |d, text| d.child(small(text.to_owned()).max_w(ui_px(220.))),
            )
            .on_click(self.cx.listener(move |state, _, _, cx| {
                cx.stop_propagation();
                state.tab(&scope, key.clone(), cx);
            }));
        show_hint(head, tip).into_any_element()
    }
    fn plan_panel(&self) -> Div {
        let workflow = self.message.get("workflow");
        let legacy = workflow.is_object();
        let plan = self.message.get("plan");
        let steps = if legacy {
            list(workflow, "steps")
        } else {
            list(plan, "steps")
        };
        let mut view = panel();
        if legacy {
            view = view.child(note("Legacy prompt sequence (saved history)."));
        }
        if steps.is_empty() {
            view = view.child(note("The agent cleared its plan."));
        }
        if !legacy && let Some(text) = plan["explanation"].as_str().filter(|s| !s.is_empty()) {
            view = view.child(plain("explanation", text.to_owned()));
        }
        let add = |mut body: Div, steps: &[Value], secondary: bool| {
            for (i, step) in steps.iter().enumerate() {
                let status = field(step, "status");
                let label = step_label(status, self.status);
                let text = if secondary && status == "running" && self.message.running() {
                    step["activeForm"]
                        .as_str()
                        .unwrap_or_else(|| field(step, "title"))
                } else {
                    field(step, "title")
                };
                let key = SharedString::from(format!("step:{secondary}:{i}"));
                body = body.child(
                    row()
                        .w_full()
                        .items_start()
                        .min_w_0()
                        .gap(zoom_px(8.))
                        .child(step_icon(label, self.style.motion))
                        .child(
                            plain(key, text.to_owned())
                                .flex_1()
                                .when(status == "complete", |d| d.text_color(rgb(palette().muted))),
                        )
                        .child(small(label).max_w(relative(0.42))),
                );
            }
            body
        };
        view = add(view, steps, false);
        if legacy && !list(plan, "steps").is_empty() {
            view = add(
                view.child(line("Agent’s current plan").font_weight(FontWeight::SEMIBOLD)),
                list(plan, "steps"),
                true,
            );
        }
        if !self.message.running() && steps.iter().any(|s| s["status"] != "complete") {
            let message = if self.status == Status::Cancelled {
                if legacy {
                    "Stopped. Remaining steps were not run."
                } else {
                    "Stopped. Unfinished steps remain unconfirmed."
                }
            } else {
                "Unfinished steps remain as reported."
            };
            view = view.child(note(message));
        }
        view
    }
    fn workflow(&self, run: &Value) -> Div {
        let agents = list(run, "agents");
        let phases = list(run, "phases");
        let complete = agents.iter().filter(|a| a["status"] == "complete").count();
        let meta = row()
            .min_w_0()
            .w_full()
            .flex_wrap()
            .gap(zoom_px(9.))
            .child(small("Native Claude workflow"))
            .child(small(format!(
                "{complete}/{} agents complete",
                agents.len()
            )));
        let mut view = panel().child(info(meta, run));
        if let Some(s) = run["description"].as_str().filter(|s| !s.is_empty()) {
            view = view.child(plain("description", s.to_owned()));
        }
        let indices = phases
            .iter()
            .filter_map(|p| p["index"].as_u64())
            .collect::<HashSet<_>>();
        let mut grouped = HashMap::<Option<u64>, Vec<&Value>>::new();
        for agent in agents {
            grouped
                .entry(agent["phaseIndex"].as_u64().filter(|i| indices.contains(i)))
                .or_default()
                .push(agent);
        }
        let mut sections = phases
            .iter()
            .map(|phase| (phase["index"].as_u64(), field(phase, "title")))
            .collect::<Vec<_>>();
        if grouped.contains_key(&None) {
            sections.push((None, "Agents"));
        }
        for (index, title) in sections {
            view = view.child(line(title.to_owned()).font_weight(FontWeight::SEMIBOLD));
            for a in grouped.remove(&index).unwrap_or_default() {
                let id = format!("agent:{:?}:{}", field(run, "id"), a["index"]);
                let flag = Flag::Updates(id.clone());
                let expanded = self.opened(&flag);
                let status = workflow_status(field(a, "status"), self.status);
                let label = a["label"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Agent {}", a["index"]));
                view = view.child(
                    self.action(flag, label.clone(), expanded)
                        .w_full()
                        .justify_start()
                        .gap(zoom_px(9.))
                        .child(step_icon(status, self.style.motion))
                        .child(line(label).flex_1())
                        .child(small(status))
                        .child(disclosure(expanded)),
                );
                if expanded {
                    let mut detail = body().pl(zoom_px(22.)).gap(zoom_px(5.));
                    let mut meta = row().flex_wrap().gap(zoom_px(8.));
                    if let Some(model) = a["model"].as_str().filter(|s| !s.is_empty()) {
                        meta = meta.child(small(model.to_owned()));
                    }
                    detail = detail.child(info(meta, a));
                    detail = if let Some(result) = a["result"].as_str().filter(|s| !s.is_empty()) {
                        detail.child(plain(SharedString::from(id), result.to_owned()))
                    } else {
                        detail.child(note("No result preview."))
                    };
                    view = view.child(detail);
                }
            }
        }
        if phases.is_empty() && agents.is_empty() {
            view = view.child(note(
                if self.message.running() && matches!(field(run, "status"), "pending" | "running") {
                    "Waiting for phases and agents…"
                } else {
                    "No phase or agent details reported."
                },
            ));
        }
        if let Some(s) = run["error"].as_str().filter(|s| !s.is_empty()) {
            view = view.child(plain("error", s.to_owned()).text_color(rgb(token("danger"))));
        }
        if run["limited"] == true {
            view = view.child(note("Display limit reached. More may exist."));
        }
        if let Some(script) = run["scriptPath"].as_str().filter(|s| !s.is_empty()) {
            let key = Flag::Updates(format!("script:{:?}", field(run, "id")));
            let expanded = self.opened(&key);
            view = view.child(
                row().child(
                    self.action(key, "Workflow script", expanded)
                        .child(disclosure(expanded))
                        .child("Workflow script"),
                ),
            );
            if expanded {
                view = view.child(
                    plain("script", script.to_owned())
                        .font_family(code_font())
                        .text_size(code_px(12.)),
                );
            }
        }
        if self.message.get("nativeWorkflows")["limited"] == true {
            view = view.child(note("Only the first 16 native workflow runs are shown."));
        }
        view
    }
}
