//! WorkflowStart.svelte: starts a workflow by hand at one of its triggers, its first manual one unless
//! another is chosen, with that trigger's inputs, on the computer chosen.
use super::{runs::trigger_name, trouble::trouble};
use crate::{
    model::HasModel,
    ui::{Button, Choice, Kind, TextStyles, dialog, dialog_actions},
    workflows::{
        changes::StartRun,
        form::{area, driver_picker, line, named, pick},
        going,
        steps::settings,
    },
};
use agent_studio_core::workflows::model::{
    Definition, DriverChoice, Node, TriggerKind, trigger_of,
};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window,
    div, px,
};
use serde::Deserialize;
use std::{collections::BTreeMap, rc::Rc, sync::Arc};

/// An input of a trigger, as the user fills it in.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Input {
    name: String,
    label: String,
    default: String,
    multiline: bool,
}

pub struct Start {
    id: SharedString,
    definition: Arc<Definition>,
    trigger: String,
    /// What was written over the inputs' defaults.
    values: BTreeMap<String, String>,
    driver: DriverChoice,
    busy: bool,
    error: Option<SharedString>,
    close: Rc<dyn Fn(&mut App)>,
}

fn starts(definition: &Definition) -> impl Iterator<Item = &Node> {
    let nodes = definition.graph.nodes.iter();
    nodes.filter(|node| node.kind == "start")
}

fn inputs_of(node: &Node) -> Vec<Input> {
    let settings = settings("start", &node.config);
    let inputs = settings.get("inputs").cloned().unwrap_or_default();
    serde_json::from_value(inputs).unwrap_or_default()
}

/// The trigger a run by hand starts at unless another is chosen.
fn first(definition: &Definition) -> String {
    let manual = starts(definition).find(|node| trigger_of(node) == TriggerKind::Manual);
    let any = manual.or_else(|| starts(definition).next());
    any.map(|node| node.id.clone()).unwrap_or_default()
}

impl Start {
    /// Starts the workflow `id`, which is `definition` now; `close` takes the dialog away.
    pub fn new(
        id: &SharedString,
        definition: Arc<Definition>,
        driver: DriverChoice,
        close: impl Fn(&mut App) + 'static,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.clone(),
            trigger: first(&definition),
            definition,
            values: BTreeMap::new(),
            driver,
            busy: false,
            error: None,
            close: Rc::new(close),
        }
    }

    fn inputs(&self) -> Vec<Input> {
        let mut nodes = starts(&self.definition);
        let chosen = nodes.find(|node| node.id == self.trigger);
        chosen.map(inputs_of).unwrap_or_default()
    }

    fn is_ready(&self) -> bool {
        !self.busy && !self.driver.preferred.is_empty() && !self.trigger.is_empty()
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if !self.is_ready() {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let inputs = self.inputs().into_iter().map(|input| {
            let written = self.values.get(&input.name).cloned();
            (input.name, written.unwrap_or(input.default))
        });
        let start = StartRun {
            workflow: self.id.clone(),
            inputs: inputs.collect(),
            driver: Some(self.driver.clone()),
            trigger: Some(self.trigger.clone()),
        };
        let flows = cx.model().flows.clone();
        let started = flows.update(cx, |flows, cx| flows.start_run(start, cx));
        let (id, close) = (self.id.clone(), self.close.clone());
        cx.spawn(async move |dialog, cx| {
            let started = started.await;
            let _ = dialog.update(cx, |dialog, cx| {
                match started {
                    Ok(run) => {
                        close(cx);
                        going::show_run(&id, Some(run), cx);
                    }
                    Err(error) => {
                        dialog.busy = false;
                        dialog.error = Some(error.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn field(&self, input: &Input, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(format!("start/{}", input.name));
        let label = if input.label.is_empty() {
            &input.name
        } else {
            &input.label
        };
        let label = SharedString::from(label.clone());
        let value = self.values.get(&input.name).unwrap_or(&input.default);
        let value = SharedString::from(value.clone());
        let (this, name) = (cx.entity(), input.name.clone());
        let typed = move |text: &SharedString, _: &mut Window, cx: &mut App| {
            this.update(cx, |start, cx| {
                start.values.insert(name.clone(), text.to_string());
                cx.notify();
            });
        };
        let control = match input.multiline {
            true => area(id, label.clone(), value)
                .rows(4)
                .labelled()
                .on_type(typed)
                .into_any_element(),
            false => {
                let this = cx.entity();
                line(id, label.clone(), value)
                    .labelled()
                    .on_type(typed)
                    .on_enter(move |_, cx| this.update(cx, |start, cx| start.start(cx)))
                    .into_any_element()
            }
        };
        named(label, control, cx).weight(500.).into_any_element()
    }
}

impl Render for Start {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let triggers: Vec<Choice> = starts(&self.definition)
            .map(|node| {
                let name = if node.title.is_empty() {
                    &node.key
                } else {
                    &node.title
                };
                Choice::new(node.id.clone(), name.clone()).detail(trigger_name(trigger_of(node)))
            })
            .collect();
        let this = cx.entity();
        let at = (triggers.len() > 1).then(|| {
            let this = this.clone();
            let at = pick(
                "start/at",
                "Start at",
                triggers,
                self.trigger.clone(),
                move |id, _, cx| {
                    this.update(cx, |start, cx| {
                        start.trigger = id.to_string();
                        cx.notify();
                    });
                },
            );
            named("Start at", at, cx)
        });
        let inputs = self.inputs();
        let fields: Vec<AnyElement> = inputs.iter().map(|input| self.field(input, cx)).collect();
        let drives = driver_picker("start/driver", self.driver.clone(), move |driver, _, cx| {
            this.update(cx, |start, cx| {
                start.driver = driver;
                cx.notify();
            });
        })
        .in_dialog();
        let (closes, cancels) = (self.close.clone(), self.close.clone());
        let error = self.error.clone();
        let actions = dialog_actions(cx)
            .child(
                Button::new("start/cancel", "Cancel")
                    .disabled(self.busy)
                    .on_click(move |_, _, cx| cancels(cx)),
            )
            .child(
                Button::new("start/run", if self.busy { "Starting…" } else { "Run" })
                    .kind(Kind::Primary)
                    .disabled(!self.is_ready())
                    .on_click(cx.listener(|start, _, _, cx| start.start(cx))),
            );
        dialog("start", format!("Run {}", self.definition.name))
            .busy(self.busy)
            .on_close(move |_, cx| closes(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .children(at)
                    .children(fields)
                    .child(drives)
                    .children(error.map(|error| trouble(error, cx)))
                    .child(actions),
            )
    }
}
