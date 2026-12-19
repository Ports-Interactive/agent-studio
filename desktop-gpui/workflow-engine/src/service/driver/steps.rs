//! Static graph execution. Every edge carries the originating activation and
//! loop scope. A merge can settle on a partial set after its scope is quiet.
use super::*;
use std::collections::VecDeque;

impl Driver {
    pub(super) fn templates<'a>(&'a self, host: &'a Host<'_>) -> TemplateContext<'a> {
        TemplateContext {
            id: &self.id,
            run: &self.run,
            chats: &host.world.chats,
            now: self.now,
        }
    }

    pub(super) fn tick_static(&mut self, host: &Host<'_>) {
        for index in 0..self.run.activations.len() {
            if self.run.status != "running" {
                return;
            }
            let a = &self.run.activations[index];
            if self.busy(index) {
                continue;
            }
            match a.status.as_str() {
                "running" if a.job.is_some() => self.poll_job(index, true),
                "running" if a.reply_id.is_some() => self.reconcile_reply(host, index),
                "running" if a.iteration.is_none() => {
                    // A fresh lease can safely repeat a pure calculation that was
                    // outstanding on the previous host. Preserve the attempt.
                    if let Some(node) = self.node(index).filter(|n| n.kind == "condition").cloned()
                    {
                        if let Err(e) = self.perform(host, index, &node) {
                            self.fail(host, index, e);
                        }
                    } else {
                        self.recover(host, index);
                    }
                }
                "waiting" => self.reconcile_wait(host, index),
                _ => {}
            }
        }
        // The same cooperative yield as the page. The queue remains durable
        // across ticks and neither a user's graph nor its duration is limited.
        let mut queue = self
            .run
            .activations
            .iter()
            .enumerate()
            .filter_map(|(i, a)| (a.status == "queued").then_some(i))
            .collect::<VecDeque<_>>();
        let mut starts = 0;
        while starts < 500 && self.run.status == "running" {
            if let Some(index) = queue.pop_front() {
                if self.run.activations[index].status != "queued" {
                    continue;
                }
                let before = self.run.activations.len();
                self.start(host, index);
                starts += 1;
                queue.extend(
                    (before..self.run.activations.len())
                        .filter(|&i| self.run.activations[i].status == "queued"),
                );
            } else {
                self.settle_scopes(host);
                queue.extend(
                    self.run
                        .activations
                        .iter()
                        .enumerate()
                        .filter_map(|(i, a)| (a.status == "queued").then_some(i)),
                );
                if queue.is_empty() {
                    break;
                }
            }
        }
        if self.run.status == "running" && !self.run.activations.iter().any(active) {
            self.complete(host);
        }
    }

    fn start(&mut self, host: &Host<'_>, index: usize) {
        let Some(node) = self.node(index).cloned() else {
            return self.fail(
                host,
                index,
                "This step is no longer in the workflow.".into(),
            );
        };
        let now = iso(self.now);
        let step = self.update(index);
        let again = step.resume == Some(true)
            || matches!(
                step.wait_for.as_deref(),
                Some("usage" | "ready" | "chat" | "reply")
            );
        let first = !again && step.attempts == 0;
        step.status = "running".into();
        step.attempts = if again {
            step.attempts.max(1)
        } else {
            step.attempts + 1
        };
        step.started_at.get_or_insert(now);
        step.wait = None;
        step.wait_for = None;
        step.wait_until = None;
        if first && node.kind != "merge" {
            self.event("step", format!("{} started", node.label()), Some(index));
        }
        if let Err(error) = self.perform(host, index, &node) {
            self.fail(host, index, error);
        }
    }

    fn perform(
        &mut self,
        host: &Host<'_>,
        index: usize,
        node: &WorkflowNode,
    ) -> Result<(), String> {
        let config = node_config(&node.kind, &node.config)?;
        let step = &self.run.activations[index];
        let templates = self.templates(host);
        let render = |source: &Value| templates.render(text(source), step);
        let field = |key: &str| render(&config[key]);
        let input = || step.input.clone().unwrap_or_default();
        match node.kind.as_str() {
            "start" => {
                let output = match &self.run.trigger {
                    Some(trigger) if trigger.node_id == node.id && trigger.payload.is_some() => {
                        let payload = trigger.payload.as_ref().unwrap();
                        StepOutput {
                            text: Some(if trigger.text.is_empty() {
                                payload.pretty()
                            } else {
                                trigger.text.clone()
                            }),
                            json: Some(payload.clone()),
                            ..Default::default()
                        }
                    }
                    _ => structured(json!(self.run.inputs)),
                };
                self.finish(host, index, output, "out");
            }
            "agent" | "screen" => self.start_agent(host, index, node, &config)?,
            "message" => self.message(host, index, &config)?,
            "read" => {
                let chat = self
                    .target_chat(host, index, &config)
                    .ok_or("Its chat is not available.")?;
                let count = config["count"]
                    .as_u64()
                    .unwrap_or(5)
                    .try_into()
                    .unwrap_or(usize::MAX);
                self.finish(
                    host,
                    index,
                    plain(chat_text(chat, text(&config["what"]), count)),
                    "out",
                );
            }
            "condition" if config["op"] == "matches" => {
                let mut templates = templates;
                // Re-evaluating a committed step must not move {{now}}.
                templates.now = step
                    .started_at
                    .as_deref()
                    .and_then(parse_time)
                    .unwrap_or(self.now);
                let left = templates.render(text(&config["left"]), step);
                let right = templates.render(text(&config["right"]), step);
                let id = self.register(index, StepOp::Condition);
                self.effects.push(Effect::Match {
                    id,
                    left,
                    right,
                    ignore_case: config["ignoreCase"] == true,
                });
            }
            "condition" => {
                let holds = condition_holds(
                    text(&config["op"]),
                    &field("left"),
                    &field("right"),
                    config["ignoreCase"] == true,
                );
                self.finish(host, index, input(), if holds { "true" } else { "false" });
            }
            "loop" => {
                let items = loop_items(templates.raw(text(&config["items"]), step));
                if items.is_empty() {
                    self.finish(host, index, structured(json!([])), "done");
                    return Ok(());
                }
                let parallel = config["parallel"] == true;
                let next = if parallel { items.len() as u64 } else { 1 };
                self.update(index).iteration = Some(LoopProgress {
                    items: items.into_iter().map(Into::into).collect(),
                    parallel,
                    next,
                    ..Default::default()
                });
                for i in 0..next {
                    self.iterate(index, i);
                }
            }
            "merge" => {
                let arrivals = step.arrivals.as_ref().ok_or("A merge needs a branch.")?;
                let outputs = self
                    .run
                    .graph
                    .edges
                    .iter()
                    .filter(|e| e.target == node.id)
                    .filter_map(|e| arrivals.get(&e.id));
                let mut lines = vec![];
                let mut values = vec![];
                for output in outputs {
                    let line = templates.output_text(Some(output));
                    values.push(
                        output
                            .json
                            .as_ref()
                            .map(|item| item.to_json())
                            .unwrap_or_else(|| json!(line)),
                    );
                    lines.push(line);
                }
                self.finish(
                    host,
                    index,
                    StepOutput {
                        text: Some(lines.join("\n\n")),
                        json: Some(Value::Array(values).into()),
                        ..Default::default()
                    },
                    "out",
                );
            }
            "wait" => {
                let until = if config["mode"] == "for" {
                    let factor = match text(&config["unit"]) {
                        "seconds" => 1000.0,
                        "hours" => 3_600_000.0,
                        "days" => 86_400_000.0,
                        _ => 60_000.0,
                    };
                    self.now.checked_add(
                        (factor * config["amount"].as_f64().unwrap_or_default()) as u64,
                    )
                } else {
                    until_time(&field("until"), self.now)
                }
                .ok_or("Give a time like 14:30 or a date and time.")?;
                if until <= self.now {
                    self.finish(host, index, input(), "out");
                } else {
                    self.wait(
                        index,
                        "time",
                        format!("Waiting until {}", clock(until)),
                        Some(until),
                    );
                }
            }
            "ask" | "confirm" => {
                let question = field("question");
                let confirm = node.kind == "confirm";
                let confirmation = if confirm {
                    let label = |name: &str, default: &str| {
                        let s = field(name);
                        if s.trim().is_empty() {
                            default.to_owned()
                        } else {
                            s.trim().into()
                        }
                    };
                    let approve = label("approve", "Approve");
                    let mut reject = label("reject", "Reject");
                    if approve == reject {
                        reject += " (no)";
                    }
                    Some(Confirmation { approve, reject })
                } else {
                    None
                };
                let option = |label: &str| json!({"label":label,"description":""});
                let choices = if let Some(c) = &confirmation {
                    vec![option(&c.approve), option(&c.reject)]
                } else {
                    list(&config["choices"])
                        .iter()
                        .filter(|v| !text(v).trim().is_empty())
                        .map(|v| option(&render(v)))
                        .collect()
                };
                let id = new_id();
                let pending = RunQuestion {
                    id: id.clone(),
                    revision: 1,
                    status: "pending".into(),
                    source: "step".into(),
                    activation_id: Some(step.id.clone()),
                    confirm: confirmation,
                    created_at: iso(self.now),
                    questions: vec![
                        json!({"id":"answer","header":field("header"),"question":question,"options":choices,"multiSelect":!confirm&&config["multiple"]==true}),
                    ],
                    ..Default::default()
                };
                if !pending.valid() {
                    return Err("The question or one of its choices is empty.".into());
                }
                self.run.questions.push(pending);
                self.alert("question", question.clone());
                self.event("question", question, Some(index));
                self.update(index).question_id = Some(id);
                self.wait(
                    index,
                    "question",
                    if confirm {
                        "Waiting for your approval"
                    } else {
                        "Waiting for your answer"
                    }
                    .into(),
                    None,
                );
            }
            "notify" => {
                let line = [field("title"), field("text")]
                    .into_iter()
                    .filter(|s| !s.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join(": ");
                let output = input();
                let title = if !line.is_empty() {
                    &line
                } else if !node.title.is_empty() {
                    &node.title
                } else {
                    "Notification"
                };
                self.alert("notify", title);
                self.event("notify", line, Some(index));
                self.finish(host, index, output, "out");
            }
            "set" => {
                // Keep previous assignments guarded if a later field is
                // invalid or if the same key is assigned more than once.
                let mut fields = std::collections::BTreeMap::new();
                for entry in list(&config["values"]) {
                    let name = text(&entry["name"]);
                    let value = render(&entry["value"]);
                    let item = if entry["json"] == true {
                        crate::tree::read(&value)
                            .map_err(|_| format!("{name} is not valid JSON."))?
                    } else {
                        Value::String(value)
                    };
                    fields.insert(name.to_string(), crate::WorkflowValue::from(item));
                }
                let values = Value::Object(
                    fields
                        .into_iter()
                        .map(|(name, value)| (name, value.into_json()))
                        .collect(),
                );
                self.finish(host, index, structured(values), "out");
            }
            "screenAction" | "screenData" | "command" => {
                self.begin_screen(host, index, node, &config)?
            }
            "workflow" => self.begin_child(host, index, &config)?,
            "end" => {
                let output = field("output");
                self.run.output = Some(output.clone());
                self.finish(host, index, plain(&output), "out");
                if config["status"] == "failed" {
                    self.stop(
                        host,
                        if output.is_empty() {
                            "Failed".into()
                        } else {
                            output
                        },
                        "failed",
                    );
                }
            }
            kind => return Err(format!("This release cannot run {kind} steps.")),
        }
        Ok(())
    }

    fn iterate(&mut self, controller: usize, index: u64) {
        let step = &self.run.activations[controller];
        let Some(item) = step
            .iteration
            .as_ref()
            .and_then(|p| p.items.get(index as usize))
        else {
            return;
        };
        let output = StepOutput {
            text: Some(value_text(item)),
            json: Some(item.clone()),
            ..Default::default()
        };
        self.follow(controller, "each", output, child_scope(step, index));
    }

    fn activate(
        &mut self,
        node_id: String,
        scope: String,
        input: Option<StepOutput>,
        from: Option<ActivationFrom>,
    ) -> usize {
        let index = self.run.activations.len();
        let id = new_id();
        self.activation_ids.insert(id.clone(), index);
        self.run.activations.push(Activation {
            id,
            revision: 1,
            node_id,
            scope,
            status: "queued".into(),
            input,
            from,
            created_at: iso(self.now),
            ..Default::default()
        });
        self.change();
        index
    }

    pub(super) fn finish(
        &mut self,
        _host: &Host<'_>,
        index: usize,
        output: StepOutput,
        port: &str,
    ) {
        let at = iso(self.now);
        let step = self.update(index);
        step.status = "done".into();
        step.output = Some(StepOutput {
            port: Some(port.into()),
            ..output.clone()
        });
        step.ended_at = Some(at);
        step.wait = None;
        step.wait_for = None;
        step.wait_until = None;
        let scope = step.scope.clone();
        if let Some(node) = self.node(index)
            && node.kind != "start"
        {
            self.event("step", format!("{} finished", node.label()), Some(index));
        }
        self.follow(index, port, output, scope);
    }

    fn follow(&mut self, index: usize, port: &str, output: StepOutput, scope: String) {
        let source = &self.run.activations[index];
        let activation_id = source.id.clone();
        let targets = self
            .run
            .graph
            .edges
            .iter()
            .filter(|e| e.source == source.node_id && e.source_port == port)
            .cloned()
            .collect::<Vec<_>>();
        for edge in targets {
            let Some(node) = self.run.graph.nodes.iter().find(|n| n.id == edge.target) else {
                continue;
            };
            if node.kind == "loop"
                && scope.split('/').any(|part| {
                    let key = part.split('#').next().unwrap_or_default();
                    self.activation_ids
                        .get(key)
                        .is_some_and(|i| self.run.activations[*i].node_id == node.id)
                })
            {
                continue;
            }
            if node.kind == "merge" {
                self.arrive(edge.target, edge.id, &scope, output.clone());
            } else {
                let from = ActivationFrom {
                    activation_id: Some(activation_id.clone()),
                    edge_id: Some(edge.id),
                };
                self.activate(edge.target, scope.clone(), Some(output.clone()), Some(from));
            }
        }
    }

    fn arrive(&mut self, target: String, edge: String, scope: &str, output: StepOutput) {
        let merge = self.run.activations.iter().rposition(|a| {
            a.node_id == target
                && a.scope == scope
                && a.status == "waiting"
                && a.wait_for.as_deref() == Some("merge")
        });
        let index = merge.unwrap_or_else(|| {
            let i = self.activate(target.clone(), scope.into(), None, None);
            self.wait(i, "merge", "Waiting for its branches".into(), None);
            i
        });
        self.update(index)
            .arrivals
            .get_or_insert_with(BTreeMap::new)
            .insert(edge, output);
        let arrivals = self.run.activations[index].arrivals.as_ref().unwrap();
        if self
            .run
            .graph
            .edges
            .iter()
            .filter(|e| e.target == target)
            .all(|e| arrivals.contains_key(&e.id))
        {
            // Queue rather than recurse so merge-only cycles yield to the service.
            self.update(index).status = "queued".into();
        }
    }

    fn settle_scopes(&mut self, host: &Host<'_>) {
        let mut loops = Vec::new();
        let mut busy = HashSet::new();
        let mut waiting = HashMap::<String, Vec<usize>>::new();
        let mut last = HashMap::<String, usize>::new();
        for (index, step) in self.run.activations.iter().enumerate() {
            if step.status == "running" && step.iteration.is_some() {
                loops.push(index);
            }
            if step.status == "waiting" && step.wait_for.as_deref() == Some("merge") {
                waiting.entry(step.scope.clone()).or_default().push(index);
                continue;
            }
            let mut scope = step.scope.as_str();
            loop {
                if active(step) {
                    busy.insert(scope.to_owned());
                } else if step.status == "done"
                    && last
                        .get(scope)
                        .is_none_or(|i| self.run.activations[*i].ended_at <= step.ended_at)
                {
                    last.insert(scope.to_owned(), index);
                }
                if scope.is_empty() {
                    break;
                }
                scope = scope.rsplit_once('/').map_or("", |(parent, _)| parent);
            }
        }
        loops.sort_by_key(|i| {
            std::cmp::Reverse(self.run.activations[*i].scope.matches('/').count())
        });
        for index in loops {
            let controller = &self.run.activations[index];
            let progress = controller.iteration.as_ref().unwrap();
            let finished = progress.finished.iter().copied().collect::<HashSet<_>>();
            if progress.next > progress.items.len() as u64 {
                self.fail(host, index, "The saved loop is incomplete.".into());
                return;
            }
            let next = progress.next;
            for i in 0..next {
                if finished.contains(&i) {
                    continue;
                }
                let scope = child_scope(&self.run.activations[index], i);
                if busy.contains(&scope) {
                    continue;
                }
                if let Some(merges) = waiting.remove(&scope) {
                    for merge in merges {
                        self.update(merge).status = "queued".into();
                    }
                    continue;
                }
                let result = last.get(&scope).map_or_else(String::new, |j| {
                    self.templates(host)
                        .output_text(self.run.activations[*j].output.as_ref())
                });
                let state = self.update(index).iteration.as_mut().unwrap();
                if state.outputs.len() <= i as usize {
                    state.outputs.resize(i as usize + 1, String::new());
                }
                state.outputs[i as usize] = result;
                state.finished.push(i);
                state.done += 1;
            }
            let progress = self.run.activations[index].iteration.as_ref().unwrap();
            if progress.finished.len() >= progress.items.len() {
                let output = structured(json!(progress.outputs));
                self.finish(host, index, output, "done");
            } else if !progress.parallel
                && progress.next < progress.items.len() as u64
                && progress.finished.len() as u64 == progress.next
            {
                let i = progress.next;
                self.iterate(index, i);
                self.update(index).iteration.as_mut().unwrap().next += 1;
            }
        }
        if !busy.contains("")
            && let Some(merges) = waiting.remove("")
        {
            for i in merges {
                self.update(i).status = "queued".into();
            }
        }
    }

    fn complete(&mut self, host: &Host<'_>) {
        if self.run.output.is_none() {
            let final_step = self
                .run
                .activations
                .iter()
                .enumerate()
                .filter(|(_, a)| a.status == "done")
                .max_by_key(|(i, a)| (self.node(*i).is_some_and(|n| n.kind == "end"), &a.ended_at));
            self.run.output = Some(
                self.templates(host)
                    .output_text(final_step.and_then(|(_, a)| a.output.as_ref())),
            );
        }
        self.run.status = "completed".into();
        self.run.ended_at = Some(iso(self.now));
        self.run.detail.clear();
        self.close_chats();
        self.event("completed", "Completed", None);
        let first = first_line(self.run.output.as_deref().unwrap_or_default()).to_owned();
        self.alert(
            "completed",
            if first.is_empty() {
                "Completed".into()
            } else {
                first
            },
        );
    }

    pub(super) fn fail(&mut self, host: &Host<'_>, index: usize, error: String) {
        let node = self.node(index).cloned();
        let title = node.as_ref().map_or("A step", WorkflowNode::label);
        let line = format!("{title} failed: {error}");
        self.event("error", &line, Some(index));
        let step = &self.run.activations[index];
        if let Some(node) = &node
            && step.attempts <= node.retries
        {
            let after = self.now.saturating_add((node.retry_delay * 1000.0) as u64);
            self.wait(
                index,
                "retry",
                format!("Retrying after: {}", first_line(&error)),
                Some(after),
            );
            self.update(index).error = Some(error);
            return;
        }
        let routed = self
            .run
            .graph
            .edges
            .iter()
            .any(|e| e.source == step.node_id && e.source_port == "error");
        let at = iso(self.now);
        let step = self.update(index);
        step.error = Some(error.clone());
        step.ended_at = Some(at);
        step.wait = None;
        step.wait_for = None;
        step.wait_until = None;
        step.status = "failed".into();
        if routed {
            let scope = step.scope.clone();
            step.output = Some(StepOutput {
                port: Some("error".into()),
                ..plain(&error)
            });
            self.follow(index, "error", plain(error), scope);
        } else if node.is_some_and(|n| n.on_error == "continue") {
            self.finish(host, index, plain(""), "out");
        } else {
            self.stop(host, line, "failed");
        }
    }

    pub(super) fn wait(&mut self, index: usize, kind: &str, message: String, until: Option<u64>) {
        let step = self.update(index);
        step.status = "waiting".into();
        step.wait_for = Some(kind.into());
        step.wait = Some(message);
        step.wait_until = until.map(iso);
    }

    fn reconcile_wait(&mut self, host: &Host<'_>, index: usize) {
        let a = &self.run.activations[index];
        let due = a
            .wait_until
            .as_deref()
            .and_then(parse_time)
            .is_none_or(|at| at <= self.now);
        match a.wait_for.as_deref() {
            Some("time") if due => {
                self.finish(host, index, a.input.clone().unwrap_or_default(), "out")
            }
            Some("retry" | "usage" | "ready" | "chat") if due => {
                self.update(index).status = "queued".into()
            }
            Some("question") => {
                let Some(q) = self
                    .run
                    .questions
                    .iter()
                    .find(|q| Some(&q.id) == a.question_id.as_ref() && q.status != "pending")
                else {
                    return;
                };
                let answer = q
                    .answers
                    .as_ref()
                    .and_then(|v| v.first())
                    .map(|v| &v["values"]);
                let accepted = q.status == "answered" && q.skipped != Some(true);
                let (json, port) = if let Some(confirm) = &q.confirm {
                    let approved = accepted && answer.is_some_and(|v| v[0] == confirm.approve);
                    (
                        json!(approved),
                        if approved { "approved" } else { "rejected" },
                    )
                } else {
                    (
                        answer.filter(|_| accepted).cloned().unwrap_or_default(),
                        "out",
                    )
                };
                self.finish(
                    host,
                    index,
                    StepOutput {
                        text: Some(answer_text(q)),
                        json: Some(json.into()),
                        ..Default::default()
                    },
                    port,
                );
            }
            Some("child") => self.reconcile_child(host, index),
            Some("reply") => {
                if a.reply_id.is_some() {
                    self.reconcile_reply(host, index);
                }
                if self.run.activations[index].status == "waiting" && due {
                    let a = self.update(index);
                    a.status = "queued".into();
                    a.resume = Some(true);
                }
            }
            _ => {}
        }
    }

    pub(super) fn update_detail(&mut self) {
        if self.run.status != "running" {
            return;
        }
        let mut waiting = None;
        let mut running = vec![];
        let mut question = None;
        for (index, a) in self.run.activations.iter().enumerate() {
            if a.status == "waiting" && a.wait_for.as_deref() != Some("merge") {
                waiting.get_or_insert(index);
                if a.wait_for.as_deref() == Some("question") {
                    question.get_or_insert(index);
                }
            }
            if a.status == "running" && a.iteration.is_none() {
                running.push(index);
            }
        }
        let detail = if let Some(i) = question {
            self.run.activations[i]
                .wait
                .clone()
                .unwrap_or_else(|| "Waiting for your answer".into())
        } else if self.run.agents.iter().any(|a| a.asking.is_some()) {
            "Waiting for your answer".into()
        } else if running.is_empty() {
            waiting.map_or_else(String::new, |i| {
                format!(
                    "{}: {}",
                    self.label(i),
                    self.run.activations[i].wait.as_deref().unwrap_or("waiting")
                )
            })
        } else if running.iter().all(|i| {
            self.run.activations[*i].job.is_some() && self.run.activations[*i].wait.is_some()
        }) {
            let i = running[0];
            format!(
                "{}: {}",
                self.label(i),
                self.run.activations[i].wait.as_deref().unwrap()
            )
        } else if running.len() == 1 {
            format!("{} running", self.label(running[0]))
        } else {
            format!("{} steps running", running.len())
        };
        if self.run.detail != detail {
            self.run.detail = detail;
            self.change();
        }
    }
}
