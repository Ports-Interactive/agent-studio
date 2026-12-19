//! Follow the end the reader could see when they asked to go down. A reply can
//! move that end while a wheel, key or scrollbar animation is still in motion.
//! Corresponds to seen-end.ts and glideFrame in +page.svelte.
use super::{Duration, Instant};
use std::collections::VecDeque;

const CARRY: Duration = Duration::from_millis(1_000);
const REACTION: Duration = Duration::from_millis(150);
const DISCLOSURE: Duration = Duration::from_millis(300);
const END_SLOP: f32 = 2.;

#[derive(Default)]
pub(super) struct SeenEnd {
    ranges: VecDeque<(Instant, f32)>,
    down: Option<Instant>,
    toggled: Option<Instant>,
}

impl SeenEnd {
    pub(super) fn note(&mut self, max: f32, now: Instant) {
        if self
            .toggled
            .is_some_and(|then| now.saturating_duration_since(then) < DISCLOSURE)
        {
            self.ranges.clear();
        } else if self
            .ranges
            .back()
            .is_some_and(|(_, previous)| *previous == max)
        {
            return;
        }
        self.ranges.push_back((now, max));
        // Keep the range visible over the boundary, even if it appeared
        // much earlier. Recording one sample per change avoids idle work.
        while self
            .ranges
            .get(1)
            .is_some_and(|(from, _)| now.saturating_duration_since(*from) >= CARRY + REACTION)
        {
            self.ranges.pop_front();
        }
    }
    pub(super) fn down(&mut self, max: f32, now: Instant) {
        self.note(max, now);
        self.down = Some(now);
    }
    pub(super) fn up(&mut self) {
        self.down = None;
    }
    pub(super) fn moved(&mut self, delta: f32) {
        for (_, range) in &mut self.ranges {
            *range += delta;
        }
    }
    pub(super) fn toggled(&mut self, now: Instant) {
        self.ranges.clear();
        self.toggled = Some(now);
    }
    pub(super) fn reached(&self, top: f32, now: Instant) -> bool {
        let Some(asked) = self
            .down
            .filter(|when| now.saturating_duration_since(*when) <= CARRY)
        else {
            return false;
        };
        for &(from, range) in self.ranges.iter().rev() {
            if range - top < END_SLOP {
                return true;
            }
            if asked.saturating_duration_since(from) >= REACTION {
                break;
            }
        }
        false
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Move(f32),
    Follow,
    Stop,
}

pub(super) struct Sending {
    start: Instant,
    last: Instant,
    expected: f32,
    range: f32,
}

impl Sending {
    pub(super) fn at(top: f32, range: f32, now: Instant) -> Self {
        Self {
            start: now,
            last: now,
            expected: top,
            range,
        }
    }
    pub(super) fn advance(&mut self, top: f32, range: f32, now: Instant) -> Step {
        // A reflow can move the view as far as the end moved. A larger
        // change indicates the user, a text selection or a focus request.
        if (top - self.expected).abs() >= (range - self.range).abs() + 1. {
            return Step::Stop;
        }
        let remaining = range - top;
        if remaining < 1. || now.saturating_duration_since(self.start) > Duration::from_millis(700)
        {
            return Step::Follow;
        }
        let time = now.saturating_duration_since(self.last).as_secs_f32();
        let share = 1. - (-time / 0.080).exp();
        self.last = now;
        self.expected = top + (remaining * share).max(1.);
        self.range = range;
        Step::Move(self.expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_streaming_end_belongs_to_the_reader_until_they_turn_around() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut end = SeenEnd::default();
        end.note(100., t);
        end.down(130., ms(145));
        end.note(160., ms(321));
        assert!(end.reached(99., ms(360)));
        assert!(!end.reached(98., ms(360)));
        assert!(!end.reached(120., ms(1_146)));
        end.moved(30.);
        assert!(!end.reached(100., ms(400)));
        assert!(end.reached(130., ms(400)));
        end.up();
        assert!(!end.reached(200., ms(402)));
        end.down(178., ms(650));
        assert!(!end.reached(150., ms(660)));
        end.down(210., ms(2_000));
        assert_eq!(end.ranges.len(), 2);
    }

    #[test]
    fn an_opened_call_is_content_to_read_even_when_the_last_wheel_went_down() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut end = SeenEnd::default();
        end.down(50., t);
        end.toggled(ms(10));
        end.note(90., ms(19));
        end.note(400., ms(200));
        assert!(!end.reached(90., ms(220)));
        end.down(400., ms(320));
        end.note(480., ms(350));
        assert!(end.reached(400., ms(370)));
    }

    #[test]
    fn send_catches_arrivals_and_ends_without_waiting_for_generation_to_stop() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut sending = Sending::at(100., 220., t);
        let Step::Move(top) = sending.advance(100., 220., ms(16)) else {
            panic!()
        };
        assert!((120. ..125.).contains(&top));
        let Step::Move(next) = sending.advance(top, 510., ms(100)) else {
            panic!()
        };
        assert!(next > 300. && next < 510.);
        assert_eq!(sending.advance(next, 920., ms(701)), Step::Follow);
    }

    #[test]
    fn send_distinguishes_an_external_scroll_from_a_shorter_response() {
        let now = Instant::now();
        let start = || Sending::at(300., 460., now);
        assert_eq!(start().advance(290., 460., now), Step::Stop);
        assert_eq!(start().advance(290., 290., now), Step::Follow);
        assert_eq!(start().advance(300., 303., now), Step::Move(301.));
    }
}
