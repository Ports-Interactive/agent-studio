//! Random sessions: a reply that goes on by itself, and a reader who does all kinds of things meanwhile.
//! The chat follows its end until they scroll up, or open something that takes the end out of sight. A text
//! longer than the view shows from where it begins, until they go on in it or ask for the end. As a reply ends,
//! so does what it came to, which nothing but they move from then on. The chat asks for frames until it is
//! there, and for none after that; and what they press stays where it is. What they send comes into view
//! quickly, and all else slowly.
//!
//! `SESSIONS=20000 cargo test --release sessions` plays more of them than every run does.
use super::*;
use gpui_kit::{IntoElement, div};
use std::time::Duration;

/// The room under the last row.
const PAD: f64 = 28.;
/// How long the way to what its reader sent takes at most, in milliseconds, while nothing holds it.
const QUICK: u64 = 800;
/// How many pixels a second it goes elsewhere by itself.
const SLOW: f64 = 260.;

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
    /// The text it begins, by what that is called.
    text: Option<String>,
    /// What its reply came to begins with it.
    answers: bool,
}

impl Own {
    /// A comment of a reply is a text of its own.
    fn new(key: String, high: f64, words: bool) -> Self {
        Self {
            text: words.then(|| key.clone()),
            key,
            high,
            version: 0,
            words,
            answers: false,
        }
    }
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

/// What the last reply came to, from when the chat goes there by itself until its reader does something else, or
/// all of it shows.
struct Shows {
    /// Its first row.
    key: String,
    /// Where its words stood as the reply ended, if they were on screen, until a frame shows it.
    stood: Option<f64>,
    /// How far up it goes at most, once a frame showed it.
    least: Option<f64>,
    /// The chat came to rest there.
    rests: bool,
}

/// The last text of the last message, by its first row.
struct Text {
    key: String,
    /// What the comments it is made of are called.
    names: Vec<String>,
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
    /// When the last frame was.
    drawn: u64,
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
    /// The last text while its beginning shows or is yet to come, or was taken out of sight by neither the
    /// reader nor the chat, and how far below the top of the view it has to stay where it is held.
    stays: Option<(String, f64)>,
    /// The texts its reader went on in, past where they begin, or asked for the end of.
    read: HashSet<String>,
    /// The message that was last as they asked for that.
    asked: String,
    /// For how many milliseconds more it may go quickly, since they sent something.
    quick: u64,
    shows: Option<Shows>,
    /// The first row of what the last reply came to, while the chat goes there or shows all of it, whatever its
    /// reader does meanwhile: it follows its end no longer once it stands there, unless the end shows.
    leaves: Option<String>,
    /// That of the one after it, which is gone to instead where the first comes to show whole.
    next: Option<String>,
    /// Something else than the chat itself moved what shows since the last frame.
    moved: bool,
    /// Its window is out of sight, for which it has no frame.
    away: bool,
    /// Its reader is back at it with the next one: whether it was out of sight until then.
    back: Option<bool>,
    /// When they came back last, or pressed something: what came until then shows at once for a while.
    came: u64,
    log: Vec<String>,
    /// The first frame that was wrong, and how.
    wrong: Option<String>,
}

type Outcome<T = ()> = Result<T, String>;

impl Session {
    fn new(seed: u64, follows: Follows) -> Self {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let message = |at: u64, dice: &mut Dice| {
            let row = |row: u64| {
                let high = dice.between(20., 220.);
                let words = row == 0 && dice.one_in(2);
                Own::new(format!("m{at}/r{row}"), high, words)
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
            scale: [0.75, 1., 1.1, 1.25, 1.5, 1.75][dice.below(6) as usize],
            dice,
            start: Instant::now(),
            ms: 0,
            drawn: 0,
            view: 500.,
            width: 800.,
            live: true,
            count,
            pressed: String::new(),
            held: false,
            late: HashSet::new(),
            stays: None,
            read: HashSet::new(),
            asked: String::new(),
            quick: 0,
            shows: None,
            leaves: None,
            next: None,
            moved: true,
            away: false,
            back: None,
            came: 0,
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
        rows.push(Own::new(key, high, false));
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
        // What is above the answer is work.
        let answer = rows.iter().rposition(|row| row.answers).unwrap_or(0);
        if last < answer {
            return None;
        }
        let begins = before.map_or(0, |at| at + 1).max(answer);
        let sum = |rows: &[Own]| rows.iter().map(|row| row.high).sum::<f64>();
        let (high, under) = (sum(&rows[begins..=last]), sum(&rows[last + 1..]) + PAD);
        let shows_whole = BEGINS + high + under.min(UNDER) <= self.view;
        let key = rows[begins].key.clone();
        let names = rows[begins..=last].iter();
        let names = names.filter_map(|row| row.text.clone());
        Some(Text {
            names: names.chain([key.clone()]).collect(),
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
        if self.away {
            return;
        }
        // What was pressed just now is where it was, wherever the answer comes to stand by that.
        if let Some(shows) = &mut self.shows
            && self.column.touch.is_some()
        {
            shows.stood = None;
        }
        let moved = std::mem::take(&mut self.moved) || self.column.rise.is_some();
        let (was, pages) = (self.text().filter(|_| !moved), self.pages());
        if self.back.is_some() || self.held || self.column.touch.is_some() {
            self.came = self.ms;
        }
        let rests =
            self.follows == Follows::End && self.column.following && !self.column.is_moving();
        let is_there = rests && self.left() <= AT_END;
        let first = self.shows().into_iter().next();
        let glides = is_there && !moved && self.column.space == 0. && self.ms > self.came + 600;
        // What is gone to at once is so from the frame on in which nothing was pressed any more.
        let jumps = moved || self.column.comes || self.column.goes.is_some();
        let rises = self.column.rise.is_some();
        let (stood, left) = (self.shows(), self.left());
        let drawn = self.drawn();
        if self.quick > 0 && (self.column.is_pressed() || self.column.goes.is_some()) {
            self.quick = QUICK;
        }
        self.ms += [4, 8, 16, 33][self.dice.below(4) as usize];
        // However long nothing was drawn, it goes no further than in a long frame.
        let took = (self.ms - std::mem::replace(&mut self.drawn, self.ms)).min(40);
        self.column.begin(Frame {
            width: self.width as f32,
            height: self.view,
            scale: self.scale,
            now: self.now(),
            live: self.live,
        });
        if let Some(unseen) = self.back.take() {
            self.column.comes_back(unseen);
        }
        self.finds_late();
        for turn in 0.. {
            assert!(turn < 100_000, "the frame never came to its end");
            match self.column.step() {
                Step::Done => {
                    if !self.finds_late() {
                        break;
                    }
                }
                Step::Measure(at) if self.late.remove(&at.message) => self.column.stale(at.message),
                Step::Make(at) => {
                    self.late.remove(&at);
                    let message = &self.messages[at];
                    let pieces = message.rows.iter().map(|row| {
                        let draw = |_: &mut _, _: &mut _| div().into_any_element();
                        let mut piece = Piece::new(row.key.clone(), row.version, draw);
                        if row.words {
                            piece = piece.words();
                        }
                        if row.answers {
                            piece = piece.answers();
                        }
                        match &row.text {
                            Some(text) => piece.begins(text.clone().into()),
                            None => piece,
                        }
                    });
                    self.column.made(at, pieces.collect(), message.made);
                }
                Step::Measure(at) => {
                    let high = self.messages[at.message].rows[at.row].high;
                    self.column.measured(at, high as f32);
                }
            }
        }
        // What comes to a chat at its end while its reader looks on has it set off, and not be there at once.
        let by = first.map_or(0., |(row, y)| y - self.lies(Some(&row)));
        if glides && by > 60. && self.left() <= AT_END && self.wrong.is_none() {
            self.wrong = Some(format!("it jumped by {by:.0}\n{}", self.told()));
        }
        let pages = pages && self.pages();
        let wrong = self.looks(was, pages);
        let wrong = wrong.or_else(|| self.leaps(&stood, left, took).filter(|_| !jumps));
        let wrong = wrong.or_else(|| self.is_drawn_anew(&drawn));
        if let Some(wrong) = wrong
            && self.wrong.is_none()
        {
            self.wrong = Some(format!("{wrong}\n{}", self.told()));
        }
        self.quick = self.quick.saturating_sub(took);
        // Whoever scrolls as it comes up into its place has it there with the next one.
        self.moved |= rises && self.column.rise.is_none();
    }

    /// Whether it went further in the frame that took so many milliseconds than one can follow, though it had no
    /// more than a view to go, and its reader sent nothing just before and looked on. Until then its rows `stood` so.
    fn leaps(&self, stood: &[(String, f64)], left: f64, took: u64) -> Option<String> {
        let goes = self.column.following && self.follows != Follows::AtOnce;
        let is_slow = goes && self.quick == 0 && self.ms > self.came + 600;
        if !is_slow || !(0. ..=self.view).contains(&left) {
            return None;
        }
        let shows = self.shows();
        let mut both = stood.iter().filter_map(|(key, was)| {
            let (_, now) = shows.iter().find(|(own, _)| own == key)?;
            Some(was - now)
        });
        let by = both.next()?;
        let most = SLOW.max(left - self.view * 0.7) * took as f64 / 1000.;
        (by > most + 1.5).then(|| format!("it went by {by:.0} in {took} ms, of {left:.0}"))
    }

    /// Has the messages made again that changed out of sight, and show now or came at the end, as the element does.
    fn finds_late(&mut self) -> bool {
        let shown = self.column.on_screen().chain(self.column.since());
        let late: Vec<usize> = shown.filter(|at| self.late.remove(at)).collect();
        late.iter().for_each(|at| self.column.stale(*at));
        !late.is_empty()
    }

    /// What is wrong with the frame, before which the last text was where `was` says, unless something else
    /// than the chat moved it. Where that `pages`, it stands wherever its page began.
    fn looks(&mut self, was: Option<Text>, pages: bool) -> Option<String> {
        let (left, stayed) = (self.left(), self.stays.take());
        let text = self.text().filter(|_| self.column.following);
        if self.column.asks.is_some()
            && self.messages.last().is_some_and(|own| own.id == self.asked)
        {
            self.read.extend(self.begun().map(|(name, _)| name));
        }
        let waits = !self.column.following || self.held || self.column.is_moving();
        let mut goes = self.leaves.take();
        if goes.as_ref().is_none_or(|key| self.is_passed(key)) {
            goes = self.next.take().or(goes);
        }
        self.leaves =
            goes.filter(|key| waits || !self.is_passed(key) && self.lies(Some(key)) >= 0.);
        let wrong = self.looks_at_answer(left);
        if wrong.is_some() {
            return wrong;
        }
        if let Some(text) = &text {
            let was = was.filter(|was| was.key == text.key).map(|was| was.top);
            let stayed = stayed.filter(|(key, _)| *key == text.key);
            let least = was.and_then(|was| match &stayed {
                Some((_, least)) => Some(*least),
                None => (was >= 0.).then_some(was.min(BEGINS)),
            });
            let holds = text.long && !pages && !self.reads(text);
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
        let text = text.filter(|text| text.long && !self.reads(text) && self.stays.is_some());
        match text {
            None => Some(format!("it stands {left:.0} short of its end")),
            Some(text) if text.top > BEGINS + 1.5 => {
                let short = text.top - BEGINS;
                Some(format!("it stands {short:.0} short of the text it goes to"))
            }
            Some(_) => None,
        }
    }

    /// What is wrong with where what the last reply came to shows, while the chat goes there by itself or stands
    /// there, with its end `left` below the view.
    fn looks_at_answer(&mut self, left: f64) -> Option<String> {
        let mut shows = self.shows.take()?;
        if self.is_passed(&shows.key) {
            return None;
        }
        let (top, rests) = (
            self.lies(Some(&shows.key)),
            !self.held && !self.column.is_moving(),
        );
        // It stands where its words did, unless the chat has nothing above that, or no more below it, or is held
        // where it is, or goes there quickly, or its reader is only just back.
        if let Some(stood) = shows.stood.take()
            && self.column.back.is_none()
            && left > AT_END
            && self.quick == 0
            && self.column.rise.is_none()
            && !self.held
            && !(stood - 12. ..stood + 1.5).contains(&top)
        {
            return Some(format!("it put the answer at {top:.0} from {stood:.0}"));
        }
        let least = *shows.least.get_or_insert(top.min(BEGINS));
        if top < least - AT_END - 1.5 {
            return Some(format!("it took the answer to {top:.0}, above {least:.0}"));
        }
        if left <= AT_END {
            // All of it shows, and the chat follows its end as ever, unless it turns out higher yet. Where that
            // was read from its beginning before, it is their place no longer.
            let stops = !self.column.following && !shows.rests;
            self.shows = Some(shows).filter(|own| self.column.following && !own.rests);
            return stops.then(|| "it stopped following at its end".into());
        }
        if rests && (top > BEGINS + 1.5 || self.column.following) {
            let follows = self.column.following;
            return Some(format!(
                "it rests with the answer at {top:.0}, follows {follows}"
            ));
        }
        shows.rests |= rests;
        self.shows = Some(shows);
        None
    }

    /// Whether what a reply came to, which begins with the row `key`, is gone, or shows whole above what came after
    /// it, which passes it then.
    fn is_passed(&self, key: &str) -> bool {
        let Some((message, row)) = self.find(key) else {
            return true;
        };
        let own = self.messages[message].rows[row..].iter();
        let high: f64 = own.map(|row| row.high).sum();
        message + 1 < self.messages.len() && BEGINS + high + PAD <= self.view + 0.01
    }

    /// Whether its reader reads on in a comment of the last text.
    fn reads(&self, text: &Text) -> bool {
        text.names.iter().any(|name| self.read.contains(name))
    }

    /// The last text that began, by its name, and how far below the top of the view that is.
    fn begun(&self) -> Option<(String, f64)> {
        let text = self.text()?;
        let rows = &self.messages.last()?.rows;
        let rows = rows.iter().skip_while(|row| row.key != text.key);
        let Some(last) = rows.filter(|row| row.text.is_some()).last() else {
            return Some((text.key, text.top));
        };
        Some((last.text.clone()?, self.lies(Some(&last.key))))
    }

    /// Its reader scrolled. At the end they are past what the last reply came to.
    fn scrolled(&mut self) {
        if self.left() <= AT_END {
            (self.leaves, self.next) = (None, None);
        }
    }

    /// Its reader went down, and reads whatever began above the view by now.
    fn went_down(&mut self) {
        let past = self.begun().filter(|(_, top)| *top < 0.);
        self.read.extend(past.map(|(name, _)| name));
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

    /// The same, with where each is drawn.
    fn drawn(&self) -> Vec<(String, f64)> {
        let nudge = self.column.nudge();
        self.shows()
            .into_iter()
            .map(|(row, y)| (row, y + nudge))
            .collect()
    }

    /// Whether most of the rows that were drawn so before went by something else than whole pixels of the display:
    /// none of them stays as it was drawn then. The words that another row has by now count for it as well, by one
    /// more than is seen here.
    fn is_drawn_anew(&self, before: &[(String, f64)]) -> Option<String> {
        let drawn = self.drawn();
        let went = before.iter().filter_map(|(key, was)| {
            let (_, y) = drawn.iter().find(|(own, _)| own == key)?;
            Some((y - was) * self.scale)
        });
        let went: Vec<f64> = went.collect();
        let whole = went.iter().filter(|by| (*by - by.round()).abs() < 1e-4);
        // Those above and below one that came to be higher go apart, and so they do for each such.
        let alike = |by: &f64| went.iter().filter(|own| (*own - by).abs() < HAIR).count();
        let most = went.iter().map(alike).max()?;
        (whole.count() + 1 < most).then(|| format!("its rows went by {went:?} pixels"))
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
            let own = Own::new(key, high, words);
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
            // Out of sight nothing is drawn, and so nothing finds its size.
            7 if self.away => return,
            0..3 => return self.does_more(),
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
                self.moves();
                return self.note(format!("{key} turned out {by:.0} higher"));
            }
            _ => {
                let at = self.dice.below(last as u64) as usize;
                let by = self.dice.between(-20., 120.);
                let message = &mut self.messages[at];
                let row = &mut message.rows[0];
                (row.high, row.version) = ((row.high + by).max(10.), row.version + 1);
                message.made.changes += 1;
                self.moves();
                self.changes(at);
                return self.note(format!("m{at} changed by {by:.0}"));
            }
        };
        self.messages[last].made.changes += 1;
        self.changes(last);
        self.note(what);
    }

    /// The reply that runs does some steps more.
    fn does_more(&mut self) {
        let last = self.messages.len() - 1;
        let end = self.messages[last].rows.len() - 1;
        let count = 1 + self.dice.below(4);
        self.brings(last, end, count, false, 160.);
        self.messages[last].made.changes += 1;
        self.changes(last);
        self.note(format!("{count} steps came"));
    }

    /// Something moves what shows, a reply that ended before the next frame among it.
    fn moves(&mut self) {
        self.moved = true;
        if let Some(shows) = &mut self.shows {
            (shows.stood, shows.least) = (None, None);
        }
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
        // Whoever just asked for the end is there by then.
        for _ in 0..2 {
            if self.column.asks.is_some() {
                self.frame();
                self.moved = true;
            }
        }
        // The words it wrote last are its answer, or it has another that nobody has seen yet, or none.
        let end = self.messages[last].rows.len() - 1;
        let words = end > 0 && self.messages[last].rows[end - 1].words;
        let mut answer = None;
        if words && !self.dice.one_in(4) {
            answer = Some(self.answers(last, end - 1));
            if self.dice.one_in(2) {
                self.messages[last].made.changes += 1;
                self.changes(last);
                self.note("its last words are its answer".into());
                self.frame();
                self.frames(12);
                self.moved = true;
            }
        }
        let read = answer.as_ref().is_some_and(|name| self.read.contains(name));
        // On its way to what the one before came to it goes there first.
        let may = self.column.following && !read;
        // Whoever turns the wheel at the end before the next frame has it follow again.
        let may_yet = !read && self.column.is_at_its_end();
        let goes_first = self.leaves.as_ref().is_some_and(|key| !self.is_passed(key));
        let goes = may && !goes_first && self.column.asks.is_none();
        let mut rows = std::mem::take(&mut self.messages[last].rows);
        rows.pop();
        let begins = |row: &Own| answer.is_some() && row.text == answer;
        let from = rows.iter().position(begins).unwrap_or(rows.len());
        let stood = rows.get(from).map(|row| row.key.clone());
        let stood = stood.map(|key| self.top_before(&key));
        // Its work folds to a line, unless its user has it stay.
        let folds = !self.dice.one_in(4);
        if folds {
            rows.drain(..from);
        }
        self.live = false;
        self.messages[last].rows = rows;
        if folds {
            self.brings(last, 0, 1, false, 30.);
        }
        let from = if folds { 1 } else { from };
        if answer.is_none() && !self.dice.one_in(3) {
            let blocks = 1 + self.dice.below(4);
            self.brings(last, from, blocks, true, 500.);
            self.messages[last].rows[from + 1..]
                .iter_mut()
                .for_each(|row| row.text = None);
        }
        let end = self.messages[last].rows.len();
        let cards = self.dice.below(3);
        self.brings(last, end, 1 + cards, false, 200.);
        let first = &mut self.messages[last].rows[from];
        first.answers = true;
        if (may || may_yet) && !goes_first {
            (self.leaves, self.next) = (Some(first.key.clone()), None);
        } else if may {
            self.next = Some(first.key.clone());
        }
        if goes {
            let glides = self.follows != Follows::AtOnce;
            let on_screen = |top: &f64| glides && (0. ..self.view).contains(top);
            self.shows = Some(Shows {
                key: first.key.clone(),
                stood: stood.flatten().filter(on_screen),
                least: None,
                rests: false,
            });
        }
        self.messages[last].made.changes += 1;
        self.changes(last);
        self.note(format!("the reply ended, folding {folds}, it goes {goes}"));
    }

    /// How far below the top of the view the row `key` was in the last frame, by the heights it had there.
    fn top_before(&self, key: &str) -> Option<f64> {
        let (at, y) = self.column.find_row(key)?;
        self.column.height(at).map(|_| y)
    }

    /// The comment that is the row at `at` is the answer now, with a row for each of its blocks, which come to as
    /// much but for a line. What it is called.
    fn answers(&mut self, message: usize, at: usize) -> String {
        let said = self.messages[message].rows.remove(at);
        let pressed = self.pressed == said.key;
        let blocks = 1 + self.dice.below(4);
        let high = (said.high + self.dice.between(-2., 30.)).max(8.) / blocks as f64;
        for next in 0..blocks as usize {
            self.count += 1;
            let mut own = Own::new(format!("answer{}", self.count), high, true);
            own.text = said.text.clone().filter(|_| next == 0);
            if let Some((key, _)) = &mut self.stays
                && *key == said.key
            {
                key.clone_from(&own.key);
            }
            if pressed && next == 0 {
                self.pressed.clone_from(&own.key);
            }
            self.messages[message].rows.insert(at + next, own);
        }
        self.moved = true;
        said.text.expect("it was a comment")
    }

    /// The view is higher or lower with the next frame. Whether it holds a text until then.
    fn is_sized(&mut self, holds: bool) {
        let high = (self.dice.between(300., 700.) * 10.).round() / 10.;
        let shows_end = self.left() <= AT_END;
        // It takes the end along, and what that takes out of sight was read.
        if high < std::mem::replace(&mut self.view, high) && !holds {
            self.stays = None;
            self.shows = self.shows.take().filter(|_| !shows_end);
        }
        self.note(format!("the view is {high} high"));
        self.moved = true;
    }

    /// The message box takes room from the view, or gives some back.
    fn grows(&mut self) -> Outcome {
        let (held, stays) = (self.holds(), self.stays.clone());
        let was = self.text().map(|text| text.top);
        self.is_sized(held.is_some());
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
        self.shows = None;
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
                let gone: Vec<Own> = gone.collect();
                // That its reader went on in a text goes with the row they did in.
                let reads = self.column.reads.as_ref().map(|[_, row]| row.to_string());
                if gone.iter().any(|row| Some(&row.key) == reads.as_ref()) {
                    self.read.clear();
                }
                let gone: f64 = gone.iter().map(|row| row.high).sum();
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
        (self.moved, self.shows) = (true, None);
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
        // What lies under the pointer by now is what it lets go of, or the first row as that comes up into its place.
        let shown = self.shows();
        let under = shown.iter().rev().find(|(_, top)| *top <= y);
        let (key, top) = under.unwrap_or(&shown[0]).clone();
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
        let mut may = May::InLongText;
        self.note(format!("turned the wheel by {by:.0}"));
        match by > 0. {
            true => self.column.asks_down(self.now()),
            false => self.column.turns_up(),
        }
        self.column.take_drift();
        let mut from = self.column.past() as f32;
        let count = 1 + self.dice.below(12);
        for at in 0..=count {
            // At its beginning it goes no further up.
            if by < 0. && self.column.past() > 0. {
                may = May::Stop;
            }
            from += self.column.take_drift() as f32;
            let share = (at as f32 / count as f32).powi(2);
            self.column.scroll_to(f64::from(from + by as f32 * share));
            if self.dice.one_in(8) {
                self.comes();
            }
            (self.moved, self.stays, self.shows) = (true, None, None);
            self.frame();
            self.scrolled();
            if by > 0. && at > 0 {
                self.went_down();
            }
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
        // A long text they are in can be the last no more by the time they let go.
        let mut long = false;
        let count = 1 + self.dice.below(3);
        for at in 1..=count {
            let past = past + by * at as f64 / count as f64;
            self.column.scroll_to(past.clamp(0., most));
            if by != 0. {
                (self.moved, self.stays, self.shows) = (true, None, None);
            }
            // Pulled against its bottom it goes nowhere.
            let goes = self.column.goes.is_some();
            self.frame();
            if goes {
                self.scrolled();
            }
            // Where it goes along a chat that became another length nobody but the chat could tell.
            let reads = self.column.reads.as_ref().filter(|_| by > 0.);
            if let Some([_, row]) = reads
                && let Some((message, at)) = self.find(row)
            {
                let own = &self.messages[message].rows[at];
                self.read.extend([own.key.clone()]);
                self.read.extend(own.text.clone());
            }
            long |= self.has_long_text();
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
            by if by < 0. || long => May::Stop,
            _ => May::InLongText,
        }
    }

    /// Its reader goes to another window, and comes back a while later. Beside that one it goes on meanwhile, and
    /// out of sight it has no frame, and can be of another size by then.
    fn returns(&mut self) -> Outcome {
        // What turned out another height shows before they go, and whoever just asked for the end is there.
        self.frame();
        for _ in 0..2 {
            if self.column.asks.is_some() {
                self.frame();
            }
        }
        let beside = self.dice.one_in(3);
        self.note(format!("its reader left, beside another: {beside}"));
        if !beside && self.dice.one_in(3) {
            let holds = self.holds().is_some();
            self.is_sized(holds);
        }
        self.away = !beside;
        for _ in 0..self.dice.below(9) {
            match self.dice.one_in(5) {
                true => self.turns_over(),
                false => self.comes(),
            }
            if beside {
                self.frames(30);
            }
        }
        self.away = false;
        self.ms += self.dice.below(if beside { 2000 } else { 60_000 });
        self.note("its reader came back".into());
        self.moves();
        self.back = Some(!beside);
        // A text it had set off past is behind it by then, though the first step of that goes nowhere.
        if self.column.stays.is_none() {
            self.stays = None;
        }
        self.frame();
        // A page stays for its time, or goes on to turn, for a reader who was away for less.
        if self.column.back.is_some_and(|back| back.page) {
            return Ok(());
        }
        // They may go on at once.
        if self.dice.one_in(3) {
            return Ok(());
        }
        // What was pressed as it went may open yet, for some frames.
        for _ in 0..ANSWERS {
            self.frame();
        }
        // Before whoever reads further up something may be coming up into its place, as ever.
        if beside && !self.column.following {
            return Ok(());
        }
        if self.column.is_moving() {
            return Err(format!("it was seen to go there\n{}", self.told()));
        }
        // From there it would go nowhere else by itself, but for a pixel of the display, which is more than one
        // of the page where that is drawn smaller.
        self.ms += 1000;
        self.frame();
        match self.column.is_moving() && self.left() > AT_END {
            true => Err(format!("it went elsewhere from there\n{}", self.told())),
            false => Ok(()),
        }
    }

    /// Goes to a match of Find that shows already, and is done with it a while later. Until then the chat stays, as
    /// under a button.
    fn looks_at_a_match(&mut self) {
        self.frame();
        let (key, y) = self.some_row();
        if y > self.view - 2. {
            return;
        }
        let (message, row) = self.find(&key).expect("it shows");
        self.note(format!("looked at {key}"));
        self.column
            .show(At { message, row }, [(-y).max(0.), 1.], 0.);
        (self.held, self.shows) = (true, None);
        for _ in 0..self.dice.below(5) {
            self.comes();
            // What comes above it goes further up.
            let stays = self.stays.take();
            self.moved = true;
            self.frame();
            // One whose end shows is passed.
            if let Some(((key, _), text)) = stays.zip(self.text())
                && key == text.key
                && self.left() > AT_END
            {
                self.stays = Some((key, text.top.min(BEGINS)));
            }
        }
        self.frame();
        self.held = false;
        self.column.looks_away();
        self.frame();
    }

    fn does(&mut self) -> Outcome<May> {
        match self.dice.below(29) {
            0..9 => self.comes(),
            9..13 => return self.presses(),
            13..15 => return Ok(self.turns()),
            15 => return Ok(self.drags()),
            16 => {
                self.note("asked for the end".into());
                self.column.ride_to_end();
                self.goes_to_its_end();
                self.frame();
            }
            26 => return self.sends(),
            17 => self.grows()?,
            18 => {
                let most = self.dice.below(400);
                self.goes_on(most);
                self.note(format!("up to {most} frames"));
            }
            19 => self.ms += self.dice.below(6000),
            20..23 => self.writes_on(),
            25 => self.looks_at_a_match(),
            23 => self.resizes()?,
            24 => self.turns_over(),
            _ => self.returns()?,
        }
        Ok(May::Not)
    }

    /// Its reader asked for the end, or sent something, which passes all there is by now.
    fn goes_to_its_end(&mut self) {
        // What came since the last frame is there as well by now.
        self.asked = self.messages.last().unwrap().id.clone();
        (self.shows, self.leaves) = (None, None);
        let known = self.column.last_begun();
        let known = known.map(|at| self.column.piece(at).clone());
        let known = known.map(|piece| piece.text.unwrap_or(piece.key));
        // What they read before is new again where it comes to be the last text once more.
        self.read = known.map(|name| name.to_string()).into_iter().collect();
        self.moved = true;
    }

    /// Its reader sends something, which shows with the reply it gets, or in the one that runs. That comes into view
    /// in a moment, wherever they were, unless they do something else meanwhile.
    fn sends(&mut self) -> Outcome<May> {
        let mut may = May::Not;
        // What they told the reply that runs shows as that took it, for whoever follows it still.
        if self.live && self.dice.one_in(3) {
            self.does_more();
            self.note("it took what it was told".into());
            self.column.hurries(self.now());
            self.quick = QUICK;
            self.frame();
            return Ok(may);
        }
        let later = self.live && self.dice.one_in(2);
        self.note(format!("sent something, later {later}"));
        self.column.hurry_to_end(self.now());
        self.quick = QUICK;
        self.goes_to_its_end();
        if later {
            // The reply that runs gives way to it a moment later, whatever they do until then.
            for _ in 0..3 {
                self.frame();
            }
            for _ in 0..self.dice.below(4) {
                self.frames(30);
                match self.dice.below(6) {
                    0 if may != May::Stop => {
                        let long = self.has_long_text();
                        may = self.turns();
                        // A long text they are in can be gone by the time all of this is over.
                        if may == May::InLongText && (long || self.has_long_text()) {
                            may = May::Stop;
                        }
                    }
                    1 => self.looks_at_a_match(),
                    _ => self.comes(),
                }
            }
            self.frame();
            self.turns_over();
            self.frames(20);
            self.turns_over();
            self.column.hurries(self.now());
            self.quick = QUICK;
        } else if !self.live {
            self.turns_over();
        }
        self.frame();
        // By then they may be elsewhere, or read what that reply came to.
        let goes = self.follows == Follows::End && self.column.following && self.leaves.is_none();
        if later && !goes || self.dice.one_in(2) {
            return Ok(may);
        }
        // Whatever the reply does meanwhile is no reason for that to take longer. It is above what it does now.
        let rows = self.messages.iter().flat_map(|own| &own.rows);
        let last = rows.rev().nth(1).expect("something was sent").key.clone();
        let until = self.ms + QUICK;
        while self.column.is_moving() && self.ms < until {
            if self.dice.one_in(8) {
                self.does_more();
            }
            self.frame();
        }
        let (message, row) = self.find(&last).expect("nothing took it away");
        let ends = self.lies(Some(&last)) + self.messages[message].rows[row].high;
        match ends > self.view + AT_END {
            true => {
                let short = ends - self.view;
                Err(format!("{last} is {short:.0} short of it\n{}", self.told()))
            }
            false => Ok(may),
        }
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
                May::Not => self.leaves.is_some(),
                May::InLongText => long || self.has_long_text() || self.leaves.is_some(),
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
            None if self.column.asks.is_some() => Err(format!("it asks still\n{}", self.told())),
            None => Ok(()),
        }
    }
}

fn sessions(follows: Follows) {
    let count = std::env::var("SESSIONS").ok();
    let count = count.and_then(|own| own.parse().ok()).unwrap_or(300);
    let first = std::env::var("FIRST").ok().and_then(|own| own.parse().ok());
    let failed = (first.unwrap_or(0)..count).filter_map(|seed| {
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
