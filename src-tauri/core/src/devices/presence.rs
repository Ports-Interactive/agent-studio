//! The heartbeat by which the other devices know this computer (`relayTail` in
//! src/lib/transport.ts, which a window still follows with an app that does not answer other
//! devices itself): that it is online and what its app takes from them, how each of its accounts
//! was last found, the replies and requests it runs, the chats its Monitors keep at work and what
//! its accounts' limits last reported. None of it is saved, here or by the relay.
use super::{checks, jobs, Devices};
use crate::{
    background_work::{Registry, Snapshot},
    live_usage::{LiveUsage, Update},
    relay::{self, Relay, Unanswered},
    relay_sync::json::{list, text},
    reply_record::is_uuid,
    runner::Runs,
    sends::{places, Sends},
    App,
};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};

const UNLINKED: &str = "Connect to the relay first";
/// How long a heartbeat waits for its answer. The relay counts a computer it has not heard from for
/// 15 seconds as offline.
const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

/// Whether Monitors keep the chat at work: one runs, or the CLI acts on what one reported.
pub(super) fn monitored(snapshot: &Snapshot) -> bool {
    snapshot.monitored || snapshot.runs.iter().any(|run| run.kind == "monitor")
}

/// The chats this computer's Monitors keep at work.
fn monitoring(app: &App) -> BTreeSet<String> {
    let Some(registry) = app.try_state::<Registry>() else {
        return BTreeSet::new();
    };
    registry
        .snapshots()
        .into_iter()
        .filter(monitored)
        .map(|snapshot| snapshot.conversation_id)
        .filter(|chat| is_uuid(chat))
        .collect()
}

/// An account of this computer.
pub(super) struct Own {
    pub connection: String,
    pub provider: String,
    pub environment: String,
}

/// The accounts this computer's app runs, its WSL distributions' included.
pub(super) fn own_accounts(app: &App, computer: &str) -> Vec<Own> {
    let fleet = fleet(app);
    let providers: HashMap<&str, &str> = list(&fleet, "accounts")
        .iter()
        .filter_map(|account| Some((text(account, "id")?, text(account, "provider")?)))
        .collect();
    list(&fleet, "connections")
        .iter()
        .filter(|connection| {
            text(connection, "environmentId")
                .is_some_and(|id| places::execution_host(&fleet, id) == computer)
        })
        .filter_map(|connection| {
            Some(Own {
                connection: text(connection, "id")?.to_owned(),
                provider: (*providers.get(text(connection, "accountId")?)?).to_owned(),
                environment: text(connection, "environmentId")?.to_owned(),
            })
        })
        .collect()
}

/// The computers and accounts of the workspace, as saved here.
pub(super) fn fleet(app: &App) -> Value {
    let unread = "The saved accounts could not be read.";
    app.path()
        .app_local_data_dir()
        .ok()
        .and_then(|root| crate::saved::fleet(&root, unread, unread).ok())
        .unwrap_or_default()
}

/// What the heartbeat says. `unfinished` are the chats that go on though their reply ended.
fn says(app: &App, computer: &str, unfinished: &BTreeSet<String>) -> Map<String, Value> {
    let accounts = own_accounts(app, computer);
    let mut says = Map::new();
    let mut say = |key: &str, value: Value| says.insert(key.to_owned(), value);
    say("environmentId", computer.into());
    say(
        "features",
        if crate::server::active() {
            json!(["signIn", "server"])
        } else {
            json!(["signIn"])
        },
    );
    // It sends the messages every device queues for the chats it runs, and answers about its
    // folders' git repositories.
    say("queues", true.into());
    say("repositories", true.into());
    // It takes what is written to a sub-agent of the chats it runs, and says whom a message is about.
    say("subAgents", true.into());
    if !unfinished.is_empty() {
        say("monitoring", unfinished.iter().cloned().collect());
    }
    // For the alerts of the user's phones (relay/push.ts).
    let powershell = crate::powershell::shown(app);
    if let Some(since) = powershell.since {
        let chats = powershell.chats.into_keys().filter(|chat| is_uuid(chat));
        let chats: Vec<String> = chats.collect();
        if !chats.is_empty() {
            say("hangs", json!({"since": since, "chats": chats}));
        }
    }
    say("start", crate::session::started().id.as_str().into());
    let known = &app.state::<Sends>().inner().accounts;
    let connections: Vec<Value> = accounts
        .iter()
        .filter_map(|own| {
            let status = known.status(&own.connection)?;
            Some(json!({
                "connectionId": own.connection,
                "installed": status.installed,
                "auth": status.auth,
                "detail": status.detail,
                "version": status.version,
            }))
        })
        .collect();
    say("connections", connections.into());
    say("running", running(app).into_iter().collect());
    let updates: Vec<Update> = app
        .try_state::<LiveUsage>()
        .map(|live| live.snapshots())
        .unwrap_or_default()
        .into_iter()
        .filter(|update| {
            accounts.iter().any(|own| {
                own.connection == update.connection_id && own.provider == update.snapshot.provider
            })
        })
        .collect();
    say(
        "accountUpdates",
        serde_json::to_value(updates).unwrap_or_else(|_| json!([])),
    );
    says
}

