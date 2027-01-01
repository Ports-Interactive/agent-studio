//! What this computer asks of another of the workspace through the relay, as a window asks it
//! (`routed` in src/lib/transport.ts): a request the relay hands to that computer, followed until it
//! ends. Workflows ask for replies, screens and commands on the computers their steps name.
//!
//! **Only the computer that was asked says how a request ended.** The relay keeps requests in memory
//! alone, so one that starts again, as each of its updates has it do, knows none of them. While it is away
//! nothing is known of a request, which is looked for until it is back. What it does not know then the
//! other computer says: it names all it runs in each heartbeat (presence.rs), and tells the relay anew what
//! it was asked (jobs.rs). Both once passed for the end of a reply, which then stood as failed in its chat
//! while it ran on (31 December 2026).
use super::{
    presence::{exchange, reason},
    Devices,
};
use crate::{
    relay::Unanswered,
    relay_sync::json::{list, text},
    App,
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// How often a request is asked how it goes, and how often at least while the relay is away.
const LOOK_EVERY: Duration = Duration::from_millis(700);
const LOOK_AT_LEAST: Duration = Duration::from_secs(5);
/// How long the relay may stay away from a request it did not confirm: it may have come there all the same.
const UNCONFIRMED: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 5 });
/// How long the relay hears nothing of a computer before nobody waits for that one any more, as it counts
/// itself (`expire` in relay/server.ts).
const SILENT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 45 });
/// How long a computer takes at most to tell a relay that started again what it was asked.
const TOLD_ANEW: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 5 });

const NO_RELAY: &str = "Connect this computer to the relay to reach another.";
/// Said of a request, or by a reply, that nobody took: a workflow has it run again.
pub(crate) const UNREACHED: &str = "It never reached the other computer. Try again.";
const GONE: &str = "The other computer has not been heard of since the relay started again.";
const UNKNOWN: &str =
    "The relay started again meanwhile, and what became of this is not known. Look on the other computer before you try again.";
pub(super) const ONLY_THERE: &str = "It can only be stopped on the computer that runs it.";

/// Why a request came to nothing.
#[derive(Debug, PartialEq)]
pub(crate) enum Unmet {
    /// It was refused, or it failed, or its computer went away: why.
    Failed(String),
    /// The relay does not know it any more, and its computer is there and does not run it: it ended
    /// meanwhile, or never came there. `taken`: that computer had it before.
    Lost { taken: bool },
}

impl From<Unmet> for String {
    fn from(unmet: Unmet) -> Self {
        match unmet {
            Unmet::Failed(why) => why,
            Unmet::Lost { taken: false } => UNREACHED.into(),
            Unmet::Lost { taken: true } => UNKNOWN.into(),
        }
    }
}

/// Asks the computer `target` for `method` with `args`, under the id `id`, and answers once it ended:
/// with its result, `"cancelled"`, or why it failed, however long that takes.
pub async fn routed(
    app: &App,
    target: &str,
    method: &str,
    args: Value,
    id: &str,
) -> Result<Value, String> {
    Ok(followed(app, target, method, args, id, |_| {}).await?)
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
    Ok(followed(app, target, method, args, id, hear).await?)
}

/// What the relay said, or why it said nothing.
enum Said {
    Answer(u64, Value),
    Nothing(String),
}

async fn says(
    app: &App,
    link: u64,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Said, Unmet> {
    match exchange(app, link, method, path, body).await {
        Ok((status, body)) => Ok(Said::Answer(status, body)),
        Err(Unanswered::Away(why)) => Ok(Said::Nothing(why)),
        Err(Unanswered::Unasked(why)) => Err(Unmet::Failed(why)),
    }
}

/// A request this app follows, for as long as it does: a Stop the relay took, and forgot before that
/// computer heard of it, goes out again.
struct Following<'a> {
    devices: &'a Devices,
    id: &'a str,
}

impl<'a> Following<'a> {
    fn begin(devices: &'a Devices, id: &'a str) -> Self {
        devices.lock().following.insert(id.to_owned(), false);
        Self { devices, id }
    }
    fn is_stopped(&self) -> bool {
        self.devices.lock().following.get(self.id) == Some(&true)
    }
}

impl Drop for Following<'_> {
    fn drop(&mut self) {
        self.devices.lock().following.remove(self.id);
    }
}

/// What the computer that was asked says itself of a request the relay does not know.
#[derive(PartialEq)]
enum Word {
    /// Nothing yet.
    None,
    Runs,
    RunsNot,
    /// The relay does not hear that computer, or has yet to hear it since it started again.
    Silent,
}

/// A request the relay does not know, and what its computer said of it since that came to light.
struct Unknown {
    since: Instant,
    /// The last heartbeat of that computer that did not name it, and how many did not.
    beat: Value,
    without: usize,
}

impl Unknown {
    fn now() -> Self {
        Self {
            since: Instant::now(),
            beat: Value::Null,
            without: 0,
        }
    }
    fn hears(&mut self, devices: &Devices, target: &str, id: &str) -> Word {
        let state = devices.lock();
        let heard = state.peers.as_ref().filter(|(at, _)| *at >= self.since);
        let Some((_, peers)) = heard else {
            return Word::None;
        };
        let mut peers = peers.iter();
        let peer = peers.find(|peer| text(peer, "environmentId") == Some(target));
        let Some(peer) = peer.filter(|peer| peer["online"] == true) else {
            return Word::Silent;
        };
        if list(peer, "running").iter().any(|run| run == id) {
            self.without = 0;
            return Word::Runs;
        }
        if self.beat != peer["seenAt"] {
            self.beat = peer["seenAt"].clone();
            self.without += 1;
        }
        // One may have been written just before the request came there.
        match self.without {
            0 | 1 => Word::None,
            _ => Word::RunsNot,
        }
    }
}

