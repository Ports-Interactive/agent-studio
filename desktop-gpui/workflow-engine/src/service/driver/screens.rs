//! Workflow command and screen requests use the same owner and cursor shape as
//! 1.x. Peek while a command is running, then fetch its entire output once.
use super::*;

pub(in crate::service) fn command_request(
    owner: &str,
    env: &str,
    config: &Value,
    params: Value,
) -> Result<Value, String> {
    if text(&config["script"]).trim().is_empty() {
        return Err("Its command is empty.".into());
    }
    let mut request = json!({"op":"command","id":owner,"environmentId":env,"folder":text(&config["location"]["path"]),"shell":config["shell"],"script":config["script"]});
    if params.as_object().is_some_and(|m| !m.is_empty()) {
        request["params"] = params;
    }
    if config["timeout"].as_u64().is_some_and(|n| n > 0) {
        request["timeout"] = config["timeout"].clone();
    }
    Ok(request)
}
pub(in crate::service) fn screen_args(env: &str, request: Value) -> Value {
    json!({"environmentId":env,"request":request})
}
pub(in crate::service) fn job_output(owner: &str, job: &CommandJob, peek: bool) -> Value {
    screen_args(
        &job.environment_id,
        json!({"op":"output","id":owner,"job":job.id,"after":if peek{9_007_199_254_740_991u64}else{0},"wait":false,"peek":peek}),
    )
}

pub(in crate::service) fn receipt(reply: &Value) -> Option<String> {
    string(&reply["id"]).filter(|id| crate::validation::uuid(id))
}
pub(in crate::service) fn stop(owner: &str, environment: &str, job: &str) -> Value {
    screen_args(environment, json!({"op":"stop","id":owner,"job":job}))
}

pub(in crate::service) fn wait_text(waiting: &str) -> String {
    match waiting {
        "build" => "Waiting for a build slot",
        "room" => "Waiting for room to run",
        _ => "Waiting for the computer",
    }
    .into()
}

pub(in crate::service) fn outcome(whole: &Value, timeout: u64) -> Result<StepOutput, String> {
    let job = &whole["job"];
    if job["timedOut"] == true {
        return Err(format!("Its command ran past its {timeout} seconds."));
    }
    if job["state"] == "stopped" {
        return Err("Its command was stopped.".into());
    }
    if job["state"] == "failed" {
        return Err(string(&job["error"]).unwrap_or_else(|| "Its command could not run.".into()));
    }
    let (mut stdout, mut stderr) = (String::new(), String::new());
    for chunk in list(&whole["chunks"]) {
        let target = if chunk["stream"] == "stderr" {
            &mut stderr
        } else {
            &mut stdout
        };
        target.push_str(text(&chunk["text"]));
    }
    if job["exitCode"] != 0 {
        return Err(if stderr.trim().is_empty() {
            format!("Its command ended with code {}.", job["exitCode"])
        } else {
            stderr.trim().into()
        });
    }
    Ok(StepOutput {
        json: crate::tree::read(stdout.trim()).ok().map(Into::into),
        text: Some(stdout),
        ..Default::default()
    })
}

pub(super) fn load(mut answer: Value, key: &str) -> Result<Option<crate::WorkflowValue>, String> {
    let invalid = "This screen's data is unreadable.";
    match answer.get_mut("values").ok_or(invalid)? {
        Value::Object(map) => Ok(map.remove(key).map(Into::into)),
        Value::String(text) => {
            // Avoid materializing unrelated keys in a second tree.
            let values: std::collections::BTreeMap<String, &serde_json::value::RawValue> =
                serde_json::from_str(text).map_err(|_| invalid)?;
            values
                .get(key)
                .map(|raw| {
                    crate::tree::read(raw.get())
                        .map(Into::into)
                        .map_err(|_| invalid.to_owned())
                })
                .transpose()
        }
        _ => Err(invalid.into()),
    }
}

