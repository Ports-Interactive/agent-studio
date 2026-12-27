//! Random sessions: a reply that goes on by itself, and a reader who does all kinds of things meanwhile.
//! The chat follows its end until they scroll up, or open something that takes the end out of sight. A text
//! longer than the view shows from where it begins, until they go on in it or ask for the end. The chat asks
//! for frames until it is there, and for none from then on; and what they press stays where it is.
//!
//! `SESSIONS=20000 cargo test --release sessions` plays more of them than every run does.
use super::*;
use gpui_kit::{IntoElement, div};
use std::time::Duration;

/// The room under the last row.
const PAD: f64 = 28.;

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

/// The last text of the last message, by its first row.
struct Text {
    key: String,
    /// How far below the top of the view it begins.
    top: f64,
    /// The chat goes no further than there by itself.
    long: bool,
}

struct Session {
    column: Column,
    follows: Follows,
    messages: Vec<Message>,
    dice: Dice,
    start: Instant,
    ms: u64,
    view: f64,
    width: f64,
    scale: f64,
    /// A reply runs, whose last row says so.
    live: bool,
    /// How many rows and messages came so far, for their names.
    count: u64,
    /// The row that was pressed last: what that turns out higher by is its reader's doing for a moment.
    pressed: String,
    held: bool,
    /// The messages that changed out of sight, which nobody looks at again until they show.
    late: HashSet<usize>,
    /// The texts that were last as their reader asked for the end, and those no frame had shown by then.
    asked: HashSet<String>,
    news: HashSet<String>,
    /// The last text while its beginning shows or is yet to come, or was taken out of sight by neither the
    /// reader nor the chat, and how far below the top of the view it has to stay where it is held.
    stays: Option<(String, f64)>,
    /// Something else than the chat itself moved what shows since the last frame.
    moved: bool,
    log: Vec<String>,
    /// The first frame that was wrong, and how.
    wrong: Option<String>,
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
            follows,
            messages,
            scale: [1., 1.25, 1.5, 1.75][dice.below(4) as usize],
            dice,
            start: Instant::now(),
            ms: 0,
            view: 500.,
            width: 800.,
            live: true,
            count,
            pressed: String::new(),
            held: false,
            late: HashSet::new(),
            asked: HashSet::new(),
            news: HashSet::new(),
            stays: None,
            moved: true,
            log: Vec::new(),
            wrong: None,
        };
        own.column.follow_as(follows);
        own.column.set_pads([0., PAD]);
        own.runs();
        own.sync();
        own.frame();
        own
    }

    /// The last message is of a reply that runs, below which stands what it does now.
    fn runs(&mut self) {
        let high = self.dice.between(12., 52.);
        self.count += 1;
        let key = format!("now{}", self.count);
        let rows = &mut self.messages.last_mut().unwrap().rows;
        rows.push(Own {
            key,
            high,
            version: 0,
            words: false,
        });
        self.live = true;
    }

    fn sync(&mut self) {
        let ids = self.messages.iter();
        let ids: Vec<_> = ids.map(|own| (own.id.clone().into(), 60.)).collect();
        self.column.set_messages(ids.into_iter());
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.ms)
    }

    /// How far below the top of the view the row `of` begins, or all of it ends, by how high each row is.
    fn lies(&self, of: Option<&str>) -> f64 {
        let Some((first, y)) = self.shows().into_iter().next() else {
            return 0.;
        };
        let above = |key: Option<&str>| {
            let rows = self.messages.iter().flat_map(|message| &message.rows);
            let above = rows.take_while(|row| Some(&*row.key) != key);
            above.map(|row| row.high).sum::<f64>()
        };
        y + above(of) - above(Some(&first))
    }

    /// How far below the view the end lies.
    fn left(&self) -> f64 {
        self.lies(None) + PAD - self.view
    }

    fn text(&self) -> Option<Text> {
        let rows = &self.messages.last()?.rows;
        let last = rows.iter().rposition(|row| row.words)?;
        let before = rows[..last].iter().rposition(|row| !row.words);
        let begins = before.map_or(0, |at| at + 1);
        let sum = |rows: &[Own]| rows.iter().map(|row| row.high).sum::<f64>();
        let (high, under) = (sum(&rows[begins..=last]), sum(&rows[last + 1..]) + PAD);
        let shows_whole = BEGINS + high + under.min(UNDER) <= self.view;
        let key = rows[begins].key.clone();
        Some(Text {
            top: self.lies(Some(&key)),
            long: self.follows != Follows::AtOnce && !(self.live && shows_whole),
            key,
        })
    }

    /// It goes on by the page, whatever that shows, unless it was sent to its end.
    fn pages(&self) -> bool {
        let rides = self.column.glide.is_some() && self.column.turn.is_none();
        self.follows == Follows::Page && self.live && !rides
    }

    fn has_long_text(&self) -> bool {
        self.text().is_some_and(|text| text.long)
    }

    fn frame(&mut self) {
        let moved = std::mem::take(&mut self.moved) || self.column.rise.is_some();
        let (was, pages) = (self.text().filter(|_| !moved), self.pages());
        self.ms += [4, 8, 16, 33][self.dice.below(4) as usize];
        self.column.begin(Frame {
            width: self.width as f32,
            height: self.view,
            scale: self.scale,
            now: self.now(),
            live: self.live,
        });
        for turn in 0.. {
            assert!(turn < 100_000, "the frame never came to its end");
            match self.column.step() {
                Step::Done => {
                    let mut shown = self.column.on_screen();
                    match shown.find(|at| self.late.remove(at)) {
                        Some(late) => self.column.stale(late),
                        None => break,
                    }
                }
                Step::Measure(at) if self.late.remove(&at.message) => self.column.stale(at.message),
                Step::Make(at) => {
                    self.late.remove(&at);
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
        let pages = pages && self.pages();
        if let Some(wrong) = self.looks(was, pages)
            && self.wrong.is_none()
        {
            self.wrong = Some(format!("{wrong}\n{}", self.told()));
        }
    }

    /// What is wrong with the frame, before which the last text was where `was` says, unless something else
    /// than the chat moved it. Where that `pages`, it stands wherever its page began.
    fn looks(&mut self, was: Option<Text>, pages: bool) -> Option<String> {
        let (left, stayed) = (self.left(), self.stays.take());
        let text = self.text().filter(|_| self.column.following);
        if self.column.asks {
            self.asked.extend(text.iter().map(|text| text.key.clone()));
        }
        if let Some(text) = &text {
            let was = was.filter(|was| was.key == text.key).map(|was| was.top);
            let stayed = stayed.filter(|(key, _)| *key == text.key);
            let least = was.and_then(|was| match &stayed {
                Some((_, least)) => Some(*least),
                None => (was >= 0.).then_some(was.min(BEGINS)),
            });
            let holds = text.long && !pages && !self.asked.contains(&text.key);
            if let Some(least) = least.filter(|_| holds)
                && text.top < least - AT_END - 1.5
            {
                let now = text.top;
                return Some(format!("it took what began at {least:.0} to {now:.0}"));
            }
            // One whose beginning does not show stays only where neither the chat went on in it, nor its end shows.
            let goes_on = was.is_some_and(|was| text.top < was - 0.01) || left <= AT_END;
            if text.top >= 0. || stayed.is_some() && !goes_on {
                let own = text.top.min(BEGINS);
                let least = least.filter(|_| holds).unwrap_or(own);
                self.stays = Some((text.key.clone(), least));
            }
        }
        // The window draws no other frame by itself.
        let waits = self.held || self.column.is_moving() || pages;
        if !self.column.following || waits || left <= AT_END {
            return None;
        }
        let text = text.filter(|text| {
            let goes_on = self.asked.contains(&text.key) && !self.news.contains(&text.key);
            text.long && !goes_on && self.stays.is_some()
        });
        match text {
            None => Some(format!("it stands {left:.0} short of its end")),
            Some(text) if text.top > BEGINS + 1.5 => {
                let short = text.top - BEGINS;
                Some(format!("it stands {short:.0} short of the text it goes to"))
            }
            Some(_) => None,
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

    /// The message at `at` changed, which is looked at again once it shows.
    fn changes(&mut self, at: usize) {
        match self.column.on_screen().contains(&at) {
            true => self.column.stale(at),
            false => drop(self.late.insert(at)),
        }
    }

    fn note(&mut self, what: String) {
        let follows = self.column.following;
        self.log.push(format!(
            "{} ms: {what} (follows {follows}, {:.0} left)",
            self.ms,
            self.column.length() - self.column.past() - self.view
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
        // Above what the reply does now.
        let end = self.messages[last].rows.len() - usize::from(self.live);
        let what = match self.dice.below(9) {
            0..7 if !self.live => return,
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
                if !self.writes(by) {
                    return;
                }
                format!("it wrote on by {by:.0}")
            }
            // The result of a step, for which every row of the reply is made anew.
            5 if end > 0 => {
                let at = self.dice.below(end as u64) as usize;
                let by = self.dice.between(-30., 80.);
                let rows = &mut self.messages[last].rows;
                rows.iter_mut().for_each(|row| row.version += 1);
                rows[at].high = (rows[at].high + by).max(10.);
                self.moved = true;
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
                self.moved = true;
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
                self.moved = true;
                return self.note(format!("{key} turned out {by:.0} higher"));
            }
            _ => {
                let at = self.dice.below(last as u64) as usize;
                let by = self.dice.between(-20., 120.);
                let message = &mut self.messages[at];
                let row = &mut message.rows[0];
                (row.high, row.version) = ((row.high + by).max(10.), row.version + 1);
                message.made.changes += 1;
                self.moved = true;
                self.changes(at);
                return self.note(format!("m{at} changed by {by:.0}"));
            }
        };
        self.messages[last].made.changes += 1;
        self.changes(last);
        self.note(what);
    }

    /// The text the reply writes is so much higher, where it writes one.
    fn writes(&mut self, by: f64) -> bool {
        let rows = &mut self.messages.last_mut().unwrap().rows;
        let mut above = rows.iter_mut().rev().skip(usize::from(self.live));
        match above.next().filter(|row| row.words) {
            Some(row) => {
                (row.high, row.version) = (row.high + by, row.version + 1);
                true
            }
            None => false,
        }
    }

    /// A text that comes a line at a time, for as long as that takes.
    fn writes_on(&mut self) {
        if !self.live {
            return;
        }
        let last = self.messages.len() - 1;
        if !self.writes(20.) {
            let end = self.messages[last].rows.len() - 1;
            self.brings(last, end, 1, true, 30.);
        }
        let lines = 5 + self.dice.below(40);
        let wait = 2 + self.dice.below(30);
        for _ in 0..lines {
            self.writes(22.);
            self.messages[last].made.changes += 1;
            self.changes(last);
            self.frames(wait);
        }
        self.note(format!("it wrote {lines} lines"));
    }

    /// The reply ends, whose work may fold, or another message has one begin.
    fn turns_over(&mut self) {
        let last = self.messages.len() - 1;
        self.moved = true;
        if !self.live {
            for _ in 0..2 {
                self.count += 1;
                self.messages.push(Message {
                    id: format!("m{}", self.count),
                    rows: Vec::new(),
                    made: Made::default(),
                });
            }
            self.brings(last + 1, 0, 1, false, 200.);
            self.runs();
            self.sync();
            return self.note("another reply began".into());
        }
        self.live = false;
        self.messages[last].rows.pop();
        let folds = self.dice.one_in(2);
        if folds && let Some(text) = self.text().and_then(|text| self.find(&text.key)) {
            self.messages[last].rows.drain(..text.1);
            self.brings(last, 0, 1, false, 30.);
        }
        let end = self.messages[last].rows.len();
        let cards = self.dice.below(3);
        self.brings(last, end, 1 + cards, false, 200.);
        self.messages[last].made.changes += 1;
        self.changes(last);
        self.note(format!("the reply ended, folding {folds}"));
    }

    /// The message box takes room from the view, or gives some back.
    fn grows(&mut self) -> Outcome {
        let (held, stays) = (self.holds(), self.stays.clone());
        let was = self.text().map(|text| text.top);
        let high = (self.dice.between(300., 700.) * 10.).round() / 10.;
        // It takes the end along, and what that takes out of sight was read.
        if high < std::mem::replace(&mut self.view, high) && held.is_none() {
            self.stays = None;
        }
        self.note(format!("the view is {high} high"));
        self.moved = true;
        self.frame();
        if self.text().map(|text| text.top) == was {
            self.stays = stays;
        }
        self.holds_still(held)
    }

    /// The view gets wider or narrower, and what is in it higher or lower.
    fn resizes(&mut self) -> Outcome {
        let held = self.holds();
        let width = self.dice.between(500., 1200.);
        let share = self.width / width;
        self.width = width;
        for message in &mut self.messages {
            for row in &mut message.rows {
                let by = self.dice.between(share.min(1.), share.max(1.));
                row.high = (row.high * by).max(8.);
            }
        }
        self.moved = true;
        self.note(format!("the view is {width:.0} wide"));
        self.frame();
        self.goes_on(3000);
        // Further up it is in rows that are other lines now.
        self.holds_still(held.filter(|text| text.top >= 0.))
    }

    /// The text it stands at the beginning of, short of its end, or where something took that out of sight.
    fn holds(&mut self) -> Option<Text> {
        // Something pressed just before may open yet.
        self.frame();
        self.goes_on(4);
        let rests = self.column.following && !self.column.is_moving() && !self.pages();
        let rests = rests && self.left() > AT_END;
        self.text().filter(|text| {
            let stays = self.stays.as_ref().is_some_and(|(key, _)| *key == text.key);
            rests && stays
        })
    }

    /// The text it stood at the beginning of is there still, unless it shows whole now.
    fn holds_still(&self, held: Option<Text>) -> Outcome {
        let now = self.text().filter(|now| now.long && self.left() > AT_END);
        match held.zip(now) {
            Some((was, now)) if (now.top - was.top).abs() > 1.5 => {
                let (was, now) = (was.top, now.top);
                Err(format!("a text went from {was} to {now}\n{}", self.told()))
            }
            _ => Ok(()),
        }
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
        self.moved = true;
        self.changes(message);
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

    /// Turns the wheel, which glides for some frames from where the chat stood in 32 bits.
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
        self.column.take_drift();
        let mut from = self.column.past() as f32;
        let count = 1 + self.dice.below(12);
        for at in 0..=count {
            from += self.column.take_drift() as f32;
            let share = (at as f32 / count as f32).powi(2);
            self.column.scroll_to(f64::from(from + by as f32 * share));
            if self.dice.one_in(8) {
                self.comes();
            }
            (self.moved, self.stays) = (true, None);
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
        let most = (self.column.length() - self.view).max(past).max(0.);
        let count = 1 + self.dice.below(3);
        for at in 1..=count {
            let past = past + by * at as f64 / count as f64;
            self.column.scroll_to(past.clamp(0., most));
            if by != 0. {
                (self.moved, self.stays) = (true, None);
            }
            self.frame();
            if self.dice.one_in(3) {
                self.comes();
                self.frame();
            }
        }
        self.held = false;
        // The button may come up where the scrollbar does not hear of it.
        match self.dice.one_in(3) {
            true => drop(self.column.let_go()),
            false => self.column.end_drag(),
        }
        self.frame();
        match by {
            0. => May::Not,
            by if by < 0. => May::Stop,
            _ => May::InLongText,
        }
    }

    fn does(&mut self) -> Outcome<May> {
        match self.dice.below(25) {
            0..9 => self.comes(),
            9..13 => return self.presses(),
            13..15 => return Ok(self.turns()),
            15 => return Ok(self.drags()),
            16 => {
                self.note("asked for the end".into());
                self.column.ride_to_end();
                if let Some(Text { key, .. }) = self.text() {
                    let known = self.column.last_text();
                    if known.is_none_or(|(at, _)| *self.column.piece(at).key != *key) {
                        self.news.insert(key.clone());
                    }
                    self.asked.insert(key);
                }
                self.moved = true;
                self.frame();
            }
            17 => self.grows()?,
            18 => {
                let most = self.dice.below(400);
                self.goes_on(most);
                self.note(format!("up to {most} frames"));
            }
            19 => self.ms += self.dice.below(6000),
            20..23 => self.writes_on(),
            23 => self.resizes()?,
            _ => self.turns_over(),
        }
        Ok(May::Not)
    }

    /// The frames it asks for by itself, `most` at most. Whether it came to rest.
    fn goes_on(&mut self, most: u64) -> bool {
        for _ in 0..most {
            if !self.column.is_moving() {
                return true;
            }
            self.frame();
        }
        !self.column.is_moving()
    }

    fn plays(&mut self) -> Outcome {
        for _ in 0..60 {
            let (followed, long) = (self.column.following, self.has_long_text());
            let may = self.does()?;
            if self.dice.one_in(2) {
                self.frames(12);
            }
            if let Some(wrong) = self.wrong.take() {
                return Err(wrong);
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
        // Left alone, it comes to its end, the last page of a reply once that is done.
        if self.follows == Follows::Page && self.live {
            self.turns_over();
        }
        self.frame();
        if !self.goes_on(40_000) {
            return Err(format!("it never rests\n{}", self.told()));
        }
        self.frame();
        match self.wrong.take() {
            Some(wrong) => Err(wrong),
            None if self.column.asks => Err(format!("it asks still\n{}", self.told())),
            None => Ok(()),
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

#[test]
fn a_chat_that_goes_by_the_page_follows_whatever_is_done_but_leaving() {
    sessions(Follows::Page);
}
