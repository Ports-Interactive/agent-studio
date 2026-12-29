//! What this computer asks of another of the workspace through the relay, as a window asks it
//! (`routed` in src/lib/transport.ts): a request the relay hands to that computer, followed until it
//! ends. Workflows ask for replies, screens and commands on the computers their steps name.
use super::presence::{ask, reason};
use crate::App;
use serde_json::{json, Value};
use std::time::Duration;

/// How often a request is asked how it goes.
const LOOK_EVERY: Duration = Duration::from_millis(700);

/// Asks the computer `target` for `method` with `args`, under the id `id`, and answers once it ended:
/// with its result, `"cancelled"`, or why it failed. The relay ends a request whose computer stops
/// reporting it, however long it runs.
pub async fn routed(
    app: &App,
    target: &str,
    method: &str,
    args: Value,
    id: &str,
) -> Result<Value, String> {
    followed(app, target, method, args, id, |_| {}).await
}

/// What another computer reads of the workspace to do what it is asked: the chat, the account or the
/// folder a request names goes to the relay before it.
const PUBLISHED_FIRST: &[&str] = &[
    "folders",
    "context",
    "mentions",
    "mcp",
    "plugins",
    "undoFiles",
    "goOn",
    "nativeInstructions",
    "signIn",
];

/// Asks the computer `target` as an interface does, whatever it needs published first.
pub async fn asked(
    app: &App,
    target: &str,
    method: &str,
    args: Value,
    id: &str,
    hear: impl Fn(&Value) + Send,
) -> Result<Value, String> {
    if PUBLISHED_FIRST.contains(&method) {
        let published = crate::relay_sync::poll(app, true).await;
        // A chat goes on by all that its user did here, as that they put away one it had started.
        if method == "goOn" {
            published?;
        }
    }
    followed(app, target, method, args, id, hear).await
}

/// As `routed`, with each thing the request reports as it goes told to `hear`, once and again as it
/// changes.
async fn followed(
    app: &App,
    target: &str,
    method: &str,
    args: Value,
    id: &str,
    hear: impl Fn(&Value) + Send,
) -> Result<Value, String> {
    let link =
        super::verified(app).ok_or("Connect this computer to the relay to reach another.")?;
    let source = crate::profiles::installation(app)?.id;
    let asked =
        json!({"id": id, "source": source, "target": target, "method": method, "args": args});
    let (status, body) = ask(app, link, "POST", "v1/jobs", Some(&asked)).await?;
    if status != 200 {
        return Err(reason(status, &body));
    }
    let path = format!("v1/jobs/{id}");
    let mut heard: Vec<Value> = Vec::new();
    loop {
        let (status, job) = ask(app, link, "GET", &path, None).await?;
        if status != 200 {
            return Err(reason(status, &job));
        }
        for (at, event) in job["events"].as_array().into_iter().flatten().enumerate() {
            if heard.get(at) == Some(event) {
                continue;
            }
            hear(event);
            match heard.get_mut(at) {
                Some(held) => *held = event.clone(),
                None => heard.push(event.clone()),
            }
        }
        match job["status"].as_str() {
            Some("error") => {
                let error = job["error"].as_str().unwrap_or("Remote request failed.");
                return Err(error.into());
            }
            Some("cancelled") => return Ok("cancelled".into()),
            Some("complete") => return Ok(job["result"].clone()),
            _ => tokio::time::sleep(LOOK_EVERY).await,
        }
    }
}

/// Asks the relay to stop a request this computer made.
pub async fn cancel(app: &App, id: &str) -> Result<(), String> {
    let link =
        super::verified(app).ok_or("Connect this computer to the relay to reach another.")?;
    let (status, body) = ask(app, link, "POST", &format!("v1/jobs/{id}/cancel"), None).await?;
    if status == 200 {
        Ok(())
    } else {
        Err(reason(status, &body))
    }
}

/// How the relay knows the other computers, as the last heartbeat heard, while it is recent.
pub fn peers(app: &App) -> Vec<Value> {
    let Some(devices) = app.try_state::<super::Devices>() else {
        return Vec::new();
    };
    let state = devices.lock();
    match &state.peers {
        // The relay counts a computer silent for 15 seconds as offline, and so does this one.
        Some((at, peers)) if at.elapsed() < Duration::from_secs(15) => peers.clone(),
        _ => Vec::new(),
    }
}
