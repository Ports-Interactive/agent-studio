//! Optional model fallback for devices without a working 3D context. A
//! request can name only a stored model previously authorized by the host.
//! Keep all model processing away from the workspace and network loops.
use super::*;
use std::path::{Path, PathBuf};

mod browser;
mod launch;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

const UNAVAILABLE: &str = "Model views require a configured Chromium executable on this computer.";
const FAILED: &str = "The isolated model renderer failed. Check Chromium and WebGL.";
const INVALID: &str = "Invalid model data.";
const IO: &str = "Cannot create a private model rendering profile.";

struct Job {
    args: Value,
    respond: Sender<Answer>,
}

pub(crate) struct Models {
    profile: PathBuf,
    executable: Option<PathBuf>,
    client: Client,
    jobs: Option<Sender<Job>>,
}

impl Models {
    pub fn new(service: &Service) -> Self {
        Self {
            client: service.client.clone(),
            profile: service.profile.clone(),
            executable: service.renderer.clone().filter(|path| path.is_absolute()),
            jobs: None,
        }
    }

    pub fn enqueue(&mut self, args: Value, respond: Sender<Answer>) {
        let Some(exe) = self.executable.clone() else {
            let _ = respond.try_send(Err(UNAVAILABLE.to_string()));
            return;
        };
        if self.jobs.as_ref().is_none_or(Sender::is_closed) {
            let client = self.client.clone();
            let profile = self.profile.clone();
            let (tx, rx) = async_channel::unbounded::<Job>();
            // The bridge deduplicates concurrent readers of the same model.
            // Serialize other jobs so each full-size scene is freed before
            // opening the next. A renderer instance sees only one model.
            if worker("models", move || {
                while let Ok(job) = rx.recv_blocking() {
                    if !job.respond.is_closed() {
                        let result = render(&client, &exe, &profile, job.args);
                        let _ = job.respond.try_send(result);
                    }
                }
            })
            .is_err()
            {
                let _ = respond.try_send(Err(FAILED.to_string()));
                return;
            }
            self.jobs = Some(tx);
        }
        let _ = self.jobs.as_ref().unwrap().try_send(Job { args, respond });
    }
}

fn render(client: &Client, exe: &Path, root: &Path, mut args: Value) -> Answer {
    if !exe.is_file() {
        return Err(UNAVAILABLE.into());
    }
    let format = args["format"].take();
    if !matches!(
        format.as_str(),
        Some("gltf" | "glb" | "obj" | "fbx" | "stl")
    ) {
        return Err(INVALID.into());
    }
    let mut request = json!({"runId":args["runId"],"toolId":args["toolId"],"index":args["index"]});
    let value = storage::call(client, "read_tool_output_model_file", request.clone())?;
    let data = value.as_str().ok_or(INVALID)?;
    let directory = launch::temporary(root)?;
    let views = browser::views(exe, directory.path(), data, format)?;
    request["renderer"] = json!(2);
    request["views"] = Value::Array(views.iter().map(|v| v["data"].clone()).collect());
    // A read-only cache does not prevent returning valid images.
    let _ = storage::call(client, "store_tool_output_model_views", request);
    let mut result = json!({});
    result["views"] = Value::Array(views);
    Ok(result)
}
