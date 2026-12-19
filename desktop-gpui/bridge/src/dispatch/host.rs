//! Native work continues even if the Viewer disappears. The local event stream keeps
//! every event. A separate publisher coalesces only the relay's live job window.
use super::*;
use crate::native::{call, call_port};
use serde_json::json;
use studio_host::{Client, Port, Reply};
use tokio::sync::Notify;

type ViewSender = async_channel::Sender<Result<Value, String>>;
type ModelKey = (String, String, u64);

/// Deduplicate concurrent model requests within the current session, including
/// the host read. The renderer may only see identifiers verified by the host.
#[derive(Clone, Default)]
pub(crate) struct ModelRequests(Arc<Mutex<HashMap<ModelKey, Vec<ViewSender>>>>);

impl ModelRequests {
    async fn load(
        &self,
        key: ModelKey,
        read: impl Future<Output = Result<Value, String>>,
        emit: impl FnOnce(BridgeEvent),
    ) -> Result<Value, String> {
        let missing = || "The model renderer is unavailable.".to_string();
        let pending = {
            let mut requests = self.0.lock().unwrap();
            if let Some(waiters) = requests.get_mut(&key) {
                let (sender, receiver) = async_channel::bounded(1);
                waiters.push(sender);
                Some(receiver)
            } else {
                requests.insert(key.clone(), vec![]);
                None
            }
        };
        if let Some(receiver) = pending {
            return receiver.recv().await.map_err(|_| missing())?;
        }
        let result = async {
            let mut kept = read.await?;
            if kept["renderer"] == 2 && kept["views"].as_array().is_some_and(|v| v.len() == 8) {
                let mut reply = json!({});
                reply["views"] = kept["views"].take();
                return Ok(reply);
            }
            let format = kept["format"].as_str().ok_or_else(missing)?;
            let args = json!({"runId":key.0,"toolId":key.1,"index":key.2,"format":format});
            let (respond, receive) = async_channel::bounded(1);
            emit(BridgeEvent::ModelViews { args, respond });
            let value = receive.recv().await.map_err(|_| missing())??;
            if !value["views"].as_array().is_some_and(|v| v.len() == 8) {
                return Err("The model renderer returned incomplete views.".to_string());
            }
            Ok(value)
        }
        .await;
        let waiters = self.0.lock().unwrap().remove(&key).unwrap_or_default();
        for waiter in waiters {
            let _ = waiter.try_send(result.clone());
        }
        result
    }
}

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

/// Version 1 accepts context jobs scoped to one connection. It also requires
/// a model for read_context, so old hosts decline a model-less preflight
/// before looking at any profile. Never turn this into a command passthrough.
fn request_command(method: &str, args: &mut Value) -> Result<&'static str, String> {
    if method == "context" && args["op"] == "checkContextChange" {
        let Some(map) = args.as_object_mut() else {
            return Err("Invalid context check.".into());
        };
        map.remove("op");
        if map.len() != 4
            || !map.get("attach").is_some_and(Value::is_boolean)
            || !matches!(
                map.get("provider").and_then(Value::as_str),
                Some("codex" | "claude")
            )
            || ["connectionId", "accountId"].into_iter().any(|name| {
                map.get(name)
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
            })
        {
            return Err("Invalid context check.".into());
        }
        return Ok("check_context_change");
    }
    command_for(method)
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
        self.publish_until_closed(&gate, &relay, &signal).await;
        // A retired session or expired job can no longer deliver the
        // sign-in page or a code. Release just the helper login it started.
        // The desktop continues to own and save ordinary replies.
        let job = self.state.lock().unwrap();
        if job.method == "signIn" && !job.status.terminal() {
            signal.cancelled.store(true, Ordering::Release);
            signal.changed.notify_one();
        }
    }
    async fn publish_until_closed(&self, gate: &Gate, relay: &Relay, signal: &Signal) {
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
                Err(Error::Http(404)) => return,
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
    sign_in: Mutex<Option<(Port, String)>>,
}