impl Driver {
    pub(super) fn begin_screen(
        &mut self,
        host: &Host<'_>,
        index: usize,
        node: &WorkflowNode,
        c: &Value,
    ) -> Result<(), String> {
        let templates = self.templates(host);
        let render = |v: &Value| templates.render(text(v), &self.run.activations[index]);
        let env = if node.kind == "command" {
            c["location"]["environmentId"]
                .as_str()
                .unwrap_or(host.local)
        } else {
            text(&c["environmentId"])
        };
        if !crate::validation::uuid(env) {
            return Err("Choose a computer.".into());
        }
        let args = || {
            Value::Object(
                c["params"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, v)| (k.clone(), render(v).into()))
                    .collect(),
            )
        };
        let screen = &c["screenId"];
        let (request, operation) = match node.kind.as_str() {
            "command" => {
                if host.online(env) == Some(false) {
                    self.wait(
                        index,
                        "ready",
                        format!("Waiting for {}", host.name(env)),
                        Some(self.now + 30_000),
                    );
                    return Ok(());
                }
                (
                    command_request(&self.id, env, c, args())?,
                    StepOp::StartJob {
                        environment: env.into(),
                        sent: false,
                    },
                )
            }
            "screenAction" => (
                json!({"op":"run","id":screen,"action":c["action"],"params":args()}),
                StepOp::Screen,
            ),
            "screenData" if c["op"] == "load" => (
                json!({"op":"load","id":screen}),
                StepOp::Load {
                    key: render(&c["key"]),
                },
            ),
            _ => {
                let text = render(&c["value"]);
                let value = if c["json"] == true {
                    crate::tree::read(&text).map_err(|_| "The value is not valid JSON.")?
                } else {
                    Value::String(text.clone())
                };
                let value = crate::WorkflowValue::from(value);
                let mut request = json!({"op":"save","id":screen,"key":render(&c["key"])});
                // The host pipe takes Value, whose parser and drop recurse.
                // Only internal copies of a nested value travel as text.
                if value.nested() {
                    request["encoded"] = true.into();
                    request["value"] = value.compact().into();
                } else {
                    request["value"] = value.to_json();
                }
                (
                    request,
                    StepOp::Save {
                        output: StepOutput {
                            text: Some(text),
                            json: Some(value),
                            ..Default::default()
                        },
                    },
                )
            }
        };
        self.request(index, "screens", screen_args(env, request), operation);
        Ok(())
    }

    pub(super) fn stop_job(&mut self, job: &CommandJob) {
        self.notify("screens", stop(&self.id, &job.environment_id, &job.id));
    }
    pub(super) fn poll_job(&mut self, index: usize, peek: bool) {
        let Some(job) = self.run.activations[index].job.as_ref() else {
            return;
        };
        if peek {
            if self
                .last_peek
                .get(&job.id)
                .is_some_and(|at| self.now.saturating_sub(*at) < 1_800)
            {
                return;
            }
            self.last_peek.insert(job.id.clone(), self.now);
        } else {
            self.last_peek.remove(&job.id);
        }
        self.request(
            index,
            "screens",
            job_output(&self.id, job, peek),
            StepOp::Job { peek },
        );
    }
    pub(super) fn accept_output(
        &mut self,
        host: &Host<'_>,
        index: usize,
        peek: bool,
        result: Result<Value, String>,
    ) -> Result<(), String> {
        let whole = match result {
            Err(error) if error.to_lowercase().contains("no longer kept") => {
                self.retry_job(index);
                return Ok(());
            }
            Err(_) => return Ok(()),
            Ok(whole) => whole,
        };
        let state = text(&whole["job"]["state"]);
        match state {
            "running" => {
                let wait = string(&whole["job"]["waiting"]).map(|v| wait_text(&v));
                if wait != self.run.activations[index].wait {
                    self.update(index).wait = wait;
                }
            }
            "interrupted" => self.retry_job(index),
            "" => return Err("The command returned no job state.".into()),
            _ if peek => self.poll_job(index, false),
            _ => {
                let timeout = self
                    .node(index)
                    .and_then(|n| n.config["timeout"].as_u64())
                    .unwrap_or(0);
                self.finish(host, index, outcome(&whole, timeout)?, "out");
            }
        }
        Ok(())
    }

    fn retry_job(&mut self, index: usize) {
        let step = self.update(index);
        step.status = "queued".into();
        step.job = None;
        step.resume = Some(true);
    }
}