/// The replies and requests under way here, which the relay keeps waiting for while it hears them.
fn running(app: &App) -> BTreeSet<String> {
    let mut running: BTreeSet<String> = app
        .state::<Runs>()
        .0
        .lock()
        .map(|active| active.keys().cloned().collect())
        .unwrap_or_default();
    running.extend(app.state::<Devices>().lock().work.keys().cloned());
    // The relay refuses a heartbeat that names anything else.
    running.retain(|id| is_uuid(id));
    running
}

/// A relay request and its answer: the status and the body.
pub(crate) async fn ask(
    app: &App,
    link: u64,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<(u64, Value), String> {
    Ok(exchange(app, link, method, path, body).await?)
}

/// The same, with a relay that is away told apart from one that refuses.
pub(super) async fn exchange(
    app: &App,
    link: u64,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<(u64, Value), Unanswered> {
    let relay = app.state::<Relay>();
    // A request of one connection never goes to the next.
    if relay.link().is_none_or(|(_, number, _)| number != link) {
        return Err(Unanswered::Unasked(UNLINKED.into()));
    }
    let body = body.map(serde_json::to_vec).transpose();
    let body = body.map_err(|_| Unanswered::Unasked("Cannot encode the relay request".into()))?;
    match relay::exchange(&relay, method, path, body).await? {
        // It is there and can do nothing now, as while its disk takes nothing.
        (status, body) if status >= 500 => Err(Unanswered::Away(reason(status, &body))),
        answer => Ok(answer),
    }
}

/// A refused request's reason, as the relay gives it.
pub(crate) fn reason(status: u64, body: &Value) -> String {
    text(body, "error").map_or_else(
        || format!("Relay request failed ({status})."),
        str::to_owned,
    )
}

/// Tells the relay that this computer is here, then takes the requests waiting for it and begins
/// them. Answers how the relay knows the workspace's devices. `asked`: an interface asks for one
/// after each of its syncs, so the app leaves the next to it.
pub(super) async fn beat(app: &App, asked: bool) -> Result<Vec<Value>, String> {
    let devices = app.state::<Devices>();
    let (link, peers) = {
        let _one = devices.beating.lock().await;
        let link = super::verified(app).ok_or(UNLINKED)?;
        // One the relay never answers is followed by the next, before it counts this computer as
        // gone.
        let told = tokio::time::timeout(ANSWERED_WITHIN, tell(app, link)).await;
        devices.lock().beat = Some((Instant::now(), asked));
        let peers = told.map_err(|_| "Relay connection lost.")??;
        devices.lock().peers = Some((Instant::now(), peers.clone()));
        (link, peers)
    };
    checks::look(app);
    // An app that is quitting takes no more work: what it leaves is another start's, if one comes
    // before the relay gives up on it. The relay hands each request over once, so an answer that
    // takes long is waited for, on a task of its own, beside the heartbeats that follow: awaited
    // here, it held them back, and the relay took this computer for gone.
    if !crate::sends::paused(app) {
        let app = app.clone();
        crate::runtime::spawn(async move {
            let devices = app.state::<Devices>();
            let Ok(_one) = devices.taking.try_lock() else {
                return;
            };
            if crate::sends::paused(&app) {
                return;
            }
            let taken = async {
                let (status, work) = ask(&app, link, "GET", "v1/jobs", None).await?;
                if status != 200 {
                    return Err(reason(status, &work));
                }
                if let Value::Array(work) = work {
                    jobs::begin(&app, link, work);
                }
                Ok(())
            };
            // A panic ends this taking alone, with its report (panics.rs).
            let _ = crate::panics::caught(taken).await;
        });
    }
    Ok(peers)
}

async fn tell(app: &App, link: u64) -> Result<Vec<Value>, String> {
    let computer = crate::profiles::installation(app)?.id;
    let monitoring = monitoring(app);
    let unfinished = {
        let mut state = app.state::<Devices>().inner().lock();
        state.monitoring = monitoring.clone();
        &monitoring | &state.awaiting
    };
    let mut says = says(app, &computer, &unfinished);
    let mut told = ask(
        app,
        link,
        "POST",
        "v1/heartbeat",
        Some(&Value::Object(says.clone())),
    )
    .await?;
    // The relay refuses readings of an account it does not know yet, as one just added here is
    // until the sync brings it there. This computer is here all the same.
    let readings = says
        .get("accountUpdates")
        .and_then(Value::as_array)
        .is_some_and(|updates| !updates.is_empty());
    if matches!(told.0, 400 | 403) && readings {
        says.insert("accountUpdates".into(), json!([]));
        told = ask(
            app,
            link,
            "POST",
            "v1/heartbeat",
            Some(&Value::Object(says)),
        )
        .await?;
    }
    match told {
        (200, Value::Array(peers)) => Ok(peers),
        (200, _) => Err("Relay returned an invalid response".into()),
        (status, body) => Err(reason(status, &body)),
    }
}
