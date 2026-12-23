//! The end the reader saw (src/lib/seen-end.ts). A chat follows its end once its reader scrolls there,
//! and a running reply moves that end on while they do: a turn of the wheel glides to where the end
//! was at that moment. So the end that counts is the one the reader saw as they last asked to go
//! down.
use std::time::{Duration, Instant};

/// How long a chat may still move after the reader asked, with room to spare.
const CARRIES: Duration = Duration::from_millis(1000);
/// Nobody answers to what has been on screen for less.
const REACTION: Duration = Duration::from_millis(150);
/// How long what the reader opened may take to load.
const LOADS: Duration = Duration::from_millis(300);
/// Within this many pixels of the end is at the end.
pub const AT_END: f64 = 2.;

#[derive(Debug, Default)]
pub struct SeenEnd {
    /// Where the end was lately, the oldest first, each from its time until the next one's.
    ends: Vec<(f64, Instant)>,
    asked: Option<Instant>,
    /// Until when what moves the end is what the reader opened.
    loads: Option<Instant>,
}

impl SeenEnd {
    /// Nobody knows how far down the chat scrolls until what lies below the reader was laid out: there
    /// is no end they could have seen.
    pub fn unseen(&mut self) {
        self.ends.clear();
    }

    /// From now on the chat scrolls as far down as `range`.
    pub fn note(&mut self, range: f64, now: Instant) {
        if self.loads.is_some_and(|until| now < until) {
            self.ends.clear();
        } else if self.ends.last().is_some_and(|(last, _)| *last == range) {
            return;
        }
        self.ends.push((range, now));
        // Only what a scroll under way can still ask about.
        let oldest = CARRIES + REACTION;
        while self.ends.len() > 1 && now.saturating_duration_since(self.ends[1].1) >= oldest {
            self.ends.remove(0);
        }
    }

    /// The reader asked to go down, as the chat scrolls as far as `range`, where that is known.
    pub fn down(&mut self, range: Option<f64>, now: Instant) {
        if let Some(range) = range {
            self.note(range, now);
        }
        self.asked = Some(now);
    }

    /// The reader turned back up.
    pub fn up(&mut self) {
        self.asked = None;
    }

    /// Whether scrolling down to `top` brought the reader to the end they saw as they asked.
    pub fn reached(&self, top: f64, now: Instant) -> bool {
        let Some(asked) = self.asked else {
            return false;
        };
        if now.saturating_duration_since(asked) > CARRIES {
            return false;
        }
        for (range, from) in self.ends.iter().rev() {
            if range - top < AT_END {
                return true;
            }
            if asked.saturating_duration_since(*from) >= REACTION {
                return false;
            }
        }
        false
    }

    /// The reader opened or closed something: what moves the end for a moment is what they asked
    /// for, not something that arrived as they scrolled.
    pub fn toggled(&mut self, now: Instant) {
        self.ends.clear();
        self.loads = Some(now + LOADS);
    }

    /// What lies above the reader came to be `by` higher: the ends they saw are as much further
    /// down.
    pub fn moved(&mut self, by: f64) {
        for (range, _) in &mut self.ends {
            *range += by;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn the_end_as_the_reader_asked_counts_though_it_moved_on() {
        let start = Instant::now();
        let mut end = SeenEnd::default();
        end.note(1000., start);
        end.down(Some(1000.), at(start, 500));
        end.note(1100., at(start, 550));
        end.note(1200., at(start, 650));
        assert!(end.reached(999., at(start, 700)));
        assert!(end.reached(1100., at(start, 700)));
        assert!(!end.reached(900., at(start, 700)), "short of any of them");
        assert!(
            !end.reached(1000., at(start, 1600)),
            "long after they asked"
        );
        end.up();
        assert!(!end.reached(1000., at(start, 700)));
    }

    #[test]
    fn an_end_that_had_just_moved_on_as_they_asked_counts_too() {
        let start = Instant::now();
        let mut end = SeenEnd::default();
        end.note(1000., start);
        end.note(1100., at(start, 400));
        // 100 ms after the end moved on: they answered the one before.
        end.down(Some(1100.), at(start, 500));
        assert!(end.reached(1000., at(start, 600)));
        let mut end = SeenEnd::default();
        end.note(1000., start);
        end.note(1100., at(start, 300));
        end.down(Some(1100.), at(start, 500));
        assert!(!end.reached(1000., at(start, 600)), "they had seen it go");
    }

    #[test]
    fn what_the_reader_opened_moves_no_end_they_saw() {
        let start = Instant::now();
        let mut end = SeenEnd::default();
        end.note(1000., start);
        end.toggled(at(start, 100));
        end.note(1500., at(start, 200));
        end.down(Some(1500.), at(start, 450));
        assert!(!end.reached(1000., at(start, 500)));
        assert!(end.reached(1499., at(start, 500)));
        end.moved(40.);
        assert!(!end.reached(1500., at(start, 500)));
        assert!(end.reached(1539., at(start, 500)));
    }
}
