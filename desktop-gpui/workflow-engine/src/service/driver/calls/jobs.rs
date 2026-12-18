use super::*;

fn worker_result(
    run: &WorkflowRun,
    agent: &str,
    computer: &str,
    folder: &str,
) -> Result<String, String> {
    let worker = run
        .agents
        .iter()
        .find(|a| a.conversation_id == agent)
        .ok_or("The agent is no longer available.")?;
    let mut row = json!({"agent":agent,"status":worker.status,"computer":computer,"folder":if folder.is_empty(){"(Standalone)"}else{folder}});
    if let Some(wait) = &worker.wait {
        row["waits"] = json!(wait);
    }
    Ok(row.to_string())
}
fn message_result(run: &WorkflowRun, chat: &str) -> String {
    let agent = run.agents.iter().find(|a| a.conversation_id == chat);
    if agent.is_some_and(|a| a.status == "running") {
        "Sent.".into()
    } else {
        format!(
            "Queued: {}.",
            agent
                .and_then(|a| a.wait.as_deref())
                .unwrap_or("it goes out when its reply ends")
        )
    }
}

impl Driver {
    pub(in crate::service::driver) fn reply_to_tool(
        &mut self,
        callback: Callback,
        result: Result<Value, String>,
    ) {
        let result = match callback.reply {
            Report::Spawn {
                agent,
                computer,
                folder,
            } => worker_result(&self.run, &agent, &computer, &folder),
            Report::Message { chat } => Ok(message_result(&self.run, &chat)),
            Report::Text(ok) => result.map(|_| ok.into()),
            Report::Screen => result.map(|value| pretty(&value)),
            Report::Child { id, message, title } => match result {
                Ok(_) => {
                    self.event("workflow", format!("Started {title}"), None);
                    self.events
                        .last_mut()
                        .unwrap()
                        .extra
                        .insert("runId".into(), json!(id));
                    Ok(message)
                }
                Err(e) => {
                    self.run.children.retain(|c| c.run_id != id);
                    self.change();
                    Err(e)
                }
            },
        };
        self.tool_answers.push(ToolAnswer {
            id: callback.id,
            result,
        });
    }
    fn host_tool(&mut self, call: &str, method: &'static str, args: Value, reply: Report) {
        let request = new_id();
        self.callbacks.insert(
            request.clone(),
            Callback {
                id: call.into(),
                reply,
            },
        );
        self.effects.push(Effect::Call {
            id: request,
            method,
            args,
        });
    }
    fn attach_worker(&mut self, call: &str, chat: &str, reply: Report) -> bool {
        let Some((request, _)) = self
            .mission
            .requests
            .iter()
            .find(|(id, r)| r.conversation == chat && !self.callbacks.contains_key(*id))
        else {
            return false;
        };
        self.callbacks.insert(
            request.clone(),
            Callback {
                id: call.into(),
                reply,
            },
        );
        true
    }
    pub(super) fn spawn(
        &mut self,
        host: &Host<'_>,
        call: &str,
        spec: Spawn,
    ) -> Result<Option<String>, String> {
        if spec.title.trim().is_empty() || spec.task.trim().is_empty() {
            return Err("Give the agent a title and task.".into());
        }
        let mission = self.run.mission.as_ref().unwrap();
        let project = mission.location.as_ref();
        let target = if let Some(computer) = spec.computer.as_deref().filter(|s| !s.is_empty()) {
            host.place(Some(computer), "")?
        } else if let Some(place) = project
            && let Some(e) = host.fleet().environment(place.target())
        {
            Location {
                environment_id: e.id.clone(),
                computer_id: e.computer_id.clone(),
                ..Default::default()
            }
        } else {
            host.local_location()
        };
        let id = target.environment_id.clone();
        let on_project = project.filter(|l| l.target() == id && !l.path.is_empty());
        let path = spec
            .folder
            .as_deref()
            .map(str::trim)
            .or_else(|| on_project.map(|p| p.path.as_str()))
            .unwrap_or_default();
        let location = on_project
            .filter(|p| p.path == path)
            .cloned()
            .unwrap_or_else(|| Location {
                path: path.into(),
                ..target
            });
        let choice = spec.agent.unwrap_or_default();
        let inherited = mission.workers.as_ref();
        let provider = choice
            .provider
            .or_else(|| inherited.and_then(|a| value_of_provider(text(&a["provider"]))))
            .or_else(|| value_of_provider(&mission.orchestrator.provider))
            .unwrap_or(Provider::Claude);
        let computer = host.name(&id).to_string();
        if !host.installed(&id, provider) {
            return Err(format!(
                "{computer} has no {} CLI. dynamic_state lists each computer's agents.",
                provider.id()
            ));
        }
        let model = choice
            .model
            .or_else(|| inherited.and_then(|a| string(&a["model"])))
            .unwrap_or_default();
        let reasoning = choice
            .reasoning
            .or_else(|| inherited.and_then(|a| string(&a["reasoning"])))
            .unwrap_or_default();
        if !crate::validation::valid_provider(provider.id(), &reasoning) {
            return Err("Choose a supported reasoning level.".into());
        }
        let named = host.named_account(choice.account.as_deref(), provider, &id)?;
        let settings = Settings {
            provider,
            model: model.clone(),
            ..Default::default()
        };
        let connection = named.or_else(|| self.least_used(host, &settings, Some(&location), &[]));
        let after = spec
            .after
            .unwrap_or_default()
            .into_iter()
            .filter(|agent| self.run.agents.iter().any(|a| &a.conversation_id == agent))
            .collect::<Vec<_>>();
        let pending = PendingMessage {
            text: worker_task(
                &self.run,
                spec.task.trim(),
                spec.include_context != Some(false),
            ),
            mode: "next".into(),
        };
        let chat = new_id();
        let folder = location.path.clone();
        let i = self.run.agents.len();
        self.run.agents.push(RunAgent {
            conversation_id: chat.clone(),
            revision: 1,
            role: "worker".into(),
            title: spec.title.trim().into(),
            task_id: spec.task_id.clone(),
            environment_id: id,
            connection_id: connection,
            provider: provider.id().into(),
            model,
            reasoning,
            persistent: (choice.persistent == Some(true) && provider == Provider::Codex)
                .then_some(true),
            location: Some(location),
            status: "waiting".into(),
            wait: Some("Starting".into()),
            pending: Some(pending),
            after,
            started_at: iso(self.now),
            ..Default::default()
        });
        if let Some(task) = self
            .run
            .tasks
            .iter_mut()
            .find(|t| Some(&t.id) == spec.task_id.as_ref() && t.status == "planned")
        {
            task.status = "running".into();
            task.revision += 1;
            task.updated_at = iso(self.now);
        }
        self.change();
        if self.run.status == "running" {
            self.start_worker(host, i);
        }
        if self.attach_worker(
            call,
            &chat,
            Report::Spawn {
                agent: chat.clone(),
                computer: computer.clone(),
                folder: folder.clone(),
            },
        ) {
            return Ok(None);
        }
        Ok(Some(worker_result(&self.run, &chat, &computer, &folder)?))
    }
    pub(super) fn send_message(
        &mut self,
        host: &Host<'_>,
        call: &str,
        id: &str,
        body: &str,
        mode: &str,
    ) -> Result<Option<String>, String> {
        if body.is_empty() || !matches!(mode, "next" | "steer") {
            return Err("Give the chat a message and a valid mode.".into());
        }
        let chat = host
            .chat(id)
            .ok_or("No chat has that id. dynamic_chats lists them.")?;
        let found = self.run.agents.iter().position(|a| a.conversation_id == id);
        if found.is_some_and(|i| self.run.agents[i].role == "orchestrator") {
            return Err("That is your own chat.".into());
        }
        if replying(chat)
            && (mode == "steer"
                || chat
                    .messages
                    .last()
                    .and_then(|m| m.settings.as_ref())
                    .is_some_and(|s| s.provider == Provider::Codex && s.flag("persistent")))
        {
            self.host_tool(
                call,
                "steerChat",
                json!({"conversationId":id,"text":body}),
                Report::Text("Steered into its running reply."),
            );
            return Ok(None);
        }
        let i = found.unwrap_or_else(|| {
            let env = chat.location.as_ref().map_or(host.local, |l| l.target());
            self.run.agents.push(RunAgent {
                conversation_id: id.into(),
                revision: 1,
                role: "worker".into(),
                title: chat.title.clone(),
                environment_id: env.into(),
                connection_id: chat.settings.connection_id.clone(),
                provider: chat.settings.provider.id().into(),
                model: chat.settings.model.clone(),
                reasoning: chat.settings.reasoning.clone(),
                external: Some(true),
                status: "waiting".into(),
                started_at: iso(self.now),
                ..Default::default()
            });
            self.run.agents.len() - 1
        });
        let a = &mut self.run.agents[i];
        a.status = "waiting".into();
        a.ended_at = None;
        a.pending = Some(PendingMessage {
            text: body.into(),
            mode: "next".into(),
        });
        a.revision += 1;
        self.change();
        if !replying(chat) && self.run.status == "running" {
            self.start_worker(host, i);
            if self.attach_worker(call, id, Report::Message { chat: id.into() }) {
                return Ok(None);
            }
        }
        Ok(Some(message_result(&self.run, id)))
    }
    pub(super) fn stop_worker(
        &mut self,
        host: &Host<'_>,
        call: &str,
        id: &str,
    ) -> Result<Option<String>, String> {
        let chat = host.chat(id).ok_or("No chat has that id.")?;
        if let Some(agent) = self.run.agents.iter_mut().find(|a| a.conversation_id == id)
            && agent.pending.take().is_some()
        {
            if agent.status == "waiting" {
                agent.status = "stopped".into();
                agent.ended_at = Some(iso(self.now));
            }
            agent.revision += 1;
            self.change();
        }
        if replying(chat) {
            self.host_tool(
                call,
                "stopChat",
                json!({"conversationId":id}),
                Report::Text("Stopped."),
            );
            Ok(None)
        } else {
            Ok(Some("Stopped.".into()))
        }
    }
    pub(super) fn screen_tool(
        &mut self,
        host: &Host<'_>,
        call: &str,
        spec: Screen,
    ) -> Result<Option<String>, String> {
        let env = host.place(spec.computer.as_deref(), "")?.environment_id;
        let mut request = json!({"op":spec.op,"id":spec.screen});
        let reply = match spec.op.as_str() {
            "run" => {
                let action = spec
                    .action
                    .filter(|s| !s.is_empty())
                    .ok_or("Name the action to run.")?;
                request["action"] = action.into();
                request["params"] = Value::Object(spec.params.unwrap_or_default());
                Report::Screen
            }
            "load" => Report::Screen,
            "save" => {
                let key = spec
                    .key
                    .filter(|s| !s.is_empty())
                    .ok_or("Name the key to save.")?;
                request["key"] = key.into();
                request["value"] = spec.value.unwrap_or_default();
                Report::Text("Saved.")
            }
            _ => return Err("Choose run, load or save.".into()),
        };
        self.host_tool(call, "screens", screens::screen_args(&env, request), reply);
        Ok(None)
    }

