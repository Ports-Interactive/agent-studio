//! A static run's steps: what each does as it starts, what it waits for, and what it hands to the
//! steps after it (`tickStatic` and what it calls in src/lib/workflow-engine.ts).
use super::{
    super::{
        chat::{self, at_a_limit, chat_text, interrupted, persists, uncertain, Chat},
        host::{Command, NewChat, Progress, Readiness, Unmade},
        js,
        model::{
            self, config, keyed_chat_id, Activation, Actor, AgentConfig, AgentStatus, AlertKind,
            AskConfig, Asked, Asker, Buttons, ChatTarget, Child, Choice, CommandConfig,
            ConditionConfig, ConfirmConfig, EndConfig, EventInput, Job, LoopConfig, LoopState,
            MessageConfig, MessageRef, Mode, Node, NotifyConfig, OnError, Origin, Output, Parent,
            Question, QuestionStatus, ReadConfig, Role, RunStatus, ScreenActionConfig,
            ScreenConfig, ScreenDataConfig, SetConfig, Stage, Target, WaitConfig, WaitFor,
            WorkflowConfig, WORKFLOW_ACCOUNT,
        },
        templates,
    },
    clock, queued, static_run, Driver, Halt, NewMission, Source, MINUTE,
};
use crate::{
    relay_sync::json::{list, message_text, text},
    sends::places::Place,
};
use jiff::Timestamp;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

/// How many steps one look at a run starts at most: a longer chain of instant steps goes on with
/// the next.
const STARTED_AT_ONCE: usize = 500;
/// How deep a value a merge hands on nests at most. One that a loop passes again and again nests a
/// list deeper each time, until no reader of the run can read it back; past this it goes as text.
const DEEPEST: usize = 64;
/// How much text a merge's branches hand on at most, in bytes: a run holds it several times over,
/// and no reader of a run takes a text of more than 512 MB. Branches that go back into their merge
/// double it each time round.
const LARGEST: usize = 128 << 20;

/// The scope of a loop's item.
fn child_scope(scope: &str, repeats: &str, index: u64) -> String {
    if scope.is_empty() {
        format!("{repeats}#{index}")
    } else {
        format!("{scope}/{repeats}#{index}")
    }
}

