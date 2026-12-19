//! How long the provider keeps a Claude conversation's prompt cache (requested 2026-12-06). Every
//! request writes what it adds to the cache and reads the rest from it, and either keeps the cache
//! for its lifetime from the request's start: an hour for the main conversation of a subscription
//! within its plan's usage, five minutes otherwise. Once the conversation goes that long without a
//! request, its next message writes the whole context again, at twice the price of plain input
//! where a read costs a tenth, so a chat left an hour can cost its next message several times what
//! it would have cost before. Each request says which lifetime it wrote with
//! (`cache_creation.ephemeral_1h_input_tokens` or `ephemeral_5m_input_tokens`); one that wrote
//! nothing keeps the one before. The page reads the reading to show when the cache lapses and to
//! compact an idle chat before it does (src/lib/idle-compact.ts, docs/USAGE.md).

use serde::Serialize;
use serde_json::Value;

/// An hour, the lifetime Claude Code gives the main conversation within a subscription's plan.
pub const HOUR: u64 = 3600;
/// Five minutes, the lifetime of everything else.
pub const FIVE_MINUTES: u64 = 300;

/// The conversation's prompt cache after the reply's latest request of its own.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCache {
    /// When that request began answering, on this computer's clock (RFC 3339): its first line,
    /// moments after the provider read and wrote the cache.
    pub at: String,
    /// How long the provider keeps the cache from then, in seconds.
    pub ttl: u64,
}

/// The cache through a reply's requests.
#[derive(Default)]
pub struct Follow {
    /// The lifetime the latest request that wrote to the cache gave it.
    ttl: Option<u64>,
    /// The request whose start `at` is, by its message id.
    message: String,
    at: Option<String>,
}

impl Follow {
    /// A request of the reply's own reported `message`, the message its first line or a later
    /// one carries with its usage. Its first line dates it, so a request whose blocks arrive one
    /// line at a time keeps the time it began. `now` reads the clock, only when needed.
    pub fn request(&mut self, message: &Value, now: impl FnOnce() -> Option<String>) {
        let written = &message["usage"]["cache_creation"];
        let wrote = |key: &str| written[key].as_u64().is_some_and(|tokens| tokens > 0);
        // A request that wrote with both keeps the conversation with the longer lifetime.
        if wrote("ephemeral_1h_input_tokens") {
            self.ttl = Some(HOUR);
        } else if wrote("ephemeral_5m_input_tokens") {
            self.ttl = Some(FIVE_MINUTES);
        }
        let id = message["id"].as_str().unwrap_or_default();
        if id.is_empty() || id != self.message || self.at.is_none() {
            self.message = id.to_owned();
            self.at = now();
        }
    }
    /// A compaction replaced the conversation with its summary, which no request cached yet.
    pub fn compacted(&mut self) {
        self.message.clear();
        self.at = None;
    }
    /// The cache as the reply's latest request left it, once a request said its lifetime.
    pub fn reading(&self) -> Option<PromptCache> {
        Some(PromptCache {
            at: self.at.clone()?,
            ttl: self.ttl?,
        })
    }
    /// When the latest request began, whether or not a request said the cache's lifetime yet.
    pub fn at(&self) -> Option<&str> {
        self.at.as_deref()
    }
    /// The lifetime the latest request that wrote to the cache gave it.
    pub fn ttl(&self) -> Option<u64> {
        self.ttl
    }
}

/// This computer's time, as the page writes its own times.
pub fn now() -> Option<String> {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    chrono::DateTime::from_timestamp_millis(i64::try_from(since.as_millis()).ok()?)
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(id: &str, hour: u64, five: u64) -> Value {
        json!({"id": id, "usage": {"input_tokens": 2, "cache_read_input_tokens": 900,
            "cache_creation": {"ephemeral_1h_input_tokens": hour, "ephemeral_5m_input_tokens": five}}})
    }
    fn at(time: &str) -> impl FnOnce() -> Option<String> + '_ {
        move || Some(time.to_owned())
    }

    #[test]
    fn a_request_dates_the_cache_and_names_its_lifetime() {
        let mut cache = Follow::default();
        assert_eq!(cache.reading(), None);
        cache.request(&message("a", 905, 0), at("2026-12-06T10:00:00.000Z"));
        assert_eq!(
            cache.reading(),
            Some(PromptCache {
                at: "2026-12-06T10:00:00.000Z".into(),
                ttl: HOUR
            })
        );
        cache.request(&message("b", 0, 40), at("2026-12-06T10:01:00.000Z"));
        assert_eq!(
            cache.reading(),
            Some(PromptCache {
                at: "2026-12-06T10:01:00.000Z".into(),
                ttl: FIVE_MINUTES
            })
        );
    }

    #[test]
    fn later_lines_of_a_request_keep_the_time_it_began() {
        let mut cache = Follow::default();
        cache.request(&message("a", 905, 0), at("2026-12-06T10:00:00.000Z"));
        // Its thinking, then its text, each printed as an assistant line of the same message.
        cache.request(&message("a", 905, 0), at("2026-12-06T10:03:00.000Z"));
        cache.request(&message("a", 905, 0), at("2026-12-06T10:04:00.000Z"));
        assert_eq!(cache.reading().unwrap().at, "2026-12-06T10:00:00.000Z");
        cache.request(&message("b", 905, 0), at("2026-12-06T10:05:00.000Z"));
        assert_eq!(cache.reading().unwrap().at, "2026-12-06T10:05:00.000Z");
    }

    #[test]
    fn a_request_that_wrote_nothing_keeps_the_lifetime_before() {
        let mut cache = Follow::default();
        // A first request that only read: the lifetime is not known yet.
        cache.request(&message("a", 0, 0), at("2026-12-06T10:00:00.000Z"));
        assert_eq!(cache.reading(), None);
        cache.request(&message("b", 120, 0), at("2026-12-06T10:01:00.000Z"));
        cache.request(&message("c", 0, 0), at("2026-12-06T10:02:00.000Z"));
        assert_eq!(
            cache.reading(),
            Some(PromptCache {
                at: "2026-12-06T10:02:00.000Z".into(),
                ttl: HOUR
            })
        );
        // Both lifetimes in one request: the conversation keeps the longer.
        cache.request(&message("d", 10, 10), at("2026-12-06T10:03:00.000Z"));
        assert_eq!(cache.reading().unwrap().ttl, HOUR);
    }

    #[test]
    fn a_compaction_leaves_nothing_cached_until_the_next_request() {
        let mut cache = Follow::default();
        cache.request(&message("a", 905, 0), at("2026-12-06T10:00:00.000Z"));
        cache.compacted();
        assert_eq!(cache.reading(), None);
        // The same message id again, as a test fixture without ids has, still dates a request.
        cache.request(&message("a", 0, 0), at("2026-12-06T10:09:00.000Z"));
        assert_eq!(
            cache.reading(),
            Some(PromptCache {
                at: "2026-12-06T10:09:00.000Z".into(),
                ttl: HOUR
            })
        );
    }

    #[test]
    fn the_clock_reads_as_the_page_writes_times() {
        let time = now().unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(&time).is_ok());
        assert!(time.ends_with('Z') && time.contains('.'));
    }
}
