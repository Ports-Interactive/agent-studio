//! Native work continues even if the Viewer disappears. The local event stream keeps
//! every event. A separate publisher coalesces only the relay's live job window.
use super::*;
use crate::native::call;
use serde_json::json;
use studio_host::{Client, Reply};
use tokio::sync::Notify;

fn command_for(method: &str) -> Result<&'static str, String> {
    Ok(match method {
        "run" => "run_agent",
        "models" => "list_models",
        "usage" => "read_usage",
        "account" => "manage_account",
        "title" => "generate_title",
        "folderIcon" => "generate_folder_icon",
        "folders" => "list_folders",
        "context" => "read_context",
        "mentions" => "search_mentions",
        "mcp" => "manage_mcp",
        "plugins" => "manage_plugins",
        "nativeInstructions" => "read_native_instructions",
        "toolOutput" => "read_tool_output",
        "toolOutputImage" => "read_tool_output_image",
        "toolOutputModel" => "read_tool_output_model",
        "toolOutputModelViews" => "read_tool_output_model_views",
        "toolOutputTable" => "read_tool_output_table",
        "toolOutputDocument" => "read_tool_output_document",
        "toolOutputFile" => "read_tool_output_file",
        "answer" => "answer_question",
        "elicitation" => "manage_elicitation",
        "steer" => "steer_run",
        "screens" => "manage_screen",
        "repository" => "manage_repository",
        "undoFiles" => "undo_files",
        "release" => "release_conversation",
        "signIn" => "sign_in",
        "signInCode" => "sign_in_code",
        _ => return Err("Unknown remote operation.".into()),
    })
}

struct Reporter {
    state: Mutex<Job>,
    alert: Notify,
}
impl Reporter {
    fn event(&self, event: Value) {
        let mut job = self.state.lock().unwrap();
        let urgent = job.method == "signIn"
            || matches!(event["kind"].as_str(), Some("question" | "elicitation"))
            || (event["kind"] == "tool"
                && matches!(
                    event["tool"]["name"].as_str(),
                    Some("AskUserQuestion" | "studio_ask_user" | "request_user_input")
                ));
        job.push_event(event);
        if urgent {
            self.alert.notify_one();
        }
    }
    fn end(&self, answer: Result<Value, String>) {
        let mut job = self.state.lock().unwrap();
        match answer {
            Ok(v) => {
                job.status = if v == "cancelled" {
                    JobStatus::Cancelled
                } else {
                    JobStatus::Complete
                };
                job.result = Some(v);
            }
            Err(message) => {
                job.status = JobStatus::Error;
                job.error = Some(message);
            }
        }
        self.alert.notify_one();
    }
    async fn publish(&self, gate: Gate, relay: Relay, signal: Arc<Signal>) {
        while gate.active() && relay.is_connected() {
            tokio::select! {
                _=self.alert.notified()=>(),
                _=sleep(700)=>(),
            }
            if !gate.active() {
                return;
            }
            let mut snapshot = self.state.lock().unwrap().clone();
            match relay.update(&snapshot).await {
                Ok(job) if job.cancel && !snapshot.status.terminal() => {
                    signal.cancelled.store(true, Ordering::Release);
                    signal.changed.notify_one();
                }
                Ok(_) => {}
                Err(e) if e.transient() => {
                    gate.post(Action::Failed(e));
                    continue;
                }
                Err(Error::Http(413)) if snapshot.status == JobStatus::Complete => {
                    snapshot.status = JobStatus::Error;
                    snapshot.result = None;
                    snapshot.error = Some("The result is larger than the relay accepts.".into());
                    if let Err(e) = relay.update(&snapshot).await {
                        gate.post(Action::Failed(e));
                    }
                    return;
                }
                Err(e) => {
                    gate.post(Action::Failed(e));
                    return;
                }
            }
            if snapshot.status.terminal() {
                return;
            }
        }
    }
}

