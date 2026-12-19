use super::{
    Response, Target, Ticket,
    model::{Action as Submit, Body, Plan, Private, Questions, Session},
    schema::Field,
};
use crate::{
    appearance::*,
    controls::{self, ButtonKind, Choice, Picked, Picker, command, text_button},
};
use gpui_kit::{
    component::{
        Sizable as _, Size as ControlSize,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        tooltip::Tooltip,
    },
    prelude::FluentBuilder as _,
    *,
};
use serde_json::Value;
use std::collections::HashMap;

type PlanRenderer = Box<dyn Fn(&str, &mut Window, &mut App) -> AnyElement>;
type ProbeRenderer = Box<dyn Fn(String) -> AnyElement>;
enum Widget {
    Text(Entity<InputState>),
    Select(Entity<Picker>),
    Checks(Vec<FocusHandle>),
}

/// Retain this entity while visiting other chats. Drop it on session change.
/// It never writes form data to a draft, profile or durable workspace.
pub struct Interview {
    state: Session,
    answers: HashMap<usize, Entity<TextareaState>>,
    options: Vec<FocusHandle>,
    heading: FocusHandle,
    fields: Vec<Widget>,
    plan: Option<PlanRenderer>,
    probe: Option<ProbeRenderer>,
    scroll: Option<ScrollHandle>,
    anchors: Vec<ScrollAnchor>,
    expanded: bool,
    motion: bool,
}
impl EventEmitter<Response> for Interview {}
impl Interview {
    pub fn new(target: Target, request: Value, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut form = Self {
            state: Session::new(target, request),
            answers: HashMap::new(),
            options: Vec::new(),
            heading: cx.focus_handle(),
            fields: Vec::new(),
            plan: None,
            probe: None,
            scroll: None,
            anchors: Vec::new(),
            expanded: true,
            motion: false,
        };
        form.page(w, cx);
        form
    }
    /// Supply the chat's trusted Markdown renderer for a complete plan-mode proposal.
    pub fn render_plan(
        mut self,
        render: impl Fn(&str, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.plan = Some(Box::new(render));
        self
    }
    pub fn motion(mut self, enabled: bool) -> Self {
        self.motion = enabled;
        self
    }
    /// Only optional geometry markers. Never expose a title, answer or private schema.
    pub(crate) fn inspect(mut self, mark: impl Fn(String) -> AnyElement + 'static) -> Self {
        self.probe = Some(Box::new(mark));
        self
    }
    pub fn track_parent(mut self, scroll: ScrollHandle) -> Self {
        self.scroll = Some(scroll);
        self
    }
    pub fn active(&self) -> bool {
        self.state.active()
    }
    pub fn hidden(&self) -> bool {
        self.state.hidden()
    }
    pub fn request_id(&self) -> &str {
        &self.state.id
    }
    pub fn current(&self, ticket: &Ticket) -> bool {
        self.state.current(ticket)
    }
    /// Dismiss picker overlays without forgetting what has been entered.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        for item in &self.fields {
            if let Widget::Select(p) = item
                && p.read(cx).is_open()
            {
                p.update(cx, |p, cx| p.dismiss(cx));
            }
        }
    }
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.hide(cx);
        self.fields.clear();
        self.anchors.clear();
        self.answers.clear();
        self.options.clear();
    }
    /// Withdraw on interruption, process loss or loss of the exact run's
    /// connection. The displayed receipt can no longer submit anything.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.state.close();
        self.clear(cx);
        cx.notify();
    }
    pub fn set_request(
        &mut self,
        target: Target,
        request: Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.replace(target, request) {
            self.clear(cx);
            self.expanded = true;
            self.page(w, cx);
            cx.notify();
        }
    }
    pub fn settle(
        &mut self,
        ticket: &Ticket,
        result: Result<Value, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fetching = self.state.loading();
        if self.state.settle(ticket, result) {
            if !self.state.active() {
                self.clear(cx);
            } else if fetching {
                self.build_fields(w, cx)
            } else {
                self.disable_pickers(false, cx)
            }
            cx.notify()
        }
    }
    fn disable_pickers(&self, disabled: bool, cx: &mut Context<Self>) {
        for widget in &self.fields {
            if let Widget::Select(p) = widget {
                p.update(cx, |p, cx| p.set_disabled(disabled, cx));
            }
        }
    }
    fn send(&mut self, action: Submit, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(response) = self.state.issue(action) {
            self.disable_pickers(true, cx);
            cx.emit(response)
        } else if let Some(index) = self.state.error_at {
            if let Some(anchor) = self.anchors.get(index) {
                anchor.scroll_to(w, cx);
            }
            match self.fields.get(index) {
                Some(Widget::Text(input)) => input.update(cx, |input, cx| input.focus(w, cx)),
                Some(Widget::Select(p)) => p.read(cx).focus_handle().clone().focus(w, cx),
                Some(Widget::Checks(checks)) => {
                    if let Some(first) = checks.first() {
                        first.focus(w, cx)
                    }
                }
                None => {}
            }
        }
        cx.notify();
    }
    fn page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.state.active() {
            return;
        }
        let Body::Questions(q) = &self.state.body else {
            return;
        };
        let page = q.page;
        let Some(current) = q.items.get(page) else {
            return;
        };
        self.options = (0..current.options.len())
            .map(|_| cx.focus_handle())
            .collect();
        self.answers.entry(page).or_insert_with(|| {
            let area = cx.new(|cx| {
                TextareaState::new(w, cx)
                    .rows(2)
                    .submit_on_enter(false)
                    .default_value(q.answers[page].custom.clone())
            });
            cx.subscribe_in(&area, w, move |s, input, event: &InputEvent, _, cx| {
                if !s.state.editable()
                    || !matches!(event, InputEvent::Change)
                    || s.answers.get(&page) != Some(input)
                {
                    return;
                }
                if let Body::Questions(q) = &mut s.state.body {
                    q.answers[page].enter(&q.items[page], input.read(cx).value().to_string());
                    s.state.error.clear();
                    cx.notify()
                }
            })
            .detach();
            area
        });
    }
    fn go(&mut self, page: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.state.editable() {
            return;
        }
        let Body::Questions(q) = &mut self.state.body else {
            return;
        };
        if page >= q.items.len() {
            return;
        }
        q.page = page;
        self.page(w, cx);
        self.heading.focus(w, cx);
        cx.notify()
    }
    fn choose(&mut self, option: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.state.editable() {
            return;
        }
        let Body::Questions(q) = &mut self.state.body else {
            return;
        };
        let item = &q.items[q.page];
        q.answers[q.page].choose(item, option);
        if !item.multi_select
            && let Some(input) = self.answers.get(&q.page)
            && !input.read(cx).value().is_empty()
        {
            input.update(cx, |field, cx| field.set_value("", w, cx))
        }
        self.state.error.clear();
        cx.notify();
    }
    fn choose_key(
        &mut self,
        index: usize,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = &event.keystroke.modifiers;
        if !self.state.editable()
            || modifiers.control
            || modifiers.alt
            || modifiers.platform
            || self.options.is_empty()
        {
            return;
        }
        let count = self.options.len();
        let index = match event.keystroke.key.as_str() {
            "up" | "left" => (index + count - 1) % count,
            "down" | "right" => (index + 1) % count,
            "home" => 0,
            "end" => count - 1,
            _ => return,
        };
        w.prevent_default();
        cx.stop_propagation();
        self.options[index].focus(w, cx);
        if matches!(&self.state.body,Body::Questions(q) if !q.items[q.page].multi_select) {
            self.choose(index, w, cx)
        }
    }
    fn build_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.fields.clear();
        self.anchors.clear();
        let Body::Mcp(_, Some(body)) = &self.state.body else {
            return;
        };
        for (index, field) in body.fields.iter().enumerate() {
            if let Some(scroll) = &self.scroll {
                self.anchors.push(ScrollAnchor::for_handle(scroll.clone()));
            }
            let value = body
                .values
                .get(&field.key)
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
                .unwrap_or_default();
            if field.kind == "array" {
                self.fields.push(Widget::Checks(
                    field.options.iter().map(|_| cx.focus_handle()).collect(),
                ));
            } else if field.kind == "boolean" || !field.options.is_empty() {
                let boolean = field.kind == "boolean";
                let options = if boolean {
                    vec![Choice::new("true", "Yes"), Choice::new("false", "No")]
                } else {
                    field
                        .options
                        .iter()
                        .map(|o| Choice::new(o.value.clone(), o.label.clone()))
                        .collect()
                };
                let picker = cx.new(|cx| {
                    let mut p = Picker::new(field.title.clone(), w, cx)
                        .field(true)
                        .fallback_to_first(false)
                        .searchable(options.len() > 8)
                        .placeholder("Choose an answer");
                    p.set_options(options, &value, cx);
                    p
                });
                cx.subscribe_in(&picker, w, move |s, widget, event: &Picked, _, cx| {
                    if !matches!(s.fields.get(index),Some(Widget::Select(p)) if p==widget) {
                        return;
                    }
                    let value = if boolean {
                        Value::Bool(event.id.as_ref() == "true")
                    } else {
                        Value::String(event.id.to_string())
                    };
                    s.enter(index, Some(value), cx)
                })
                .detach();
                self.fields.push(Widget::Select(picker));
            } else {
                let input = cx.new(|cx| InputState::new(w, cx).default_value(value));
                cx.subscribe_in(&input, w, move |s, widget, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change)
                        && matches!(s.fields.get(index),Some(Widget::Text(t)) if t==widget)
                    {
                        s.enter(
                            index,
                            Some(Value::String(widget.read(cx).value().to_string())),
                            cx,
                        )
                    }
                })
                .detach();
                self.fields.push(Widget::Text(input))
            }
        }
    }
    fn enter(&mut self, index: usize, value: Option<Value>, cx: &mut Context<Self>) {
        if !self.state.editable() {
            return;
        }
        if let Body::Mcp(_, Some(input)) = &mut self.state.body
            && let Some(field) = input.fields.get(index)
        {
            if let Some(value) = value {
                input.values.insert(field.key.clone(), value);
            } else if !field.required {
                input.values.remove(&field.key);
            }
            self.state.error_at = None;
            self.state.error.clear();
            cx.notify()
        }
    }
    fn reset_field(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.state.editable() {
            return;
        }
        match self.fields.get(index) {
            Some(Widget::Text(t)) => t.update(cx, |t, cx| t.set_value("", w, cx)),
            Some(Widget::Select(p)) => p.update(cx, |p, cx| p.set_selected("", cx)),
            _ => {}
        }
        self.enter(index, None, cx);
    }
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if !self.state.editable()
            || !(k.modifiers.control || k.modifiers.platform)
            || k.key != "enter"
            || event.is_held
        {
            return;
        }
        let action = match &self.state.body {
            Body::Questions(q)
                if q.last()
                    && q.complete()
                    && self
                        .answers
                        .get(&q.page)
                        .is_some_and(|a| !a.read(cx).is_composing()) =>
            {
                Submit::Submit
            }
            Body::Mcp(_, Some(body))
                if body.url.is_none()
                    && !self.fields.iter().any(|item| match item {
                        Widget::Select(p) => p.read(cx).is_open(),
                        Widget::Text(t) => t.read(cx).is_composing(),
                        _ => false,
                    }) =>
            {
                Submit::Accept
            }
            _ => return,
        };
        w.prevent_default();
        cx.stop_propagation();
        self.send(action, w, cx);
    }
    fn action(
        &self,
        id: &'static str,
        text: &'static str,
        style: ButtonKind,
        action: Submit,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        text_button(id, text, style)
            .flex_none()
            .when_some(self.probe.as_ref(), |d, mark| {
                if id == "send" {
                    d.child(mark("submit-answers".into()))
                        .when(self.state.editable() && enabled, |d| {
                            d.child(mark("submit-answers-ready".into()))
                        })
                } else {
                    d.child(mark(format!("interview-{id}")))
                }
            })
            .map(|d| {
                if self.state.editable() && enabled {
                    d.on_click(cx.listener(move |s, _, w, cx| s.send(action, w, cx)))
                } else {
                    inert(d).opacity(0.5)
                }
            })
    }
    fn question_view(&self, q: &Questions, cx: &Context<Self>) -> Div {
        let p = palette();
        let writing = self.state.target == Target::Writing;
        let active = self.state.editable();
        if !self.state.active() && !writing {
            return col()
                .gap(zoom_px(9.))
                .child(
                    command(
                        "past",
                        "Questions no longer awaiting answers",
                        ButtonKind::Quiet,
                    )
                    .justify_start()
                    .aria_expanded(self.expanded)
                    .gap(zoom_px(6.))
                    .child(icon(
                        if self.expanded {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        13.,
                        p.muted,
                    ))
                    .child(label("Questions no longer awaiting answers", 13., p.sub))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.expanded = !s.expanded;
                        cx.notify()
                    })),
                )
                .when(self.expanded, |d| {
                    d.children(
                        q.items
                            .iter()
                            .map(|question| title(question.question.clone(), 14., p.txt)),
                    )
                });
        }
        let total = q.items.len();
        let page = q.page;
        let mut headline = row().flex_wrap().gap(zoom_px(8.)).justify_between().child(
            row()
                .gap(zoom_px(8.))
                .child(icon("message-circle-question-mark", 16., p.orange))
                .child(title("Your input is needed", 14., p.txt)),
        );
        if writing {
            let text = label("Writing…", 12., p.muted).when_some(self.probe.as_ref(), |d, mark| {
                d.child(mark(format!("writing-question-{}", self.state.revision)))
            });
            headline = if self.motion {
                headline.child(text.with_animation(
                    "writing-pulse",
                    Animation::new(std::time::Duration::from_millis(1600)).repeat(),
                    |d, phase| d.opacity(0.75 + 0.25 * (phase * std::f32::consts::TAU).cos()),
                ))
            } else {
                headline.child(text)
            }
        } else if total > 1 {
            headline = headline.child(label(
                format!("Question {} of {total}", page + 1),
                12.,
                p.muted,
            ))
        }
        let mut card = col().gap(zoom_px(14.)).child(headline);
        if total > 1 {
            let mut steps = row()
                .flex_wrap()
                .gap(zoom_px(6.))
                .id("steps")
                .role(Role::Group)
                .aria_label("Question navigation");
            for (i, question) in q.items.iter().enumerate() {
                let answered = q.answers.get(i).is_some_and(|a| a.valid());
                let name = if question.header.is_empty() {
                    &question.question
                } else {
                    &question.header
                }
                .clone();
                let a11y = format!(
                    "Question {}: {name}{}",
                    i + 1,
                    if answered { ", answered" } else { "" }
                );
                let step = command(("step", i), a11y, ButtonKind::Secondary)
                    .min_h(controls::button_height())
                    .min_w(control_px(40.))
                    .gap(zoom_px(6.))
                    .px(zoom_px(10.))
                    .aria_selected(i == page)
                    .when(i == page, |d| {
                        d.border_color(rgba(token_rgba("accent-border")))
                            .bg(rgba(token_rgba("accent-soft")))
                            .text_color(rgb(p.accent_text))
                    })
                    .child((i + 1).to_string())
                    .child(icon("check", 14., p.green).opacity(if answered { 1. } else { 0. }))
                    .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx));
                steps = steps.child(if active {
                    step.on_click(cx.listener(move |s, _, w, cx| s.go(i, w, cx)))
                } else {
                    inert(step)
                });
            }
            card = card.child(steps)
        }
        let mut fields = col().gap(zoom_px(7.)).min_w_0();
        if let Some(item) = q.items.get(page) {
            fields = fields.child(
                title(item.question.clone(), 15., p.txt)
                    .w_full()
                    .min_h(ui_px(20.))
                    .id("heading")
                    .track_focus(&self.heading)
                    .tab_stop(false)
                    .role(Role::Heading)
                    .aria_label(item.question.clone()),
            );
            if !item.options.is_empty() {
                fields = fields.child(label(
                    if item.multi_select {
                        "Choose any that apply."
                    } else {
                        "Choose one."
                    },
                    13.,
                    p.muted,
                ));
                let mut options = col()
                    .gap(zoom_px(6.))
                    .w_full()
                    .min_w_0()
                    .id("choices")
                    .role(if item.multi_select {
                        Role::Group
                    } else {
                        Role::RadioGroup
                    })
                    .aria_label(item.question.clone());
                let selected = &q.answers[page].selected;
                let tab = item
                    .options
                    .iter()
                    .position(|o| selected.contains(&o.label))
                    .unwrap_or(0);
                for (i, opt) in item.options.iter().enumerate() {
                    let checked = selected.contains(&opt.label);
                    let mut choice = controls::button_base(("option", i), opt.label.clone())
                        .when_some(self.probe.as_ref(), |d, mark| {
                            d.child(mark(format!("answer-{i}")))
                                .when(checked, |d| d.child(mark(format!("checked-answer-{i}"))))
                        })
                        .w_full()
                        .items_start()
                        .justify_start()
                        .gap(zoom_px(11.))
                        .border_1()
                        .px(zoom_px(12.))
                        .py(zoom_px(10.))
                        .rounded(radius(10.))
                        .role(if item.multi_select {
                            Role::CheckBox
                        } else {
                            Role::RadioButton
                        })
                        .aria_toggled(toggled(checked))
                        .aria_selected(checked)
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(item.options.len())
                        .border_color(rgba(token_rgba(if checked {
                            "accent-border"
                        } else {
                            "border-strong"
                        })))
                        .bg(rgba(token_rgba(if checked {
                            "accent-soft"
                        } else {
                            "input-bg"
                        })))
                        .hover(|d| {
                            d.bg(rgba(palette().hover))
                                .text_color(rgb(palette().txt))
                                .border_color(rgba(token_rgba("border-hover")))
                        })
                        .active(|d| d.bg(rgba(palette().active)))
                        .child(indicator(item.multi_select, checked).mt(ui_px(2.)))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .gap(zoom_px(2.))
                                .child(
                                    label(opt.label.clone(), 14., p.txt)
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .when(!opt.description.is_empty(), |d| {
                                    d.child(label(opt.description.clone(), 13., p.muted))
                                }),
                        );
                    if !opt.description.is_empty() {
                        choice = choice.aria_description(opt.description.clone())
                    }
                    options = options.child(if active {
                        choice
                            .track_focus(&self.options[i])
                            .tab_stop(item.multi_select || i == tab)
                            .on_key_down(cx.listener(move |s, e, w, cx| s.choose_key(i, e, w, cx)))
                            .on_click(cx.listener(move |s, _, w, cx| s.choose(i, w, cx)))
                    } else {
                        inert(choice)
                    });
                }
                fields = fields.child(options)
            }
            fields = fields.child(
                label(
                    if item.options.is_empty() {
                        "Your answer"
                    } else {
                        "Your own answer"
                    },
                    12.,
                    p.muted,
                )
                .mt(zoom_px(5.)),
            );
            let editor = input_frame(false)
                .min_h(control_px(64.))
                .when_some(self.probe.as_ref(), |d, mark| {
                    d.child(mark("answer-text".into()))
                });
            fields = fields.child(if let Some(input) = self.answers.get(&page) {
                editor.child(
                    Textarea::new(input)
                        .appearance(false)
                        .bordered(false)
                        .disabled(!active)
                        .with_size(ControlSize::Size(ui_px(14.)))
                        .aria_label(format!("Your answer: {}", item.question)),
                )
            } else {
                editor
            });
        } else {
            fields = fields.min_h(ui_px(21.))
        }
        card = card.child(fields);
        if total > 1 && q.last() && !q.complete() && !writing {
            card = card.child(label("Answer all questions to send.", 13., p.muted))
        }
        card = card.children(self.error());
        let mut actions = row().gap(zoom_px(8.)).flex_wrap();
        if page > 0 {
            let back = text_button("back", "Back", ButtonKind::Secondary)
                .when_some(self.probe.as_ref(), |d, mark| {
                    d.child(mark("interview-back".into()))
                });
            actions = actions.child(if active {
                back.on_click(cx.listener(move |s, _, w, cx| s.go(page - 1, w, cx)))
            } else {
                inert(back)
            })
        }
        if q.last() || total == 0 {
            actions = actions.child(self.action(
                "send",
                if self.state.busy() {
                    "Sending…"
                } else {
                    "Send answers"
                },
                ButtonKind::Primary,
                Submit::Submit,
                q.complete(),
                cx,
            ));
        } else {
            let next = text_button("next", "Next", ButtonKind::Primary)
                .when_some(self.probe.as_ref(), |d, mark| {
                    d.child(mark("interview-next".into()))
                });
            actions = actions.child(if active {
                next.on_click(cx.listener(move |s, _, w, cx| s.go(page + 1, w, cx)))
            } else {
                inert(next)
            })
        }
        card.child(actions.child(self.action(
            "skip",
            "Skip questions",
            ButtonKind::Quiet,
            Submit::Skip,
            true,
            cx,
        )))
    }
    fn plan_view(&self, plan: &Plan, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let mut body = col().gap(zoom_px(12.));
        if !plan.text.is_empty() {
            let rendered = if let Some(render) = &self.plan {
                render(&plan.text, w, cx)
            } else {
                label(plan.text.clone(), 14., p.prose).into_any_element()
            };
            body = body.child(proposed_plan("approval-plan", rendered, true, false, false));
        }
        if !self.state.active() {
            let text = match (plan.decision, plan.enter) {
                (Some(true), true) => "Plan mode entry approved.",
                (Some(true), false) => "Plan approved for implementation.",
                (Some(false), _) => "Plan-mode change declined.",
                _ => "Plan approval is no longer available.",
            };
            return body.child(label(text, 13., p.muted));
        }
        let (question, yes, no) = if plan.enter {
            (
                "Claude wants to enter plan mode.",
                "Enter plan mode",
                "Decline",
            )
        } else {
            (
                "Approve this plan and let Claude implement it?",
                "Approve and implement",
                "Keep planning",
            )
        };
        body.child(label(question, 14., p.txt).font_weight(FontWeight::MEDIUM))
            .child(
                row()
                    .flex_wrap()
                    .gap(zoom_px(8.))
                    .child(self.action(
                        "yes",
                        yes,
                        ButtonKind::Primary,
                        Submit::Plan(true),
                        true,
                        cx,
                    ))
                    .child(self.action(
                        "no",
                        no,
                        ButtonKind::Secondary,
                        Submit::Plan(false),
                        true,
                        cx,
                    )),
            )
            .children(self.error())
    }
    fn error(&self) -> Option<Stateful<Div>> {
        let e = &self.state.error;
        (!e.is_empty()).then(|| {
            label(e.clone(), 13., token("danger"))
                .id("error")
                .when_some(self.probe.as_ref(), |d, mark| {
                    d.child(mark("interview-error".into()))
                })
                .role(Role::Alert)
                .aria_label(e.clone())
        })
    }
    fn field(
        &self,
        index: usize,
        field: &Field,
        body: &Private,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = palette();
        let active = self.state.editable();
        let invalid = self.state.error_at == Some(index);
        let mut content = col()
            .min_w_0()
            .gap(zoom_px(6.))
            .mt(zoom_px(6.))
            .child(title(
                format!(
                    "{}{}",
                    field.title,
                    if field.required { " *" } else { " (optional)" }
                ),
                14.,
                if invalid { token("danger") } else { p.txt },
            ));
        if !field.description.is_empty() {
            content = content.child(label(field.description.clone(), 13., p.muted))
        }
        match self.fields.get(index) {
            Some(Widget::Text(t)) => {
                content = content.child(
                    input_frame(invalid).min_h(controls::button_height()).child(
                        Input::new(t)
                            .appearance(false)
                            .bordered(false)
                            .disabled(!active)
                            .with_size(ControlSize::Size(ui_px(14.)))
                            .aria_label(field.title.clone()),
                    ),
                );
            }
            Some(Widget::Select(picker)) => content = content.child(picker.clone()),
            Some(Widget::Checks(checks)) => {
                for (option, (choice, focus)) in field.options.iter().zip(checks).enumerate() {
                    let checked = body
                        .values
                        .get(&field.key)
                        .and_then(Value::as_array)
                        .is_some_and(|items| items.iter().any(|v| v == &choice.value));
                    let check = command(
                        (SharedString::from(format!("check-{index}")), option),
                        choice.label.clone(),
                        ButtonKind::Quiet,
                    )
                    .justify_start()
                    .min_h(control_px(if touch_controls() { 40. } else { 26. }))
                    .gap(zoom_px(9.))
                    .role(Role::CheckBox)
                    .aria_toggled(toggled(checked))
                    .child(indicator(true, checked))
                    .child(label(choice.label.clone(), 13., p.sub).flex_1());
                    content = content.child(if active {
                        check
                            .track_focus(focus)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if s.state.editable()
                                    && let Body::Mcp(_, Some(input)) = &mut s.state.body
                                {
                                    input.toggle(index, option);
                                    s.state.error.clear();
                                    s.state.error_at = None;
                                    cx.notify()
                                }
                            }))
                    } else {
                        inert(check)
                    });
                }
            }
            _ => {}
        }
        if let Some(pattern) = &field.pattern {
            content = content.child(
                label(format!("Required format: {pattern}"), 13., p.muted).font_family(code_font()),
            )
        }
        if !field.required && body.values.contains_key(&field.key) {
            let clear = command(
                ("clear", index),
                format!("Clear {}", field.title),
                ButtonKind::Quiet,
            )
            .min_h(control_px(25.))
            .child(label(format!("Clear {}", field.title), 12., p.sub));
            content = content.child(row().child(if active {
                clear.on_click(cx.listener(move |s, _, w, cx| s.reset_field(index, w, cx)))
            } else {
                inert(clear)
            }))
        }
        content
            .id(("mcp-field", index))
            .when_some(self.probe.as_ref(), |d, mark| {
                d.child(mark(format!("interview-field-{index}")))
            })
            .anchor_scroll(self.anchors.get(index).cloned())
    }
    fn mcp(&self, server: &str, body: Option<&Private>, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut card = col().min_w_0().gap(zoom_px(9.)).child(
            row()
                .flex_wrap()
                .gap(zoom_px(8.))
                .child(title(server.to_owned(), 14., p.txt))
                .child(label("requests your input", 13., p.muted)),
        );
        let mut actions = row().flex_wrap().gap(zoom_px(8.)).mt(zoom_px(3.));
        if self.state.loading() {
            card = card.child(label("Loading request…", 13., p.muted));
        } else if let Some(input) = body {
            card = card.child(label(input.message.clone(), 14., p.txt));
            if let Some(url) = &input.url {
                card = card
                    .child(label("Open this page to continue.", 14., p.txt))
                    .child(
                        label(url.clone(), 12., p.sub)
                            .font_family(code_font())
                            .rounded(radius(7.))
                            .bg(rgb(token("code-bg")))
                            .px(zoom_px(10.))
                            .py(zoom_px(6.))
                            .border_1()
                            .border_color(rgb(p.line)),
                    )
                    .child(row().child(self.action(
                        "open",
                        "Open page",
                        ButtonKind::Secondary,
                        Submit::Open,
                        true,
                        cx,
                    )));
                actions = actions.child(self.action(
                    "continue",
                    "Continue",
                    ButtonKind::Primary,
                    Submit::Accept,
                    input.opened,
                    cx,
                ));
            } else {
                card = card.child(label(
                    format!("Sent to {server}. Don’t enter passwords or other secrets."),
                    13.,
                    p.muted,
                ));
                for (i, field) in input.fields.iter().enumerate() {
                    card = card.child(self.field(i, field, input, cx))
                }
                card = card.child(row().child(self.action(
                    "accept",
                    if self.state.busy() {
                        "Sending…"
                    } else {
                        "Send answers"
                    },
                    ButtonKind::Primary,
                    Submit::Accept,
                    true,
                    cx,
                )));
            }
        } else {
            actions = actions.child(self.action(
                "retry",
                "Retry loading",
                ButtonKind::Secondary,
                Submit::Fetch,
                true,
                cx,
            ));
        }
        card.children(self.error()).child(
            actions
                .child(self.action(
                    "decline",
                    "Decline",
                    ButtonKind::Secondary,
                    Submit::Decline,
                    true,
                    cx,
                ))
                .child(self.action(
                    "cancel",
                    "Cancel",
                    ButtonKind::Secondary,
                    Submit::Cancel,
                    true,
                    cx,
                )),
        )
    }
}