fn depth(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(depth).max().unwrap_or(0),
        Value::Object(fields) => 1 + fields.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

fn parsed(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

/// When a Wait step's HH:MM (the next such time) or date and time is (`untilTime`).
pub fn until_time(text: &str, now: i64) -> Option<i64> {
    static CLOCK: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = CLOCK.get_or_init(|| {
        regex::Regex::new("^([01]?[0-9]|2[0-3]):([0-5][0-9])$").expect("the pattern is valid")
    });
    let Some(time) = pattern.captures(js::trim(text)) else {
        return js::parse_date(text);
    };
    let zone = js::local_zone();
    let (hour, minute) = (time[1].parse().ok()?, time[2].parse().ok()?);
    let today = Timestamp::from_millisecond(now)
        .ok()?
        .to_zoned(zone.clone())
        .date();
    let at = js::instant(today.at(hour, minute, 0, 0), &zone)?;
    if at > now {
        Some(at)
    } else {
        js::instant(today.tomorrow().ok()?.at(hour, minute, 0, 0), &zone)
    }
}

/// What a Command step's card says while its job waits at the reservations gate.
fn gate_text(waiting: &str) -> &'static str {
    match waiting {
        "build" => "Waiting for a build slot",
        "room" => "Waiting for room to run",
        _ => "Waiting for the computer",
    }
}

impl Driver {
    pub(super) fn node(&self, id: &str) -> Option<&Node> {
        self.run.graph.node(id)
    }
    fn node_of(&self, activation: &str) -> Option<Node> {
        self.activation(activation)
            .and_then(|activation| self.node(&activation.node_id))
            .cloned()
    }

    /// A new activation of a step, queued to start.
    fn activate(
        &mut self,
        node: &str,
        scope: &str,
        input: Option<Output>,
        from: Option<Origin>,
    ) -> String {
        let id = self.host.new_id();
        self.run.activations.push(Activation {
            input,
            from,
            ..queued(id.clone(), node.into(), scope.into(), self.at())
        });
        self.change();
        id
    }

    pub(super) fn tick_static(&mut self) -> Result<(), String> {
        let ids = |driver: &Self| -> Vec<String> {
            let activations = driver.run.activations.iter();
            let going = activations
                .filter(|activation| matches!(activation.status, Stage::Running | Stage::Waiting));
            going.map(|activation| activation.id.clone()).collect()
        };
        for id in ids(self) {
            if self.run.status != RunStatus::Running {
                return Ok(());
            }
            let Some(activation) = self.activation(&id) else {
                continue;
            };
            match activation.status {
                Stage::Running if activation.job.is_some() => self.follow_command(&id),
                Stage::Running if activation.reply_id.is_some() => self.follow_reply(&id),
                Stage::Waiting => self.follow_wait(&id),
                _ => {}
            }
        }
        // Steps that end at once hand over to more, and ended loop items and merges to the steps
        // after them; a tick goes on until nothing more is ready, and leaves a long chain of
        // instant steps to the next tick.
        let mut started = 0;
        while started < STARTED_AT_ONCE && self.run.status == RunStatus::Running {
            let next = |driver: &Self| {
                let mut activations = driver.run.activations.iter();
                activations
                    .find(|activation| activation.status == Stage::Queued)
                    .map(|activation| activation.id.clone())
            };
            if let Some(id) = next(self) {
                self.start(&id)?;
                started += 1;
                continue;
            }
            self.settle_scopes();
            if next(self).is_none() {
                break;
            }
        }
        if self.run.status == RunStatus::Running {
            self.complete();
        }
        Ok(())
    }

    /// Whether nothing of a scope, or of the loop items inside it, is still to do.
    fn quiescent(&self, scope: &str) -> bool {
        !self.run.activations.iter().any(|activation| {
            within(&activation.scope, scope)
                && activation.status.open()
                && activation.wait_for != Some(WaitFor::Merge)
        })
    }

    /// Loop items and merges whose scope has nothing left to do.
    fn settle_scopes(&mut self) {
        // Deeper scopes first, so an inner loop ends before the outer item it belongs to.
        let mut loops: Vec<(usize, String)> = self
            .run
            .activations
            .iter()
            .filter(|activation| {
                activation.status == Stage::Running && activation.repeats.is_some()
            })
            .map(|activation| (activation.scope.split('/').count(), activation.id.clone()))
            .collect();
        loops.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
        for (_, id) in loops {
            self.settle_loop(&id);
        }
        if self.quiescent("") {
            self.fire_merges("");
        }
    }

    fn settle_loop(&mut self, id: &str) {
        let Some((scope, mut state)) = self
            .activation(id)
            .and_then(|found| Some((found.scope.clone(), found.repeats.clone()?)))
        else {
            return;
        };
        let mut moved = false;
        for index in 0..state.next {
            if state.finished.contains(&index) {
                continue;
            }
            let item = child_scope(&scope, id, index);
            if !self.quiescent(&item) {
                continue;
            }
            // Merges of the item that still wait go on with what reached them.
            self.fire_merges(&item);
            if !self.quiescent(&item) {
                continue;
            }
            let at = index as usize;
            if state.outputs.len() <= at {
                state.outputs.resize(at + 1, String::new());
            }
            state.outputs[at] = self.last_output(&item);
            state.finished.push(index);
            state.done += 1;
            moved = true;
        }
        let left = state.items.len() as u64;
        if !state.parallel && state.next < left && state.finished.len() as u64 == state.next {
            let next = state.next;
            state.next += 1;
            moved = true;
            self.iterate(id, &scope, &state, next);
        }
        let ended = state.finished.len() as u64 >= left;
        let outputs = ended.then(|| state.outputs.clone());
        if moved {
            self.update(id, |activation| activation.repeats = Some(state));
        }
        if let Some(outputs) = outputs {
            let outputs = Value::from(outputs);
            self.finish(
                id,
                Output::with(js::pretty(&outputs), Some(outputs)),
                "done",
            );
        }
    }

    fn fire_merges(&mut self, scope: &str) {
        let waiting: Vec<(String, String)> = self
            .run
            .activations
            .iter()
            .filter(|activation| {
                activation.status == Stage::Waiting
                    && activation.wait_for == Some(WaitFor::Merge)
                    && activation.scope == scope
            })
            .map(|activation| (activation.id.clone(), activation.node_id.clone()))
            .collect();
        for (id, node) in waiting {
            self.merge(&id, &node);
        }
    }

    /// The text of the latest step to end in a scope, for a loop item's output.
    fn last_output(&self, scope: &str) -> String {
        let last = self
            .run
            .activations
            .iter()
            .filter(|found| within(&found.scope, scope) && found.status == Stage::Done)
            .max_by(|a, b| by_end(a, b));
        last.map(|last| self.output_text(last.output.as_ref()))
            .unwrap_or_default()
    }

    /// Completes the run once nothing is left to do.
    fn complete(&mut self) {
        let activations = &self.run.activations;
        let merging = activations.iter().any(|activation| {
            activation.wait_for == Some(WaitFor::Merge) && activation.status == Stage::Waiting
        });
        if merging || !self.quiescent("") {
            return;
        }
        let mut ended: Vec<&Activation> = activations
            .iter()
            .filter(|activation| activation.status == Stage::Done)
            .collect();
        ended.sort_by(|a, b| by_end(a, b));
        let is_end = |found: &&&Activation| {
            self.node(&found.node_id)
                .is_some_and(|node| node.kind == "end")
        };
        let last = ended.iter().rev().find(is_end).or(ended.last());
        let output = self
            .run
            .output
            .clone()
            .unwrap_or_else(|| self.output_text(last.and_then(|last| last.output.as_ref())));
        let said = js::first_line(&output).to_owned();
        self.run.output = Some(output);
        self.run.status = RunStatus::Completed;
        self.run.ended_at = Some(self.at());
        self.run.detail.clear();
        self.close_chats();
        self.event(EventInput::new("completed", "Completed"));
        let said = if said.is_empty() {
            "Completed".into()
        } else {
            said
        };
        self.alert(AlertKind::Completed, said);
        self.change();
    }

    /// Starts a queued activation.
    fn start(&mut self, id: &str) -> Result<(), String> {
        let Some(node) = self.node_of(id) else {
            self.fail(id, "This step is no longer in the workflow.");
            return Ok(());
        };
        let Some(activation) = self.activation(id) else {
            return Ok(());
        };
        // Waiting for a computer, an account, a chat or a usage reset, or continuing an interrupted
        // reply, is not another try.
        let again = activation.resume == Some(true)
            || matches!(
                activation.wait_for,
                Some(WaitFor::Usage | WaitFor::Ready | WaitFor::Chat | WaitFor::Reply)
            );
        let first = !again && activation.attempts == 0;
        let at = self.at();
        self.update(id, |activation| {
            activation.status = Stage::Running;
            activation.attempts = if again {
                activation.attempts.max(1)
            } else {
                activation.attempts + 1
            };
            activation.started_at.get_or_insert(at);
            activation.wait = None;
            activation.wait_for = None;
            activation.wait_until = None;
        });
        if first {
            self.event(
                EventInput::new("step", format!("{} started", node.name()))
                    .about("nodeId", &node.id)
                    .about("activationId", id),
            );
        }
        match self.perform(id, &node) {
            Ok(()) => Ok(()),
            Err(Halt::Failed(error)) => {
                self.fail(id, &error);
                Ok(())
            }
            // Nothing went out: it starts again once the run can be saved, under the same ids.
            Err(Halt::Unsaved(error)) => {
                let until = self.now() + 5_000;
                self.wait(id, WaitFor::Ready, "Waiting to save the run", Some(until));
                Err(error)
            }
        }
    }

    fn perform(&mut self, id: &str, node: &Node) -> Result<(), Halt> {
        let render = |driver: &Self, text: &str| driver.render(text, id);
        // A question whose template gives nothing is its step's name: no reader takes a run that
        // asks nothing.
        let asks = |driver: &Self, text: &str| {
            let question = driver.render(text, id);
            if js::trim(&question).is_empty() {
                node.name().to_owned()
            } else {
                question
            }
        };
        match node.kind.as_str() {
            "start" => {
                // The trigger that started the run hands over what fired it; a manual one, its
                // inputs.
                let fired = self.run.trigger.as_ref();
                let fired = fired.filter(|trigger| trigger.node_id == node.id);
                let output =
                    match fired.and_then(|trigger| Some((trigger, trigger.payload.clone()?))) {
                        Some((trigger, payload)) => {
                            let text = if trigger.text.is_empty() {
                                js::pretty(&payload)
                            } else {
                                trigger.text.clone()
                            };
                            Output::with(text, Some(payload))
                        }
                        None => {
                            let inputs = json!(self.run.inputs);
                            Output::with(js::pretty(&inputs), Some(inputs))
                        }
                    };
                self.finish(id, output, "out");
            }
            "agent" | "screen" => return self.start_agent(id, node),
            "message" => return self.start_message(id, node),
            "read" => {
                let config: ReadConfig = config(node, "read");
                let chat = self.target_chat(&config.chat, id);
                let chat = chat.ok_or("Its chat is not available.")?;
                let text = chat_text(&chat, config.what, config.count as usize);
                self.finish(id, Output::text(text), "out");
            }
            "condition" => {
                let config: ConditionConfig = config(node, "condition");
                let holds = templates::condition_holds(
                    &config.op,
                    &render(self, &config.left),
                    &render(self, &config.right),
                    config.ignore_case,
                );
                let input = self.input(id);
                self.finish(id, input, if holds { "true" } else { "false" });
            }
            "loop" => {
                let config: LoopConfig = config(node, "loop");
                let items = templates::loop_items(self.raw(&config.items, id).as_ref());
                if items.is_empty() {
                    self.finish(id, Output::with("[]", Some(json!([]))), "done");
                    return Ok(());
                }
                let state = LoopState {
                    next: if config.parallel {
                        items.len() as u64
                    } else {
                        1
                    },
                    items,
                    done: 0,
                    outputs: Vec::new(),
                    parallel: config.parallel,
                    finished: Vec::new(),
                };
                let scope = self.scope(id);
                self.update(id, |activation| activation.repeats = Some(state.clone()));
                for index in 0..state.next {
                    self.iterate(id, &scope, &state, index);
                }
            }
            "merge" => {}
            "wait" => {
                let config: WaitConfig = config(node, "wait");
                let now = self.now();
                let until = if config.mode == "for" {
                    let unit = match config.unit.as_str() {
                        "seconds" => 1e3,
                        "hours" => 36e5,
                        "days" => 864e5,
                        _ => 6e4,
                    };
                    now.saturating_add((config.amount * unit) as i64)
                } else {
                    until_time(&render(self, &config.until), now)
                        .ok_or("Give a time like 14:30 or a date and time.")?
                };
                if until <= now {
                    let input = self.input(id);
                    self.finish(id, input, "out");
                } else {
                    let text = format!("Waiting until {}", clock(until));
                    self.wait(id, WaitFor::Time, &text, Some(until));
                }
            }
            "ask" => {
                let config: AskConfig = config(node, "ask");
                let question = self.host.new_id();
                let options = config.choices.iter();
                let options = options
                    .map(|choice| render(self, choice))
                    .filter(|choice| !js::trim(choice).is_empty())
                    .collect();
                let asked = asks(self, &config.question);
                let header = render(self, &config.header);
                self.ask(id, question, header, asked, options, config.multiple, None);
                self.wait(id, WaitFor::Question, "Waiting for your answer", None);
            }
            "confirm" => {
                let config: ConfirmConfig = config(node, "confirm");
                let question = self.host.new_id();
                let asked = asks(self, &config.question);
                let or = |text: String, otherwise: &str| match js::trim(&text) {
                    "" => otherwise.to_owned(),
                    text => text.to_owned(),
                };
                let approve = or(render(self, &config.approve), "Approve");
                let mut reject = or(render(self, &config.reject), "Reject");
                if reject == approve {
                    reject.push_str(" (no)");
                }
                let header = render(self, &config.header);
                let options = vec![approve.clone(), reject.clone()];
                let buttons = Buttons { approve, reject };
                self.ask(id, question, header, asked, options, false, Some(buttons));
                self.wait(id, WaitFor::Question, "Waiting for your approval", None);
            }
            "notify" => {
                let config: NotifyConfig = config(node, "notify");
                let parts = [render(self, &config.title), render(self, &config.text)];
                let parts: Vec<String> = parts
                    .into_iter()
                    .filter(|part| !js::trim(part).is_empty())
                    .collect();
                let text = parts.join(": ");
                let shown = [text.as_str(), node.title.as_str(), "Notification"]
                    .into_iter()
                    .find(|text| !text.is_empty())
                    .unwrap_or_default()
                    .to_owned();
                self.alert(AlertKind::Notify, shown);
                self.event(EventInput::new("notify", text).about("nodeId", &node.id));
                let input = self.input(id);
                self.finish(id, input, "out");
            }
            "command" => return self.start_command(id, node),
            "set" => {
                let config: SetConfig = config(node, "set");
                let mut values = Map::new();
                for entry in &config.values {
                    let text = render(self, &entry.value);
                    let value = if entry.json {
                        parsed(&text).ok_or_else(|| format!("{} is not valid JSON.", entry.name))?
                    } else {
                        text.into()
                    };
                    values.insert(entry.name.clone(), value);
                }
                let values = Value::Object(values);
                self.finish(id, Output::with(js::pretty(&values), Some(values)), "out");
            }
            "screenAction" => {
                let config: ScreenActionConfig = config(node, "screenAction");
                let params = config
                    .params
                    .iter()
                    .map(|(name, value)| (name.clone(), render(self, value).into()))
                    .collect();
                let outcome = self.host.run_screen(
                    &config.environment_id,
                    &config.screen_id,
                    &config.action,
                    params,
                )?;
                if outcome.exit_code != Some(0) {
                    return Err(
                        ended_badly("The action", &outcome.stderr, outcome.exit_code).into(),
                    );
                }
                let json = parsed(&outcome.stdout);
                self.finish(id, Output::with(outcome.stdout, json), "out");
            }
            "screenData" => {
                let config: ScreenDataConfig = config(node, "screenData");
                let (environment, screen) = (&config.environment_id, &config.screen_id);
                if config.op == "load" {
                    let mut values = self.host.load_screen(environment, screen)?;
                    let value = values.remove(&render(self, &config.key));
                    let text = templates::value_text(value.as_ref());
                    self.finish(id, Output::with(text, value), "out");
                    return Ok(());
                }
                let text = render(self, &config.value);
                let value = if config.json {
                    parsed(&text).ok_or("The value is not valid JSON.")?
                } else {
                    text.clone().into()
                };
                let key = render(self, &config.key);
                self.host.save_screen(environment, screen, &key, &value)?;
                self.finish(id, Output::with(text, Some(value)), "out");
            }
            "workflow" => return self.start_child(id, node),
            "end" => {
                let config: EndConfig = config(node, "end");
                let output = render(self, &config.output);
                self.run.output = Some(output.clone());
                self.finish(id, Output::text(&output), "out");
                if config.status == "failed" {
                    let text = if output.is_empty() { "Failed" } else { &output };
                    self.stop(text, true);
                }
            }
            kind => return Err(format!("This release cannot run {kind} steps.").into()),
        }
        Ok(())
    }

    /// Asks the user for a step.
    #[allow(clippy::too_many_arguments)]
    fn ask(
        &mut self,
        id: &str,
        question: String,
        header: String,
        asked: String,
        options: Vec<String>,
        multi_select: bool,
        confirm: Option<Buttons>,
    ) {
        let choice = |label: String| Choice {
            label,
            description: String::new(),
        };
        self.run.questions.push(Question {
            id: question.clone(),
            revision: 1,
            status: QuestionStatus::Pending,
            source: Asker::Step,
            activation_id: Some(id.into()),
            confirm,
            created_at: self.at(),
            questions: vec![Asked {
                id: "answer".into(),
                header,
                question: asked.clone(),
                options: options.into_iter().map(choice).collect(),
                multi_select,
            }],
            answers: None,
            skipped: None,
            answered_at: None,
            answered_by: None,
        });
        self.alert(AlertKind::Question, asked.clone());
        let node = self.activation(id).map(|found| found.node_id.clone());
        self.event(
            EventInput::new("question", asked)
                .about("nodeId", &node.unwrap_or_default())
                .about("activationId", id),
        );
        self.update(id, |activation| activation.question_id = Some(question));
    }

    fn input(&self, id: &str) -> Output {
        self.activation(id)
            .and_then(|activation| activation.input.clone())
            .unwrap_or_default()
    }
    fn scope(&self, id: &str) -> String {
        self.activation(id)
            .map(|activation| activation.scope.clone())
            .unwrap_or_default()
    }

    fn iterate(&mut self, id: &str, scope: &str, state: &LoopState, index: u64) {
        let item = state.items.get(index as usize).cloned().unwrap_or_default();
        let output = Output::with(templates::value_text(Some(&item)), Some(item));
        self.hand_on(id, "each", &output, &child_scope(scope, id, index));
    }

    /// Ends an activation and hands its output to the steps its port connects to.
    pub(super) fn finish(&mut self, id: &str, output: Output, port: &str) {
        let at = self.at();
        self.update(id, |activation| {
            activation.status = Stage::Done;
            activation.output = Some(Output {
                port: Some(port.into()),
                ..output.clone()
            });
            activation.ended_at = Some(at);
            activation.wait = None;
            activation.wait_for = None;
            activation.wait_until = None;
        });
        if let Some(node) = self.node_of(id).filter(|node| node.kind != "start") {
            self.event(
                EventInput::new("step", format!("{} finished", node.name()))
                    .about("nodeId", &node.id)
                    .about("activationId", id),
            );
        }
        self.hand_on(id, port, &output, &self.scope(id));
    }

    /// Activates the steps a port of an activation connects to (`follow`).
    fn hand_on(&mut self, id: &str, port: &str, output: &Output, scope: &str) {
        let Some(node) = self.activation(id).map(|found| found.node_id.clone()) else {
            return;
        };
        let edges = self.run.graph.edges.iter();
        let edges: Vec<(String, String)> = edges
            .filter(|edge| edge.source == node && edge.source_port == port)
            .map(|edge| (edge.id.clone(), edge.target.clone()))
            .collect();
        for (edge, target) in edges {
            let Some(kind) = self.node(&target).map(|node| node.kind.clone()) else {
                continue;
            };
            // A connection back into the loop an item belongs to only ends that item.
            let belongs = kind == "loop"
                && scope.split('/').any(|part| {
                    let repeats = part.split('#').next().unwrap_or_default();
                    self.activation(repeats)
                        .is_some_and(|found| found.node_id == target)
                });
            if belongs {
                continue;
            }
            if kind == "merge" {
                self.arrive(&target, edge, scope, output);
            } else {
                let from = Origin {
                    activation_id: Some(id.into()),
                    edge_id: Some(edge),
                };
                self.activate(&target, scope, Some(output.clone()), Some(from));
            }
        }
    }

    fn arrive(&mut self, node: &str, edge: String, scope: &str, output: &Output) {
        let waiting = self.run.activations.iter().find(|activation| {
            activation.node_id == node
                && activation.scope == scope
                && activation.status == Stage::Waiting
                && activation.wait_for == Some(WaitFor::Merge)
        });
        let id = match waiting {
            Some(merge) => merge.id.clone(),
            None => {
                let id = self.activate(node, scope, None, None);
                self.update(&id, |merge| {
                    merge.status = Stage::Waiting;
                    merge.wait_for = Some(WaitFor::Merge);
                    merge.wait = Some("Waiting for its branches".into());
                    merge.arrivals = Some(BTreeMap::new());
                });
                id
            }
        };
        self.update(&id, |merge| {
            let arrivals = merge.arrivals.get_or_insert_default();
            arrivals.insert(edge, output.clone());
        });
        let arrived = self
            .activation(&id)
            .and_then(|merge| merge.arrivals.as_ref());
        let all = arrived.is_some_and(|arrived| {
            let mut incoming = self
                .run
                .graph
                .edges
                .iter()
                .filter(|edge| edge.target == node);
            incoming.all(|edge| arrived.contains_key(&edge.id))
        });
        if all {
            self.merge(&id, node);
        }
    }

    /// Ends a merge, which hands on its branches' texts, in the order the branches are connected,
    /// and their values as a list (`combine`).
    fn merge(&mut self, id: &str, node: &str) {
        let arrivals = self
            .activation(id)
            .and_then(|merge| merge.arrivals.clone())
            .unwrap_or_default();
        let incoming = self
            .run
            .graph
            .edges
            .iter()
            .filter(|edge| edge.target == node);
        let outputs: Vec<&Output> = incoming.filter_map(|edge| arrivals.get(&edge.id)).collect();
        let texts: Vec<String> = outputs
            .iter()
            .map(|output| self.output_text(Some(output)))
            .collect();
        if texts.iter().map(String::len).sum::<usize>() > LARGEST {
            return self.fail(id, "Its branches hand on more text than a run can hold.");
        }
        let values = outputs.iter().zip(&texts).map(|(output, text)| {
            let json = output.json.clone().filter(|json| depth(json) < DEEPEST);
            json.unwrap_or_else(|| text.clone().into())
        });
        let values: Vec<Value> = values.collect();
        self.finish(
            id,
            Output::with(texts.join("\n\n"), Some(values.into())),
            "out",
        );
    }

    /// A failure: retried, routed to the error port, passed over, or ending the run.
    pub(super) fn fail(&mut self, id: &str, error: &str) {
        let Some(activation) = self.activation(id) else {
            return;
        };
        let (node_id, attempts) = (activation.node_id.clone(), activation.attempts);
        let node = self.node(&node_id).cloned();
        let name = node
            .as_ref()
            .map(Node::name)
            .filter(|name| !name.is_empty());
        let failed = format!("{} failed: {error}", name.unwrap_or("A step"));
        self.event(
            EventInput::new("error", &failed)
                .about("nodeId", &node_id)
                .about("activationId", id),
        );
        if let Some(node) = node.as_ref().filter(|node| attempts <= node.retries) {
            let until = self.now() + (node.retry_delay * 1000.0) as i64;
            let text = format!("Retrying after: {}", js::first_line(error));
            self.wait(id, WaitFor::Retry, &text, Some(until));
            self.run_activation(id, |activation| activation.error = Some(error.into()));
            return;
        }
        let at = self.at();
        let routed = self
            .run
            .graph
            .edges
            .iter()
            .any(|edge| edge.source == node_id && edge.source_port == "error");
        let end = |activation: &mut Activation| {
            activation.status = Stage::Failed;
            activation.error = Some(error.into());
            activation.ended_at = Some(at.clone());
            activation.wait = None;
            activation.wait_for = None;
        };
        if routed {
            self.update(id, |activation| {
                end(activation);
                activation.output = Some(Output {
                    port: Some("error".into()),
                    ..Output::text(error)
                });
            });
            self.hand_on(id, "error", &Output::text(error), &self.scope(id));
        } else if node.is_some_and(|node| node.on_error == OnError::Continue) {
            self.update(id, |activation| activation.error = Some(error.into()));
            self.finish(id, Output::text(""), "out");
        } else {
            self.update(id, end);
            self.stop(&failed, true);
        }
    }

    /// Changes an activation within a change of it already counted.
    fn run_activation(&mut self, id: &str, change: impl FnOnce(&mut Activation)) {
        let mut activations = self.run.activations.iter_mut().rev();
        if let Some(activation) = activations.find(|found| found.id == id) {
            change(activation);
        }
    }

    pub(super) fn wait(&mut self, id: &str, what: WaitFor, text: &str, until: Option<i64>) {
        self.update(id, |activation| {
            activation.status = Stage::Waiting;
            activation.wait_for = Some(what);
            activation.wait = Some(text.into());
            activation.wait_until = until.map(js::iso);
        });
    }
    /// Waits, then continues the interrupted reply in the same chat.
    fn wait_to_resume(&mut self, id: &str, what: WaitFor, text: &str, until: i64) {
        self.wait(id, what, text, Some(until));
        self.run_activation(id, |activation| activation.resume = Some(true));
    }
    fn queue(&mut self, id: &str, resume: bool) {
        self.update(id, |activation| {
            activation.status = Stage::Queued;
            if resume {
                activation.resume = Some(true);
            }
        });
    }

    fn follow_wait(&mut self, id: &str) {
        let Some(activation) = self.activation(id) else {
            return;
        };
        let due = activation
            .wait_until
            .as_deref()
            .filter(|until| !until.is_empty())
            .is_none_or(|until| js::parse_date(until).is_some_and(|until| until <= self.now()));
        match activation.wait_for {
            Some(WaitFor::Time) if due => {
                let input = self.input(id);
                self.finish(id, input, "out");
            }
            Some(WaitFor::Retry | WaitFor::Usage | WaitFor::Ready | WaitFor::Chat) if due => {
                self.queue(id, false);
            }
            Some(WaitFor::Question) => self.follow_question(id),
            Some(WaitFor::Child) => self.follow_child(id),
            Some(WaitFor::Reply) => {
                if activation.reply_id.is_some() {
                    self.follow_reply(id);
                }
                let waits = self
                    .activation(id)
                    .is_some_and(|activation| activation.status == Stage::Waiting);
                if waits && due {
                    self.queue(id, true);
                }
            }
            _ => {}
        }
    }

    fn follow_question(&mut self, id: &str) {
        let asked = self
            .activation(id)
            .and_then(|found| found.question_id.as_deref());
        let questions = self.run.questions.iter();
        let Some(question) = questions
            .filter(|question| !question.pending())
            .find(|question| Some(question.id.as_str()) == asked)
        else {
            return;
        };
        let text = question.answer_text();
        let answered =
            question.status == QuestionStatus::Answered && question.skipped != Some(true);
        let values = question
            .answers
            .as_ref()
            .filter(|_| answered)
            .and_then(|answers| answers.first())
            .map(|answer| answer.values.clone());
        if let Some(buttons) = &question.confirm {
            // Approved only by its button; a skipped or withdrawn question is not approval.
            let approved = values
                .and_then(|values| values.into_iter().next())
                .is_some_and(|value| value == buttons.approve);
            let port = if approved { "approved" } else { "rejected" };
            self.finish(id, Output::with(text, Some(approved.into())), port);
            return;
        }
        let json = if answered {
            values.map(Value::from)
        } else {
            Some(Value::Null)
        };
        self.finish(id, Output::with(text, json), "out");
    }

    fn follow_child(&mut self, id: &str) {
        let named = self
            .activation(id)
            .and_then(|activation| activation.child_run_id.clone());
        let children = &self.run.children;
        let child = children
            .iter()
            .position(|child| Some(&child.run_id) == named.as_ref())
            .or_else(|| {
                children
                    .iter()
                    .position(|child| child.activation_id.as_deref() == Some(id))
            });
        let Some((index, known)) = child
            .and_then(|index| Some((index, self.host.known_run(&children[index].run_id)?)))
            .filter(|(_, known)| !known.status.active())
        else {
            return;
        };
        let child = &mut self.run.children[index];
        child.status = known.status;
        child.output = known.output.clone();
        child.revision += 1;
        if known.status == RunStatus::Completed {
            // Its result, and its value when it is JSON.
            let text = known.output.clone().unwrap_or_default();
            let json = templates::reply_json(&text);
            self.finish(id, Output::with(text, json), "out");
            return;
        }
        let ended = if known.status == RunStatus::Failed {
            "failed"
        } else {
            "stopped"
        };
        let why = [known.detail.as_str(), known.output.as_deref().unwrap_or("")]
            .into_iter()
            .find(|why| !why.is_empty())
            .unwrap_or_default();
        let error = format!("{} {ended}: {why}", known.title);
        self.fail(id, js::trim(&error));
    }

    /// Follows the reply an Agent, Screen or Message step waits for.
    fn follow_reply(&mut self, id: &str) {
        let Some(activation) = self.activation(id) else {
            return;
        };
        let waits_to_hear = activation.wait_for == Some(WaitFor::Reply);
        let chat = activation
            .conversation_id
            .as_deref()
            .and_then(|chat| self.host.chat(chat));
        let reply = activation.reply_id.as_deref();
        // A chat or reply another computer runs may not have arrived yet.
        let Some((chat, reply)) = chat.as_ref().and_then(|chat| {
            let reply = chat.message(reply?)?;
            (chat::status(reply) != "running").then_some((chat, reply))
        }) else {
            return;
        };
        if chat::status(reply) == "complete" {
            self.reply_completed(id, chat, reply);
            return;
        }
        if at_a_limit(reply) {
            let settings = reply
                .get("settings")
                .filter(|settings| settings.is_object());
            let account = settings.map(|settings| {
                let connection = text(settings, "connectionId").filter(|id| !id.is_empty());
                (
                    connection,
                    text(settings, "provider").unwrap_or("claude"),
                    text(settings, "model").unwrap_or_default(),
                )
            });
            if let Some((connection, provider, _)) = account {
                self.host.refresh_usage(connection, provider);
                // The chat of a step that names no account goes on at once on another with room.
                if self.follows_least_used(chat.id())
                    && (chat.connection() != connection || self.give_way(chat, true, None))
                {
                    self.queue(id, true);
                    return;
                }
            }
            let now = self.now();
            let until = account
                .and_then(|(connection, provider, model)| {
                    let reading = self.host.usage(connection, provider)?;
                    reading.exhausted_until(provider, model, now)
                })
                .unwrap_or(now + 15 * MINUTE);
            let wait = format!("Waiting for a usage reset at {}", clock(until));
            self.settle_agent(chat.id(), AgentStatus::Waiting, Some(&wait));
            self.wait_to_resume(id, WaitFor::Usage, &wait, until);
            return;
        }
        if interrupted(reply) {
            self.queue(id, true);
            return;
        }
        if uncertain(reply) {
            if !waits_to_hear {
                let until = self.now() + 5 * MINUTE;
                let text = "Waiting to hear from its computer";
                self.wait(id, WaitFor::Reply, text, Some(until));
            }
            return;
        }
        let cancelled = chat::status(reply) == "cancelled";
        let error = match text(reply, "error") {
            Some(error) if !(cancelled && error.is_empty()) => error.to_owned(),
            _ if cancelled => "Its reply was stopped.".into(),
            _ => "Its reply failed.".into(),
        };
        let status = if cancelled {
            AgentStatus::Stopped
        } else {
            AgentStatus::Failed
        };
        self.settle_agent(chat.id(), status, Some(&error));
        self.fail(id, &error);
    }

    fn reply_completed(&mut self, id: &str, chat: &Chat, reply: &Value) {
        let node = self.node_of(id);
        let text = message_text(reply);
        let agent = node.as_ref().filter(|node| node.agent_like());
        let wants_json = agent.is_some_and(|node| config::<AgentConfig>(node, "agent").json);
        let json = if wants_json {
            templates::reply_json(&text)
        } else {
            None
        };
        self.settle_agent(chat.id(), AgentStatus::Done, None);
        if node.as_ref().is_some_and(|node| node.kind == "screen") {
            let screen = list(reply, "screens").last();
            let named = screen.and_then(|screen| screen["id"].as_str());
            let text = named.map_or(text, str::to_owned);
            self.finish(id, Output::with(text, screen.cloned()), "out");
            return;
        }
        if agent.is_some() {
            self.host.release(chat.id(), false);
        }
        let reply = MessageRef {
            conversation_id: chat.id().into(),
            message_id: reply["id"].as_str().unwrap_or_default().into(),
        };
        self.finish(
            id,
            Output {
                json,
                reply: Some(reply),
                ..Output::default()
            },
            "out",
        );
    }

    /// Keeps the chat of an Agent or Screen step in the run's agents in step with its reply
    /// (`settleStep`).
    fn settle_agent(&mut self, chat: &str, status: AgentStatus, wait: Option<&str>) {
        let at = self.at();
        let mut agents = self.run.agents.iter_mut();
        let Some(agent) =
            agents.find(|agent| agent.role == Role::Step && agent.conversation_id == chat)
        else {
            return;
        };
        if agent.status == status && agent.wait.as_deref() == wait {
            return;
        }
        agent.status = status;
        agent.revision += 1;
        agent.ended_at = if status.live() { None } else { Some(at) };
        agent.wait = wait.map(str::to_owned);
        self.change();
    }

    /// Whether a chat is, in this run, the chat of an Agent or Screen step that names no account.
    fn follows_least_used(&self, chat: &str) -> bool {
        let steps: HashSet<&str> = self
            .run
            .activations
            .iter()
            .filter(|activation| activation.conversation_id.as_deref() == Some(chat))
            .map(|activation| activation.node_id.as_str())
            .collect();
        self.run.graph.nodes.iter().any(|node| {
            steps.contains(node.id.as_str())
                && node.agent_like()
                && config::<AgentConfig>(node, "agent")
                    .choice
                    .connection_id
                    .is_empty()
        })
    }

    /// When an account at one of its limits can answer a chat of this agent and model again.
    pub fn exhausted(&self, connection: Option<&str>, provider: &str, model: &str) -> Option<i64> {
        self.host
            .usage(connection, provider)?
            .exhausted_until(provider, model, self.now())
    }

    /// Moves the chat of a step that names no account to the least used other account of its agent
    /// where it runs, when its own cannot answer: it needs sign-in, is no longer connected there, or
    /// used a limit up (`limited`, or by its reading). The other must be able to answer now, so a
    /// chat whose accounts all wait keeps its own. Returns whether it moved.
    fn give_way(&mut self, chat: &Chat, limited: bool, title: Option<&str>) -> bool {
        let (own, place) = (chat.connection(), chat.place());
        let (provider, model) = (chat.provider(), chat.setting("model").unwrap_or_default());
        let stuck = match self.host.readiness(chat.settings(), place.as_ref()) {
            Readiness::Ready => limited || self.exhausted(own, provider, model).is_some(),
            Readiness::Waits { account, .. } => account,
        };
        if !stuck {
            return false;
        }
        let Some(other) = self.host.least_used(provider, place.as_ref(), model, own) else {
            return false;
        };
        let mut next = chat.settings().clone();
        next["connectionId"] = other.clone().into();
        if !self.host.readiness(&next, place.as_ref()).ready()
            || self.exhausted(Some(&other), provider, model).is_some()
        {
            return false;
        }
        self.host.switch_account(chat.id(), &other);
        let mut agents = self.run.agents.iter_mut();
        let agent = agents.find(|agent| agent.conversation_id == chat.id());
        let mut named = None;
        if let Some(agent) = agent {
            agent.connection_id = Some(other.clone());
            agent.revision += 1;
            named = Some(agent.title.clone());
        }
        let name = self.host.accounts().into_iter();
        let name = name
            .filter(|account| account.connection == other)
            .map(|account| account.name)
            .find(|name| !name.is_empty())
            .unwrap_or_else(|| "another account".into());
        let title = [title, named.as_deref(), Some(chat.title())]
            .into_iter()
            .flatten()
            .find(|title| !title.is_empty())
            .unwrap_or_default()
            .to_owned();
        let text = format!("{title} continues on {name}");
        self.event(EventInput::new("account", text));
        true
    }

    /// Where a step runs that names no place: here.
    fn own_place(&self) -> Place {
        let here = self.host.here();
        Place {
            computer_id: here.computer,
            environment_id: here.environment,
            ..Place::default()
        }
    }

    /// Starts or continues the chat of an Agent or Screen step.
    fn start_agent(&mut self, id: &str, node: &Node) -> Result<(), Halt> {
        let config: AgentConfig = config(node, "agent");
        let screen = (node.kind == "screen").then(|| model::config::<ScreenConfig>(node, "screen"));
        let choice = &config.choice;
        let location = choice.location.clone().unwrap_or_else(|| self.own_place());
        // The chat it keeps for the value of its key in every run of the workflow, else the chat of
        // this step for the same loop item, which a repeated run continues.
        let key = self.render(&config.chat_key, id);
        let key = js::trim(&key);
        let own = self
            .activation(id)
            .and_then(|activation| activation.conversation_id.clone());
        let keyed = (!key.is_empty() && own.is_none()).then(|| {
            let workflow = self.run.definition.as_ref().map(|made| made.id.as_str());
            keyed_chat_id(workflow.unwrap_or(&self.id), &node.id, key)
        });
        let previous = || {
            let scope = self.scope(id);
            let mut activations = self.run.activations.iter().rev();
            activations
                .find(|found| {
                    found.id != id
                        && found.node_id == node.id
                        && found.scope == scope
                        && found.conversation_id.is_some()
                })
                .and_then(|found| found.conversation_id.clone())
        };
        let previous = if keyed.is_none() && config.chat == "continue" {
            previous()
        } else {
            None
        };
        let conversation = own.or(keyed).or(previous);
        let chat = |driver: &Self| driver.host.chat(conversation.as_deref()?);
        let mut existing = chat(self);
        // A kept chat of a step that names no account follows the least used one too: it moves when
        // its own account cannot answer and another can.
        let follows = existing.is_some() && choice.connection_id.is_empty();
        if let Some(kept) = existing.as_ref().filter(|_| follows) {
            if kept.running().is_none() && self.give_way(kept, false, Some(node.name())) {
                existing = chat(self);
            }
        }
        // An account the step names; following the workflow chat's, the one it finds where the step
        // runs; otherwise the least used, which gives way to another with room.
        let mut chosen =
            !choice.connection_id.is_empty() && choice.connection_id != WORKFLOW_ACCOUNT;
        let mut connection = match &existing {
            Some(chat) => chat.connection().map(str::to_owned),
            None if choice.connection_id == WORKFLOW_ACCOUNT => {
                let found = self.workflow_account(&choice.provider, &location)?;
                chosen = found.is_some();
                found
            }
            None => Some(choice.connection_id.clone()).filter(|id| !id.is_empty()),
        };
        if connection.is_none() {
            connection =
                self.host
                    .least_used(&choice.provider, Some(&location), &choice.model, None);
        }
        let schema = js::trim(&config.schema);
        let mut settings = match &existing {
            Some(chat) => chat.settings().clone(),
            None => {
                let mut settings = json!({
                    "provider": choice.provider,
                    "model": choice.model,
                    "reasoning": choice.reasoning,
                    "instructions": config.instructions,
                });
                if choice.persistent == Some(true) && choice.provider == "codex" {
                    settings["persistent"] = true.into();
                }
                if let Some(connection) = &connection {
                    settings["connectionId"] = connection.as_str().into();
                }
                if config.json && !schema.is_empty() && screen.is_none() {
                    settings["outputSchema"] = config.schema.as_str().into();
                }
                settings
            }
        };
        let place = existing.as_ref().and_then(Chat::place);
        let ready = self
            .host
            .readiness(&settings, Some(place.as_ref().unwrap_or(&location)));
        if let Some(reason) = ready.reason() {
            let until = self.now() + 30_000;
            self.wait(id, WaitFor::Ready, &reason, Some(until));
            return Ok(());
        }
        let provider = text(&settings, "provider").unwrap_or("claude").to_owned();
        let model = text(&settings, "model").unwrap_or_default().to_owned();
        let used = text(&settings, "connectionId").map(str::to_owned);
        if let Some(until) = self.exhausted(used.as_deref(), &provider, &model) {
            // Without a chosen account, another with room takes the step.
            let other = if !chosen && existing.is_none() {
                self.host.least_used(
                    &choice.provider,
                    Some(&location),
                    &choice.model,
                    connection.as_deref(),
                )
            } else {
                None
            };
            let other =
                other.filter(|other| self.exhausted(Some(other), &provider, &model).is_none());
            let Some(other) = other else {
                // A kept chat that may move looks again for another account with room meanwhile.
                let look = if follows {
                    until.min(self.now() + 5 * MINUTE)
                } else {
                    until
                };
                let text = format!("Waiting for a usage reset at {}", clock(until));
                self.wait(id, WaitFor::Usage, &text, Some(look));
                return Ok(());
            };
            settings["connectionId"] = other.into();
        }
        let task = match &screen {
            Some(screen) => self.screen_task(id, node, screen),
            None => {
                let mut task = self.render(&config.prompt, id);
                if config.json && schema.is_empty() {
                    task.push_str("\n\nReply with JSON only.");
                }
                task
            }
        };
        let resumes = self
            .activation(id)
            .is_some_and(|activation| activation.resume == Some(true));
        let task = if resumes {
            format!("Your previous reply was interrupted before it finished. Continue the task below from where you stopped, checking what is already done first.\n\n{task}")
        } else {
            task
        };
        let title = node.name().to_owned();
        if let Some(chat) = existing {
            return self.continue_chat(id, &chat, title, &task);
        }
        let conversation = conversation.unwrap_or_else(|| self.host.new_id());
        let runs_on = location
            .execution_environment_id
            .clone()
            .unwrap_or_else(|| location.environment_id.clone());
        self.update(id, |activation| {
            activation.conversation_id = Some(conversation.clone());
            activation.resume = None;
        });
        let used = text(&settings, "connectionId").map(str::to_owned);
        self.track(&conversation, |agent| {
            agent.role = Role::Step;
            agent.title = title.clone();
            agent.activation_id = Some(id.into());
            agent.environment_id = runs_on;
            agent.connection_id = used;
            agent.provider = provider;
            agent.model = model;
        });
        // The chat's id is saved before the chat exists, so a driver that stops in between reuses
        // it.
        self.flush().map_err(Halt::Unsaved)?;
        let named = self.render(&config.title, id);
        let named = if named.is_empty() { title } else { named };
        let reply = self.host.start_chat(NewChat {
            id: conversation,
            title: format!("{} · {named}", self.run.title),
            location: Some(location),
            settings,
            text: task,
            mission: None,
        })?;
        self.update(id, |activation| activation.reply_id = Some(reply));
        Ok(())
    }

    fn screen_task(&self, id: &str, node: &Node, screen: &ScreenConfig) -> String {
        let title = self.render(&screen.screen_title, id);
        let title = if title.is_empty() {
            &node.title
        } else {
            &title
        };
        let existing = self.render(&screen.screen_id, id);
        let update = if existing.is_empty() {
            String::new()
        } else {
            format!(", updating the screen whose id is {existing}")
        };
        let spec = self.render(&screen.spec, id);
        format!("Build an Agent Studio screen titled \"{title}\" with save_screen{update}. It should: {spec}\n\nTest any actions with your own shell first. Reply with the screen's id.")
    }

    fn continue_chat(
        &mut self,
        id: &str,
        chat: &Chat,
        title: String,
        task: &str,
    ) -> Result<(), Halt> {
        if chat.running().is_some() {
            let until = self.now() + 5_000;
            self.wait(id, WaitFor::Chat, "Waiting for its chat", Some(until));
            return Ok(());
        }
        // A chat an earlier run kept for this key joins this run too, as its own.
        let mut agents = self.run.agents.iter();
        if !agents.any(|agent| agent.conversation_id == chat.id()) {
            let place = chat.place();
            let runs_on = place.map(|place| {
                place
                    .execution_environment_id
                    .unwrap_or(place.environment_id)
            });
            let runs_on = runs_on.unwrap_or_else(|| self.host.here().environment);
            self.track(chat.id(), |agent| {
                agent.title = title;
                agent.activation_id = Some(id.into());
                agent.environment_id = runs_on;
                agent.connection_id = chat.connection().map(str::to_owned);
                agent.provider = chat.provider().into();
                agent.model = chat.setting("model").unwrap_or_default().into();
            });
        }
        let reply = self.host.send(chat.id(), task, None)?;
        self.update(id, |activation| {
            activation.conversation_id = Some(chat.id().into());
            activation.reply_id = Some(reply);
            activation.resume = None;
        });
        self.settle_agent(chat.id(), AgentStatus::Running, None);
        Ok(())
    }

    fn start_message(&mut self, id: &str, node: &Node) -> Result<(), Halt> {
        let config: MessageConfig = config(node, "message");
        let chat = self.target_chat(&config.chat, id);
        let mut chat = chat.ok_or("Its chat is not available.")?;
        let message = self.render(&config.text, id);
        // The chat of a step that names no account moves when its own account cannot answer.
        if chat.running().is_none()
            && self.follows_least_used(chat.id())
            && self.give_way(&chat, false, None)
        {
            chat = self.host.chat(chat.id()).unwrap_or(chat);
        }
        let ready = self.host.readiness(chat.settings(), chat.place().as_ref());
        if let Some(reason) = ready.reason() {
            let until = self.now() + 30_000;
            self.wait(id, WaitFor::Ready, &reason, Some(until));
            return Ok(());
        }
        let follow = |driver: &mut Self, reply: String| {
            if !config.wait {
                driver.finish(id, Output::text(""), "out");
                return;
            }
            driver.update(id, |activation| {
                activation.conversation_id = Some(chat.id().into());
                activation.reply_id = Some(reply);
            });
        };
        if let Some(running) = chat.running() {
            // A reply in Persistent mode may not end for days, so a message reaches it as it runs.
            if config.mode == "steer" || persists(running.get("settings")) {
                let reply = text(running, "id").unwrap_or_default().to_owned();
                self.host.steer(chat.id(), &message)?;
                follow(self, reply);
            } else {
                let until = self.now() + 5_000;
                self.wait(id, WaitFor::Chat, "Waiting for its chat", Some(until));
            }
            return Ok(());
        }
        let workflow = self.run.definition.as_ref().map(|made| made.id.as_str());
        let reply = self.host.send(chat.id(), &message, workflow)?;
        follow(self, reply);
        Ok(())
    }

    /// Starts a Command step's script as a job on its computer: in the folder it names, or that
    /// computer's home folder, with its values as `PARAM_<NAME>` variables. The step goes on while
    /// the job runs, and follows it from any driver that reads the run.
    fn start_command(&mut self, id: &str, node: &Node) -> Result<(), Halt> {
        let config: CommandConfig = config(node, "command");
        if js::trim(&config.script).is_empty() {
            return Err("Its command is empty.".into());
        }
        let place = config.location.unwrap_or_default();
        let environment = if place.environment_id.is_empty() {
            self.host.here().environment
        } else {
            place.environment_id
        };
        if self.host.online(&environment) == Some(false) {
            let name = self.computer_name(&environment);
            let name = name.unwrap_or_else(|| "its computer".into());
            let until = self.now() + 30_000;
            self.wait(
                id,
                WaitFor::Ready,
                &format!("Waiting for {name}"),
                Some(until),
            );
            return Ok(());
        }
        let params = config
            .params
            .iter()
            .map(|(name, value)| (name.clone(), self.render(value, id).into()))
            .collect();
        let job = self.host.start_command(Command {
            owner: self.id.clone(),
            environment: environment.clone(),
            folder: place.path,
            shell: config.shell,
            script: config.script,
            params,
            timeout: Some(config.timeout).filter(|seconds| *seconds > 0),
        })?;
        self.update(id, |activation| {
            activation.job = Some(Job {
                environment_id: environment,
                id: job,
            });
            activation.resume = None;
        });
        Ok(())
    }

    /// Follows a Command step's job until it ends, saying what it waits for while its computer's
    /// reservations gate holds it back (a measurement, a build slot, room to run).
    fn follow_command(&mut self, id: &str) {
        let Some(job) = self.activation(id).and_then(|found| found.job.clone()) else {
            return;
        };
        let again = |driver: &mut Self| {
            driver.update(id, |activation| {
                activation.status = Stage::Queued;
                activation.job = None;
                activation.resume = Some(true);
            });
        };
        let outcome = match self
            .host
            .poll_command(&job.environment_id, &self.id, &job.id)
        {
            Ok(Progress::Ended(outcome)) => outcome,
            Ok(progress) => {
                let wait = match progress {
                    Progress::Waiting(what) => Some(gate_text(&what).to_owned()),
                    _ => None,
                };
                let shown = self.activation(id).and_then(|found| found.wait.as_ref());
                if wait.as_ref() != shown {
                    self.update(id, |activation| activation.wait = wait);
                }
                return;
            }
            Err(error) => {
                // A job its computer no longer keeps runs again; anything else is asked again.
                if error.to_lowercase().contains("no longer kept") {
                    again(self);
                }
                return;
            }
        };
        // A command its computer's app ended under it runs again, as an interrupted reply does.
        if outcome.interrupted {
            return again(self);
        }
        if outcome.timed_out {
            let node = self.node_of(id);
            let seconds = node.map_or(0, |node| config::<CommandConfig>(&node, "command").timeout);
            let error = format!("Its command ran past its {seconds} seconds.");
            return self.fail(id, &error);
        }
        if outcome.stopped {
            return self.fail(id, "Its command was stopped.");
        }
        if outcome.exit_code != Some(0) {
            let error = ended_badly("Its command", &outcome.stderr, outcome.exit_code);
            return self.fail(id, &error);
        }
        let json = parsed(js::trim(&outcome.stdout));
        self.finish(id, Output::with(outcome.stdout, json), "out");
    }

    /// The account of the chat this run answers to, connected where `place` runs and of the agent
    /// `provider`: the orchestrator's of the nearest dynamic workflow up the runs that started it,
    /// else the assistant's of the nearest static workflow that has one, this one first.
    fn workflow_account(&self, provider: &str, place: &Place) -> Result<Option<String>, String> {
        let mut assistant: Option<String> = None;
        let mut source: Option<String> = None;
        let mut seen = HashSet::new();
        let mut id = self.id.clone();
        let mut parent: Option<std::sync::Arc<model::Run>> = None;
        while seen.insert(id.clone()) {
            let run = parent.as_deref().unwrap_or(&self.run);
            if run.mode == Mode::Dynamic {
                if let Some(session) = run.session() {
                    let chat = self.host.chat(&session.conversation_id);
                    source = chat
                        .and_then(|chat| chat.connection().map(str::to_owned))
                        .or_else(|| session.connection_id.clone());
                }
                if source.is_some() {
                    break;
                }
            } else if let Some(made) = run.definition.as_ref().filter(|_| assistant.is_none()) {
                let found = self.host.definition(&made.id)?;
                let chat = found.and_then(|(definition, _)| definition.assistant);
                let chat = chat.and_then(|chat| self.host.chat(&chat.conversation_id));
                assistant = chat.and_then(|chat| chat.connection().map(str::to_owned));
            }
            let Some(next) = run.parent.as_ref().map(|parent| parent.run_id.clone()) else {
                break;
            };
            let Some(known) = self.host.known_run(&next) else {
                break;
            };
            id = next;
            parent = Some(known);
        }
        let Some(source) = source.or(assistant) else {
            return Ok(None);
        };
        let fleet = self.host.fleet();
        let of = |id: &str| crate::sends::places::connection(&fleet, id);
        let Some(account) = of(&source).and_then(|found| text(found, "accountId")) else {
            return Ok(None);
        };
        let mut accounts = list(&fleet, "accounts").iter();
        let runs = accounts.any(|found| {
            text(found, "id") == Some(account) && text(found, "provider") == Some(provider)
        });
        if !runs {
            return Ok(None);
        }
        let environment = place
            .execution_environment_id
            .as_ref()
            .unwrap_or(&place.environment_id);
        let mut connections = list(&fleet, "connections").iter();
        let connected = connections.find(|found| {
            text(found, "accountId") == Some(account)
                && text(found, "environmentId") == Some(environment)
        });
        Ok(connected
            .and_then(|found| text(found, "id"))
            .map(str::to_owned))
    }

    /// Starts the run of another workflow a Run workflow step calls: static, or dynamic.
    fn start_child(&mut self, id: &str, node: &Node) -> Result<(), Halt> {
        let config: WorkflowConfig = config(node, "workflow");
        // A run it started that still goes on; a retry after one ended starts another.
        let earlier: Vec<&Child> = self
            .run
            .children
            .iter()
            .filter(|child| child.activation_id.as_deref() == Some(id))
            .collect();
        if let Some(going) = earlier.iter().find(|child| child.status.active()) {
            let text = format!("Waiting for {}", going.title);
            self.wait(id, WaitFor::Child, &text, None);
            return Ok(());
        }
        let named = self
            .activation(id)
            .and_then(|activation| activation.child_run_id.clone())
            .filter(|named| !earlier.iter().any(|child| child.run_id == *named));
        // It runs where this run does, and may continue where this one may.
        let driver = model::DriverChoice {
            preferred: self.host.here().environment,
            elsewhere: self.run.driver.elsewhere,
            continue_on: self.run.driver.continue_on.clone(),
        };
        let actor = Actor::Workflow {
            run_id: self.id.clone(),
        };
        let now = self.now();
        let mut child = if config.kind == "dynamic" {
            let goal = self.render(&config.goal, id);
            let goal = js::trim(&goal);
            if goal.is_empty() {
                return Err("Its goal is empty.".into());
            }
            let mut choice = config.choice.clone();
            if choice.connection_id == WORKFLOW_ACCOUNT {
                let place = choice.location.clone().unwrap_or_else(|| self.own_place());
                let found = self.workflow_account(&choice.provider, &place)?;
                choice.connection_id = found.unwrap_or_default();
            }
            NewMission {
                title: self.render(&config.title, id),
                text: goal.into(),
                location: choice.location.take(),
                orchestrator: model::AgentChoice {
                    persistent: None,
                    ..choice
                },
                driver,
                actor,
            }
            .run(now)
        } else {
            let found = self.host.definition(&config.workflow_id)?;
            let (definition, revision) = found.ok_or("That workflow no longer exists.")?;
            let inputs = config
                .inputs
                .iter()
                .map(|(name, value)| (name.clone(), self.render(value, id)))
                .collect();
            let source = Source {
                id: &config.workflow_id,
                revision,
                definition: &definition,
            };
            static_run(&source, &inputs, driver, actor, None, now, || {
                self.host.new_id()
            })
        };
        let run = named.unwrap_or_else(|| self.host.new_id());
        child.parent = Some(Parent {
            run_id: self.id.clone(),
            activation_id: Some(id.into()),
        });
        self.run.children.push(Child {
            run_id: run.clone(),
            revision: 1,
            title: child.title.clone(),
            activation_id: Some(id.into()),
            wait: config.wait,
            status: RunStatus::Running,
            output: None,
        });
        self.update(id, |activation| activation.child_run_id = Some(run.clone()));
        // The child's id is saved before the child, so a driver that stops in between reuses it.
        let saved = self.flush().map_err(Halt::Unsaved);
        let made = saved.and_then(|()| match self.host.create_run(&run, &child) {
            Ok(()) | Err(Unmade::Exists) => Ok(()),
            Err(Unmade::Unreached(error)) => Err(Halt::Unsaved(error)),
        });
        if let Err(halt) = made {
            self.run.children.retain(|child| child.run_id != run);
            self.change();
            return Err(halt);
        }
        self.event(
            EventInput::new("workflow", format!("Started {}", child.title))
                .about("nodeId", &node.id)
                .about("activationId", id)
                .about("runId", &run),
        );
        if config.wait {
            let text = format!("Waiting for {}", child.title);
            self.wait(id, WaitFor::Child, &text, None);
        } else {
            let json = json!({"runId": run});
            self.finish(id, Output::with(run, Some(json)), "out");
        }
        Ok(())
    }

    /// The chat a Message or Read step names: an earlier step's, or a chosen one.
    fn target_chat(&self, target: &ChatTarget, id: &str) -> Option<Chat> {
        if target.target == Target::Chat {
            // A chat chosen, or one a template names.
            let chat = self.render(&target.conversation_id, id);
            let chat = js::trim(&chat);
            return self.host.chat(chat).filter(|_| !chat.is_empty());
        }
        let mut nodes = self.run.graph.nodes.iter();
        let node = nodes.find(|node| node.key == target.step)?;
        let source = self.latest(&node.id, &self.scope(id), |found| {
            found.conversation_id.is_some()
        })?;
        self.host.chat(source.conversation_id.as_deref()?)
    }

    /// The latest activation of a step that `test` accepts, preferring the same loop item, then the
    /// items it belongs to, then any.
    fn latest(
        &self,
        node: &str,
        scope: &str,
        test: impl Fn(&Activation) -> bool,
    ) -> Option<&Activation> {
        let candidates: Vec<&Activation> = self
            .run
            .activations
            .iter()
            .filter(|activation| activation.node_id == node && test(activation))
            .collect();
        let mut scope = scope;
        loop {
            let mut latest = candidates.iter().rev();
            if let Some(found) = latest.find(|activation| activation.scope == scope) {
                return Some(found);
            }
            if scope.is_empty() {
                return candidates.last().copied();
            }
            scope = scope.rsplit_once('/').map_or("", |(outer, _)| outer);
        }
    }

    // ---- Templates ----------------------------------------------------------------------------------

    pub(super) fn output_text(&self, output: Option<&Output>) -> String {
        let Some(output) = output else {
            return String::new();
        };
        if let Some(text) = &output.text {
            return text.clone();
        }
        if let Some(reply) = &output.reply {
            let chat = self.host.chat(&reply.conversation_id);
            let message = chat
                .as_ref()
                .and_then(|chat| chat.message(&reply.message_id));
            if let Some(message) = message {
                return message_text(message);
            }
        }
        templates::value_text(output.json.as_ref())
    }
    fn output_json(&self, output: Option<&Output>) -> Option<Value> {
        let output = output?;
        output
            .json
            .clone()
            .or_else(|| templates::reply_json(&self.output_text(Some(output))))
    }
    /// A template's value: the raw value a single placeholder names, otherwise its text.
    fn raw(&self, template: &str, id: &str) -> Option<Value> {
        let single = js::trim(template)
            .strip_prefix("{{")
            .and_then(|rest| rest.strip_suffix("}}"))
            .filter(|path| !path.is_empty() && !path.contains(['{', '}']));
        match single {
            Some(path) => self.resolve(js::trim(path), id),
            None => Some(self.render(template, id).into()),
        }
    }
    pub(super) fn render(&self, template: &str, id: &str) -> String {
        templates::render(template, |path| self.resolve(path, id))
    }
    fn resolve(&self, path: &str, id: &str) -> Option<Value> {
        let path: Vec<&str> = path.split('.').collect();
        let (head, rest) = path.split_first()?;
        let part = |value: &Value| templates::value_at(Some(value), rest).cloned();
        match *head {
            "input" => return part(&json!(self.run.inputs)),
            "run" => return part(&json!({"id": self.id, "title": self.run.title})),
            "now" => return Some(self.at().into()),
            "item" | "index" => {
                let scope = self.scope(id);
                let (repeats, index) = scope.rsplit('/').next()?.split_once('#')?;
                let state = self.activation(repeats)?.repeats.as_ref()?;
                let index: usize = index.parse().ok()?;
                return if *head == "index" {
                    Some(index.into())
                } else {
                    part(state.items.get(index)?)
                };
            }
            "previous" => {
                let input = self.activation(id)?.input.as_ref();
                return self.field(input, rest);
            }
            "trigger" => {
                // Whichever trigger started the run: what fired it and its kind.
                let trigger = self.run.trigger.as_ref()?;
                let written = |text: &Option<String>| text.clone().unwrap_or_default().into();
                return match rest.first().copied() {
                    Some("kind") => Some(trigger.kind.clone().into()),
                    // A Watch trigger's item and the version it had before; a webhook's headers.
                    Some("id") => Some(written(&trigger.key)),
                    Some("previous") => Some(written(&trigger.previous)),
                    Some("headers") => {
                        let headers = json!(trigger.headers.clone().unwrap_or_default());
                        templates::value_at(Some(&headers), &rest[1..]).cloned()
                    }
                    _ => {
                        let mut activations = self.run.activations.iter();
                        let fired = activations.find(|found| {
                            found.node_id == trigger.node_id && found.scope.is_empty()
                        });
                        self.field(fired.and_then(|found| found.output.as_ref()), rest)
                    }
                };
            }
            _ => {}
        }
        let node = self.run.graph.nodes.iter().find(|node| node.key == *head)?;
        let done = |found: &Activation| found.status == Stage::Done;
        let source = self.latest(&node.id, &self.scope(id), done)?;
        match rest.first().copied() {
            Some("chat") => source.conversation_id.clone().map(Value::from),
            // The run a Run workflow step started.
            Some("run") => source.child_run_id.clone().map(Value::from),
            _ => self.field(source.output.as_ref(), rest),
        }
    }
    fn field(&self, output: Option<&Output>, rest: &[&str]) -> Option<Value> {
        match rest.first().copied() {
            None | Some("" | "output") => Some(self.output_text(output).into()),
            Some("json") => {
                templates::value_at(self.output_json(output).as_ref(), &rest[1..]).cloned()
            }
            Some("chat") => {
                let reply = output?.reply.as_ref()?;
                Some(reply.conversation_id.clone().into())
            }
            _ => None,
        }
    }

    // ---- Status -------------------------------------------------------------------------------------

    pub(super) fn update_detail(&mut self) {
        if self.run.status != RunStatus::Running {
            return;
        }
        let activations = &self.run.activations;
        let waiting: Vec<&Activation> = activations
            .iter()
            .filter(|found| {
                found.status == Stage::Waiting && found.wait_for != Some(WaitFor::Merge)
            })
            .collect();
        let running: Vec<&Activation> = activations
            .iter()
            .filter(|found| found.status == Stage::Running && found.repeats.is_none())
            .collect();
        let question = waiting
            .iter()
            .find(|found| found.wait_for == Some(WaitFor::Question));
        let asking = self.run.agents.iter().any(|agent| agent.asking.is_some());
        let answer = "Waiting for your answer";
        // Commands that wait at their computer's reservations gate run only once it lets them.
        let gated = running
            .iter()
            .all(|found| found.job.is_some() && found.wait.is_some());
        let detail = if let Some(question) = question {
            question.wait.clone().unwrap_or_else(|| answer.into())
        } else if asking {
            answer.into()
        } else if let (Some(first), true) = (waiting.first(), running.is_empty()) {
            let wait = first.wait.as_deref().unwrap_or("waiting");
            format!("{}: {wait}", self.label(first))
        } else {
            match running.as_slice() {
                [] => String::new(),
                [first, ..] if gated => {
                    let wait = first.wait.as_deref().unwrap_or_default();
                    format!("{}: {wait}", self.label(first))
                }
                [only] => format!("{} running", self.label(only)),
                more => format!("{} steps running", more.len()),
            }
        };
        if detail != self.run.detail {
            self.run.detail = detail;
            self.change();
        }
    }
}

/// Whether a scope is `outer`, or of a loop item inside it.
fn within(scope: &str, outer: &str) -> bool {
    outer.is_empty()
        || scope
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The order two activations ended in.
fn by_end(a: &Activation, b: &Activation) -> std::cmp::Ordering {
    a.ended_at.cmp(&b.ended_at)
}

/// What a command or screen action that ended with another code than 0 says.
fn ended_badly(what: &str, stderr: &str, code: Option<i64>) -> String {
    let said = js::trim(stderr);
    if said.is_empty() {
        let code = code.map_or("null".into(), |code| code.to_string());
        format!("{what} ended with code {code}.")
    } else {
        said.into()
    }
}
