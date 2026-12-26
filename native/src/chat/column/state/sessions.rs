//! Random sessions: a reply that goes on by itself, and a reader who does all kinds of things meanwhile.
//! The chat follows its end until they scroll up, or open something that takes the end out of sight; it
//! asks for frames until it is there; and what they press stays where it is.
//!
//! `SESSIONS=20000 cargo test --release sessions` plays more of them than every run does.
use super::*;
use gpui_kit::{IntoElement, div};
use std::time::Duration;

/// As random as this needs (xorshift*).
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16) % most
    }

    fn between(&mut self, least: f64, most: f64) -> f64 {
        least + (most - least) * (self.below(10_000) as f64 / 10_000.)
    }

    fn one_in(&mut self, most: u64) -> bool {
        self.below(most) == 0
    }
}

struct Own {
    key: String,
    high: f64,
    version: u64,
    words: bool,
}

struct Message {
    id: String,
    rows: Vec<Own>,
    made: Made,
}

/// Whether the chat may stop following for what its reader did.
#[derive(Clone, Copy, PartialEq)]
enum May {
    Not,
    /// Down in a text longer than the view they read on.
    InLongText,
    Stop,
}

struct Session {
    column: Column,
    messages: Vec<Message>,
    dice: Dice,
    start: Instant,
    ms: u64,
    view: f64,
    /// How many rows came so far, for their names.
    count: u64,
    /// The row that was pressed last: what that turns out higher by is its reader's doing for a moment.
    pressed: String,
    held: bool,
    log: Vec<String>,
    /// The first frame that left it standing short of its end.
    stands: Option<String>,
}

type Outcome<T = ()> = Result<T, String>;