    pub(super) fn child_tool(
        &mut self,
        host: &Host<'_>,
        call: &str,
        spec: Child,
        definition: Option<&WorkflowDoc>,
    ) -> Result<Option<String>, String> {
        let mission = self.run.mission.as_ref().unwrap();
        let driver = RunDriverChoice {
            preferred: host.local.into(),
            ..self.run.driver.clone()
        };
        let actor = json!({"kind":"workflow","runId":self.id});
        let mut child = if let Some(goal) = spec
            .goal
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let location = if let Some(folder) = spec.folder {
                Some(host.place(folder.computer.as_deref(), &folder.path)?)
            } else {
                mission.location.clone()
            };
            let orchestrator = host.orchestrator(
                spec.orchestrator.unwrap_or_default(),
                Some(&mission.orchestrator),
            )?;
            let next = Mission {
                text: goal.into(),
                orchestrator,
                location,
                workers: None,
            };
            new_mission(
                spec.title.as_deref().unwrap_or_default(),
                next,
                driver,
                actor,
                self.now,
                None,
            )?
        } else {
            let id = spec
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("Give the id of a saved workflow, or a goal for a dynamic one.")?;
            let doc = definition
                .filter(|doc| doc.id == id)
                .ok_or("No saved workflow has that id. workflow_list lists them.")?;
            static_run(
                doc,
                spec.inputs.unwrap_or_default(),
                driver,
                actor,
                self.now,
                None,
            )?
        };
        child.parent = Some(ParentRun {
            run_id: self.id.clone(),
            activation_id: None,
        });
        let id = new_id();
        let request = new_id();
        let title = child.title.clone();
        let wait = spec.wait.unwrap_or(true);
        self.run.children.push(ChildRun {
            run_id: id.clone(),
            title: title.clone(),
            revision: 1,
            wait,
            status: "running".into(),
            ..Default::default()
        });
        self.change();
        let label = if child.mode == "dynamic" {
            "the dynamic workflow"
        } else {
            "the workflow"
        };
        let later = if wait {
            " Its result arrives with a later turn when it ends."
        } else {
            ""
        };
        let message = format!("Run {id} of {label} \"{title}\" started.{later}");
        self.callbacks.insert(
            request.clone(),
            Callback {
                id: call.into(),
                reply: Report::Child {
                    id: id.clone(),
                    message,
                    title,
                },
            },
        );
        self.effects.push(Effect::Create {
            id: request,
            child_id: id,
            run: Box::new(child),
        });
        Ok(None)
    }
}
