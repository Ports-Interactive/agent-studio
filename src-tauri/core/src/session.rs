//! This start of the app: History groups the chats used until the next one under it, and the
//! heartbeats this computer sends name it, so that the other devices know the Monitors of an
//! earlier one ended with it (devices/presence.rs). Reloads of the window keep it.
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

pub struct Session {
    pub id: String,
    /// When the app started, in milliseconds since 1970.
    pub started_at: u64,
}

/// This start, which begins with the first call: the app makes it as it starts.
pub fn started() -> &'static Session {
    static SESSION: OnceLock<Session> = OnceLock::new();
    SESSION.get_or_init(|| Session {
        id: uuid::Uuid::new_v4().to_string(),
        started_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis() as u64),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_app_starts_once() {
        let started = super::started();
        assert_eq!(super::started().id, started.id);
        assert!(uuid::Uuid::parse_str(&started.id).is_ok());
        assert!(started.started_at > 1_700_000_000_000);
    }
}