impl Session {
    fn new(seed: u64, follows: Follows) -> Self {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let message = |at: u64, dice: &mut Dice| {
            let row = |row: u64| Own {
                key: format!("m{at}/r{row}"),
                high: dice.between(20., 220.),
                version: 0,
                words: row == 0 && dice.one_in(2),
            };
            let count = 1 + Dice(at + seed + 1).below(4);
            Message {
                id: format!("m{at}"),
                rows: (0..count).map(row).collect(),
                made: Made::default(),
            }
        };
        let count = 2 + dice.below(30);
        let messages: Vec<_> = (0..count).map(|at| message(at, &mut dice)).collect();
        let mut own = Self {
            column: Column::default(),
            messages,
            dice,
            start: Instant::now(),
            ms: 0,
            view: 500.,
            count: 0,
            pressed: String::new(),
            held: false,
            log: Vec::new(),
            stands: None,
        };
        own.column.follow_as(follows);
        let ids = own.messages.iter();
        let ids: Vec<_> = ids.map(|own| (own.id.clone().into(), 60.)).collect();
        own.column.set_messages(ids.into_iter());
        own.frame();
        own
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.ms)
    }

    fn left(&self) -> f64 {
        self.column.length() - self.column.past() - self.view
    }

    fn frame(&mut self) {
        self.ms += [4, 8, 16, 33][self.dice.below(4) as usize];
        self.column.begin(Frame {
            width: 800.,
            height: self.view,
            scale: 1.5,
            now: self.now(),
            live: true,
        });
        for turn in 0.. {
            assert!(turn < 100_000, "the frame never came to its end");
            match self.column.step() {
                Step::Done => break,
                Step::Make(at) => {
                    let message = &self.messages[at];
                    let pieces = message.rows.iter().map(|row| {
                        let draw = |_: &mut _, _: &mut _| div().into_any_element();
                        let piece = Piece::new(row.key.clone(), row.version, draw);
                        if row.words { piece.words() } else { piece }
                    });
                    self.column.made(at, pieces.collect(), message.made);
                }
                Step::Measure(at) => {
                    let high = self.messages[at.message].rows[at.row].high;
                    self.column.measured(at, high as f32);
                }
            }
        }
        // The window draws no other frame by itself.
        let waits = self.held || self.column.is_moving();
        let stands = self.column.following && !waits && self.left() > AT_END;
        if stands && self.stands.is_none() && !self.shows_long_text() {
            let left = self.left();
            self.stands = Some(format!(
                "it stands {left:.0} short of its end\n{}",
                self.told()
            ));
        }
    }

    fn frames(&mut self, most: u64) {
        for _ in 0..self.dice.below(most) {
            self.frame();
        }
    }

    /// The rows on screen, with where each begins.
    fn shows(&self) -> Vec<(String, f64)> {
        let shown = self.column.shown().iter();
        shown
            .map(|(at, y)| (self.column.piece(*at).key.to_string(), *y))
            .collect()
    }

    fn at(&self, key: &str) -> Option<f64> {
        let shown = self.shows().into_iter();
        shown.rev().find(|(own, _)| own == key).map(|(_, y)| y)
    }

    fn find(&self, key: &str) -> Option<(usize, usize)> {
        self.messages.iter().enumerate().find_map(|(at, own)| {
            let row = own.rows.iter().position(|row| row.key == key)?;
            Some((at, row))
        })
    }

    /// One of the rows on screen.
    fn some_row(&mut self) -> (String, f64) {
        let mut shown = self.shows();
        let at = self.dice.below(shown.len() as u64) as usize;
        shown.swap_remove(at)
    }

    /// Where the last text of the reply begins, and how high it is.
    fn text(&self) -> Option<(&str, f64)> {
        let rows = &self.messages.last()?.rows;
        let last = rows.iter().rposition(|row| row.words)?;
        let before = rows[..last].iter().rposition(|row| !row.words);
        let begins = before.map_or(0, |at| at + 1);
        let high = rows[begins..=last].iter().map(|row| row.high).sum();
        Some((&rows[begins].key, high))
    }

    fn has_long_text(&self) -> bool {
        self.text().is_some_and(|(_, high)| high > self.view - 60.)
    }

    fn shows_long_text(&self) -> bool {
        let top = self.text().and_then(|(key, _)| self.at(key));
        self.has_long_text() && top.is_some_and(|top| (top - BEGINS).abs() < 1.)
    }

    fn note(&mut self, what: String) {
        let follows = self.column.following;
        self.log.push(format!(
            "{} ms: {what} (follows {follows}, {:.0} left)",
            self.ms,
            self.left()
        ));
    }

    /// What happened last, for who looks into a session that failed.
    fn told(&self) -> String {
        let last = self.log.len().saturating_sub(12);
        format!("{}\n{:?}", self.log[last..].join("\n"), self.shows())
    }

    /// `count` rows more of the message at `message`, from its row `at` on. How high they are together.
    fn brings(&mut self, message: usize, at: usize, count: u64, words: bool, most: f64) -> f64 {
        let mut sum = 0.;
        for next in 0..count as usize {
            self.count += 1;
            let key = format!("m{message}/{}", self.count);
            let high = self.dice.between(15., most);
            let own = Own {
                key,
                high,
                version: 0,
                words,
            };
            self.messages[message].rows.insert(at + next, own);
            sum += high;
        }
        sum
    }

    /// Something the reply does, or the app, by itself.
    fn comes(&mut self) {
        let last = self.messages.len() - 1;
        let end = self.messages[last].rows.len();
        let what = match self.dice.below(9) {
            0..3 => {
                let count = 1 + self.dice.below(4);
                self.brings(last, end, count, false, 160.);
                format!("{count} steps came")
            }
            3 => {
                let most = if self.dice.one_in(4) { 1400. } else { 200. };
                let high = self.brings(last, end, 1, true, most);
                format!("it said something {high:.0} high")
            }
            4 => {
                let by = self.dice.between(5., 120.);
                let Some(row) = self.messages[last].rows.last_mut().filter(|row| row.words) else {
                    return;
                };
                (row.high, row.version) = (row.high + by, row.version + 1);
                format!("it wrote on by {by:.0}")
            }
            // The result of a step, for which every row of the reply is made anew.
            5 => {
                let at = self.dice.below(end as u64) as usize;
                let by = self.dice.between(-30., 80.);
                let rows = &mut self.messages[last].rows;
                rows.iter_mut().for_each(|row| row.version += 1);
                rows[at].high = (rows[at].high + by).max(10.);
                format!("{} got its result, {by:.0} higher", rows[at].key)
            }
            // What is done above the view folds.
            6 => {
                let first = self.shows().first().and_then(|(key, _)| self.find(key));
                let Some((_, row)) = first.filter(|(at, row)| *at == last && *row > 3) else {
                    return;
                };
                self.messages[last].rows.drain(..row - 1);
                self.brings(last, 0, 1, false, 30.);
                format!("{} rows folded above", row - 1)
            }
            // Something in sight turns out another height, as a picture does.
            7 => {
                let (key, _) = self.some_row();
                let Some((message, row)) = self.find(&key).filter(|_| key != self.pressed) else {
                    return;
                };
                let by = self.dice.between(1., 60.);
                self.messages[message].rows[row].high += by;
                return self.note(format!("{key} turned out {by:.0} higher"));
            }
            _ => {
                let at = self.dice.below(last as u64) as usize;
                let by = self.dice.between(-20., 120.);
                let message = &mut self.messages[at];
                let row = &mut message.rows[0];
                (row.high, row.version) = ((row.high + by).max(10.), row.version + 1);
                message.made.changes += 1;
                self.column.stale(at);
                return self.note(format!("m{at} changed by {by:.0}"));
            }
        };
        self.messages[last].made.changes += 1;
        self.column.stale(last);
        self.note(what);
    }

    /// Opens or closes something in the row `key`. By how much the chat is longer then.
    fn opens(&mut self, key: &str) -> f64 {
        let Some((message, at)) = self.find(key) else {
            return 0.;
        };
        let rows = self.messages[message].rows.len();
        // Some things keep by themselves that they are open, and only their own row tells of it.
        let mut counts = true;
        let by = match self.dice.below(4) {
            0 => {
                let count = 1 + self.dice.below(6);
                self.brings(message, at + 1, count, false, 60.)
            }
            1 if at + 3 < rows => {
                let gone = self.messages[message].rows.drain(at + 1..at + 3);
                let gone: f64 = gone.map(|row| row.high).sum();
                self.brings(message, at + 1, 1, false, 30.) - gone
            }
            grows => {
                let by = match grows {
                    2 => self.dice.between(3., 400.),
                    _ => self.dice.between(-200., -1.),
                };
                counts = !self.dice.one_in(3);
                let row = &mut self.messages[message].rows[at];
                let was = row.high;
                (row.high, row.version) = ((was + by).max(8.), row.version + 1);
                row.high - was
            }
        };
        self.messages[message].made.opened += u64::from(counts);
        self.column.stale(message);
        self.note(format!("opened {key}, {by:.0} longer"));
        by
    }

    /// Presses something for a while, in which more comes, and may open it.
    fn presses(&mut self) -> Outcome<May> {
        self.frame();
        let (key, y) = self.some_row();
        let y = (y + 1.).max(0.);
        self.note(format!("pressed {key}"));
        (self.pressed, self.held) = (key, true);
        self.column.press(y);
        for _ in 0..self.dice.below(4) {
            if self.dice.one_in(3) {
                self.comes();
            }
            self.frames(12);
        }
        self.frame();
        // What lies under the pointer by now is what it lets go of.
        let shown = self.shows().into_iter().rev();
        let under = shown.into_iter().find(|(_, top)| *top <= y);
        let (key, top) = under.expect("something lies there");
        self.pressed = key.clone();
        self.column.touched(Some(y));
        // What is opened is drawn before anything else comes: nobody could tell the two apart in one frame.
        let opens = self.dice.one_in(3);
        let longer = if opens { self.opens(&key) } else { 0. };
        self.held = false;
        if self.column.let_go() || opens {
            self.frame();
            let now = self.at(&key).unwrap_or(top);
            // At its beginning a chat has nothing to come down from.
            if longer != 0. && (now - top).abs() > 1. && self.column.past() > 1. {
                return Err(format!("{key} went from {top} to {now}\n{}", self.told()));
            }
        }
        Ok(if longer > 0. { May::Stop } else { May::Not })
    }

    /// Turns the wheel, which glides for some frames.
    fn turns(&mut self) -> May {
        let by = self.dice.between(-220., 260.);
        let may = match by < 0. && self.column.past() > 0. {
            true => May::Stop,
            false => May::InLongText,
        };
        self.note(format!("turned the wheel by {by:.0}"));
        match by > 0. {
            true => self.column.asks_down(self.now()),
            false => self.column.turns_up(),
        }
        let count = 1 + self.dice.below(12);
        for _ in 0..count {
            self.column
                .scroll_to(self.column.past() + by / count as f64);
            if self.dice.one_in(8) {
                self.comes();
            }
            self.frame();
        }
        may
    }

    /// Takes the scrollbar's thumb, and holds it still or puts it elsewhere.
    fn drags(&mut self) -> May {
        self.held = true;
        self.column.start_drag();
        let past = self.column.past();
        let by = match self.dice.one_in(2) {
            true => 0.,
            false => self.dice.between(-300., 300.),
        };
        self.note(format!("took the thumb by {by:.0}"));
        self.column.scroll_to((past + by).max(0.));
        self.frame();
        if self.dice.one_in(2) {
            self.comes();
            self.frame();
        }
        self.held = false;
        self.column.end_drag();
        self.frame();
        if by < 0. { May::Stop } else { May::InLongText }
    }

    fn does(&mut self) -> Outcome<May> {
        Ok(match self.dice.below(20) {
            0..9 => {
                self.comes();
                May::Not
            }
            9..13 => return self.presses(),
            13..15 => self.turns(),
            15 => self.drags(),
            16 => {
                self.note("asked for the end".into());
                self.column.go_to_end();
                self.frame();
                May::Not
            }
            17 => {
                self.view = self.dice.between(300., 700.).round();
                self.note(format!("the view is {} high", self.view));
                self.frame();
                May::Not
            }
            18 => {
                let most = self.dice.below(400);
                self.goes_on(most);
                self.note(format!("up to {most} frames"));
                May::Not
            }
            _ => {
                self.ms += self.dice.below(6000);
                May::Not
            }
        })
    }

    /// The frames it asks for by itself, `most` at most.
    fn goes_on(&mut self, most: u64) {
        for _ in 0..most {
            if !self.column.is_moving() {
                return;
            }
            self.frame();
        }
    }

    fn plays(&mut self) -> Outcome {
        for _ in 0..60 {
            let (followed, long) = (self.column.following, self.has_long_text());
            let may = self.does()?;
            if self.dice.one_in(2) {
                self.frames(12);
            }
            if let Some(stands) = self.stands.take() {
                return Err(stands);
            }
            let may = match may {
                May::Not => false,
                May::InLongText => long || self.has_long_text(),
                May::Stop => true,
            };
            if followed && !self.column.following && !may {
                return Err(format!("it stopped following\n{}", self.told()));
            }
        }
        // Left alone, it comes to its end.
        self.frame();
        self.goes_on(40_000);
        match self.column.following && self.left() > AT_END && !self.shows_long_text() {
            true => Err(format!("it rests short of its end\n{}", self.told())),
            false => Ok(()),
        }
    }
}

fn sessions(follows: Follows) {
    let count = std::env::var("SESSIONS").ok();
    let count = count.and_then(|own| own.parse().ok()).unwrap_or(300);
    let failed = (0..count).filter_map(|seed| {
        let failed = Session::new(seed, follows).plays().err()?;
        Some(format!("session {seed}: {failed}"))
    });
    let failed: Vec<String> = failed.collect();
    assert!(
        failed.is_empty(),
        "{} of {count} failed, such as\n{}",
        failed.len(),
        failed[0]
    );
}

#[test]
fn a_chat_that_goes_slowly_follows_whatever_is_done_but_leaving() {
    sessions(Follows::End);
}

#[test]
fn a_chat_that_goes_at_once_follows_whatever_is_done_but_leaving() {
    sessions(Follows::AtOnce);
}
