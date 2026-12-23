//! How long replies took, as their footers say it (src/lib/replies.ts).
use crate::model::{Message, Status};

/// How long a running reply has taken, to the second (RunningReplyTime.svelte).
pub fn running_time(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    let seconds = seconds % 60;
    match (hours, minutes) {
        (0, 0) => format!("{seconds}s elapsed"),
        (0, minutes) => format!("{minutes}m {seconds}s elapsed"),
        (hours, minutes) => format!("{hours}h {minutes}m {seconds}s elapsed"),
    }
}

/// The recorded time of a chat's replies, up to one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Total {
    /// None where no reply so far recorded any.
    pub ms: Option<f64>,
    /// Replies that recorded none.
    pub missing: usize,
}

/// What the replies of a chat took through the reply `id` (`replyTimeTotals`), or none while it
/// runs.
pub fn total(messages: &[Message], id: &str) -> Option<Total> {
    let mut total = Total::default();
    let ended = |message: &&Message| message.is_reply() && message.status != Status::Running;
    for message in messages.iter().filter(ended) {
        match message.duration_ms.filter(|ms| ms.is_finite() && *ms >= 0.) {
            Some(ms) => total.ms = Some(total.ms.unwrap_or(0.) + ms),
            None => total.missing += 1,
        }
        if message.id == id {
            return Some(total);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Role;

    fn reply(id: &'static str, status: Status, ms: Option<f64>) -> Message {
        Message {
            id: id.into(),
            role: Role::Assistant,
            status,
            duration_ms: ms,
            ..Message::default()
        }
    }

    #[test]
    fn a_running_reply_is_timed_to_the_second() {
        assert_eq!(running_time(9_900), "9s elapsed");
        assert_eq!(running_time(61_000), "1m 1s elapsed");
        assert_eq!(running_time(3_600_000), "1h 0m 0s elapsed");
        assert_eq!(running_time(-5), "0s elapsed");
    }

    #[test]
    fn replies_add_up_through_each_and_unknown_times_are_never_made_up() {
        let chat = [
            reply("first", Status::Complete, Some(1250.)),
            reply("stopped", Status::Cancelled, Some(61_250.)),
            reply("failed", Status::Error, Some(1000.)),
            reply("runs", Status::Running, Some(9000.)),
        ];
        let through = |id| total(&chat, id).map(|total| (total.ms, total.missing));
        assert_eq!(through("first"), Some((Some(1250.), 0)));
        assert_eq!(through("stopped"), Some((Some(62_500.), 0)));
        assert_eq!(through("failed"), Some((Some(63_500.), 0)));
        assert_eq!(through("runs"), None);
        let odd = [
            reply("missing", Status::Complete, None),
            reply("none", Status::Complete, Some(0.)),
            reply("wrong", Status::Complete, Some(-12.)),
            reply("timed", Status::Complete, Some(12_000.)),
        ];
        let through = |id| total(&odd, id).unwrap();
        assert_eq!(
            through("missing"),
            Total {
                ms: None,
                missing: 1
            }
        );
        assert_eq!(
            through("none"),
            Total {
                ms: Some(0.),
                missing: 1
            }
        );
        assert_eq!(
            through("timed"),
            Total {
                ms: Some(12_000.),
                missing: 2
            }
        );
    }
}
