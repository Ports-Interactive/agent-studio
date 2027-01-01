//! Whether the account of a chat has room for it to go on. Another chat, or another computer, may have used up what
//! it had left as that was read last, and a limit can end before its time. So the account's CLI is asked first,
//! whichever way a chat comes to go on without its user, and what that told is looked at after it (`barred`): an
//! agent that has one go on waits for it (`asks`), and one that goes on by itself is looked at again then
//! (`is_asked`).
use super::{follow::lock, StartedChats};
use crate::{
    relay_sync::json::{list, text},
    sends::{limits, places::Place},
    workflows::{
        host::Host,
        js,
        studio::Studio,
        supervisor::{self, Workflows},
    },
    App,
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// For how long it counts what an account had left as its CLI was asked: of several chats that are written to in a
/// row, one asks for all.
pub(super) const COUNTS: Duration = Duration::from_secs(20);
/// The same of an account that was at its limit then, while a chat of it waits to go on: seldom does one end before
/// its time.
pub(super) const FULL_COUNTS: Duration = Duration::from_secs(5 * 60);

/// When accounts were asked last what they have left, or none while one is asked.
pub(super) type Asked = Mutex<HashMap<String, Option<Instant>>>;

/// Why an account takes no reply now.
pub(super) enum Barred {
    /// In a few words, such as that it needs sign-in.
    NotReady(String),
    /// It is at its usage limit until then.
    Full(i64),
}

/// The account a chat runs on, where it takes no reply now, as far as that was read.
pub(super) fn barred(studio: &Studio, chat: &Value) -> Option<Barred> {
    let settings = &chat["settings"];
    let place = chat.get("location");
    let place: Option<Place> = place.and_then(|place| serde_json::from_value(place.clone()).ok());
    if let Some(reason) = studio.readiness(settings, place.as_ref()).reason() {
        return Some(Barred::NotReady(reason));
    }
    let provider = text(settings, "provider").unwrap_or("claude");
    let model = text(settings, "model").unwrap_or_default();
    let connection = text(settings, "connectionId").filter(|id| !id.is_empty());
    let now = studio.now();
    let reading = studio.usage(connection, provider);
    let until = reading
        .as_ref()
        .and_then(|reading| reading.exhausted_until(provider, model, now));
    let until = until.or_else(|| stopped_until(chat, reading.map(|read| read.checked_at), now));
    until.map(Barred::Full)
}

/// When the limit that stopped a chat's last reply on the account it still has lets it go on, unless its use
/// was read since, at `read` in seconds: right after a start of the app nothing else tells of it.
fn stopped_until(chat: &Value, read: Option<u64>, now: i64) -> Option<i64> {
    let last = list(chat, "messages")
        .last()
        .filter(|last| limits::limited(last))?;
    let account = |settings: &Value| text(settings, "connectionId").map(str::to_owned);
    if account(&last["settings"]) != account(&chat["settings"]) {
        return None;
    }
    let began = text(last, "createdAt").and_then(js::parse_date)?;
    let stopped = began + last["durationMs"].as_i64().unwrap_or(0);
    if read.is_some_and(|read| read as i64 * 1000 > stopped) {
        return None;
    }
    super::limit_until(last, text(&chat["settings"], "provider")).filter(|until| *until > now)
}

/// The account that these settings have a chat run on, with its agent's provider.
pub(super) fn account_of(settings: &Value) -> Option<(&str, &str)> {
    let account = text(settings, "connectionId").filter(|id| !id.is_empty())?;
    Some((account, text(settings, "provider")?))
}

/// Whether it is known what an account has left, as far as that can be: it was read a moment ago, or was asked within
/// this time. Where no answer came, what was read before counts.
fn is_known(
    chats: &StartedChats,
    studio: &Studio,
    (account, provider): (&str, &str),
    counts: Duration,
) -> bool {
    let asked = lock(&chats.asked_for_use).get(account).copied().flatten();
    studio.knows_usage(account, provider, COUNTS) || asked.is_some_and(|at| at.elapsed() < counts)
}

/// Asks what an account has left, until that is told, for an agent that has a chat go on there.
pub(super) fn asks(app: &App, studio: &Studio, account: &str, provider: &str) {
    let chats = app.state::<StartedChats>();
    if !is_known(&chats, studio, (account, provider), COUNTS) {
        studio.reads_usage(account, provider);
        lock(&chats.asked_for_use).insert(account.to_owned(), Some(Instant::now()));
    }
}

/// Has it be asked what the account of a chat has left that goes on by itself, unless that was asked within this time.
/// That takes a while, for which nothing else waits: whether it is being asked, after which the chat is looked at again.
pub(super) fn is_asked(app: &App, studio: &Studio, chat: &Value, counts: Duration) -> bool {
    let Some((account, provider)) = account_of(&chat["settings"]) else {
        return false;
    };
    #[cfg(test)]
    if let Some(stage) = app.try_state::<crate::sends::tests::Stage>() {
        stage.reads_meanwhile(app, account);
    }
    let chats = app.state::<StartedChats>();
    if is_known(&chats, studio, (account, provider), counts) {
        return false;
    }
    let (account, provider) = (account.to_owned(), provider.to_owned());
    let before = lock(&chats.asked_for_use).insert(account.clone(), None);
    if before == Some(None) {
        return true;
    }
    let app = app.clone();
    crate::runtime::spawn(async move {
        let (reads, of) = (app.clone(), account.clone());
        let read = move || supervisor::host(&reads).reads_usage(&of, &provider);
        let _ = crate::panics::spawn_blocking(read).await;
        let chats = app.state::<StartedChats>();
        lock(&chats.asked_for_use).insert(account, Some(Instant::now()));
        if let Some(flows) = app.try_state::<Workflows>() {
            flows.wake();
        }
    });
    true
}
