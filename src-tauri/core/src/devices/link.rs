//! The app's own connection to its relay, from the pairing this computer saved or its service gives
//! it (relay.rs), where no window makes it: a window that starts connects once it has read and
//! saved the chats, which the sync would otherwise change under it, and the app does it by itself
//! when none has after a while. Disconnecting forgets the pairing, so nothing connects again after
//! it.
use crate::{relay::Relay, App};
use std::time::{Duration, Instant};

/// How long the app leaves the connection to a window, as it starts.
const WINDOW_WAIT: Duration = Duration::from_secs(60);
/// How long between two tries, at first and at most.
const TRY_AFTER: Duration = Duration::from_millis(2500);
const TRY_AT_MOST: Duration = Duration::from_secs(30);

/// Connects the app to the relay it is paired with, for its life.
pub(super) fn keep_linked(app: &App) {
    let app = app.clone();
    crate::runtime::spawn(async move {
        let started = Instant::now();
        let mut wait = TRY_AFTER;
        loop {
            tokio::time::sleep(wait).await;
            if app.state::<Relay>().link().is_some() {
                wait = TRY_AFTER;
                continue;
            }
            // A server with no window connects at once, since none will.
            if started.elapsed() < WINDOW_WAIT && !crate::server::windowless(&app) {
                continue;
            }
            // A failure, or a computer that is paired with none, waits longer for the next try.
            let linked = crate::panics::caught(resume(&app)).await;
            wait = match linked {
                Ok(true) => TRY_AFTER,
                _ => (wait * 2).min(TRY_AT_MOST),
            };
        }
    });
}

async fn resume(app: &App) -> Result<bool, String> {
    let relay = app.state::<Relay>();
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate app data")?;
    let computer = crate::profiles::installation(app)?.id;
    crate::relay::resume(&relay, &app.config().identifier, computer, &data)
        .await
        .map(|origin| origin.is_some())
}