/// As `routed`, with each thing the request reports as it goes told to `hear`, once and again as it
/// changes.
pub(crate) async fn followed(
    app: &App,
    target: &str,
    method: &str,
    args: Value,
    id: &str,
    hear: impl Fn(&Value) + Send,
) -> Result<Value, Unmet> {
    let link = super::verified(app).ok_or_else(|| Unmet::Failed(NO_RELAY.into()))?;
    let source = crate::profiles::installation(app)
        .map_err(Unmet::Failed)?
        .id;
    let asked =
        json!({"id": id, "source": source, "target": target, "method": method, "args": args});
    let devices = app.state::<Devices>();
    let following = Following::begin(&devices, id);
    let began = Instant::now();
    // Whether the relay said that it has the request, and that its computer took it.
    let mut confirmed = match says(app, link, "POST", "v1/jobs", Some(&asked)).await? {
        Said::Answer(200, _) => true,
        Said::Answer(status, body) => return Err(Unmet::Failed(reason(status, &body))),
        Said::Nothing(_) => false,
    };
    let mut taken = false;
    let path = format!("v1/jobs/{id}");
    let mut heard: Vec<Value> = Vec::new();
    let mut unknown: Option<Unknown> = None;
    // Since when the relay answers without a break, and how long until it is asked again.
    let (mut there, mut wait) = (Instant::now(), LOOK_EVERY);
    loop {
        let job = match says(app, link, "GET", &path, None).await? {
            Said::Answer(200, job) => job,
            Said::Answer(404, _) if confirmed => json!({"silent": true}),
            Said::Answer(404, _) => return Err(Unmet::Lost { taken }),
            Said::Answer(status, body) => return Err(Unmet::Failed(reason(status, &body))),
            Said::Nothing(why) => {
                if !confirmed && began.elapsed() >= UNCONFIRMED {
                    return Err(Unmet::Failed(why));
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(LOOK_AT_LEAST);
                (there, unknown) = (Instant::now(), None);
                continue;
            }
        };
        (confirmed, wait) = (true, LOOK_EVERY);
        // The relay does not know it, or gave it up for its computer, which it did not hear for a while: it
        // may itself have been what was away.
        if job["silent"] == true {
            let unknown = unknown.get_or_insert_with(Unknown::now);
            let word = unknown.hears(&devices, target, id);
            // One that gave it up waited as long already, unless it was away from here too.
            let gave_up = text(&job, "error");
            let since = match word == Word::Silent && gave_up.is_some() {
                true => there,
                false => unknown.since,
            };
            match word {
                Word::Runs => taken = true,
                Word::RunsNot => return Err(Unmet::Lost { taken }),
                Word::Silent | Word::None if since.elapsed() >= SILENT => {
                    return Err(Unmet::Failed(gave_up.unwrap_or(GONE).into()));
                }
                Word::Silent | Word::None => {}
            }
            tokio::time::sleep(LOOK_EVERY).await;
            continue;
        }
        unknown = None;
        for (at, event) in list(&job, "events").iter().enumerate() {
            if heard.get(at) == Some(event) {
                continue;
            }
            hear(event);
            match heard.get_mut(at) {
                Some(held) => *held = event.clone(),
                None => heard.push(event.clone()),
            }
        }
        match text(&job, "status") {
            Some("error") => {
                let error = text(&job, "error").unwrap_or("Remote request failed.");
                return Err(Unmet::Failed(error.into()));
            }
            Some("cancelled") => return Ok("cancelled".into()),
            Some("complete") => return Ok(job["result"].clone()),
            status => {
                taken |= status == Some("running");
                if following.is_stopped() && job["cancel"] != true {
                    says(app, link, "POST", &format!("{path}/cancel"), None).await?;
                }
                tokio::time::sleep(LOOK_EVERY).await;
            }
        }
    }
}

/// Asks the relay to stop a request, a reply that another computer runs among them. One the relay does not
/// know, as where it started again, that computer tells it of within a moment, unless an earlier release
/// runs there or nobody asked it for that reply.
pub async fn cancel(app: &App, id: &str) -> Result<(), String> {
    let link = super::verified(app).ok_or(NO_RELAY)?;
    let path = format!("v1/jobs/{id}/cancel");
    let began = Instant::now();
    loop {
        match says(app, link, "POST", &path, None).await? {
            Said::Answer(200, _) => {
                let devices = app.state::<Devices>();
                if let Some(stopped) = devices.lock().following.get_mut(id) {
                    *stopped = true;
                }
                return Ok(());
            }
            Said::Answer(404, _) => {
                let named = |peer: &Value| list(peer, "running").iter().any(|run| run == id);
                if began.elapsed() >= TOLD_ANEW || !peers(app).iter().any(named) {
                    return Err(ONLY_THERE.into());
                }
            }
            Said::Answer(status, body) => return Err(reason(status, &body)),
            Said::Nothing(why) => return Err(why),
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// How the relay knows the other computers, as the last heartbeat heard, while it is recent.
pub fn peers(app: &App) -> Vec<Value> {
    let Some(devices) = app.try_state::<Devices>() else {
        return Vec::new();
    };
    let state = devices.lock();
    match &state.peers {
        // The relay counts a computer silent for 15 seconds as offline, and so does this one.
        Some((at, peers)) if at.elapsed() < Duration::from_secs(15) => peers.clone(),
        _ => Vec::new(),
    }
}