pub(super) fn run(
    platform: &Platform,
    gate: &Gate,
    ticket: Ticket,
    mut op: Operation,
    incoming: Option<(Relay, Job, crate::leases::Lease)>,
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
        if let Some((relay, mut job, lease)) = incoming {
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
                    Err(Error::Http(404)) => return,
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
                let _lease = lease;
                reporter.publish(gate, remote, signal).await;
            });
            if run {
                op.args["job"] = true.into();
                let request = &op.args["request"];
                let chat_id = request["conversationId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let run_id = op.id.clone();
                if request["takeOver"].is_null() {
                    work.gate.local(BridgeEvent::Follow { chat_id, run_id });
                } else {
                    let turn = match studio_domain::decode(request["takeOver"].clone()) {
                        Ok(turn) => turn,
                        Err(e) => {
                            work.complete(Err(e));
                            return;
                        }
                    };
                    work.gate.local(BridgeEvent::Offer {
                        chat_id,
                        run_id,
                        turn,
                    });
                }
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
                let pending = self.sign_in.lock().unwrap().clone();
                if let Some((port, id)) = pending {
                    call_port(&port, "cancel_sign_in", json!({"id":id})).await?;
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
                        self.gate.local(BridgeEvent::CancelFailed {
                            id: self.ticket.id.clone(),
                            error: cause,
                        });
                    }
                }
            }
        }
    }
    async fn invoke(&self, method: &str, mut args: Value) -> Result<Value, String> {
        let command = request_command(method, &mut args)?;
        if method == "signIn" {
            return self.sign_in(args).await;
        }
        if method == "signInCode" {
            // The helper that validated this exact sign-in must also accept
            // the code. A later reconnection belongs to a different process.
            let port = self.client.port();
            let open = call_port(&port, "sign_ins", json!({})).await?;
            if !open.as_array().is_some_and(|items| {
                items.iter().any(|view| {
                    view["id"] == args["id"]
                        && view["connectionId"] == args["connectionId"]
                        && view["phase"] == "waiting"
                        && view["code"] == true
                })
            }) {
                return Err("This sign-in has ended.".into());
            }
            return call_port(&port, command, json!({"id":args["id"],"code":args["code"]})).await;
        } else if method == "release" {
            args = json!({"conversationId":args["conversationId"],"closed":args["closed"]==true});
        }
        if !self.run {
            if method == "toolOutputModelViews" {
                let bad = || "Missing model identifier.".to_string();
                let key = (
                    args["runId"].as_str().ok_or_else(bad)?.to_owned(),
                    args["toolId"].as_str().ok_or_else(bad)?.to_owned(),
                    args["index"].as_u64().ok_or_else(bad)?,
                );
                let local = json!({"runId":key.0,"toolId":key.1,"index":key.2});
                return self
                    .gate
                    .views
                    .load(key, call(&self.client, command, local), |event| {
                        self.gate.emit(event)
                    })
                    .await;
            }
            return call(&self.client, command, args).await;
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
        let port = self.client.port();
        let events = port.events();
        let first = call_port(
            &port, "sign_in",
            json!({"provider":args["provider"],"connectionId":args["connectionId"],"remote":self.reporter.is_some()}),
        ).await?;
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
        *self.sign_in.lock().unwrap() = Some((port, id.clone()));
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
    #[tokio::test]
    async fn rendered_views_are_scoped_deduplicated_and_checked() {
        let key = ("run".into(), "tool".into(), 5);
        let views = ModelRequests::default();
        let list = (0..8)
            .map(|n| json!({"data":n.to_string()}))
            .collect::<Vec<_>>();
        let hit = views
            .load(
                key.clone(),
                async { Ok(json!({"views":list,"bytes":234,"renderer":2})) },
                |_| panic!("already cached"),
            )
            .await
            .unwrap();
        assert_eq!(hit, json!({"views":list}));
        let (capture, receive) = async_channel::unbounded();
        let first = views.load(
            key.clone(),
            async { Ok(json!({"format":"glb","views":list,"renderer":1})) },
            |event| capture.try_send(event).unwrap(),
        );
        let second = views.load(key.clone(), async { panic!("duplicate host read") }, |_| {
            panic!("duplicate render")
        });
        let render = async {
            let BridgeEvent::ModelViews { args, respond } = receive.recv().await.unwrap() else {
                panic!()
            };
            assert_eq!(
                args,
                json!({"runId":"run","toolId":"tool","format":"glb","index":5})
            );
            respond.try_send(Ok(json!({"views":list}))).unwrap();
        };
        let (a, b, _) = tokio::join!(biased;first,second,render);
        assert_eq!(a.unwrap(), hit);
        assert_eq!(b.unwrap(), hit);
        assert!(
            views
                .load(
                    key.clone(),
                    async { Err("missing model".into()) },
                    |_| panic!()
                )
                .await
                .is_err()
        );
        assert!(
            views
                .load(key.clone(), async { Ok(json!({"format":"glb"})) }, drop)
                .await
                .is_err()
        );
        assert!(
            views
                .load(key, async { Ok(json!({"format":"glb"})) }, |event| {
                    let BridgeEvent::ModelViews { respond, .. } = event else {
                        panic!()
                    };
                    respond.try_send(Ok(json!({"views":[]}))).unwrap();
                })
                .await
                .is_err()
        );
    }
    #[test]
    fn context_preflight_is_the_only_extension_and_accepts_no_launch_fields() {
        let args = json!({"op":"checkContextChange","provider":"claude","connectionId":"selected","accountId":"owner","attach":false});
        let mut request = args.clone();
        assert_eq!(
            request_command("context", &mut request).unwrap(),
            "check_context_change"
        );
        assert_eq!(
            request,
            json!({"provider":"claude","connectionId":"selected","accountId":"owner","attach":false})
        );
        assert!(request_command("check_context_change", &mut request).is_err());
        assert_eq!(
            request_command("context", &mut request).unwrap(),
            "read_context"
        );
        for (name, value) in [
            ("connectionId", Value::Null),
            ("accountId", json!("")),
            ("provider", json!("gemini")),
            ("attach", json!("false")),
            ("model", json!("unwanted")),
            ("path", json!("../other")),
        ] {
            let mut invalid = args.clone();
            invalid[name] = value;
            assert!(request_command("context", &mut invalid).is_err());
        }
    }
    #[test]
    fn relay_methods_do_not_dispatch_native_command_names() {
        assert_eq!(command_for("models").unwrap(), "list_models");
        assert!(command_for("list_models").is_err());
        assert!(command_for("run_in_console").is_err());
        assert!(command_for("save_workspace").is_err());
    }
}
