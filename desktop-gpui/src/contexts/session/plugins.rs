use super::*;

impl Session {
    pub(super) fn list(&mut self, fill: bool) {
        if self.plugins.busy || self.tab != Tab::Plugins || !self.visible {
            return;
        }
        if let Err(error) = self.authorized() {
            self.plugins.error = error;
            return;
        }
        self.plugins.error.clear();
        self.plugins.busy = true;
        let args = self.key.management_args(json!({"kind":"list"}));
        self.send(
            "manage_plugins",
            args,
            Task::Plugins(PluginTask::List { fill }),
        );
    }
    pub fn plugin(&mut self, action: Plugin) {
        if self.plugins.busy || !self.visible {
            return;
        }
        if matches!(action, Plugin::Skill { .. }) {
            if self.tab != Tab::Skills || self.busy() {
                return;
            }
        } else if self.tab != Tab::Plugins {
            return;
        }
        self.plugins.error.clear();
        self.plugins.notice.clear();
        let check = self
            .authorized()
            .and_then(|_| action.validate(self.key.provider, self.key.conversation_id.is_some()));
        if let Err(error) = check {
            self.plugins.error = error;
            return;
        }
        if self.selection.running && !matches!(action, Plugin::Details { .. } | Plugin::List {}) {
            self.plugins.error = "Wait for the reply to finish.".into();
            return;
        }
        let args = self.key.management_args(json!(&action));
        let task = match action {
            Plugin::List {} => return self.list(true),
            Plugin::Cancel { .. } => return self.cancel_evaluation(false),
            Plugin::Details { id } => PluginTask::Details(id),
            Plugin::Eval { operation_id, .. } => {
                self.plugins.evaluation = Some(operation_id);
                PluginTask::Evaluate
            }
            Plugin::Skill { path, enabled } => {
                // The host also requires a fresh catalog lookup before writing.
                let wanted = if enabled {
                    super::super::Status::Disabled
                } else {
                    super::super::Status::Reported
                };
                if !self.peek().is_some_and(|s| {
                    s.entries
                        .iter()
                        .any(|e| e.path == path && e.kind == Kind::Skills && e.status == wanted)
                }) {
                    self.plugins.error =
                        "Refresh the selected profile before changing this skill.".into();
                    return;
                }
                self.plugins.changing = path;
                PluginTask::Skill
            }
            _ => PluginTask::Change,
        };
        self.plugins.busy = true;
        self.send("manage_plugins", args, Task::Plugins(task));
    }

    pub fn cancel_evaluation(&mut self, silent: bool) {
        let Some(id) = self.plugins.evaluation.clone() else {
            return;
        };
        if self.plugins.cancelling {
            return;
        }
        if silent {
            self.cleanup(&self.key.clone(), "manage_plugins", &id);
        } else {
            self.plugins.cancelling = true;
            let args = self
                .key
                .management_args(json!({"kind":"cancel","operationId":id}));
            self.send("manage_plugins", args, Task::Plugins(PluginTask::Cancel));
        }
    }

    pub(super) fn receive_plugin(
        &mut self,
        task: PluginTask,
        response: Result<Value, String>,
        now: u64,
    ) {
        if matches!(task, PluginTask::Cancel) {
            if self.plugins.evaluation.is_some() {
                self.plugins.cancelling = false;
                if let Err(error) = response {
                    self.plugins.error = format!("Cancellation was not confirmed. {error}")
                }
            }
            return;
        }
        let writes = matches!(task, PluginTask::Change | PluginTask::Skill);
        self.plugins.busy = false;
        self.plugins.changing.clear();
        if matches!(task, PluginTask::Evaluate) {
            self.plugins.evaluation = None;
            self.plugins.cancelling = false;
            self.pending
                .retain(|_, p| !matches!(p.task, Task::Plugins(PluginTask::Cancel)));
        }
        // Even a failed write may have changed the profile before the response
        // was lost. Invalidate metadata for the inspector and composer together.
        if writes {
            self.sources_changed(now)
        }
        let parsed = response.and_then(|v| {
            serde_json::from_value::<PluginResult>(v)
                .map_err(|_| "Unsupported plugin response.".to_owned())
        });
        let result = match parsed {
            Ok(v) => v,
            Err(error) => {
                self.plugins.error = error;
                return;
            }
        };
        match task {
            PluginTask::Details(id) => self.plugins.details = Some((id, result.details)),
            PluginTask::List { fill } => {
                self.plugins.result = Some(result);
                if fill {
                    self.effects.push(Effect::PluginFields)
                }
            }
            PluginTask::Skill | PluginTask::Cancel => {}
            PluginTask::Change | PluginTask::Evaluate => {
                self.plugins.notice = result.message;
                self.plugins.details = None;
                self.effects.push(Effect::ClearInstall);
                self.list(false);
            }
        }
    }
}
