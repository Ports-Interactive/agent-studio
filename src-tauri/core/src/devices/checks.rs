//! Checks of this computer's accounts for the other devices, which send to one only once its
//! computer says it is signed in. A window checks them as it starts, as its reader comes back to it
//! and as accounts come, and what it finds counts here too (sends/accounts.rs): the app checks by
//! itself the accounts no window checked for a while, those something put in doubt, and on a
//! server, where no one comes back to a window, each of them every few minutes.
use super::{presence, Devices};
use crate::{
    sends::{accounts, Sends},
    App,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, PoisonError,
    },
    time::{Duration, Instant},
};

/// How long an account waits for a window to check it. Tests ask no CLI.
const WINDOW_FIRST: Duration = Duration::from_secs(if cfg!(test) { 100_000 } else { 15 });
/// How long what a server found of an account stands.
const SERVER_STANDS: Duration = Duration::from_secs(5 * 60 + 30);
/// How long between two checks of an account whose usage could not be read.
const DOUBT_AFTER: Duration = Duration::from_secs(10);
/// How many are checked at once, each by its own CLI.
const AT_ONCE: usize = 4;

#[derive(Default)]
pub(super) struct Checks {
    /// Whether a look is under way.
    looking: AtomicBool,
    /// When each account nobody checked yet was first seen.
    seen: Mutex<HashMap<String, Instant>>,
}

/// Whether an account is to be checked now.
struct Known {
    /// Since when nobody checked it.
    unknown_for: Option<Duration>,
    doubted_for: Option<Duration>,
    /// How long ago it was last found as it is.
    found_for: Option<Duration>,
}

fn due(known: &Known, server: bool) -> bool {
    known.unknown_for.is_some_and(|since| since >= WINDOW_FIRST)
        || known.doubted_for.is_some_and(|since| since >= WINDOW_FIRST)
        || server && known.found_for.is_some_and(|since| since >= SERVER_STANDS)
}

/// Checks the accounts that are due, beside whatever else goes on, unless a look still does.
pub(super) fn look(app: &App) {
    let checks = &app.state::<Devices>().inner().checks;
    if checks.looking.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    crate::runtime::spawn(async move {
        let looked = async {
            for own in due_now(&app)?.chunks(AT_ONCE) {
                let checked = own.iter().map(|own| {
                    let (app, provider, connection) =
                        (app.clone(), own.provider.clone(), own.connection.clone());
                    crate::runtime::spawn(async move {
                        let check = accounts::check(&app, &provider, Some(&connection));
                        let _ = crate::panics::caught(check).await;
                    })
                });
                for check in checked.collect::<Vec<_>>() {
                    let _ = check.await;
                }
            }
            Ok::<(), String>(())
        };
        let _ = crate::panics::caught(looked).await;
        checks.looking.store(false, Ordering::SeqCst);
    });
}

fn due_now(app: &App) -> Result<Vec<presence::Own>, String> {
    let computer = crate::profiles::installation(app)?.id;
    let own = presence::own_accounts(app, &computer);
    let accounts = &app.state::<Sends>().inner().accounts;
    // A server checks its accounts again only while it runs nothing, as its window did.
    let runs = app.state::<crate::runner::Runs>();
    let idle = runs.0.lock().is_ok_and(|runs| runs.is_empty())
        && app.state::<Devices>().lock().work.is_empty();
    let server = crate::server::active() && idle;
    let checks = &app.state::<Devices>().inner().checks;
    let mut seen = checks.seen.lock().unwrap_or_else(PoisonError::into_inner);
    let listed: HashSet<&str> = own.iter().map(|own| own.connection.as_str()).collect();
    seen.retain(|connection, _| listed.contains(connection.as_str()));
    let mut wanted = Vec::new();
    for own in own {
        let status = accounts.status(&own.connection);
        let (doubted, checking) = accounts.doubt(&own.connection);
        let unknown_for = if status.is_none() {
            Some(
                seen.entry(own.connection.clone())
                    .or_insert_with(Instant::now)
                    .elapsed(),
            )
        } else {
            seen.remove(&own.connection);
            None
        };
        let known = Known {
            unknown_for,
            doubted_for: doubted.map(|since| since.elapsed()),
            found_for: status.map(|status| status.at.elapsed()),
        };
        if !checking && due(&known, server) {
            wanted.push(own);
        }
    }
    Ok(wanted)
}

/// An account's usage could not be read, which renews its login first, so it may have lapsed: it is
/// checked again now, unless it just was.
pub(super) fn unread(app: &App, provider: &str, connection: &str) {
    let accounts = &app.state::<Sends>().inner().accounts;
    let checked = accounts
        .status(connection)
        .is_some_and(|status| status.at.elapsed() < DOUBT_AFTER);
    if checked || accounts.doubt(connection).1 {
        return;
    }
    let (app, provider, connection) = (app.clone(), provider.to_owned(), connection.to_owned());
    crate::runtime::spawn(async move {
        let check = accounts::check(&app, &provider, Some(&connection));
        let _ = crate::panics::caught(check).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_checks_accounts_first_and_a_server_again_by_itself() {
        let seconds = |seconds| Some(Duration::from_secs(seconds));
        let known = |unknown_for, doubted_for, found_for| Known {
            unknown_for,
            doubted_for,
            found_for,
        };
        let window = Some(WINDOW_FIRST);
        assert!(!due(&known(seconds(5), None, None), false));
        assert!(due(&known(window, None, None), false));
        assert!(!due(&known(None, seconds(5), seconds(60)), false));
        assert!(due(&known(None, window, seconds(60)), false));
        assert!(!due(&known(None, None, seconds(86_400)), false));
        assert!(!due(&known(None, None, seconds(300)), true));
        assert!(due(&known(None, None, seconds(400)), true));
    }
}