struct Work {
    client: Client,
    gate: Gate,
    ticket: Ticket,
    reporter: Option<Arc<Reporter>>,
    run: bool,
    conversation: Option<String>,
    sign_in: Mutex<Option<String>>,
}

pub(super) fn run(
    platform: &Platform,
    gate: &Gate,
    ticket: Ticket,
    mut op: Operation,
    incoming: Option<(Relay, Job)>,
) {
    let platform = platform.clone();
    let gate = gate.clone();
    spawn(async move {
        let run = op.method == "run";
        let mut work = Work {
            client: platform.client.clone(),
            gate,
            ticket,
            reporter: None,
            run,
            conversation: op.args["conversationId"].as_str().map(str::to_owned),
            sign_in: Mutex::new(None),
        };
        if let Some((relay, mut job)) = incoming {
            // Poll cancellation before starting. A save or a long sync may have intervened
            // between the destructive claim and this computer becoming ready.
            loop {
                if !work.gate.active() {
                    return;
                }
                match relay.update(&job).await {
                    Ok(now) if now.cancel => {
                        job.status = JobStatus::Cancelled;
                        if let Err(e) = relay.update(&job).await {
                            work.gate.post(Action::Failed(e))
                        }
                        return;
                    }
                    Ok(_) => break,
                    Err(e) if e.transient() => {
                        work.gate.post(Action::Failed(e));
                        sleep(700).await;
                    }
                    Err(e) => {
                        work.gate.post(Action::Failed(e));
                        return;
                    }
                }
            }
            let reporter = Arc::new(Reporter {
                state: Mutex::new(job),
                alert: Notify::new(),
            });
            work.reporter = Some(reporter.clone());
            let gate = work.gate.clone();
            let signal = work.ticket.signal.clone();
            let remote = relay.clone();
            spawn(async move {
                reporter.publish(gate, remote, signal).await;
            });
            if run {
                op.args["job"] = true.into();
                let request = &op.args["request"];
                work.gate.local(BridgeEvent::Follow {
                    chat_id: request["conversationId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    run_id: op.id.clone(),
                });
                if platform.isolated
                    && let Err(e) = platform.materialize(&relay, &request["messages"]).await
                {
                    work.complete(Err(e.to_string()));
                    return;
                }
            }
        }
        let answer = work.execute(op).await;
        work.complete(answer);
    })
}

impl Work {
    fn event(&self, event: Value) {
        if self.run || self.reporter.is_none() {
            self.gate
                .local(streamed(&self.ticket.id, self.run, event.clone()));
        }
        if let Some(reporter) = &self.reporter {
            reporter.event(event);
        }
    }
    fn complete(self, answer: Result<Value, String>) {
        if self.run || self.reporter.is_none() {
            let result = if self.reporter.is_some() {
                answer.clone()
            } else {
                self.gate
                    .local(finished(self.ticket.id.clone(), self.run, answer));
                return;
            };
            self.gate
                .local(finished(self.ticket.id.clone(), self.run, result));
        }
        if let Some(reporter) = self.reporter {
            reporter.end(answer);
        }
    }
    async fn cancel(&self, method: &str) -> Result<(), String> {
        match method {
            "run" => {
                call(&self.client, "cancel_run", json!({"runId":self.ticket.id})).await?;
            }
            "title" => {
                call(
                    &self.client,
                    "cancel_title",
                    json!({"conversationId":self.conversation}),
                )
                .await?;
            }
            "signIn" => {
                let id = self.sign_in.lock().unwrap().clone();
                if let Some(id) = id {
                    call(&self.client, "cancel_sign_in", json!({"id":id})).await?;
                } else {
                    self.ticket.signal.cancelled.store(true, Ordering::Release);
                }
            }
            _ => {}
        }
        Ok(())
    }
    async fn execute(&self, op: Operation) -> Result<Value, String> {
        let Operation { method, args, .. } = op;
        if self.ticket.signal.cancelled.load(Ordering::Acquire) {
            return Ok("cancelled".into());
        }
        let operation = self.invoke(&method, args);
        tokio::pin!(operation);
        loop {
            tokio::select! {
                result=&mut operation=>return result,
                _=self.ticket.signal.changed.notified()=>{
                    if self.ticket.signal.cancelled.swap(false,Ordering::AcqRel)
                        && let Err(cause)=self.cancel(&method).await{
                        self.gate.local(BridgeEvent::Error(cause));
                    }
                }
            }
        }
    }
    async fn invoke(&self, method: &str, mut args: Value) -> Result<Value, String> {
        let command = command_for(method)?;
        if method == "signIn" {
            return self.sign_in(args).await;
        }
        if method == "signInCode" {
            let open = call(&self.client, "sign_ins", json!({})).await?;
            if !open.as_array().is_some_and(|items| {
                items.iter().any(|view| {
                    view["id"] == args["id"]
                        && view["connectionId"] == args["connectionId"]
                        && view["phase"] == "waiting"
                })
            }) {
                return Err("This sign-in has ended.".into());
            }
            args = json!({"id":args["id"],"code":args["code"]});
        } else if method == "release" {
            args = json!({"conversationId":args["conversationId"],"closed":args["closed"]==true});
        }
        if !self.run {
            let answer = call(&self.client, command, args).await?;
            if method == "toolOutputModelViews"
                && !answer["views"]
                    .as_array()
                    .is_some_and(|list| !list.is_empty())
            {
                return Err("The model has no rendered views on this computer.".into());
            }
            return Ok(answer);
        }
        let channel = self.client.request(command, args);
        let (send, receive) = async_channel::unbounded();
        // Each provider has an independent read. It cannot starve storage requests or
        // block an unrelated conversation while its provider waits for a question.
        std::thread::Builder::new()
            .name("studio-job-stream".into())
            .spawn(move || {
                for reply in channel {
                    if send.try_send(reply).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| "Could not receive this reply.".to_string())?;
        while let Ok(reply) = receive.recv().await {
            match reply {
                Reply::Event(value) => self.event(value),
                Reply::Done(answer) => return answer,
            }
        }
        Err("The native host stopped before completing the reply.".into())
    }

    async fn sign_in(&self, args: Value) -> Result<Value, String> {
        // Subscribe before opening so a quick response cannot be lost. Filter by both
        // ids, and never send other sessions' views to the requesting device.
        let events = self.client.events();
        let first=call(&self.client,"sign_in",json!({"provider":args["provider"],"connectionId":args["connectionId"],"remote":self.reporter.is_some()})).await?;
        if first.is_null() && self.reporter.is_none() {
            return Ok(first);
        }
        let id = first["id"]
            .as_str()
            .ok_or_else(|| "Sign-in did not start.".to_owned())?
            .to_owned();
        if first["connectionId"] != args["connectionId"] {
            return Err(Error::WrongHost.to_string());
        }
        *self.sign_in.lock().unwrap() = Some(id.clone());
        if self.ticket.signal.cancelled.load(Ordering::Acquire) {
            self.ticket.signal.changed.notify_one();
        }
        self.event(first.clone());
        if first["phase"] != "waiting" {
            return Ok(first);
        }
        loop {
            match events.try_recv() {
                Ok((topic, view))
                    if topic == "studio-sign-in"
                        && view["id"] == id
                        && view["connectionId"] == args["connectionId"] =>
                {
                    self.event(view.clone());
                    if view["phase"] != "waiting" {
                        return Ok(view);
                    }
                }
                Ok(_) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => sleep(100).await,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return Err("The sign-in service stopped.".into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relay_methods_do_not_dispatch_native_command_names() {
        assert_eq!(command_for("models").unwrap(), "list_models");
        assert!(command_for("list_models").is_err());
        assert!(command_for("run_in_console").is_err());
        assert!(command_for("save_workspace").is_err());
    }
}
