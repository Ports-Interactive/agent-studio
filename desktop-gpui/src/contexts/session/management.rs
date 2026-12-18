use super::*;

impl Servers {
    pub fn accepts_input(&self) -> bool {
        !self.busy || self.polling && self.deferred.is_none()
    }
    pub fn pending(&self) -> Option<&str> {
        self.result.as_ref()?.pending()
    }
    pub fn url(&self) -> Option<&str> {
        self.result.as_ref()?.url()
    }
    pub fn status(&self, name: &str, fallback: super::super::Status) -> super::super::Status {
        self.result
            .as_ref()
            .and_then(|r| r.servers.iter().find(|e| e.name == name))
            .map_or(fallback, |s| s.status)
    }
}

impl Session {
    fn poll_later(&mut self, ms: u64) {
        let token = ticket();
        self.servers.poll = Some(token);
        self.effects.push(Effect::Poll { token, ms });
    }
    pub fn poll(&mut self, token: u64) -> bool {
        if self.servers.poll != Some(token) {
            return false;
        }
        self.servers.poll = None;
        let Some(id) = self.servers.pending() else {
            return false;
        };
        self.server(Mcp::Poll {
            operation_id: id.to_owned(),
        });
        true
    }
    pub(super) fn cancel_owned(&mut self) {
        if let Some(id) = self.servers.pending().map(str::to_owned)
            && !self
                .pending
                .values()
                .any(|p| matches!(&p.task,Task::Mcps(McpTask::Cancel(op)) if op==&id))
        {
            self.cleanup(&self.key.clone(), "manage_mcp", &id);
        }
    }
    pub fn server(&mut self, action: Mcp) {
        if !self.visible
            || self.tab != Tab::Mcps
            || !self.servers.accepts_input()
            || self.servers.busy && !matches!(action, Mcp::Callback { .. } | Mcp::Cancel { .. })
        {
            return;
        }
        self.servers.error.clear();
        let valid = self
            .authorized()
            .and_then(|_| action.validate(self.key.provider, self.key.conversation_id.is_some()));
        if let Err(error) = valid {
            self.servers.error = error;
            return;
        }
        if action.operation_id() != self.servers.pending() {
            self.servers.error = "This sign-in is no longer waiting.".into();
            return;
        }
        if action.operation_id().is_none() && self.selection.running {
            self.servers.error = "Wait for the reply to finish.".into();
            return;
        }
        if let Mcp::Authenticate { name } = &action {
            use super::super::Status;
            let status = self
                .peek()
                .and_then(|scan| {
                    scan.entries
                        .iter()
                        .find(|entry| entry.kind == Kind::Mcps && entry.name == *name)
                })
                .map_or(Status::Unknown, |entry| entry.status);
            if self.servers.status(name, status) == Status::Disabled {
                self.servers.error = "Enable the server before signing in.".into();
                return;
            }
        }
        if matches!(action, Mcp::Callback { .. })
            && !self
                .servers
                .result
                .as_ref()
                .is_some_and(|s| s.callback_allowed)
        {
            self.servers.error = "Manual callback is unavailable for this sign-in.".into();
            return;
        }
        if self.servers.polling {
            if matches!(action, Mcp::Callback { .. }) {
                self.effects.push(Effect::ForgetCallback)
            }
            self.servers.deferred = Some(action);
            return;
        }
        let args = self.key.management_args(json!(&action));
        self.servers.polling = matches!(action, Mcp::Poll { .. });
        let task = match action {
            Mcp::Authenticate { .. } | Mcp::Login { .. } => McpTask::SignIn(self.key.clone()),
            Mcp::Poll { operation_id } => McpTask::Poll(operation_id),
            Mcp::Callback { operation_id, .. } => {
                self.effects.push(Effect::ForgetCallback);
                McpTask::Callback(operation_id)
            }
            Mcp::Cancel { operation_id } => McpTask::Cancel(operation_id),
            _ => McpTask::Manage,
        };
        self.servers.busy = true;
        self.servers.poll = None;
        self.send("manage_mcp", args, Task::Mcps(task));
    }

    pub(super) fn receive_server(
        &mut self,
        task: McpTask,
        response: Result<Value, String>,
        now: u64,
    ) {
        self.servers.busy = false;
        self.servers.polling = false;
        let follow_up = self.servers.deferred.take();
        let decoded = response
            .and_then(|v| {
                serde_json::from_value::<McpResult>(v)
                    .map_err(|_| "Unsupported server response.".to_owned())
            })
            .and_then(|mut result| {
                let follow = match &task {
                    McpTask::Poll(id) | McpTask::Cancel(id) | McpTask::Callback(id) => {
                        Some(id.as_str())
                    }
                    _ => None,
                };
                if matches!(result.status, Stage::Pending) {
                    let id = result.pending().ok_or("Missing sign-in operation.")?;
                    if matches!(task, McpTask::Manage)
                        || follow.is_some_and(|expected| expected != id)
                    {
                        return Err("The sign-in belongs to another operation.".into());
                    }
                    if self.key.provider != Provider::Claude {
                        result.callback_allowed = false
                    }
                } else {
                    if let Some(id) = result.operation_id.as_deref()
                        && follow.is_some_and(|expected| expected != id)
                    {
                        return Err("The sign-in belongs to another operation.".into());
                    }
                    result.forget_operation();
                }
                Ok(result)
            });
        match decoded {
            Ok(value) => {
                let pending = value.status == Stage::Pending;
                let complete = value.status == Stage::Complete;
                self.servers.result = Some(value);
                if pending {
                    if let Some(action) = follow_up {
                        self.server(action);
                    }
                    if !self.servers.busy {
                        self.poll_later(2000);
                    }
                } else {
                    self.servers.callback = false;
                    self.effects.push(Effect::ForgetCallback);
                    if complete {
                        self.servers.adding = false;
                        self.servers.logout.clear();
                        self.sources_changed(now);
                    }
                }
            }
            Err(reason) => {
                self.servers.error = reason;
                if matches!(task, McpTask::Poll(_)) {
                    self.cancel_owned();
                    self.servers.result = None;
                    self.servers.callback = false;
                    self.effects.push(Effect::ForgetCallback);
                } else if self.servers.pending().is_some() {
                    // Let a rejected redirect be corrected. Keep waiting for CLI
                    // confirmation; requesting cancellation is not confirmation.
                    self.poll_later(3000);
                }
            }
        }
    }
}