/// Shared by Claude approvals, Gemini artifacts and Codex plan streams.
/// Older records can be complete on the agent and incomplete on disk.
pub fn proposed_plan(
    id: impl Into<ElementId>,
    body: impl IntoElement,
    complete: bool,
    running: bool,
    truncated: bool,
) -> Stateful<Div> {
    let p = palette();
    col()
        .id(id)
        .role(Role::Group)
        .aria_label("Proposed plan")
        .w_full()
        .min_w_0()
        .relative()
        .bg(rgb(p.sheet))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(radius(10.))
        .pl(zoom_px(18.))
        .pr(zoom_px(16.))
        .py(zoom_px(14.))
        .gap(zoom_px(8.))
        .child(
            // GPUI's overflow mask is rectangular, so a flat strip
            // would overpaint the rounded corners on both targets.
            div()
                .absolute()
                .inset_0()
                .rounded(radius(10.))
                .border_l(zoom_px(3.))
                .border_color(rgb(p.accent_strong)),
        )
        .child(
            title("Proposed plan", 11., p.accent_text)
                .id("title")
                .role(Role::Heading)
                .aria_label("Proposed plan"),
        )
        .when(!complete, |d| {
            d.child(label(
                if running {
                    "Drafting plan…"
                } else {
                    "Plan was not completed."
                },
                13.,
                p.muted,
            ))
        })
        .child(body)
        .when(truncated, |d| {
            d.child(label("Only part of this plan is available.", 13., p.muted))
        })
}
fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}
fn inert(d: Stateful<Div>) -> Stateful<Div> {
    d.tab_stop(false)
        .cursor_default()
        .aria_description("Unavailable")
}
fn input_frame(invalid: bool) -> Div {
    col()
        .justify_center()
        .min_w_0()
        .w_full()
        .px(zoom_px(10.))
        .py(zoom_px(5.))
        .bg(rgba(token_rgba("input-bg")))
        .border_1()
        .rounded(radius(7.))
        .border_color(rgba(token_rgba(if invalid {
            "danger-border"
        } else {
            "border-strong"
        })))
        .in_focus(|d| d.border_color(rgba(token_rgba("focus-ring"))))
}
fn indicator(check: bool, selected: bool) -> Div {
    let p = palette();
    center()
        .size(control_px(16.))
        .flex_none()
        .rounded(if check { radius(4.) } else { control_px(8.) })
        .border_1()
        .border_color(rgb(if selected { p.accent_strong } else { p.dim }))
        .when(selected, |d| {
            if check {
                d.bg(rgb(p.accent)).child(icon("check", 13., p.accent_fg))
            } else {
                d.child(div().size(control_px(8.)).rounded_full().bg(rgb(p.accent)))
            }
        })
}
impl Render for Interview {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.hidden() {
            return div().into_any_element();
        }
        if self.state.fetch_due
            && let Some(request) = self.state.issue(Submit::Fetch)
        {
            cx.emit(request)
        }
        let p = palette();
        let writing = self.state.target == Target::Writing;
        let active = self.state.active() || writing;
        let (name, body) = match &self.state.body {
            Body::Questions(q) => ("Agent questions", self.question_view(q, cx)),
            Body::Approval(plan) => ("Plan mode approval", self.plan_view(plan, w, cx)),
            Body::Mcp(receipt, _) if !active => {
                let status = if self.state.sent {
                    "response sent"
                } else if receipt.status == "pending" {
                    "closed"
                } else {
                    &receipt.status
                };
                return label(
                    format!("{} · MCP request {status}", receipt.server_name),
                    13.,
                    p.muted,
                )
                .into_any_element();
            }
            Body::Mcp(receipt, private) => (
                "MCP request",
                self.mcp(&receipt.server_name, private.as_deref(), cx),
            ),
            Body::Invalid => {
                return label("This request is unavailable.", 13., token("danger"))
                    .into_any_element();
            }
        };
        let approval = matches!(self.state.body, Body::Approval(_));
        let tint = rgba(token_rgba(if active {
            "warning-soft"
        } else {
            "accent-soft"
        }));
        let card = col()
            .w_full()
            .flex_none()
            .min_w_0()
            .mx_0()
            .my(zoom_px(15.))
            .px(zoom_px(if approval { 16. } else { 18. }))
            .py(zoom_px(if approval { 14. } else { 16. }))
            .font_family(interface_font())
            .bg(rgb(p.sheet))
            .border_1()
            .rounded(radius(14.))
            .border_color(rgba(token_rgba(if active {
                "warning"
            } else {
                "accent-border"
            })))
            .when(approval, |d| d.bg(tint))
            .when(!approval, |d| {
                d.shadow(vec![BoxShadow {
                    color: tint.into(),
                    offset: Point::default(),
                    blur_radius: px(0.),
                    spread_radius: zoom_px(4.),
                    inset: false,
                }])
            })
            .when(matches!(self.state.body, Body::Mcp(..)), |d| {
                d.max_w(ui_px(640.))
            })
            .id("interview")
            .role(Role::Group)
            .aria_label(name)
            .tab_group()
            .capture_key_down(cx.listener(Self::key))
            .child(body);
        appear(card, "interview-in", writing && self.motion)
    }
}
