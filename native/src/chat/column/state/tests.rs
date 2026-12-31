//! What the view shows as messages come, change and go, and as its reader scrolls and opens things:
//! .claude/rules/chat-view.md's rules, over rows whose heights a test says.
use super::*;
use gpui_kit::{IntoElement, div};
use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

/// How high the view is.
const VIEW: f64 = 500.;

/// A chat a test writes: each message's rows by their names, and how high each is.
struct Chat {
    column: Column,
    messages: Vec<(String, Vec<String>)>,
    heights: BTreeMap<String, f64>,
    view: f64,
    width: f32,
    scale: f64,
    live: bool,
    start: Instant,
    ms: u64,
    /// What is told of each message (`Made`).
    told: BTreeMap<String, Made>,
    /// The rows that are words of an answer.
    words: HashSet<String>,
    /// How often each row became another version of itself.
    versions: BTreeMap<String, u64>,
    /// The rows that grow at their end by themselves.
    go_on: HashSet<String>,
    /// The rows with which what a reply came to begins.
    answers: HashSet<String>,
    /// The rows that begin a text, by what that is called whichever rows it is shown as.
    texts: BTreeMap<String, String>,
    /// Those that are of a text further down in it.
    later: BTreeMap<String, String>,
    /// The rows that were measured by the last frame.
    measured: HashSet<String>,
    made: Vec<String>,
    /// The messages that changed out of sight, which nobody looks at again until they show.
    late: HashSet<String>,
    /// Its reader is back at it with the next frame, who could not see it until then or was in another window.
    back: Option<bool>,
}

impl Chat {
    /// `count` messages of one row each, 100 high.
    fn new(count: usize) -> Self {
        let mut chat = Self {
            column: Column::default(),
            messages: Vec::new(),
            heights: BTreeMap::new(),
            view: VIEW,
            width: 800.,
            scale: 1.5,
            live: false,
            start: Instant::now(),
            ms: 0,
            told: BTreeMap::new(),
            words: HashSet::new(),
            versions: BTreeMap::new(),
            go_on: HashSet::new(),
            answers: HashSet::new(),
            texts: BTreeMap::new(),
            later: BTreeMap::new(),
            measured: HashSet::new(),
            made: Vec::new(),
            late: HashSet::new(),
            back: None,
        };
        for at in 0..count {
            chat.messages
                .push((format!("m{at}"), vec![format!("r{at}")]));
        }
        chat.sync();
        chat.frame();
        chat
    }

    fn sync(&mut self) {
        let messages = self.messages.iter();
        let messages = messages.map(|(id, _)| (SharedString::from(id.clone()), 60.));
        self.column.set_messages(messages);
    }

    /// Adds a message with these rows, or sets the rows it has.
    fn says(&mut self, id: &str, rows: &[&str]) {
        let rows = rows.iter().map(|row| row.to_string()).collect();
        match self.messages.iter().position(|(known, _)| known == id) {
            Some(at) => {
                self.messages[at].1 = rows;
                self.column.stale(at);
            }
            None => {
                self.messages.push((id.into(), rows));
                self.sync();
            }
        }
    }

    fn told(&mut self, id: &str) -> &mut Made {
        self.told.entry(id.into()).or_default()
    }

    /// The message has these rows since its reader opened or closed something in it.
    fn opens(&mut self, id: &str, rows: &[&str]) {
        self.told(id).opened += 1;
        self.says(id, rows);
    }

    /// It came to these rows by itself.
    fn comes(&mut self, id: &str, rows: &[&str]) {
        self.told(id).changes += 1;
        self.says(id, rows);
    }

    fn high(&mut self, row: &str, height: f64) {
        self.heights.insert(row.into(), height);
    }

    /// A reply wrote on in a text, which is so high now.
    fn writes(&mut self, row: &str, height: f64) {
        self.words.insert(row.into());
        self.turns_out(row, height);
    }

    /// The row is so high now by itself, as a step whose result came.
    fn turns_out(&mut self, row: &str, height: f64) {
        let message = self.message_of(row);
        self.told(&message).changes += 1;
        self.becomes(row, height);
    }

    /// What its reader opened in the row had to be read first, and is there: it is so high now.
    fn arrives(&mut self, row: &str, height: f64) {
        let message = self.message_of(row);
        self.told(&message).arrived += 1;
        self.becomes(row, height);
    }

    /// How far its end lies below the view.
    fn left(&self) -> f64 {
        self.column.length() - self.column.past() - self.view
    }

    /// The message that has the row.
    fn message_of(&self, row: &str) -> String {
        let holds = |(_, rows): &&(String, Vec<String>)| rows.iter().any(|own| own == row);
        self.messages.iter().find(holds).unwrap().0.clone()
    }

    /// The row becomes another version of itself, so high: what a call opens is in its own row.
    fn becomes(&mut self, row: &str, height: f64) {
        self.high(row, height);
        *self.versions.entry(row.into()).or_default() += 1;
        let message = self.message_of(row);
        let message = self.messages.iter().position(|(id, _)| *id == message);
        self.column.stale(message.unwrap());
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.ms)
    }

    /// Makes the rows of a message, as the element does once they are asked for.
    fn make(&mut self, message: usize) {
        let (id, rows) = &self.messages[message];
        self.made.push(id.clone());
        let piece = |row: &String| {
            let version = self.versions.get(row).copied().unwrap_or_default();
            let piece = Piece::new(row.clone(), version, |_, _| div().into_any_element());
            let mut piece = piece.goes_on(self.go_on.contains(row));
            if self.words.contains(row) {
                piece = piece.words();
            }
            if self.answers.contains(row) {
                piece = piece.answers();
            }
            if let Some(text) = self.later.get(row) {
                piece.text = Some(text.clone().into());
            }
            match self.texts.get(row) {
                Some(text) => piece.begins(text.clone().into()),
                None => piece,
            }
        };
        let pieces = rows.iter().map(piece);
        let made = self.told.get(id).copied().unwrap_or_default();
        self.column.made(message, pieces.collect(), made);
    }

    /// Has the messages that show made again whose rows are others by now, as the element does.
    fn finds_late(&mut self) -> bool {
        let shown = self.column.on_screen().chain(self.column.since());
        let late = shown.filter(|at| self.late.remove(&self.messages[*at].0));
        let late: Vec<usize> = late.collect();
        late.iter().for_each(|at| self.column.stale(*at));
        !late.is_empty()
    }

    /// Draws a frame, 8 ms after the last.
    fn frame(&mut self) {
        self.ms += 8;
        self.column.begin(Frame {
            width: self.width,
            height: self.view,
            scale: self.scale,
            now: self.now(),
            live: self.live,
        });
        if let Some(unseen) = self.back.take() {
            self.column.comes_back(unseen);
        }
        self.measured.clear();
        self.made.clear();
        self.finds_late();
        for _ in 0..100_000 {
            match self.column.step() {
                Step::Done if self.finds_late() => {}
                Step::Done => return,
                Step::Make(message) => self.make(message),
                Step::Measure(at) => {
                    // The window would have those made again, and be asked for the same without end.
                    let is_made = self.column.generation(at.message).is_some();
                    assert!(is_made, "rows that are to be made again are measured");
                    let row = self.column.piece(at).key.to_string();
                    let height = self.heights.get(&row).copied().unwrap_or(100.);
                    self.measured.insert(row);
                    self.column.measured(at, height as f32);
                }
            }
        }
        panic!("the frame never came to its end");
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    /// The message has these rows, of which the last is words so high.
    fn writes_among(&mut self, id: &str, rows: &[&str], height: f64) {
        let last = rows.last().expect("it has some").to_string();
        self.high(&last, height);
        self.words.insert(last);
        self.comes(id, rows);
    }

    /// Its window comes back into sight a while after nobody saw it, for which it had no frame.
    fn returns(&mut self) {
        self.returns_after(60_000);
    }

    fn returns_after(&mut self, ms: u64) {
        self.ms += ms;
        self.back = Some(true);
        self.frame();
    }

    /// As many frames as it moves for by itself.
    fn rest(&mut self) {
        self.frame();
        for _ in 0..4000 {
            if !self.column.is_moving() {
                return;
            }
            self.frame();
        }
        panic!("it never rests");
    }

    /// The rows on screen and where each begins, to a hundredth of a pixel.
    fn shows(&self) -> Vec<(String, f64)> {
        let rows = self.column.shown().iter();
        rows.map(|(at, y)| {
            let row = self.column.piece(*at).key.to_string();
            (row, (y * 100.).round() / 100.)
        })
        .collect()
    }

    /// Where `row` begins on screen.
    fn at(&self, row: &str) -> f64 {
        let shown = self.shows();
        let found = shown.iter().find(|(name, _)| name == row);
        found
            .unwrap_or_else(|| panic!("{row} is not among {shown:?}"))
            .1
    }

    /// Scrolls by `by` pixels, at once, as the wheel does: where the column ends is a guess until it
    /// was there.
    /// The rows on screen, with where each is drawn.
    fn drawn(&self) -> Vec<(String, f64)> {
        let rows = self.column.shown().iter();
        let nudge = self.column.nudge();
        let drawn = rows.map(|(at, y)| (self.column.piece(*at).key.to_string(), y + nudge));
        drawn.collect()
    }

    fn scroll(&mut self, by: f64) {
        if by > 0. {
            self.column.asks_down(self.now());
        } else {
            self.column.turns_up();
        }
        self.column.scroll_to(self.column.past() + by);
        self.frame();
    }

    fn follows(&self) -> bool {
        self.column.following
    }
}

/// What a reader goes to lies a third down the view with the next frame, and moves nothing where it shows.
#[test]
fn what_is_gone_to_comes_a_third_down_the_view() {
    let mut chat = Chat::new(40);
    // To something 50 into its row and 20 high, below the first `covered` pixels of the view.
    let goes = |chat: &mut Chat, message: usize, covered: f64| {
        let row = format!("r{message}");
        if chat.column.row(message, &row).is_none() {
            chat.make(message);
        }
        let at = chat.column.row(message, &row).unwrap();
        chat.column.show(at, [50., 20.], covered);
        chat.frame();
    };
    goes(&mut chat, 10, 0.);
    assert_eq!(chat.at("r10"), 116.67);
    assert!(!chat.follows());
    let before = chat.shows();
    goes(&mut chat, 11, 0.);
    goes(&mut chat, 9, 40.);
    assert_eq!(chat.shows(), before);
    // Beneath what lies over the view, or cut off by its edge, it does not show.
    goes(&mut chat, 9, 80.);
    assert_eq!(chat.at("r9"), 116.67);
    goes(&mut chat, 13, 0.);
    assert_eq!(chat.at("r13"), 116.67);
    // By an end of the chat it comes as near as it can.
    goes(&mut chat, 0, 0.);
    assert_eq!(chat.at("r0"), 0.);
    goes(&mut chat, 39, 0.);
    assert_eq!(chat.at("r39"), 400.);
    // A chat that was going to its end by itself stays with what shows as well, though more comes.
    chat.column.ride_to_end();
    chat.rest();
    chat.says("m40", &["r40"]);
    chat.frame();
    assert!(chat.follows() && chat.column.is_moving());
    let before = (chat.shows(), chat.at("r38"));
    goes(&mut chat, 38, 0.);
    assert_eq!(chat.shows(), before.0);
    chat.says("m41", &["r41"]);
    chat.frames(60);
    assert_eq!(chat.at("r38"), before.1);
    assert!(!chat.column.is_moving() && chat.column.offers_end());
    // Whatever turns out higher above it in the view.
    chat.turns_out("r37", 130.);
    chat.frames(3);
    assert_eq!(chat.at("r38"), before.1);
    // Back at its end it is followed again.
    chat.scroll(4000.);
    chat.says("m43", &["r43"]);
    chat.rest();
    assert!(chat.follows() && chat.left().abs() < 0.01);
    // It goes on once they are done with that, unless they went elsewhere since.
    for scrolls in [false, true] {
        chat.column
            .show(chat.column.row(41, "r41").unwrap(), [50., 20.], 0.);
        let before = chat.at("r41");
        // However high the view is.
        for view in [420., VIEW] {
            chat.view = view;
            chat.frames(3);
            assert_eq!(chat.at("r41"), before, "in {view}");
        }
        if scrolls {
            chat.scroll(-30.);
        }
        chat.says("m42", &["r42"]);
        chat.column.looks_away();
        chat.rest();
        assert_eq!(chat.follows(), !scrolls);
        assert_eq!(chat.left().abs() < 0.01, !scrolls);
        chat.column.ride_to_end();
        chat.rest();
    }
}

/// What reads all of a chat goes from row to row by their numbers, and has those of messages out of
/// sight made on its way.
#[test]
fn rows_are_walked_by_numbers_of_their_own() {
    let mut chat = Chat::new(40);
    chat.says("m1", &["a", "b", "c"]);
    chat.says("m2", &[]);
    chat.frame();
    let read = chat.shows();
    let (mut walked, mut after) = (Vec::new(), None);
    loop {
        match chat.column.next_row(after) {
            Ok(Some(at)) => {
                assert!(after.is_none_or(|after| after < at.number()));
                after = Some(at.number());
                walked.push(chat.column.piece(at).key.to_string());
            }
            Ok(None) => break,
            Err(message) => chat.make(message),
        }
    }
    assert_eq!(walked.len(), 41);
    assert_eq!(walked[..5], ["r0", "a", "b", "c", "r3"]);
    chat.frame();
    assert_eq!(chat.shows(), read, "nothing moved for it");
}

#[test]
fn a_chat_opens_at_its_end_and_makes_only_what_shows() {
    let chat = Chat::new(2000);
    assert_eq!(
        chat.shows(),
        [
            ("r1995".into(), 0.),
            ("r1996".into(), 100.),
            ("r1997".into(), 200.),
            ("r1998".into(), 300.),
            ("r1999".into(), 400.),
        ]
    );
    assert!(chat.made.len() <= 6, "{} were made", chat.made.len());
    assert!(chat.follows() && !chat.column.offers_end());
    // One that fits begins at its top.
    let short = Chat::new(2);
    assert_eq!(short.shows(), [("r0".into(), 0.), ("r1".into(), 100.)]);
    assert!(short.follows());
    assert!(Chat::new(0).shows().is_empty());
}

#[test]
fn a_followed_chat_shows_what_comes_at_its_end() {
    let mut chat = Chat::new(20);
    chat.says("m20", &["r20"]);
    chat.high("r20", 30.);
    chat.rest();
    assert_eq!(chat.at("r20"), 470.);
    for height in [90., 260.] {
        chat.high("r20", height);
        chat.rest();
        assert_eq!(chat.at("r20"), VIEW - height);
    }
    // A taller composer, or a lower window, keeps its end in view.
    chat.view = 300.;
    chat.rest();
    assert_eq!(chat.at("r20"), 40.);
    chat.view = VIEW;
    chat.rest();
    assert_eq!(chat.at("r20"), 240.);
}

/// The scrollbar is drawn with the last frame of it, and with no other after.
#[test]
fn a_chat_comes_to_its_end_where_it_rests() {
    let mut chat = Chat::new(3);
    for (at, height) in [30.3, 77.7, 41.1, 90.9, 55.5, 63.2].into_iter().enumerate() {
        chat.high(&format!("call{at}"), height);
    }
    let rows = ["call0", "call1", "call2", "call3", "call4", "call5"];
    for count in 1..=rows.len() {
        chat.comes("m3", &rows[..count]);
        chat.rest();
        let (past, shows) = (chat.column.past(), chat.shows());
        chat.frame();
        assert_eq!((chat.column.past(), chat.shows()), (past, shows), "{count}");
    }
}

#[test]
fn a_reader_above_the_end_stays_where_they_are() {
    let mut chat = Chat::new(40);
    chat.scroll(-350.);
    assert_eq!(chat.at("r36"), 450.);
    let before = chat.shows();
    assert!(!chat.follows());
    // What comes below moves nothing, and a way back is offered.
    chat.says("m40", &["r40"]);
    chat.frame();
    assert_eq!(chat.shows(), before);
    assert!(chat.column.offers_end());
    // Nor does what changes above, whether a message there grows or goes.
    chat.high("r2", 900.);
    chat.frame();
    assert_eq!(chat.shows(), before);
    chat.messages.remove(5);
    chat.sync();
    chat.frame();
    assert_eq!(chat.shows(), before);
    // Another width measures all of it again, around what was at the top.
    let (top, y) = before[0].clone();
    chat.width = 500.;
    for at in 0..=40 {
        chat.high(&format!("r{at}"), 170.);
    }
    chat.frame();
    assert_eq!(chat.at(&top), y);
}

#[test]
fn the_smallest_step_up_stops_following_and_the_end_resumes_it() {
    let mut chat = Chat::new(40);
    chat.scroll(-1.);
    assert!(!chat.follows());
    chat.says("m40", &["r40"]);
    chat.rest();
    assert_eq!(chat.at("r39"), 401.);
    // Down to the end again.
    chat.scroll(101.);
    assert!(chat.follows());
    chat.says("m41", &["r41"]);
    chat.rest();
    assert_eq!(chat.at("r41"), 400.);
    // A chat that fits its view goes nowhere.
    let mut short = Chat::new(2);
    short.column.turns_up();
    short.column.scroll_to(0.);
    short.frame();
    assert!(short.follows());
}

#[test]
fn the_end_they_were_going_to_counts_though_it_moved_on() {
    let mut chat = Chat::new(40);
    chat.scroll(-60.);
    chat.ms += 1000;
    chat.frame();
    // A notch of the wheel glides to the end as it was, while a reply writes on.
    let end = chat.column.length() - VIEW;
    chat.column.asks_down(chat.now());
    chat.column.scroll_to(end - 20.);
    chat.high("r39", 180.);
    chat.frame();
    assert!(!chat.follows());
    chat.column.scroll_to(end);
    chat.frame();
    assert!(chat.follows());
    assert_eq!(chat.at("r39"), VIEW - 180.);
}

#[test]
fn scrolling_through_rows_never_seen_moves_by_what_was_asked() {
    let mut chat = Chat::new(400);
    // Each is otherwise high than guessed.
    for at in 0..400 {
        chat.high(&format!("r{at}"), 40. + f64::from(at % 7) * 55.);
    }
    chat.column.forget_heights();
    chat.frame();
    for _ in 0..300 {
        let before: BTreeMap<_, _> = chat.shows().into_iter().collect();
        chat.scroll(-37.);
        for (row, y) in chat.shows() {
            if let Some(was) = before.get(&row) {
                assert!((y - was - 37.).abs() < 0.02, "{row} went {}", y - was);
            }
        }
        // What the wheel glides along is told how far the numbers moved without it.
        let past = chat.column.past();
        let drift = chat.column.take_drift();
        assert!(past.is_finite() && drift.is_finite());
    }
    // The beginning is reached, whatever was guessed of it.
    chat.column.scroll_to(0.);
    chat.frame();
    assert_eq!(chat.at("r0"), 0.);
    assert_eq!(chat.column.past(), 0.);
}

#[test]
fn a_guess_at_the_end_is_no_end_the_reader_saw() {
    let mut chat = Chat::new(40);
    for at in 0..40 {
        chat.high(&format!("r{at}"), 400.);
    }
    chat.column.forget_heights();
    chat.column.turns_up();
    chat.column.scroll_to(0.);
    chat.frame();
    assert_eq!(chat.at("r0"), 0.);
    // Rows further down are guessed to be lower than they are, and the end to be nearer.
    let guessed = chat.column.length() - VIEW;
    assert!(guessed < 4000., "{guessed}");
    let mut gone = 0.;
    while gone < guessed + 600. {
        chat.column.asks_down(chat.now());
        chat.column.scroll_to(chat.column.past() + 300.);
        chat.frame();
        gone += 300.;
        assert!(!chat.follows(), "after {gone}");
        let first = (gone / 400.) as usize;
        assert_eq!(chat.at(&format!("r{first}")), first as f64 * 400. - gone);
    }
    // Beyond the last of them is the end.
    chat.column.asks_down(chat.now());
    chat.column.scroll_to(chat.column.past() + 40_000.);
    chat.frame();
    assert!(chat.follows());
    assert_eq!(chat.at("r39"), VIEW - 400.);
}

#[test]
fn a_drift_is_what_the_numbers_moved_without_the_view() {
    let mut chat = Chat::new(100);
    chat.column.take_drift();
    // Rows above are 60 high until they are measured, then 100.
    let before = chat.column.past();
    chat.column.turns_up();
    chat.column.scroll_to(before - 150.);
    chat.frame();
    let drift = chat.column.take_drift();
    assert_eq!(chat.at("r95"), 150., "the view moved by what was asked");
    assert!((chat.column.past() - (before - 150. + drift)).abs() < 0.01);
    assert!(drift > 40., "two rows were higher than guessed: {drift}");
}

#[test]
fn what_is_opened_stays_under_the_pointer_and_ends_following() {
    let mut chat = Chat::new(20);
    chat.says("m19", &["r19", "more"]);
    chat.high("r19", 60.);
    chat.high("more", 40.);
    chat.frame();
    assert_eq!(chat.at("r19"), 400.);
    // A press on `more` opens rows beneath it.
    chat.column.touched(Some(470.));
    chat.opens("m19", &["r19", "more", "a", "b", "c"]);
    chat.frame();
    assert_eq!((chat.at("r19"), chat.at("more")), (400., 460.));
    assert!(!chat.follows(), "what it opened lies below");
    // Closed again, the view stays, over blank space.
    chat.column.touched(Some(470.));
    chat.opens("m19", &["r19", "more"]);
    chat.frame();
    assert_eq!((chat.at("r19"), chat.at("more")), (400., 460.));
    assert!(chat.follows());
}

/// A call's row holds what it opens itself: it is another version of the same row then.
#[test]
fn a_row_that_opens_within_itself_keeps_its_place_as_well() {
    for live in [false, true] {
        let mut chat = Chat::new(20);
        chat.live = live;
        chat.frame();
        assert_eq!(chat.at("r17"), 200.);
        chat.column.touched(Some(250.));
        chat.becomes("r17", 800.);
        chat.frame();
        assert_eq!(chat.at("r17"), 200., "opened, live {live}");
        assert!(!chat.follows(), "what it opened lies below");
        chat.column.touched(Some(250.));
        chat.becomes("r17", 100.);
        chat.frame();
        assert_eq!(chat.at("r17"), 200., "closed, live {live}");
        assert!(chat.follows(), "all of it shows again");
        // Closed near the end, blank space holds its place.
        chat.becomes("r17", 300.);
        chat.column.follow_end();
        chat.frame();
        assert_eq!((chat.at("r17"), chat.at("r18")), (0., 300.));
        chat.column.touched(Some(20.));
        chat.becomes("r17", 100.);
        chat.frame();
        assert_eq!((chat.at("r17"), chat.at("r18")), (0., 100.));
        assert_eq!(chat.column.length() - chat.column.past(), VIEW);
        assert!(chat.follows());
        for _ in 0..20 {
            chat.frame();
        }
        assert_eq!(chat.at("r17"), 0., "for as long as nothing fills it");
    }
}

/// A command that runs prints on where it is open, at the end of the chat.
#[test]
fn what_goes_on_below_as_it_is_opened_is_followed() {
    let opens = |row: &str| {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.frame();
        chat.go_on.insert(row.into());
        let at = chat.at(row);
        chat.column.touched(Some(at + 50.));
        chat.becomes(row, 260.);
        chat.frame();
        // It opens in its place.
        assert_eq!(chat.at(row), at);
        chat
    };
    let mut chat = opens("r19");
    assert!(chat.follows());
    // Its end then comes into view, slowly, and so does what it prints further on.
    let before = chat.at("r19");
    for _ in 0..4 {
        chat.frame();
    }
    let moved = before - chat.at("r19");
    assert!(moved > 0. && moved < 160., "by {moved}");
    chat.rest();
    assert_eq!(chat.at("r19"), VIEW - 260.);
    chat.high("r19", 300.);
    chat.rest();
    assert_eq!(chat.at("r19"), VIEW - 300.);
    // Its reader scrolls up, and stays there whatever comes.
    chat.scroll(-120.);
    let read = chat.at("r18");
    chat.high("r19", 380.);
    chat.rest();
    assert_eq!(chat.at("r18"), read);
    assert!(!chat.follows());
    // One with more of the chat below it stays where it was opened: what is below is not what they look for.
    let mut chat = opens("r17");
    assert!(!chat.follows());
    let read = chat.at("r17");
    chat.high("r17", 400.);
    chat.rest();
    assert_eq!(chat.at("r17"), read);
}

/// A chat whose reader is further up stays there as they open something that goes on.
#[test]
fn what_goes_on_leaves_a_reader_further_up_alone() {
    let mut chat = Chat::new(20);
    chat.go_on.insert("r19".into());
    chat.scroll(-60.);
    assert!(!chat.follows());
    let at = chat.at("r19");
    chat.column.touched(Some(at + 10.));
    chat.becomes("r19", 260.);
    chat.rest();
    assert_eq!(chat.at("r19"), at);
    assert!(!chat.follows());
}

/// What a press opens may have to be read first, and stands there as a line until then.
#[test]
fn what_arrives_in_what_was_opened_leaves_it_in_place() {
    for live in [false, true] {
        // All of the chat fits its view.
        let mut chat = Chat::new(3);
        chat.live = live;
        chat.frame();
        assert_eq!(chat.at("r1"), 100.);
        chat.column.touched(Some(120.));
        chat.becomes("r1", 130.);
        chat.frame();
        assert!(chat.follows(), "all of it shows still");
        for _ in 0..30 {
            chat.frame();
        }
        chat.arrives("r1", 700.);
        chat.frame();
        assert_eq!((chat.at("r0"), chat.at("r1")), (0., 100.), "live {live}");
        assert!(!chat.follows(), "the end lies below now");
        // What the reply writes meanwhile moves nothing.
        chat.comes("m2", &["r2", "more"]);
        chat.frame();
        assert_eq!((chat.at("r0"), chat.at("r1")), (0., 100.));
    }
}

/// Where all of it still shows, the chat goes on following what its reply brings.
#[test]
fn what_arrives_in_a_view_that_has_room_leaves_the_chat_following() {
    let mut chat = Chat::new(3);
    chat.live = true;
    chat.rest();
    chat.column.touched(Some(120.));
    for height in [130., 200.] {
        chat.arrives("r1", height);
        chat.rest();
        assert_eq!(chat.at("r1"), 100.);
        assert!(chat.follows());
    }
    chat.comes("m2", &["r2", "a", "b", "c"]);
    chat.rest();
    assert_eq!(chat.at("c"), 400.);
    assert!(chat.follows());
}

/// A chat shown again at its end reads again what its reader left open there, and stays at its end; so
/// does one whose reader went there after they pressed.
#[test]
fn what_arrives_unasked_is_followed() {
    let mut chat = Chat::new(20);
    chat.arrives("r18", 300.);
    chat.rest();
    assert_eq!(chat.at("r19"), 400.);
    assert!(chat.follows());
    chat.column.touched(Some(350.));
    chat.becomes("r18", 340.);
    chat.rest();
    assert!(!chat.follows(), "it opened further");
    chat.scroll(500.);
    assert!(chat.follows());
    chat.arrives("r18", 390.);
    chat.rest();
    assert_eq!(chat.at("r19"), 400.);
    assert!(chat.follows());
}

/// A press on its way to the end opens something: the end that moved for that is none they were going to.
#[test]
fn what_opens_as_the_reader_scrolls_down_is_no_end_they_saw() {
    let mut chat = Chat::new(20);
    chat.scroll(-60.);
    for _ in 0..40 {
        chat.frame();
    }
    chat.column.asks_down(chat.now());
    chat.column.scroll_to(chat.column.past() + 30.);
    chat.frame();
    let before = chat.at("r17");
    chat.column.touched(Some(before + 10.));
    chat.becomes("r17", 600.);
    chat.column.scroll_to(chat.column.past() + 30.);
    chat.frame();
    assert_eq!(chat.at("r17"), before - 30.);
    assert!(!chat.follows());
}

#[test]
fn blank_space_holds_what_is_read_until_something_fills_it() {
    let mut chat = Chat::new(20);
    chat.says("m19", &["r19", "a", "b", "c"]);
    chat.rest();
    assert_eq!(chat.at("r19"), 100.);
    chat.column.touched(Some(150.));
    chat.opens("m19", &["r19"]);
    chat.rest();
    assert_eq!(chat.at("r19"), 100., "300 pixels of nothing lie below");
    assert!(chat.follows());
    assert_eq!(chat.column.length() - chat.column.past(), VIEW);
    // New content fills it before the chat follows.
    chat.says("m20", &["r20"]);
    chat.rest();
    assert_eq!((chat.at("r19"), chat.at("r20")), (100., 200.));
    chat.says("m21", &["r21"]);
    chat.high("r21", 250.);
    chat.rest();
    assert_eq!(chat.at("r21"), 250., "it follows again");
    // Scrolled up through it, what was passed is gone.
    chat.column.touched(Some(400.));
    chat.high("r21", 50.);
    chat.rest();
    assert_eq!(chat.at("r20"), 150.);
    chat.scroll(-120.);
    assert_eq!(chat.at("r20"), 270.);
    assert!(!chat.follows());
    chat.scroll(500.);
    assert_eq!(
        chat.at("r20"),
        270.,
        "it reaches no further down than it was"
    );
    // Asked to go down where it cannot, it follows again.
    chat.column.asks_down(chat.now());
    assert!(chat.follows());
}

#[test]
fn what_closes_over_what_is_read_leaves_what_was_pressed() {
    let mut chat = Chat::new(10);
    let rows: Vec<String> = (0..30).map(|at| format!("w{at}")).collect();
    let mut all = vec!["heading"];
    all.extend(rows.iter().map(String::as_str));
    all.push("collapse");
    chat.says("m10", &all);
    chat.says("m11", &["r11"]);
    chat.rest();
    chat.scroll(-100.);
    assert_eq!(chat.at("collapse"), 400.);
    // Its control goes with what it closed: the heading takes its place.
    chat.column.touched(Some(450.));
    chat.opens("m10", &["heading"]);
    chat.rest();
    assert_eq!(chat.at("heading"), 400.);
}

#[test]
fn a_press_that_opens_nothing_keeps_following() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.column.touched(Some(100.));
    chat.rest();
    chat.says("m20", &["r20"]);
    chat.rest();
    assert_eq!(chat.at("r20"), 400.);
    assert!(chat.follows());
}

#[test]
fn what_a_reply_brings_just_after_a_press_is_followed_still() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.says("m20", &["r20"]);
    chat.rest();
    chat.column.touched(Some(100.));
    chat.comes("m20", &["r20", "call1"]);
    chat.rest();
    assert_eq!(chat.at("call1"), 400.);
    assert!(chat.follows());
    // What the reader opens is theirs, as before.
    chat.column.touched(Some(100.));
    chat.opens("m20", &["r20", "call1", "opened"]);
    chat.rest();
    assert_eq!(chat.at("call1"), 400.);
    assert!(!chat.follows());
}

/// A running reply has its chat on the way to its end nearly all the time.
fn on_its_way() -> Chat {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.says("m20", &["r20"]);
    chat.rest();
    chat.comes("m20", &["r20", "call1", "call2"]);
    chat.frames(40);
    assert!(chat.column.is_moving() && chat.left() > 100.);
    chat
}

#[test]
fn a_press_holds_a_chat_on_the_way_to_its_end_until_it_is_let_go_of() {
    let mut chat = on_its_way();
    let first = chat.shows()[0].clone();
    chat.column.press(250.);
    for _ in 0..40 {
        chat.frame();
    }
    assert_eq!(
        chat.shows()[0],
        first,
        "a press meets what it was meant for"
    );
    assert!(
        !chat.column.is_moving(),
        "no frame is drawn for it meanwhile"
    );
    // What comes meanwhile moves nothing either.
    chat.comes("m20", &["r20", "call1", "call2", "call3"]);
    chat.frame();
    assert_eq!(chat.shows()[0], first);
    chat.column.touched(Some(250.));
    assert!(chat.column.let_go() && chat.follows());
    chat.rest();
    assert_eq!(chat.at("call3"), 400.);
    // At its end there is nothing to go on with, nor where nothing was pressed.
    chat.column.press(250.);
    assert!(!chat.column.let_go() && !chat.column.let_go());
    assert!(chat.follows());
}

#[test]
fn what_comes_to_a_chat_that_is_pressed_waits_until_it_is_let_go_of() {
    for follows in [Follows::End, Follows::AtOnce] {
        let mut chat = Chat::new(20);
        chat.column.follow_as(follows);
        chat.live = true;
        chat.column.press(250.);
        chat.comes("m20", &["r20", "call1"]);
        for _ in 0..20 {
            chat.frame();
        }
        assert_eq!(chat.at("r19"), 400., "{follows:?}");
        assert!(chat.column.let_go());
        chat.rest();
        assert_eq!(chat.at("call1"), 400., "{follows:?}");
        assert!(chat.follows());
    }
}

/// So does the scrollbar's thumb, which goes where its reader takes it.
#[test]
fn a_thumb_that_is_held_still_leaves_the_chat_following() {
    let mut chat = on_its_way();
    let first = chat.shows()[0].clone();
    chat.column.start_drag();
    chat.column.scroll_to(chat.column.past());
    chat.frame();
    chat.comes("m20", &["r20", "call1", "call2", "call3"]);
    chat.frame();
    assert_eq!(chat.shows()[0], first);
    chat.column.end_drag();
    chat.rest();
    assert_eq!(chat.at("call3"), 400.);
    // As it does where its button came up and the scrollbar did not hear of it.
    chat.column.start_drag();
    chat.comes("m20", &["r20", "call1", "call2", "call3", "call4"]);
    chat.frame();
    assert!(chat.column.let_go());
    chat.rest();
    assert_eq!(chat.at("call4"), 400.);
    // Taken up, it leaves the end.
    chat.column.start_drag();
    chat.column.scroll_to(chat.column.past() - 40.);
    chat.frame();
    chat.column.end_drag();
    assert!(!chat.follows());
}

/// The end rests on a whole pixel of the display, and so up to one lower than the thumb's bottom is.
#[test]
fn the_thumb_at_its_bottom_has_the_chat_at_its_end_however_long_it_is_held_there() {
    let mut chat = Chat::new(20);
    chat.column.lay_out_whole(true);
    chat.turns_out("r3", 100.4);
    chat.rest();
    chat.column.start_drag();
    let most = chat.column.length() - VIEW;
    chat.column.scroll_to(most - 40.);
    chat.frame();
    assert!(!chat.follows());
    // It tells of its place each time the pointer moves, wherever beside it that is.
    for _ in 0..3 {
        chat.column.scroll_to(most);
        chat.frame();
        assert!(chat.follows());
    }
    chat.column.end_drag();
    assert!(chat.follows() && !chat.column.is_moving());
}

/// Which way that goes is for the thumb to say, and not for where its place comes to lie as more comes below, or
/// something gives way above.
#[test]
fn a_thumb_that_is_pulled_up_leaves_the_end_though_more_came_below() {
    let rows: Vec<String> = (0..12).map(|at| format!("call{at}")).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    for (count, by, follows) in [(12, -20., false), (12, 20., true), (2, 20., true)] {
        let mut chat = Chat::new(10);
        chat.live = true;
        chat.column.lay_out_whole(true);
        chat.comes("m10", &rows[..6]);
        chat.frames(40);
        assert!(chat.column.is_moving());
        chat.column.start_drag();
        chat.comes("m10", &rows[..count]);
        chat.frame();
        let before = chat.column.past();
        chat.column.scroll_to(before + by);
        chat.frame();
        assert_eq!(chat.follows(), follows, "{by} with {count} rows");
    }
}

#[test]
fn the_wheel_turned_down_on_the_way_to_the_end_only_hastens_it() {
    let mut chat = on_its_way();
    let left = chat.left();
    for _ in 0..5 {
        chat.scroll(4.);
        assert!(chat.follows());
    }
    assert!(
        (chat.left() - (left - 20.)).abs() < 0.01,
        "as far as it turned"
    );
    chat.rest();
    assert_eq!(chat.at("call2"), 400.);
}

/// Whoever scrolls has its place in 32 bits. Far down a chat that is a hair above where it stands as often as
/// it is one below.
#[test]
fn a_scroll_that_sets_out_from_a_hair_above_is_no_step_up() {
    let mut chat = Chat::new(700);
    chat.live = true;
    chat.column.lay_out_whole(true);
    chat.comes("m700", &["r700", "call1", "call2", "call3"]);
    chat.frames(40);
    let mut above = 0;
    for _ in 0..40 {
        chat.frames(3);
        let past = chat.column.past();
        let place = f64::from(past as f32);
        above += usize::from(place < past);
        chat.column.asks_down(chat.now());
        chat.column.scroll_to(place);
        chat.frame();
        assert!(chat.follows(), "from {place} at {past}");
    }
    assert!(above > 5, "{above}");
    chat.column.turns_up();
    chat.column.scroll_to(chat.column.past() - 0.2);
    chat.frame();
    assert!(!chat.follows(), "as little as anybody goes is one");
}

/// Where the chat goes a page at a time, one that was turned by hand stays as long as any.
#[test]
fn a_page_that_was_turned_by_hand_stays_a_while_too() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.column.follow_as(Follows::Page);
    let rows: Vec<String> = (0..12).map(|at| format!("call{at}")).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    chat.comes("m20", &rows);
    chat.rest();
    assert_eq!(chat.at("r19"), 400., "it stays a while");
    chat.scroll(100.);
    assert!(chat.follows() && !chat.column.is_moving());
    chat.ms += 11_000;
    chat.rest();
    assert_eq!(chat.at("r19"), 300.);
    chat.ms += 2_000;
    chat.rest();
    let turned = 300. - VIEW * 0.64;
    assert!((chat.at("r19") - turned).abs() < 1., "{}", chat.at("r19"));
    // By one page, and the next one after its time.
    chat.ms += 11_000;
    chat.rest();
    assert!((chat.at("r19") - turned).abs() < 1.);
}

/// Once a reply is done there is nothing more to wait for with a page.
#[test]
fn a_reply_that_ends_while_a_page_turns_shows_to_its_end() {
    for sends in [false, true] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.column.follow_as(Follows::Page);
        let rows: Vec<String> = (0..12).map(|at| format!("call{at}")).collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        chat.comes("m20", &rows);
        chat.rest();
        chat.ms += 13_000;
        chat.frames(40);
        assert!(chat.column.is_moving() && chat.left() > VIEW);
        match sends {
            true => chat.column.ride_to_end(),
            false => chat.live = false,
        }
        chat.rest();
        assert!(chat.left().abs() < 0.01, "{} with {sends}", chat.left());
        assert!(chat.follows());
    }
}

/// The end of a page rests on a whole pixel of the display, up to one lower than its view ends.
#[test]
fn a_chat_at_its_end_asks_for_no_frame_on_any_display() {
    for scale in [1., 1.25, 1.5, 1.75] {
        for tenth in 0..10 {
            let mut chat = Chat::new(20);
            (chat.scale, chat.view) = (scale, VIEW + f64::from(tenth) / 10.);
            chat.live = true;
            chat.column.lay_out_whole(true);
            chat.high("call1", 33.3);
            chat.comes("m20", &["r20", "call1"]);
            chat.rest();
            chat.frame();
            assert!(chat.follows() && !chat.column.is_moving());
            assert!(chat.left().abs() < 1., "{}", chat.left());
        }
    }
}

/// Neither what is new, nor what gives way above it, is what was pressed a moment before: what a reply shows
/// comes a few seconds later, and its result later still.
#[test]
fn what_comes_after_a_press_is_not_what_it_opened() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.says("m20", &["r20", "call1", "call2", "call3"]);
    chat.rest();
    // At rest nothing is drawn, so that what comes next is the first frame after the press.
    chat.column.press(450.);
    chat.column.touched(Some(450.));
    chat.column.let_go();
    chat.comes("m20", &["r20", "call1", "call2", "call3", "call4"]);
    chat.rest();
    assert_eq!(chat.at("call4"), 400.);
    assert!(chat.follows());
    chat.column.press(450.);
    chat.column.touched(Some(450.));
    chat.column.let_go();
    // The step that was pressed gets its result, and one beside it turns out higher.
    chat.turns_out("call4", 160.);
    chat.high("call3", 130.);
    chat.rest();
    assert_eq!(chat.at("call4"), VIEW - 160.);
    assert!(chat.follows());
}

/// What one closes on the way to the end takes nothing of it out of sight, and what one opens does.
#[test]
fn on_the_way_to_the_end_what_is_opened_is_read_and_what_is_closed_is_not() {
    let mut chat = on_its_way();
    let (row, at) = chat.shows()[2].clone();
    chat.column.press(at + 1.);
    chat.column.touched(Some(at + 1.));
    chat.column.let_go();
    chat.becomes(&row, 70.);
    chat.frame();
    assert_eq!(chat.at(&row), at, "what was pressed stays where it is");
    assert!(
        chat.follows() && chat.column.is_moving(),
        "and it goes on from there"
    );
    chat.rest();
    assert_eq!(chat.at("call2"), 400.);
    // The same while the reply writes on.
    let mut chat = on_its_way();
    chat.column.press(at + 1.);
    chat.column.touched(Some(at + 1.));
    chat.column.let_go();
    chat.becomes(&row, 140.);
    chat.frame();
    chat.comes("m20", &["r20", "call1", "call2", "call3"]);
    chat.rest();
    assert_eq!(chat.at(&row), at);
    assert!(!chat.follows());
}

#[test]
fn a_text_longer_than_the_view_shows_from_where_it_begins_and_then_as_its_reader_goes() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.comes("m20", &["said"]);
    for height in [200., 380., 520., 900.] {
        chat.writes("said", height);
        chat.rest();
        let top = if height < 440. { VIEW - height } else { BEGINS };
        assert_eq!(chat.at("said"), top, "{height}");
        assert!(chat.follows());
    }
    // Going down within it is reading on, and at its end one reads it as it is written.
    chat.ms += 1000;
    chat.frame();
    chat.scroll(100.);
    assert!(!chat.follows());
    chat.writes("said", 950.);
    chat.rest();
    assert_eq!(chat.at("said"), BEGINS - 100.);
    chat.scroll(2000.);
    assert!(chat.follows());
    for height in [1000., 1300.] {
        chat.writes("said", height);
        chat.rest();
        assert_eq!(chat.at("said"), VIEW - height);
        assert!(chat.follows());
    }
    // What is said next shows from where it begins again.
    chat.comes("m20", &["said", "call1", "more"]);
    chat.writes("more", 700.);
    chat.rest();
    assert_eq!(chat.at("more"), BEGINS);
}

/// Under a text that is written stands a line that says so. The chat goes along with the text until that begins
/// at the top of the view, and no further, however slowly it comes and whatever comes after it.
#[test]
fn a_text_that_outgrows_the_view_is_shown_from_where_it_begins_as_it_is_written() {
    for (under, wait) in [(30., 40), (60., 40), (60., 200), (80., 40)] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.high("now", under);
        chat.comes("m20", &["r20", "call1", "said", "now"]);
        let mut seen = f64::MAX;
        for lines in 1..60 {
            chat.writes("said", 24. * f64::from(lines));
            chat.frames(wait);
            assert!(chat.follows());
            if chat.shows().iter().any(|(row, _)| row == "said") {
                seen = seen.min(chat.at("said"));
            }
        }
        chat.rest();
        // As far as the line below it is no higher than it is taken for.
        let begins = BEGINS - (under - UNDER).max(0.);
        assert!(seen >= begins - 0.7, "it came to {seen} over {under}");
        assert_eq!(chat.at("said"), seen);
        assert!(chat.left() > 800., "it stays there");
        chat.comes("m20", &["r20", "call1", "said", "call2", "call3", "now"]);
        chat.rest();
        assert_eq!(
            chat.at("said"),
            seen,
            "with what comes after it out of sight"
        );
    }
}

/// What gives way above it as it outgrows the view takes its beginning out of sight. Nobody read on for that.
#[test]
fn a_text_whose_beginning_was_moved_out_of_sight_is_not_passed() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("call1", 200.);
    chat.high("now", 60.);
    chat.comes("m20", &["r20", "call1", "said", "now"]);
    chat.writes("said", 410.);
    chat.rest();
    assert_eq!(chat.at("said"), 30.);
    chat.turns_out("call1", 150.);
    chat.writes("said", 1200.);
    chat.rest();
    assert!(chat.at("said") > -30., "{}", chat.at("said"));
    assert!(chat.follows() && chat.left() > 600.);
}

/// One it stays at is read from there, whatever becomes of the rows above that.
#[test]
fn a_text_that_is_shown_from_where_it_begins_keeps_its_place() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("thought", 240.);
    chat.high("now", 60.);
    chat.comes("m20", &["r20", "thought", "said", "now"]);
    chat.writes("said", 1200.);
    chat.rest();
    assert_eq!(chat.at("said"), BEGINS);
    // A wider view takes fewer lines for all of it.
    chat.width = 1000.;
    chat.high("thought", 180.);
    chat.high("said", 1000.);
    chat.rest();
    assert_eq!(chat.at("said"), BEGINS);
    chat.turns_out("thought", 100.);
    chat.rest();
    assert_eq!(chat.at("said"), BEGINS);
    chat.comes("m20", &["r20", "folded", "said", "now"]);
    chat.rest();
    assert_eq!(chat.at("said"), BEGINS);
    assert!(chat.follows() && chat.left() > 400.);
}

/// A message box that grows takes the end along, and what is said there with it: that is followed as it goes on,
/// also where more of it comes at the same moment. A text that is read from its beginning stays with that.
#[test]
fn a_text_whose_end_shows_in_a_lower_view_is_followed() {
    for at_once in [false, true] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.high("now", 60.);
        chat.comes("m20", &["r20", "said", "now"]);
        chat.writes("said", 400.);
        chat.rest();
        assert_eq!(chat.at("said"), 40.);
        chat.view = 300.;
        if !at_once {
            chat.rest();
            assert_eq!(chat.at("said"), -160.);
        }
        for high in [500., 900.] {
            chat.writes("said", high);
            chat.rest();
            assert!(chat.left().abs() < 0.01, "{} at {high}", chat.left());
        }
    }
}

#[test]
fn a_message_box_that_grows_leaves_a_text_that_is_read_from_its_beginning() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("now", 60.);
    chat.comes("m20", &["r20", "said", "now"]);
    // Whether its end lies just below the view or far.
    for high in [430., 900.] {
        chat.writes("said", high);
        chat.rest();
        for view in [440., 300., 420., VIEW] {
            chat.view = view;
            chat.frame();
            assert_eq!(chat.at("said"), BEGINS, "{high} in {view}");
            chat.rest();
            assert_eq!(chat.at("said"), BEGINS, "{high} in {view}");
            assert!(chat.follows());
        }
    }
    // One that shows whole in a higher view is gone along with.
    chat.view = 1000.;
    chat.rest();
    assert!(chat.left().abs() < 0.01 && chat.at("said") > BEGINS);
}

/// Nor does one that shrinks bring such a text back, where its first line was moved out of sight.
#[test]
fn a_message_box_that_shrinks_leaves_a_text_whose_first_line_is_gone() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.view = 300.;
    chat.high("call1", 200.);
    chat.comes("m20", &["r20", "call1", "said", "more"]);
    chat.writes("said", 24.);
    chat.writes("more", 900.);
    chat.rest();
    assert_eq!(chat.at("said"), BEGINS);
    chat.column.touched(Some(1.));
    chat.told("m20").opened += 1;
    chat.becomes("call1", 140.);
    chat.rest();
    assert_eq!(chat.at("more"), -12.);
    chat.view = VIEW;
    chat.frame();
    assert_eq!(chat.at("more"), -12.);
    chat.rest();
    assert_eq!(chat.at("more"), -12.);
    assert!(chat.follows());
}

/// What the chat went past by itself, for more was done after it, is no text it stays with once that ended.
#[test]
fn a_reply_that_ends_has_its_chat_go_on_past_what_was_said_before() {
    let mut chat = Chat::new(20);
    chat.live = true;
    let steps: Vec<String> = (0..9).map(|at| format!("call{at}")).collect();
    let steps = steps.iter().map(String::as_str);
    let rows: Vec<&str> = ["r20", "said"].into_iter().chain(steps).collect();
    chat.comes("m20", &rows[..5]);
    chat.writes("said", 100.);
    chat.rest();
    assert!(chat.at("said") > 0.);
    chat.comes("m20", &rows);
    // On its way, with the first words of it out of sight by now.
    let is_past = |(row, y): &(String, f64)| row == "said" && *y < -20.;
    for _ in 0..2000 {
        if chat.shows().iter().any(is_past) {
            break;
        }
        chat.frame();
    }
    assert!(chat.at("said") < -20. && chat.column.is_moving());
    chat.live = false;
    chat.comes("m20", &[&rows[..], &["card1", "card2"]].concat());
    chat.rest();
    assert!(chat.left().abs() < 0.01, "{}", chat.left());
}

/// A chat whose reply runs, after `steps` steps, at its end. What it does now stands below them.
fn at_work(steps: usize, follows: Follows) -> (Chat, Vec<String>) {
    at_work_after(20, steps, follows)
}

/// The same after `count` messages.
fn at_work_after(count: usize, steps: usize, follows: Follows) -> (Chat, Vec<String>) {
    let mut chat = Chat::new(count);
    chat.column.follow_as(follows);
    chat.live = true;
    for (row, high) in [("who", 40.), ("history", 26.), ("now", 50.), ("after", 44.)] {
        chat.high(row, high);
    }
    let mut rows = vec!["who".to_owned()];
    rows.extend((0..steps).map(|at| format!("step{at}")));
    chat.runs(&rows, &["now"]);
    chat.rest();
    (chat, rows)
}

impl Chat {
    /// The running reply has these rows, then `more`.
    fn runs(&mut self, rows: &[String], more: &[&str]) {
        let rows = rows.iter().map(String::as_str);
        let rows: Vec<&str> = rows.chain(more.iter().copied()).collect();
        self.comes("m20", &rows);
    }

    /// The reply writes a text `high`, a line at a time, each `wait` frames after the one before: a comment
    /// among its work until that is over.
    fn writes_last(&mut self, rows: &[String], high: f64, wait: usize) {
        self.texts.insert("said".into(), "text".into());
        self.runs(rows, &["said", "now"]);
        for line in 1..=(high / 24.) as usize {
            self.writes("said", 24. * line as f64);
            self.frames(wait);
        }
    }

    /// That text is the answer, a row for each of its blocks.
    const ANSWER: [&str; 3] = ["answer0", "answer1", "answer2"];

    fn answers(&mut self, high: f64) {
        self.texts.insert("answer0".into(), "text".into());
        for row in Self::ANSWER {
            self.words.insert(row.into());
            self.high(row, high / 3.);
        }
    }

    /// The reply ends: its work folds to a line, below which its answer stands, and then `more`.
    fn ends(&mut self, high: f64, more: &[&str]) {
        self.answers(high);
        self.answers.insert("answer0".into());
        self.live = false;
        self.comes(
            "m20",
            &[&["who", "history"], &Self::ANSWER[..], more].concat(),
        );
    }

    /// Something comes by itself after the last message, as a reply to a report of its background work does.
    fn begins_another(&mut self) {
        self.live = true;
        self.says("m21", &["report"]);
        self.says("m22", &["who2", "more1", "more2", "more3"]);
    }
}

/// As a reply ends its work folds, and its answer is read from its beginning: that is gone to, from where its
/// words stood as they were written, whether or not a frame showed them as the answer before the work folded.
#[test]
fn as_a_reply_ends_its_answer_shows_from_where_it_begins() {
    for (steps, high, wait) in [(2, 1200., 40), (30, 1200., 40), (9, 1200., 2), (9, 700., 1)] {
        for apart in [false, true] {
            let (mut chat, rows) = at_work(steps, Follows::End);
            chat.writes_last(&rows, high, wait);
            let written = chat.at("said");
            chat.answers(high + 60.);
            if apart {
                let answer = [&Chat::ANSWER[..], &["now"]].concat();
                chat.runs(&rows, &answer);
                chat.frame();
            }
            chat.ends(high + 60., &["card", "after"]);
            chat.frame();
            let mut places = vec![written, chat.at("answer0")];
            assert!(
                (places[1] - places[0]).abs() < 5.,
                "{places:?}, apart {apart}"
            );
            while chat.column.is_moving() {
                chat.frame();
                places.push(chat.at("answer0"));
            }
            assert!(
                places.is_sorted_by(|a, b| a >= b),
                "it never turns: {places:?}"
            );
            assert_eq!(chat.at("answer0"), BEGINS, "{steps} steps, {high} high");
            assert!(chat.left() > 100., "it goes on below");
        }
    }
}

/// What nobody has seen yet comes to stand where the reply ended, or higher where that is far down.
#[test]
fn an_answer_that_was_never_seen_shows_from_where_it_begins() {
    for steps in [0, 1, 4, 30] {
        let (mut chat, _) = at_work(steps, Follows::End);
        // The end of the last row lies in the view by this much.
        chat.column.set_pads([0., 28.]);
        chat.rest();
        chat.ends(1200., &["after"]);
        chat.frame();
        let first = chat.at("answer0");
        assert!(
            first > 200. && first <= VIEW * LOWEST,
            "{first} after {steps}"
        );
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS);
    }
    // Nor one of a reply that came and ended before a frame showed anything of it.
    let mut chat = Chat::new(20);
    chat.says("m20", &["mine"]);
    chat.answers.insert("answer0".into());
    chat.answers(1200.);
    chat.says("m21", &["who", "answer0", "answer1", "answer2", "after"]);
    chat.rest();
    assert_eq!(chat.at("answer0"), BEGINS);
    assert!(!chat.follows());
}

/// With little of the chat above it the answer comes up into its place slowly, as whatever its work leaves
/// without a stand does.
#[test]
fn an_answer_with_little_above_it_comes_up_slowly() {
    for shown in [true, false] {
        let (mut chat, rows) = at_work_after(1, 9, Follows::End);
        if shown {
            chat.writes_last(&rows, 700., 1);
        }
        let from = if shown {
            chat.at("said")
        } else {
            VIEW * LOWEST
        };
        assert!(from > 200., "{from}");
        chat.ends(1200., &["after"]);
        let mut places = vec![from];
        chat.frame();
        places.push(chat.at("answer0"));
        while chat.column.is_moving() {
            chat.frame();
            places.push(chat.at("answer0"));
        }
        let steps = places.windows(2).map(|own| own[0] - own[1]);
        let most = steps.clone().fold(0., f64::max);
        assert!(
            most < 12. && steps.clone().all(|by| by > -0.01),
            "{places:?}"
        );
        assert_eq!(chat.at("answer0"), BEGINS);
    }
}

/// One that the view shows whole is not moved up any further than that takes.
#[test]
fn an_answer_that_shows_whole_stays_at_the_end() {
    for (steps, shown) in [(2, true), (30, true), (2, false), (30, false)] {
        let (mut chat, rows) = at_work(steps, Follows::End);
        if shown {
            chat.writes_last(&rows, 240., 20);
            chat.rest();
        }
        chat.ends(240., &["after"]);
        chat.rest();
        let first = chat.at("answer0");
        assert!(
            (BEGINS..=VIEW - 284.).contains(&first),
            "{first} with {steps}"
        );
        assert!(chat.follows() && !chat.column.offers_end());
        let place = chat.column.place();
        let is_end = place.as_ref().is_none_or(|place| place.follows);
        assert!(is_end, "it is left at its end: {place:?}");
        // The chat goes on from there as ever, also where a button was down in it meanwhile.
        chat.column.press(250.);
        chat.frame();
        assert!(!chat.column.let_go());
        chat.begins_another();
        chat.rest();
        assert_eq!(chat.at("more3"), 400.);
    }
    for steps in [2, 30] {
        let (mut chat, _) = at_work(steps, Follows::End);
        chat.column.press(250.);
        chat.ends(240., &["after"]);
        chat.frames(20);
        chat.column.let_go();
        chat.begins_another();
        chat.rest();
        assert_eq!(chat.at("more3"), 400., "after {steps}");
    }
    // Nor one that does with less below it.
    let (mut chat, _) = at_work(5, Follows::End);
    chat.ends(400., &["card", "after"]);
    chat.rest();
    assert_eq!(chat.at("answer0"), BEGINS);
}

/// From there on it is read. What comes after it moves nothing, and a way to the end is offered.
#[test]
fn an_answer_that_is_read_stays_whatever_comes_after_it() {
    for rests in [true, false] {
        let (mut chat, rows) = at_work(9, Follows::End);
        chat.writes_last(&rows, 1200., 2);
        chat.ends(1200., &["after"]);
        match rests {
            true => chat.rest(),
            false => chat.frames(3),
        }
        assert_eq!(chat.column.is_moving(), !rests);
        chat.begins_another();
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS, "at rest before: {rests}");
        assert!(!chat.follows() && chat.column.offers_end());
        chat.view = 400.;
        chat.rest();
        chat.view = 520.;
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS);
        // What its reader sends comes into view, and so does the end as they ask for it.
        chat.column.ride_to_end();
        chat.rest();
        assert!(chat.left().abs() < 0.01 && chat.follows());
    }
}

/// What a reply came to is gone to first, though the next one comes to its end meanwhile.
#[test]
fn the_first_of_two_answers_is_gone_to() {
    for whole in [false, true] {
        for frames in [3, 0] {
            let (mut chat, rows) = at_work(9, Follows::End);
            chat.column.lay_out_whole(whole);
            chat.writes_last(&rows, 700., 1);
            chat.ends(1200., &["after"]);
            chat.frames(frames);
            assert!(chat.column.is_moving());
            chat.answers.insert("other".into());
            chat.high("other", 900.);
            chat.says("m21", &["report"]);
            chat.says("m22", &["who2", "other", "after2"]);
            chat.rest();
            assert_eq!(chat.at("answer0"), BEGINS, "whole {whole}, after {frames}");
        }
    }
}

/// What stands over the message box can go as the reply ends, which gives the view its room.
#[test]
fn an_answer_stands_where_it_did_in_a_view_that_grows_as_well() {
    for view in [470., 530.] {
        let (mut chat, rows) = at_work(9, Follows::End);
        chat.writes_last(&rows, 240., 20);
        chat.rest();
        let written = chat.at("said");
        chat.view = view;
        chat.high("card", 400.);
        chat.ends(240., &["card", "after"]);
        chat.frame();
        let moved = written - chat.at("answer0");
        assert!((0. ..4.).contains(&moved), "{moved} in {view}");
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS);
    }
}

/// The next message and its reply can come with the end of the one before, as a queued one does, and all of it
/// between two frames. What that came to is gone to all the same, unless it shows whole.
#[test]
fn an_answer_is_gone_to_though_another_reply_began_since() {
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        for shown in [true, false] {
            let (mut chat, rows) = at_work(9, follows);
            chat.column.ride_to_end();
            chat.rest();
            if shown {
                chat.writes_last(&rows, 240., 20);
                chat.rest();
            }
            chat.ends(1200., &["after"]);
            chat.begins_another();
            chat.rest();
            assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}, seen {shown}");
            assert!(!chat.follows() && chat.column.offers_end());
        }
    }
    for follows in [Follows::End, Follows::AtOnce] {
        let (mut chat, _) = at_work(9, follows);
        // Rows nobody measured yet are no reason to take it for longer or shorter than it is.
        chat.ends(240., &["after"]);
        chat.begins_another();
        chat.rest();
        assert_eq!(chat.at("more3"), 400., "{follows:?}");
        assert!(chat.follows());
    }
    // A window that drew no frame meanwhile has more of them: the first that is longer than the view is gone to.
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        let (mut chat, _) = at_work(3, follows);
        chat.column.ride_to_end();
        chat.rest();
        chat.answers.insert("short".into());
        chat.says("m20", &["who", "history", "short", "after"]);
        chat.answers(1200.);
        chat.answers.insert("answer0".into());
        chat.says("m21", &["asks"]);
        chat.says("m22", &[&["who2"], &Chat::ANSWER[..]].concat());
        chat.says("m23", &["asks2"]);
        chat.says("m24", &["who3", "more1", "more2", "more3", "more4"]);
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}");
        assert!(!chat.follows());
    }
    // One that something above takes out of sight right then is found there too.
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        let (mut chat, _) = at_work(1, follows);
        chat.column.ride_to_end();
        chat.rest();
        chat.turns_out("r17", 700.);
        chat.answers(1200.);
        chat.answers.insert("answer0".into());
        let rows = [&["who", "history"], &Chat::ANSWER[..], &["after"]].concat();
        chat.messages[20].1 = rows.into_iter().map(String::from).collect();
        chat.late.insert("m20".into());
        chat.begins_another();
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}");
    }
    // Two of them in one go, whose rows nobody has measured yet.
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        let (mut chat, _) = at_work(3, follows);
        chat.column.ride_to_end();
        chat.rest();
        chat.answers.extend(["first0", "answer0"].map(String::from));
        chat.answers(1200.);
        for row in ["first0", "first1"] {
            chat.words.insert(row.into());
            chat.high(row, 300.);
        }
        chat.says("m20", &["who", "history", "first0", "first1", "after"]);
        chat.says("m21", &["asks"]);
        chat.says("m22", &[&["who2"], &Chat::ANSWER[..]].concat());
        chat.rest();
        assert_eq!(chat.at("first0"), BEGINS, "{follows:?}");
    }
    // Nor does a page that was turning take the chat past where it begins.
    let (mut chat, _) = at_work(12, Follows::Page);
    chat.ms += 13_000;
    chat.frames(4);
    assert!(chat.column.is_moving() && chat.left() > VIEW);
    chat.ends(1200., &["after"]);
    chat.begins_another();
    chat.rest();
    assert_eq!(chat.at("answer0"), BEGINS);
    // Nor does it matter whether it was in sight: the chat goes on to it past what is above.
    let (mut chat, _) = at_work(9, Follows::End);
    chat.high("mine", 900.);
    chat.says("m21", &["mine"]);
    chat.says("m22", &["who2", "now"]);
    chat.frame();
    chat.answers(1200.);
    chat.answers.insert("answer0".into());
    let rows = ["who2", "answer0", "answer1", "answer2"];
    chat.messages[22].1 = rows.map(String::from).to_vec();
    chat.late.insert("m22".into());
    let before = chat.at("mine");
    chat.frame();
    assert!((0. ..4.).contains(&(before - chat.at("mine"))));
    chat.says("m23", &["report"]);
    chat.says("m24", &["who3", "more1", "more2", "more3"]);
    chat.rest();
    assert_eq!(chat.at("answer0"), BEGINS);
    assert!(!chat.follows());
}

/// What its work showed last follows the answer from then on, as a picture does that was sent right before it. The
/// chat hangs on that as the work folds, and goes to the answer above it all the same.
#[test]
fn an_answer_is_gone_to_above_what_its_work_showed_last() {
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        for (frames, high) in [
            (0, 300.),
            (3, 300.),
            (400, 300.),
            (0, 900.),
            (3, 900.),
            (400, 900.),
        ] {
            let (mut chat, rows) = at_work(9, follows);
            chat.column.ride_to_end();
            chat.rest();
            chat.high("sent", high);
            chat.runs(&rows, &["sent", "now"]);
            chat.frames(frames);
            chat.ends(1200., &["sent", "after"]);
            chat.rest();
            assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}, {frames}, {high}");
        }
    }
}

/// A reply that failed can have given way to another by the next frame, and that to the next message.
#[test]
fn an_answer_that_took_the_place_of_another_is_gone_to() {
    for more in [false, true] {
        let (mut chat, _) = at_work(3, Follows::End);
        chat.live = false;
        chat.rest();
        chat.messages.pop();
        chat.answers(1200.);
        chat.answers.insert("answer0".into());
        chat.says("again", &[&["who"], &Chat::ANSWER[..]].concat());
        if more {
            chat.begins_another();
        }
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS, "more came: {more}");
    }
}

/// Its answer can be there before any frame showed what was sent, as in a window put away right after that. It is
/// read by nobody yet, as is the end of a reply whose reader asked for it.
#[test]
fn an_answer_to_what_was_just_sent_is_gone_to() {
    for follows in [Follows::End, Follows::AtOnce] {
        let mut chat = Chat::new(20);
        chat.column.follow_as(follows);
        chat.column.ride_to_end();
        chat.answers(1200.);
        chat.answers.insert("answer0".into());
        chat.says("m20", &["mine"]);
        chat.says("m21", &[&["who"], &Chat::ANSWER[..]].concat());
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}");
        // The end that was asked for is that of the reply that was there.
        let (mut chat, _) = at_work(9, follows);
        chat.column.ride_to_end();
        chat.ends(1200., &["after"]);
        chat.rest();
        assert!(chat.follows() && chat.left().abs() < 0.01, "{follows:?}");
        // One that ended while they were further up is passed as they send something.
        let (mut chat, _) = at_work(9, follows);
        chat.scroll(-1500.);
        chat.ends(1200., &["after"]);
        chat.column.ride_to_end();
        chat.says("m21", &["mine"]);
        chat.says("m22", &["who2", "now"]);
        chat.rest();
        assert!(chat.follows() && chat.left().abs() < 0.01, "{follows:?}");
    }
    // What it is answered with on the way there shows from where it begins, as it is written too.
    let (mut chat, _) = at_work(9, Follows::End);
    chat.scroll(-1500.);
    chat.column.ride_to_end();
    chat.says("m21", &["mine"]);
    chat.words.insert("long".into());
    chat.texts.insert("long".into(), "long".into());
    chat.high("long", 900.);
    chat.says("m22", &["who2", "long", "now"]);
    chat.rest();
    assert_eq!(chat.at("long"), BEGINS);
}

/// Whoever turns up before the frame in which the reply ends goes on from where they were.
#[test]
fn an_answer_is_none_for_whoever_just_turned_up() {
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        let (mut chat, _) = at_work(1, follows);
        chat.column.ride_to_end();
        chat.rest();
        let read = chat.at("r19");
        chat.column.turns_up();
        chat.column.scroll_to(chat.column.past() - 28.);
        chat.ends(1200., &["after"]);
        chat.rest();
        assert!((chat.at("r19") - read - 28.).abs() < 0.01, "{follows:?}");
        assert!(!chat.follows());
    }
}

/// What shows whole may turn out higher yet, as a picture in it does once that is there. It shows from where it
/// begins then as well, unless its reader went on since.
#[test]
fn an_answer_that_turns_out_longer_shows_from_where_it_begins() {
    let does = |chat: &mut Chat, what: &str| match what {
        "ask for the end" => chat.column.ride_to_end(),
        "turn the wheel at the end" => chat.scroll(60.),
        "send" => {
            chat.column.ride_to_end();
            chat.begins_another();
        }
        _ => {}
    };
    let all = [
        "nothing",
        "ask for the end",
        "turn the wheel at the end",
        "send",
    ];
    for follows in [Follows::End, Follows::AtOnce] {
        for what in all {
            let (mut chat, rows) = at_work(9, follows);
            chat.writes_last(&rows, 240., 20);
            chat.ends(240., &["after"]);
            chat.rest();
            chat.frames(100);
            assert!(chat.follows() && chat.left().abs() < 0.01);
            does(&mut chat, what);
            chat.rest();
            chat.turns_out("answer2", 1000.);
            chat.rest();
            let shows = chat.shows();
            let begins = shows
                .iter()
                .any(|(row, y)| row == "answer0" && *y == BEGINS);
            // A long text shows from its beginning anyway, unless the chat goes at once.
            let text = follows == Follows::End && what == "turn the wheel at the end";
            assert_eq!(
                begins,
                what == "nothing" || text,
                "{follows:?}, {what}: {shows:?}"
            );
            assert!(begins || chat.left().abs() < 0.01, "{follows:?}, {what}");
            assert_eq!(chat.follows(), what != "nothing");
        }
    }
}

/// The words among the work that stays open above are no text the chat goes along with any more.
#[test]
fn the_words_above_what_a_reply_came_to_are_passed() {
    let (mut chat, rows) = at_work(1, Follows::End);
    chat.writes_last(&rows, 72., 20);
    chat.rest();
    let ends = |chat: &mut Chat| {
        chat.answers.insert("card".into());
        chat.live = false;
        chat.runs(&rows, &["said", "card", "after"]);
        chat.rest();
        assert!(chat.at("said") > BEGINS && chat.left().abs() < 0.01);
    };
    ends(&mut chat);
    // Its reader is at the end, which a picture that comes to its size moves down.
    chat.scroll(60.);
    chat.turns_out("card", 900.);
    chat.rest();
    assert!(
        chat.follows() && chat.left().abs() < 0.01,
        "{}",
        chat.left()
    );
}

/// A step down right after the chat came there is one in the answer: the end that showed until then is none its
/// reader was going to.
#[test]
fn a_small_step_down_from_where_an_answer_begins_goes_no_further() {
    for follows in [Follows::End, Follows::AtOnce] {
        for (first, steps) in [(true, 9), (false, 9), (true, 1), (false, 1)] {
            let (mut chat, rows) = at_work(steps, follows);
            if steps > 1 {
                chat.writes_last(&rows, 1200., 1);
            }
            // Its reader was turning the wheel already.
            if first {
                chat.column.asks_down(chat.now());
            }
            chat.ends(1200., &[]);
            // The last of it is one long block, which shows with the beginning: so it is known where it ends.
            for (row, high) in [("answer0", 60.), ("answer1", 60.), ("answer2", 1080.)] {
                chat.high(row, high);
            }
            chat.rest();
            for step in 1..=5 {
                chat.scroll(6.);
                let now = chat.at("answer0");
                let place = BEGINS - 6. * f64::from(step);
                assert_eq!(now, place, "{follows:?}, {first}, {steps} steps");
            }
            assert!(!chat.follows());
        }
    }
}

/// The same in one that showed whole until just now.
#[test]
fn a_small_step_down_in_an_answer_that_turned_out_longer_goes_no_further() {
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        let (mut chat, _) = at_work(1, follows);
        chat.column.ride_to_end();
        chat.rest();
        chat.ends(180., &[]);
        chat.rest();
        chat.frames(20);
        chat.turns_out("answer2", 1000.);
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS);
        chat.scroll(20.);
        assert_eq!(chat.at("answer0"), BEGINS - 20., "{follows:?}");
        assert!(!chat.follows());
    }
}

/// Whoever was further down in the words comes back there too, in what is another row by then, below a picture that
/// stands among them.
#[test]
fn a_place_below_a_picture_in_a_text_is_come_back_to() {
    let (mut chat, rows) = at_work(9, Follows::End);
    chat.heights.extend(
        [("said0", 300.), ("shown", 400.), ("said1", 700.)].map(|(row, high)| (row.into(), high)),
    );
    chat.texts.insert("said0".into(), "text".into());
    chat.later
        .extend(["said1"].map(|row| (row.into(), "text".into())));
    chat.words.extend(["said0", "said1"].map(String::from));
    chat.runs(&rows, &["said0", "shown", "said1", "now"]);
    chat.rest();
    chat.scroll(150.);
    let read = chat.at("said1");
    assert!(read < -100. && !chat.follows(), "{read}");
    let place = chat.column.place().unwrap();
    // The picture is another row as well.
    chat.heights.extend(
        [("answer0", 300.), ("answer1", 400.), ("answer2", 700.)]
            .map(|(row, high)| (row.into(), high)),
    );
    chat.texts.insert("answer0".into(), "text".into());
    chat.answers.insert("answer0".into());
    chat.live = false;
    chat.comes(
        "m20",
        &[&["who", "history"], &Chat::ANSWER[..], &["after"]].concat(),
    );
    chat.column.follow_end();
    chat.frame();
    chat.column.go_back(place);
    chat.frame();
    assert_eq!(chat.at("answer2"), read);
}

/// On its way there what its reader sends is gone to instead, and the message box takes nothing along.
#[test]
fn an_answer_is_gone_to_until_something_is_sent() {
    let on_its_way = || {
        let (mut chat, rows) = at_work(9, Follows::End);
        chat.writes_last(&rows, 700., 1);
        chat.ends(1200., &["after"]);
        chat.frames(3);
        assert!(chat.at("answer0") > 200.);
        chat
    };
    let mut chat = on_its_way();
    chat.column.ride_to_end();
    chat.says("m21", &["mine"]);
    chat.rest();
    assert!(chat.left().abs() < 0.01 && chat.follows());
    for view in [440., 620.] {
        let mut chat = on_its_way();
        let before = chat.at("answer0");
        chat.view = view;
        chat.frame();
        let moved = before - chat.at("answer0");
        assert!((0. ..4.).contains(&moved), "{moved} in {view}");
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS);
    }
}

/// Whoever went on in it as it was written is read to where they are, and whoever is further up stays there.
#[test]
fn a_reader_who_went_on_in_an_answer_stays_where_they_are() {
    for apart in [false, true] {
        for down in [100., 400., 4000.] {
            let (mut chat, rows) = at_work(6, Follows::End);
            chat.writes_last(&rows, 1200., 40);
            chat.rest();
            chat.ms += 1000;
            chat.frame();
            chat.scroll(down);
            chat.rest();
            let (read, follows) = (chat.at("said"), chat.follows());
            assert_eq!(follows, down > 1000.);
            chat.answers(1200.);
            if apart {
                chat.runs(&rows, &[&Chat::ANSWER[..], &["now"]].concat());
                chat.frame();
            }
            chat.ends(1200., &["after"]);
            chat.frame();
            let first = chat.shows()[0].clone();
            let above = first.0.trim_start_matches("answer").parse::<f64>();
            let begins = first.1 - above.expect("it is in the answer") * 400.;
            // At its end the line that said what it does now gives way to another.
            assert!(
                (begins - read).abs() < 7.,
                "from {read} to {begins}, {down} down"
            );
            chat.rest();
            assert_eq!(chat.follows(), follows);
            assert!(!follows || chat.left().abs() < 0.01, "{}", chat.left());
        }
    }
    // So does whoever asked for its end.
    let (mut chat, rows) = at_work(6, Follows::End);
    chat.writes_last(&rows, 1200., 40);
    chat.column.ride_to_end();
    chat.rest();
    chat.ends(1260., &["card", "after"]);
    chat.rest();
    assert!(
        chat.follows() && chat.left().abs() < 0.01,
        "{}",
        chat.left()
    );
}

/// Whoever is up in what was said before stays there, whatever becomes of the work below.
#[test]
fn a_reader_above_an_answer_stays_where_they_are() {
    // Also right above the end, with the work in sight.
    for (steps, up) in [(2, 500.), (9, 1400.), (1, 60.)] {
        let (mut chat, rows) = at_work(steps, Follows::End);
        chat.writes_last(&rows, if steps > 1 { 700. } else { 240. }, 1);
        chat.rest();
        chat.scroll(-up);
        let read = chat.shows()[0].clone();
        assert!(read.0.starts_with('r') && !chat.follows(), "{read:?}");
        chat.ends(1200., &["after"]);
        chat.rest();
        assert_eq!(chat.shows()[0], read);
        assert!(!chat.follows());
    }
    // Nor is one from before anything to go to, as a view that grows brings it into sight for the first time.
    let mut chat = Chat::new(20);
    chat.answers.insert("old".into());
    chat.high("old", 900.);
    chat.messages[12].1 = vec!["old".into()];
    chat.column.follow_end();
    chat.rest();
    chat.view = 900.;
    chat.rest();
    assert!(chat.shows().iter().any(|(row, _)| row == "old"));
    assert!(chat.follows() && chat.left().abs() < 0.01);
}

/// A chat that is opened as its reply writes the last of a long text shows the end of that. Nobody has read it.
#[test]
fn an_answer_whose_beginning_nobody_saw_shows_from_there_at_once() {
    let (mut chat, rows) = at_work(6, Follows::End);
    chat.high("said", 1200.);
    chat.words.insert("said".into());
    chat.texts.insert("said".into(), "text".into());
    chat.runs(&rows, &["said", "now"]);
    chat.column.follow_end();
    chat.frame();
    assert!(chat.at("said") < -600. && chat.follows());
    chat.ends(1200., &["after"]);
    chat.frame();
    assert_eq!(chat.at("answer0"), BEGINS);
}

/// However a chat goes on by itself, an answer is read from its beginning. One that does not is left alone.
#[test]
fn an_answer_shows_from_where_it_begins_however_the_chat_goes() {
    // Where nothing is to move it is there with the first frame, from wherever it would have come.
    for (count, shown) in [(20, true), (20, false), (1, true), (1, false)] {
        let (mut chat, rows) = at_work_after(count, 4, Follows::AtOnce);
        if shown {
            chat.writes_last(&rows, 100., 1);
        }
        chat.ends(1200., &["after"]);
        chat.frame();
        assert_eq!(chat.at("answer0"), BEGINS, "after {count}, seen {shown}");
        assert!(!chat.follows() && !chat.column.is_moving());
    }
    for (follows, long) in [
        (Follows::AtOnce, true),
        (Follows::AtOnce, false),
        (Follows::Page, true),
        (Follows::Off, true),
    ] {
        let high = if long { 1200. } else { 240. };
        let (mut chat, rows) = at_work(6, follows);
        chat.column.ride_to_end();
        chat.rest();
        chat.writes_last(&rows, high, 40);
        chat.ends(high, &["after"]);
        chat.frame();
        let first = chat.at("answer0");
        match (follows, long) {
            (Follows::AtOnce, true) => assert_eq!(first, BEGINS),
            (Follows::AtOnce, false) => assert!(chat.left().abs() < 0.01 && chat.follows()),
            (Follows::Off, _) => {
                chat.rest();
                assert_eq!(chat.at("answer0"), first);
                assert!((0. ..VIEW).contains(&first), "{first}");
            }
            _ => {
                chat.rest();
                assert_eq!(chat.at("answer0"), BEGINS);
            }
        }
    }
}

/// Under a button of the mouse it waits, as whatever the chat goes to by itself does.
#[test]
fn an_answer_waits_under_a_press() {
    let (mut chat, rows) = at_work(9, Follows::End);
    chat.writes_last(&rows, 700., 1);
    chat.column.press(250.);
    chat.frame();
    let written = chat.at("said");
    chat.ends(700., &["after"]);
    chat.frames(40);
    assert_eq!(chat.at("answer0"), written);
    chat.column.touched(Some(250.));
    assert!(chat.column.let_go());
    chat.rest();
    assert_eq!(chat.at("answer0"), BEGINS);
    // What is pressed stays where it is, also where a line comes in place of the work, and what that opens is read.
    for follows in [Follows::End, Follows::AtOnce] {
        for (held, opens) in [(true, false), (true, true), (false, false), (false, true)] {
            let (mut chat, _) = at_work(1, follows);
            let pressed = chat.at("r19");
            chat.column.press(pressed + 20.);
            chat.frame();
            if held {
                chat.ends(1200., &["after"]);
                chat.frames(40);
                assert_eq!(chat.at("r19"), pressed, "{follows:?}");
            }
            chat.column.touched(Some(pressed + 20.));
            assert_eq!(chat.column.let_go(), held);
            // It may end between the press and what that opens.
            if !held {
                chat.ends(1200., &["after"]);
                chat.frame();
                assert_eq!(chat.at("r19"), pressed, "{follows:?}, just pressed");
            }
            if opens {
                chat.opens("m19", &["r19", "opened"]);
            }
            chat.frame();
            assert_eq!(chat.at("r19"), pressed);
            chat.rest();
            match opens {
                true => assert_eq!(chat.at("r19"), pressed),
                false => assert_eq!(chat.at("answer0"), BEGINS),
            }
            assert!(!chat.follows());
        }
        // One whose beginning is out of sight is gone to as the button comes up.
        let (mut chat, rows) = at_work(6, follows);
        chat.high("said", 1200.);
        chat.words.insert("said".into());
        chat.texts.insert("said".into(), "text".into());
        chat.runs(&rows, &["said", "now"]);
        chat.column.follow_end();
        chat.frame();
        let out = chat.at("said");
        assert!(out < -600.);
        chat.column.press(250.);
        chat.ends(1200., &["after"]);
        chat.frames(40);
        assert_eq!(chat.shows()[0], ("answer1".into(), out + 400.));
        chat.column.touched(Some(250.));
        assert!(!chat.column.is_moving() && chat.column.let_go());
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}");
        // Whoever scrolls as it comes up goes on from where they are.
        let (mut chat, rows) = at_work(6, follows);
        chat.high("said", 1200.);
        chat.words.insert("said".into());
        chat.texts.insert("said".into(), "text".into());
        chat.runs(&rows, &["said", "now"]);
        chat.column.follow_end();
        chat.frame();
        chat.column.press(250.);
        chat.ends(1200., &["after"]);
        chat.frames(40);
        let read = chat.at("answer2");
        chat.column.let_go();
        chat.scroll(-30.);
        chat.rest();
        assert_eq!(chat.at("answer2"), read + 30., "{follows:?}");
    }
}

/// A chat that does not go on by itself stays where it is as well, unless nothing of what showed is left.
#[test]
fn an_answer_moves_nothing_in_a_chat_that_stays() {
    for shown in [true, false] {
        let (mut chat, rows) = at_work(1, Follows::Off);
        if shown {
            chat.writes_last(&rows, 240., 20);
        }
        chat.column.ride_to_end();
        chat.rest();
        assert!(chat.follows() && chat.left().abs() < 0.01);
        let above = chat.at("r19");
        chat.ends(1200., &["after"]);
        chat.rest();
        assert_eq!(chat.at("r19"), above, "seen {shown}");
        assert!(!chat.follows());
    }
    let (mut chat, _) = at_work(9, Follows::Off);
    chat.column.ride_to_end();
    chat.rest();
    chat.ends(1200., &["after"]);
    chat.rest();
    assert_eq!(chat.at("answer0"), VIEW * LOWEST);
    assert!(!chat.follows());
}

/// The wheel turned down on the way there only hastens it, and beyond that it is their place.
#[test]
fn the_wheel_on_the_way_to_an_answer_takes_its_reader_on() {
    for (by, read) in [(60., None), (-60., Some(-60.)), (480., Some(480.))] {
        let (mut chat, rows) = at_work(9, Follows::End);
        chat.writes_last(&rows, 700., 1);
        chat.ends(1200., &["after"]);
        chat.frames(3);
        let before = chat.at("answer0");
        assert!((200. ..480.).contains(&before), "{before}");
        chat.scroll(by);
        chat.rest();
        let place = read.map_or(BEGINS, |by: f64| before - by);
        assert!(
            (chat.at("answer0") - place).abs() < 0.01,
            "{by} from {before}"
        );
    }
    // The end the chat had until then is no end they were going to, which lies above the answer after few steps.
    let (mut chat, _) = at_work(1, Follows::End);
    chat.ends(1200., &[]);
    for (row, high) in [("answer0", 60.), ("answer1", 60.), ("answer2", 1080.)] {
        chat.high(row, high);
    }
    chat.frames(3);
    assert!(chat.at("answer0") > 200.);
    chat.scroll(20.);
    chat.rest();
    assert_eq!(chat.at("answer0"), BEGINS);
}

/// A chat come back to after its reply ended shows the answer from there with its first frame, and one that is
/// left there comes back there.
#[test]
fn a_chat_is_shown_from_where_its_answer_begins() {
    let come = |high: f64| {
        let mut chat = Chat::new(20);
        chat.ends(high, &["after"]);
        chat.column.show_answer("m20".into());
        chat.frame();
        chat
    };
    let mut chat = come(1200.);
    assert_eq!(chat.at("answer0"), BEGINS);
    assert!(!chat.follows() && chat.column.offers_end());
    let place = chat.column.place().unwrap();
    chat.column.follow_end();
    chat.frame();
    chat.column.go_back(place);
    chat.frame();
    assert_eq!(chat.at("answer0"), BEGINS);
    // One that shows whole is at the end, and so is a chat whose last reply came to nothing yet.
    let short = come(240.);
    assert!(short.follows() && short.left().abs() < 0.01);
    let (mut chat, _) = at_work(9, Follows::End);
    for reply in ["m20", "gone"] {
        chat.column.show_answer(reply.into());
        chat.frame();
        assert!(chat.follows() && chat.left().abs() < 0.01);
    }
    // One that shows whole, with a picture in it that is yet to come to its size, shows from there as that does.
    for follows in [Follows::End, Follows::AtOnce, Follows::Page] {
        let mut chat = come(240.);
        chat.column.follow_as(follows);
        chat.frames(20);
        chat.turns_out("answer2", 1000.);
        chat.rest();
        assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}");
        assert!(!chat.follows() && chat.column.offers_end());
    }
    // With another reply below, the first of them that is longer than the view shows, whoever guessed how high
    // its rows are.
    for (high, long) in [(240., false), (1200., true)] {
        let mut chat = Chat::new(20);
        chat.ends(high, &["after"]);
        chat.begins_another();
        chat.column = Column::default();
        chat.sync();
        chat.column.show_answer("m20".into());
        chat.frame();
        match long {
            true => assert_eq!(chat.at("answer0"), BEGINS),
            false => assert_eq!(chat.at("more3"), 400.),
        }
        assert_eq!(chat.follows(), !long);
    }
    // On its way there it is left for there.
    let (mut chat, rows) = at_work(9, Follows::End);
    chat.writes_last(&rows, 700., 1);
    chat.ends(1200., &["after"]);
    chat.frames(3);
    assert!(chat.at("answer0") > 200.);
    let place = chat.column.place().unwrap();
    chat.column.go_back(place);
    chat.frame();
    assert_eq!(chat.at("answer0"), BEGINS);
}

/// Whoever was in the words as they were written comes back to them, whichever rows they are by then.
#[test]
fn a_place_in_a_text_is_come_back_to_though_that_is_the_answer_now() {
    let (mut chat, rows) = at_work(9, Follows::End);
    chat.writes_last(&rows, 1200., 40);
    chat.rest();
    chat.scroll(500.);
    let read = chat.at("said");
    assert!(read < -400. && !chat.follows(), "{read}");
    let place = chat.column.place().unwrap();
    chat.ends(1200., &["after"]);
    chat.column.follow_end();
    chat.frame();
    chat.column.go_back(place);
    chat.frame();
    assert_eq!(chat.at("answer1"), read + 400.);
}

/// Rows of a kind nobody measured yet are guessed to be as high as others are.
#[test]
fn what_closes_to_a_line_makes_the_chat_shorter_whatever_was_guessed_of_that() {
    let mut chat = Chat::new(20);
    chat.live = true;
    for row in ["a", "b", "c"] {
        chat.high(row, 20.);
    }
    chat.high("line", 25.);
    chat.says("m20", &["r20", "a", "b", "c"]);
    chat.rest();
    chat.comes("m21", &["call1", "call2"]);
    chat.frame();
    let at = chat.at("a");
    chat.column.touched(Some(at + 1.));
    chat.opens("m20", &["r20", "line"]);
    chat.frame();
    assert_eq!(chat.at("line"), at);
    assert!(chat.follows() && chat.column.is_moving());
    chat.rest();
    assert_eq!(chat.at("call2"), 400.);
}

/// Those out of sight are no other: nothing but this would measure them before the chat is laid out.
#[test]
fn what_closes_out_of_sight_leaves_the_chat_on_its_way_whatever_was_guessed_of_that() {
    let mut chat = Chat::new(20);
    chat.live = true;
    for (row, height) in [("a", 60.), ("b", 60.), ("line", 25.), ("more", 25.)] {
        chat.high(row, height);
    }
    chat.says("m20", &["r20"]);
    chat.rest();
    chat.comes("m20", &["r20", "a", "b", "call1"]);
    chat.frame();
    let at = chat.at("r20");
    assert!(at > 390., "what comes after it is out of sight");
    chat.column.touched(Some(at + 1.));
    chat.opens("m20", &["r20", "line", "more", "call1"]);
    chat.frame();
    assert_eq!(chat.at("r20"), at);
    assert!(chat.follows() && chat.column.is_moving());
    chat.rest();
    assert_eq!(chat.at("call1"), 400.);
}

/// What is said in a few words is no such text, however much is done after it, nor is any that the view shows
/// whole.
#[test]
fn the_steps_after_a_text_that_shows_whole_are_followed() {
    for high in [30., 250., 410.] {
        let mut chat = Chat::new(20);
        chat.live = true;
        let steps: Vec<String> = (0..20).map(|at| format!("call{at}")).collect();
        for count in [1, 2, 5, 9, 20] {
            let steps = steps[..count].iter().map(String::as_str);
            let rows: Vec<&str> = ["r20", "said"].into_iter().chain(steps).collect();
            chat.comes("m20", &rows);
            chat.writes("said", high);
            chat.rest();
            let left = chat.left();
            assert!(left.abs() < 0.01, "{left} after {count} of {high}");
        }
    }
}

/// Every row of a reply is made anew as its reader opens something in it. Those above keep the heights they had.
#[test]
fn what_is_opened_in_a_long_reply_has_only_what_shows_laid_out() {
    let mut chat = Chat::new(3);
    chat.live = true;
    let rows: Vec<String> = (0..400).map(|at| format!("call{at}")).collect();
    let mut rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    chat.column.lay_out_whole(true);
    chat.comes("m3", &rows);
    chat.rest();
    chat.column.lay_out_whole(false);
    let at = chat.at("call397");
    chat.column.touched(Some(at + 1.));
    for row in &rows {
        *chat.versions.entry(row.to_string()).or_default() += 1;
    }
    rows.splice(398..398, ["inside1", "inside2", "inside3"]);
    chat.opens("m3", &rows);
    chat.frame();
    assert_eq!(chat.at("call397"), at);
    assert!(!chat.follows());
    assert!(chat.measured.len() < 12, "{} rows", chat.measured.len());
}

#[test]
fn who_asks_for_the_end_gets_there_through_a_long_text() {
    let mut chat = Chat::new(20);
    chat.comes("m20", &["r20", "said"]);
    chat.writes("said", 1200.);
    for up in [-300., -2500.] {
        chat.column.follow_end();
        chat.frame();
        assert_eq!(chat.left(), 0.);
        chat.scroll(up);
        assert!(chat.column.offers_end());
        chat.column.ride_to_end();
        chat.rest();
        assert!(chat.left().abs() < 0.01, "{} from {up}", chat.left());
        assert!(chat.follows());
    }
    // Another text begins where every one does.
    chat.live = true;
    chat.comes("m20", &["r20", "said", "call1", "more"]);
    chat.writes("more", 900.);
    chat.rest();
    assert_eq!(chat.at("more"), BEGINS);
}

/// Which text is last there may show only on the way: a message out of sight is not looked at again until it
/// shows, whatever came to it.
#[test]
fn who_asks_for_the_end_gets_there_through_a_text_that_came_meanwhile() {
    let mut chat = Chat::new(40);
    chat.live = true;
    chat.comes("m40", &["r40", "few"]);
    chat.writes("few", 40.);
    chat.rest();
    chat.scroll(-3000.);
    assert!(!chat.follows());
    let rows = ["r40", "few", "call1", "said", "now"];
    chat.messages[40].1 = rows.map(String::from).to_vec();
    chat.words.insert("said".into());
    chat.high("said", 1200.);
    chat.late.insert("m40".into());
    chat.column.ride_to_end();
    chat.rest();
    assert!(chat.left().abs() < 0.01, "{}", chat.left());
    assert!(chat.follows());
}

#[test]
fn a_running_reply_that_folds_its_work_leaves_the_view_in_place() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.says("m20", &["r20", "call1", "call2", "call3"]);
    chat.rest();
    assert_eq!(chat.at("r20"), 100.);
    chat.says("m20", &["r20", "calls"]);
    chat.rest();
    assert_eq!(chat.at("r20"), 100., "its calls folded into one row");
    assert!(chat.follows());
    chat.says("m20", &["r20", "calls", "call4", "call5", "call6"]);
    chat.rest();
    assert_eq!(
        chat.at("r20"),
        0.,
        "what comes fills the space, then it follows"
    );
    // Once it ended its history folds, and what is read stays where it stood, over blank space.
    chat.live = false;
    chat.says("m20", &["r20", "history"]);
    chat.rest();
    assert_eq!((chat.at("r20"), chat.at("history")), (0., 100.));
    assert!(chat.follows());
}

#[test]
fn what_turns_out_lower_by_itself_leaves_no_space_beneath_it() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("r19", 90.);
    chat.frame();
    assert_eq!(chat.at("r19"), 410.);
    assert!(chat.follows());
    // Nor does it on the way to the end, as in a window that became wider.
    let mut chat = on_its_way();
    while chat.left() > 40. {
        chat.frame();
    }
    chat.high("call2", 60. - chat.left());
    chat.width = 900.;
    chat.frame();
    assert!(chat.left().abs() < 0.7, "{} left", chat.left());
    assert_eq!(chat.column.space, 0.);
    assert!(chat.follows());
}

#[test]
fn a_chat_that_became_shorter_brings_its_reader_to_the_end() {
    let mut chat = Chat::new(20);
    chat.scroll(-150.);
    assert!(!chat.follows());
    chat.messages.truncate(18);
    chat.sync();
    chat.frame();
    assert_eq!(chat.at("r17"), 400.);
    assert!(chat.follows());
}

/// How many frames the chat moves for by itself, and it turns back in none.
fn moves_for(chat: &mut Chat) -> usize {
    let mut past = chat.column.past();
    for frame in 0..4000 {
        chat.frame();
        let before = std::mem::replace(&mut past, chat.column.past());
        assert!(past >= before - 0.01, "it turned from {before} to {past}");
        if !chat.column.is_moving() {
            return frame;
        }
    }
    panic!("it never rests");
}

/// The chat is where it goes by itself within so many frames of 8 ms, and no sooner than one sees it go.
#[track_caller]
fn is_quick(chat: &mut Chat) {
    let frames = moves_for(chat);
    assert!((15..75).contains(&frames), "{frames} frames");
    assert!(chat.left().abs() < 0.01, "{} left", chat.left());
}

#[track_caller]
fn is_slow(chat: &mut Chat) {
    let frames = moves_for(chat);
    assert!(frames > 250, "{frames} frames");
    assert!(chat.left().abs() < 0.01, "{} left", chat.left());
}

impl Chat {
    /// Its reader sends something, which shows with the next frame.
    fn sends(&mut self) {
        self.column.hurry_to_end(self.now());
    }

    /// What they sent a while ago shows with the next frame, or what they told the reply that runs.
    fn shows_sent(&mut self) {
        self.column.hurries(self.now());
    }
}

#[test]
fn a_message_sent_from_the_end_glides_there_quickly() {
    let mut chat = Chat::new(20);
    chat.sends();
    chat.says("m20", &["mine"]);
    chat.says("m21", &["reply"]);
    is_quick(&mut chat);
    assert_eq!(chat.at("reply"), 400.);
    assert!(chat.follows());
    // Turned up, the wheel takes it over where it is, however late the first frame with it was.
    chat.sends();
    chat.says("m22", &["again"]);
    chat.ms += 700;
    chat.frames(8);
    let at = chat.at("reply");
    assert!((320. ..390.).contains(&at), "{at}");
    chat.scroll(-1.);
    chat.frame();
    assert_eq!(chat.at("reply"), at + 1.);
    assert!(!chat.follows());
    // From above the end it goes there too, however far that is: what its reader sent comes into view.
    for by in [-20., -300., -1500.] {
        chat.scroll(by);
        chat.sends();
        is_quick(&mut chat);
        assert_eq!(chat.at("again"), 400.);
    }
    // Whoever asks for the end by the button is taken there slowly, as ever, however soon after that.
    for waits in [2, 100] {
        chat.sends();
        chat.frames(waits);
        chat.scroll(-300.);
        chat.column.ride_to_end();
        is_slow(&mut chat);
        assert_eq!(chat.at("again"), 400.);
    }
}

/// It is quick for what was sent alone, whether the chat is there by the time more comes or on its way still.
#[test]
fn what_comes_after_a_message_that_was_sent_is_followed_slowly() {
    for waits in [45, 80, 400] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.sends();
        chat.says("m20", &["mine", "more", "most"]);
        chat.comes("m21", &["reply"]);
        chat.frames(waits);
        assert!(chat.left() < 12., "{} left", chat.left());
        let quickly = chat.column.past();
        chat.comes("m21", &["reply", "call1", "call2", "call3"]);
        chat.frames(40);
        let gone = chat.column.past() - quickly;
        assert!((4. ..60.).contains(&gone), "{gone} after {waits} frames");
        is_slow(&mut chat);
        assert!(chat.follows());
    }
    // What comes with it is a part of that.
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.sends();
    chat.says("m20", &["mine"]);
    chat.frames(12);
    chat.comes("m21", &["reply", "call1"]);
    is_quick(&mut chat);
}

/// Neither is what came while its window was out of sight, or while something was pressed, be that before it set off.
#[test]
fn what_comes_while_the_way_to_what_was_sent_is_held_up_is_followed_slowly() {
    let holds = [Some(0), Some(12)].map(|held| [(held, false), (held, true)]);
    for (held, comes_first) in [vec![(None, false)], holds.concat()].concat() {
        let is_held = held.is_some();
        let mut chat = Chat::new(20);
        chat.live = true;
        if held == Some(0) {
            chat.column.press(180.);
            chat.frame();
        }
        chat.sends();
        chat.says("m20", &["mine"]);
        chat.comes("m21", &["reply"]);
        chat.frames(12);
        let sent = chat.left();
        assert!(sent > 40., "it is on its way");
        if held == Some(12) {
            chat.column.press(180.);
            chat.frame();
        }
        chat.ms += 3000;
        let more = ["reply", "call1", "call2", "call3"];
        if comes_first {
            chat.comes("m21", &more);
            chat.frames(3);
        }
        if is_held {
            chat.column.touched(Some(180.));
            assert!(chat.column.let_go());
            chat.frames(4);
        } else {
            chat.frame();
        }
        if !comes_first {
            chat.comes("m21", &more);
        }
        chat.frames(36);
        let left = chat.left();
        assert!(
            (230. ..312.).contains(&left),
            "{left} left of {sent} and 300"
        );
        is_slow(&mut chat);
    }
    // Nor is what comes to one that had nowhere to go for it, and so drew no frame since.
    let (mut chat, _) = at_work(3, Follows::End);
    chat.high("mine", 65.);
    chat.runs(&["who".into(), "history".into()], &["mine", "now"]);
    chat.shows_sent();
    chat.frame();
    assert!(!chat.column.is_moving());
    chat.ms += 1500;
    let more = ["mine", "call1", "call2", "call3", "call4", "now"];
    chat.runs(&["who".into(), "history".into()], &more);
    is_slow(&mut chat);
}

/// Nor is there more of it for what its reader goes through themselves under a press, or for a view that gets higher
/// by a message box that went, before more comes or after.
#[test]
fn what_brings_what_was_sent_nearer_leaves_less_to_hurry_for() {
    let more = ["reply", "call1", "call2", "call3"];
    let cases = [(true, false), (true, true), (false, true)].map(|case| (case, false));
    for ((is_held, grows), comes_first) in cases.into_iter().chain([((true, false), true)]) {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.sends();
        chat.says("m20", &["mine", "more", "most"]);
        chat.comes("m21", &["reply"]);
        chat.frames(4);
        if is_held {
            chat.column.press(180.);
            chat.ms += 400;
            chat.frame();
        }
        if comes_first {
            chat.comes("m21", &more);
            chat.frame();
        }
        let left = chat.left();
        assert!(left > 300.);
        if grows {
            chat.view += 200.;
        } else {
            chat.column.asks_down(chat.now());
            chat.column.scroll_to(chat.column.past() + 200.);
        }
        chat.frame();
        assert!(chat.left() > 60. && chat.left() < left - 199.);
        // Before another frame.
        chat.ms += 400;
        chat.comes("m21", &more);
        if is_held {
            chat.column.touched(Some(180.));
            assert!(chat.column.let_go());
            chat.frames(4);
        }
        chat.frames(36);
        let left = chat.left();
        let case = format!("{left}: {is_held}, {grows}, {comes_first}");
        assert!((230. ..312.).contains(&left), "{case}");
        is_slow(&mut chat);
    }
}

/// The thumb pulled down once some of what is below folded takes the chat up, for it is shorter by then. Nothing is
/// hurried for after that.
#[test]
fn a_thumb_that_is_pulled_down_as_the_work_folds_hurries_nothing() {
    let (mut chat, rows) = at_work(9, Follows::End);
    let more = ["last1", "last2", "last3", "last4", "now"];
    chat.runs(&rows, &more);
    chat.frames(4);
    chat.column.start_drag();
    chat.frame();
    let (past, stood) = (chat.column.past(), chat.at("step4"));
    chat.runs(&rows, &["history", "last4", "now"]);
    chat.frame();
    assert_eq!(chat.at("step4"), stood);
    chat.column.scroll_to(past + 5.);
    chat.frame();
    assert!(chat.at("step4") > stood + 200.);
    assert!(chat.column.let_go() && chat.follows());
    let left = chat.left();
    chat.frames(36);
    let gone = left - chat.left();
    assert!(left > 300. && gone < 70., "{gone} of {left}");
    is_slow(&mut chat);
}

/// Whoever turns the wheel in the very frame that shows it, and holds the chat then, gets there as quickly after.
#[test]
fn what_was_sent_is_hurried_for_though_its_first_frame_was_scrolled() {
    let mut chat = Chat::new(20);
    chat.scroll(-400.);
    chat.sends();
    chat.says("m20", &["mine"]);
    chat.scroll(100.);
    assert!(chat.follows() && chat.left() > 350.);
    chat.column.press(180.);
    chat.ms += 500;
    chat.frame();
    chat.column.touched(Some(180.));
    assert!(chat.column.let_go());
    is_quick(&mut chat);
    assert_eq!(chat.at("mine"), 400.);
}

/// What a reply that works is told shows only as that took it. That is no reason to leave what is read by then.
#[test]
fn what_a_reply_is_told_hurries_who_goes_there() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.comes("m20", &["r20"]);
    chat.frames(60);
    assert!(chat.left() > 10., "it is on its way there");
    chat.comes("m20", &["r20", "mine"]);
    chat.shows_sent();
    is_quick(&mut chat);
    assert_eq!(chat.at("mine"), 400.);
    chat.comes("m20", &["r20", "mine", "call1"]);
    is_slow(&mut chat);
    chat.comes("m20", &["r20", "mine", "call1", "more"]);
    chat.shows_sent();
    is_quick(&mut chat);
    // A page stays for its time, and is turned no quicker.
    for turns in [false, true] {
        let [other, own] = [false, true].map(|told| {
            let mut chat = Chat::new(20);
            chat.live = true;
            chat.column.follow_as(Follows::Page);
            let rows: Vec<String> = (0..12).map(|at| format!("call{at}")).collect();
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            chat.comes("m20", &rows);
            chat.rest();
            if turns {
                chat.ms += 13_000;
                chat.frames(40);
                assert!(chat.column.is_moving());
            }
            if told {
                chat.shows_sent();
            }
            chat.frames(40);
            chat.shows()
        });
        assert_eq!(own, other, "while it turns: {turns}");
    }
}

/// The work before it folds into a line, and its reader's place stays where it is, over blank space: at the end of
/// the chat, on the way there, and under a press or a match of Find.
#[test]
fn what_a_reply_is_told_leaves_the_view_in_place_as_the_work_folds() {
    for steps in [2, 9] {
        for on_its_way in [false, true] {
            for (is_held, looks) in [(false, false), (true, false), (false, true)] {
                let (mut chat, mut rows) = at_work(steps, Follows::End);
                if on_its_way {
                    rows.extend(["last1".to_owned(), "last2".to_owned()]);
                    chat.runs(&rows, &["now"]);
                    chat.frame();
                    while chat.left() > 120. {
                        chat.frame();
                    }
                    assert!(chat.column.is_moving() && chat.left() > 80.);
                }
                let who = chat.column.row(20, "who").unwrap();
                let shown = chat.column.shown().iter().any(|(at, _)| *at == who);
                let stood = if shown { chat.at("who") } else { 0. };
                if is_held {
                    chat.column.press(stood.max(0.) + 5.);
                }
                if looks {
                    let first = chat.column.shown()[1].0;
                    chat.column.show(first, [1., 2.], 0.);
                    assert!(chat.column.is_looked_at());
                }
                let before = chat.shows();
                chat.high("mine", 65.);
                chat.runs(&["who".into(), "history".into()], &["mine", "now"]);
                chat.shows_sent();
                for frame in 0..60 {
                    chat.frame();
                    let now = chat.shows();
                    let both = before.iter().find_map(|(row, was)| {
                        let (_, now) = now.iter().find(|(own, _)| own == row)?;
                        Some((*was, *now))
                    });
                    let case = format!("{steps} steps, {on_its_way}, {is_held}, {looks}, {frame}");
                    if let Some((was, now)) = both {
                        assert!((now - was).abs() < 0.7, "{was}, then {now}: {case}");
                    }
                    assert!(chat.follows(), "{case}");
                }
                // Where nothing is left of what showed, it may have come below the view.
                chat.column.let_go();
                chat.column.looks_away();
                chat.rest();
                let mine = chat.at("mine");
                assert!((0. ..=VIEW - 115.).contains(&mine), "{mine}");
                assert!(chat.follows());
            }
        }
    }
}

/// The end comes to lie a hair from the bottom of the view as the work folds, on either side of it.
#[test]
fn work_that_folds_to_the_very_end_of_the_view_leaves_it_in_place() {
    for scale in [0.75, 1., 1.25, 1.5] {
        for high in 0..80 {
            let mut chat = Chat::new(5);
            chat.live = true;
            chat.column.set_pads([0., 10.]);
            chat.becomes("r3", 90.);
            (chat.scale, chat.view) = (scale, 499.375);
            chat.frame();
            chat.high("more", 82.);
            chat.comes("m4", &["r4", "more"]);
            chat.frames(9);
            assert!(chat.column.is_moving());
            let stood = chat.at("r3");
            let high = 96. + f64::from(high) / 10.;
            chat.high("line", high);
            chat.comes("m4", &["line"]);
            chat.shows_sent();
            for _ in 0..40 {
                chat.frame();
                let by = chat.at("r3") - stood;
                assert!((-9. ..1.7).contains(&by), "by {by}: {high} at {scale}");
            }
            assert!(chat.follows() && !chat.column.is_moving());
        }
    }
}

/// The message box gives back more room than there is left to go, as it does once what was in it went: the chat is at
/// its end then, and sets off for it no second time, whatever comes or folds away above in that frame.
#[test]
fn a_message_box_that_gives_room_back_on_the_way_brings_the_end() {
    for case in ["", "sends", "comes", "folds"] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.high("line", 30.);
        let steps = ["r20", "call1", "call2", "call3", "call4", "call5", "call6"];
        chat.comes("m20", &steps);
        chat.rest();
        chat.comes("m20", &[&steps[..], &["last"]].concat());
        chat.frame();
        while chat.left() > 60. {
            chat.frame();
        }
        let (left, last) = (chat.left(), chat.at("last"));
        match case {
            "sends" => {
                chat.says("m21", &["line"]);
                chat.sends();
            }
            "comes" => chat.comes("m20", &[&steps[..], &["last", "line"]].concat()),
            // What did stand above the view.
            "folds" => chat.comes("m20", &[&["line"], &steps[3..], &["last"]].concat()),
            _ => {}
        }
        chat.view += 140.;
        let comes = matches!(case, "sends" | "comes");
        let down = 140. - left - if comes { 30. } else { 0. };
        for _ in 0..40 {
            chat.frame();
            assert!(chat.left().abs() < 0.7, "{} left: {case}", chat.left());
            let by = chat.at("last") - last;
            assert!((by - down).abs() < 0.7, "by {by}, not {down}: {case}");
        }
        assert!(chat.follows() && !chat.column.is_moving());
    }
}

/// A press holds it still, and it goes on as quickly after that.
#[test]
fn a_press_holds_the_way_to_what_was_sent() {
    let mut chat = Chat::new(20);
    chat.sends();
    chat.says("m20", &["mine", "more"]);
    chat.frames(8);
    let shows = chat.shows();
    chat.column.press(120.);
    chat.frames(200);
    assert_eq!(chat.shows(), shows);
    chat.column.touched(Some(120.));
    assert!(chat.column.let_go() && chat.follows());
    is_quick(&mut chat);
    assert_eq!(chat.at("more"), 400.);
    // So does one that was there before.
    chat.column.press(120.);
    chat.frame();
    chat.sends();
    chat.says("m21", &["again"]);
    chat.frames(60);
    assert_eq!(chat.at("more"), 400.);
    chat.column.let_go();
    is_quick(&mut chat);
    assert_eq!(chat.at("again"), 400.);
}

/// Where nothing is to move it is there at once.
#[test]
fn a_message_that_was_sent_is_there_at_once_where_nothing_moves() {
    let mut chat = Chat::new(20);
    chat.column.follow_as(Follows::AtOnce);
    chat.sends();
    chat.says("m20", &["mine"]);
    chat.frame();
    assert_eq!(chat.at("mine"), 400.);
    assert!(chat.follows() && !chat.column.is_moving());
    // So it is in one that does not go on by itself, and so is the end that is asked for.
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.column.follow_as(Follows::Off);
    chat.column.keep_still(true);
    chat.sends();
    chat.says("m20", &["mine"]);
    chat.frame();
    assert_eq!(chat.at("mine"), 400.);
    chat.comes("m20", &["mine", "more"]);
    chat.frames(3);
    assert_eq!(chat.at("mine"), 400.);
    assert!(!chat.column.is_moving() && chat.column.offers_end());
    chat.column.ride_to_end();
    chat.frame();
    assert_eq!(chat.at("more"), 400.);
    // And in one that goes by the page, or not at all by itself, it comes into view as well.
    for follows in [Follows::Page, Follows::Off] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.column.follow_as(follows);
        chat.sends();
        chat.says("m20", &["mine", "more"]);
        is_quick(&mut chat);
        assert_eq!(chat.at("more"), 400.);
    }
}

/// A reply that only waits gives way to what was sent a moment later, and ends before that shows or after. Its answer
/// was there by then, short or long, and what was sent comes into view below that, as quickly.
#[test]
fn what_a_reply_gives_way_to_comes_into_view_as_it_shows() {
    for high in [96., 960.] {
        for ends_first in [false, true] {
            let (mut chat, rows) = at_work(1, Follows::End);
            chat.writes_last(&rows, high, 1);
            chat.rest();
            chat.sends();
            chat.frames(100);
            assert!(chat.left().abs() < 0.01, "{} left", chat.left());
            if ends_first {
                chat.ends(high, &["after"]);
                chat.frames(100);
            }
            chat.live = true;
            chat.says("m21", &["mine", "more"]);
            chat.says("m22", &["who2", "now2"]);
            chat.shows_sent();
            if !ends_first {
                chat.frames(4);
                chat.ends(high, &["after"]);
                chat.live = true;
            }
            chat.frames(75);
            let (mine, now) = (chat.at("mine"), chat.at("now2"));
            let case = format!("{mine}, {now}: {high}, {ends_first}");
            assert!(mine >= 0. && now <= VIEW - 100., "{case}");
            assert!(chat.follows() && !chat.column.is_moving(), "{case}");
        }
    }
}

/// It takes nobody anywhere else than they go: whoever left the end since, in that very frame as well, stays there.
#[test]
fn what_shows_a_while_after_it_was_sent_brings_nobody_back() {
    type Does = fn(&mut Chat);
    let does: [(&str, Does); 6] = [
        ("scrolls up", |chat| {
            chat.column.turns_up();
            chat.column.scroll_to(chat.column.past() - 160.);
        }),
        ("pulls the thumb up", |chat| {
            chat.column.start_drag();
            chat.column.scroll_to(chat.column.past() - 200.);
        }),
        ("opens something", |chat| {
            chat.column.touched(Some(chat.at("r19") + 1.));
            chat.opens("m19", &["r19", "deep1", "deep2", "deep3", "deep4", "deep5"]);
        }),
        ("goes to something", |chat| {
            chat.column.seek("m9".into(), "r9".into());
        }),
        ("goes to a match", |chat| {
            chat.make(9);
            let at = chat.column.row(9, "r9").unwrap();
            chat.column.show(at, [1., 2.], 0.);
        }),
        ("looks at one that shows", |chat| {
            let at = chat.column.row(18, "r18").unwrap();
            chat.column.show(at, [1., 2.], 0.);
        }),
    ];
    for (what, does) in does {
        let left = [false, true].map(|at_once| {
            let mut chat = Chat::new(20);
            chat.sends();
            chat.frames(100);
            does(&mut chat);
            if !at_once {
                chat.frame();
            }
            chat.says("m20", &["mine", "more"]);
            chat.shows_sent();
            chat.frames(60);
            chat.shows()[0].clone()
        });
        let mut chat = Chat::new(20);
        does(&mut chat);
        chat.frames(60);
        let read = chat.shows()[0].clone();
        assert_eq!(left, [read.clone(), read], "whoever {what}");
    }
}

/// Nobody saw what came while the window was covered, minimized or hidden: the first frame its reader sees again
/// shows where that led. What comes from then on moves it as ever.
#[test]
fn a_chat_out_of_sight_is_at_its_end_as_it_comes_back() {
    for steps in [2, 5, 30] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.comes("m20", &["r20", "now"]);
        chat.rest();
        let names: Vec<String> = (0..steps).map(|at| format!("call{at}")).collect();
        let mut rows = vec!["r20"];
        rows.extend(names.iter().map(String::as_str));
        rows.push("now");
        chat.comes("m20", &rows);
        chat.returns();
        assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
        assert!(
            chat.follows() && !chat.column.is_moving(),
            "it is on no way"
        );
        // What a step printed is read as that shows.
        chat.turns_out(rows[steps], 160.);
        chat.frame();
        assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
        chat.ms += 1000;
        rows.insert(steps + 1, "later");
        chat.comes("m20", &rows);
        chat.frames(20);
        assert!(
            chat.column.is_moving() && chat.left() > 50.,
            "it glides again"
        );
        chat.rest();
        assert!(chat.left().abs() < 0.01);
    }
}

/// However much came, no more of it is laid out than its reader sees with the first frame.
#[test]
fn only_what_shows_is_measured_as_a_chat_comes_back() {
    for says in [false, true] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.comes("m20", &["r20", "now"]);
        chat.rest();
        let names: Vec<String> = (0..400).map(|at| format!("call{at}")).collect();
        let mut rows = vec!["r20"];
        rows.extend(names.iter().map(String::as_str));
        if says {
            // What is said among them is longer than the view, and read from its beginning.
            rows.insert(300, "said");
            chat.high("said", 900.);
            chat.words.insert("said".into());
        }
        rows.push("now");
        chat.comes("m20", &rows);
        chat.returns();
        match says {
            true => assert_eq!(chat.at("said"), BEGINS),
            false => assert!(chat.left().abs() < 0.01, "{} short of it", chat.left()),
        }
        let measured = chat.measured.len();
        assert!(measured < 20, "{measured} of 400 rows were measured");
    }
    // Nor by where the view hung before, which can be far up in what is a line by now.
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("long", 30_000.);
    chat.comes("m20", &["long"]);
    chat.column.follow_end();
    chat.frame();
    let names: Vec<String> = (0..400).map(|at| format!("call{at}")).collect();
    let mut rows = vec!["long"];
    rows.extend(names.iter().map(String::as_str));
    chat.comes("m20", &rows);
    chat.turns_out("long", 40.);
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
    let measured = chat.measured.len();
    assert!(measured < 20, "{measured} of 400 rows were measured");
}

/// It was on its way as it went out of sight.
#[test]
fn a_chat_that_went_out_of_sight_on_its_way_is_there_as_it_comes_back() {
    let mut chat = on_its_way();
    chat.returns();
    assert!(chat.left().abs() < 0.01 && !chat.column.is_moving());
    // Whether or not its reader was about to press something as it went.
    let mut chat = on_its_way();
    chat.column.touched(Some(10.));
    chat.returns();
    chat.frames(4);
    assert!(chat.left().abs() < 0.01 && !chat.column.is_moving());
}

/// Whoever read further up is there still, and so is who has their chats go nowhere by themselves.
#[test]
fn a_reader_above_the_end_is_where_they_were_as_it_comes_back() {
    let mut chat = Chat::new(20);
    chat.scroll(-700.);
    let read = chat.shows();
    chat.comes("m20", &["r20", "call1", "call2"]);
    chat.returns();
    assert_eq!(chat.shows(), read);
    assert!(!chat.follows());

    let mut chat = Chat::new(20);
    chat.column.follow_as(Follows::Off);
    chat.frame();
    let read = chat.shows();
    chat.comes(
        "m20",
        &["r20", "call1", "call2", "call3", "call4", "call5", "call6"],
    );
    chat.returns();
    assert_eq!(chat.shows(), read);
}

/// A text longer than the view shows from where it begins, as if its reader had seen it come.
#[test]
fn a_long_text_that_came_out_of_sight_shows_from_where_it_begins() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("now", 60.);
    chat.comes("m20", &["r20", "now"]);
    chat.rest();
    chat.comes("m20", &["r20", "call1", "call2", "said", "now"]);
    chat.writes("said", 1300.);
    chat.returns();
    assert_eq!(chat.at("said"), BEGINS);
    assert!(chat.follows() && !chat.column.is_moving());
    // It is read from there, whatever is done after it meanwhile.
    chat.comes("m20", &["r20", "call1", "call2", "said", "call3", "now"]);
    chat.returns();
    assert_eq!(chat.at("said"), BEGINS);
    // Whoever had asked for its end has that.
    chat.column.ride_to_end();
    chat.rest();
    chat.writes("said", 1900.);
    chat.returns();
    assert!(chat.left().abs() < 0.01);
}

/// What a reply came to while nobody saw it is read from where it begins as well, and stands there with the first
/// frame, whatever came after it meanwhile. One that shows whole does so at the end.
#[test]
fn an_answer_that_came_out_of_sight_shows_from_where_it_begins_as_the_chat_comes_back() {
    for follows in [Follows::End, Follows::Page, Follows::AtOnce] {
        for goes_on in [false, true] {
            let (mut chat, rows) = at_work(9, follows);
            chat.writes_last(&rows, 240., 2);
            chat.ends(1200., &["after"]);
            if goes_on {
                chat.begins_another();
            }
            // Though its reader was away for less than a page of the reply after it has.
            chat.returns_after(if goes_on { 5000 } else { 60_000 });
            assert_eq!(chat.at("answer0"), BEGINS, "{follows:?}, {goes_on}");
            assert!(!chat.column.is_moving() && !chat.follows());
            assert!(chat.column.offers_end());
        }
        let (mut chat, _) = at_work(9, follows);
        chat.ends(200., &["after"]);
        chat.returns();
        assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
        assert!(!chat.column.is_moving() && chat.follows());
    }
}

/// The work of a reply that ended out of sight folded there, and nothing one was looking at has to stay for it.
#[test]
fn what_gave_way_out_of_sight_leaves_no_space_beneath_the_end() {
    for falls in [false, true] {
        let mut chat = Chat::new(if falls { 1 } else { 20 });
        chat.live = true;
        let names: Vec<String> = (0..9).map(|at| format!("call{at}")).collect();
        let mut rows = vec!["r20"];
        rows.extend(names.iter().map(String::as_str));
        chat.comes("m20", &rows);
        chat.rest();
        chat.live = false;
        chat.comes("m20", &["r20", "folded", "said"]);
        chat.high("folded", 30.);
        chat.writes("said", 120.);
        chat.returns();
        assert!(!chat.column.is_moving(), "it comes from nowhere");
        assert_eq!(chat.column.space, 0.);
        match falls {
            true => assert_eq!(chat.shows()[0], ("r0".into(), 0.)),
            false => assert!(chat.left().abs() < 0.01, "{} short of it", chat.left()),
        }
    }
}

/// Nothing moves for whoever has their chats go nowhere by themselves, holds a button down or looks at a match of
/// Find, whether what came is longer or shorter.
#[test]
fn a_chat_that_is_held_is_where_it_was_as_it_comes_back() {
    let holds: [fn(&mut Chat); 3] = [
        |chat| chat.column.follow_as(Follows::Off),
        |chat| chat.column.press(100.),
        |chat| {
            let at = chat.column.row(20, "r20").unwrap();
            chat.column.show(at, [0., 10.], 0.);
        },
    ];
    for (at, holds) in holds.into_iter().enumerate() {
        for rows in [&["r20"][..], &["r20", "a", "b", "c", "d", "e"]] {
            let mut chat = Chat::new(20);
            chat.comes("m20", &["r20", "a", "b"]);
            chat.rest();
            holds(&mut chat);
            chat.frames(4);
            let read = chat.at("r20");
            chat.comes("m20", rows);
            chat.returns();
            assert_eq!(chat.at("r20"), read, "held by {at}, {rows:?}");
            chat.frames(4);
            assert_eq!(chat.at("r20"), read, "held by {at}, {rows:?}");
        }
    }
}

/// A text that something has taken further up is read on where it is, and is no text to go back to the beginning of.
#[test]
fn a_text_whose_first_line_is_gone_is_where_it_was_as_the_chat_comes_back() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("call1", 300.);
    chat.high("now", 60.);
    chat.comes("m20", &["r20", "call1", "said", "now"]);
    chat.writes("said", 1300.);
    chat.rest();
    assert_eq!(chat.at("said"), BEGINS);
    chat.column.touched(Some(1.));
    chat.told("m20").opened += 1;
    chat.becomes("call1", 60.);
    chat.rest();
    assert_eq!(chat.at("said"), -216.);
    chat.returns();
    assert_eq!(chat.at("said"), -216.);
    chat.comes("m20", &["r20", "call1", "said", "call2", "now"]);
    chat.returns();
    assert_eq!(chat.at("said"), -216.);
}

/// A window beside others is seen without being the one its reader is in: a chat on its way is there as they come
/// back to it, while a page has its time as ever.
#[test]
fn a_chat_is_at_its_end_as_its_reader_comes_back_from_another_window() {
    let mut chat = on_its_way();
    chat.back = Some(false);
    chat.frame();
    assert!(chat.left().abs() < 0.01 && !chat.column.is_moving());

    let mut chat = Chat::new(20);
    chat.live = true;
    chat.column.follow_as(Follows::Page);
    chat.frame();
    let names: Vec<String> = (0..20).map(|at| format!("call{at}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    chat.comes("m20", &names);
    chat.frame();
    let read = chat.shows();
    for ms in [5000, 6900] {
        chat.ms += ms;
        chat.back = Some(false);
        chat.frame();
        assert_eq!(chat.shows(), read);
    }
    chat.ms += 100;
    chat.frame();
    assert!(chat.column.is_moving(), "it had its time");
    chat.back = Some(false);
    chat.frame();
    assert!(chat.column.is_moving(), "a page turns before its reader");
}

/// A chat that is opened has nothing behind it: what comes from then on moves it as ever.
#[test]
fn what_comes_just_after_a_chat_is_opened_moves_it_slowly() {
    let mut chat = Chat::new(20);
    chat.column = Column::default();
    chat.live = true;
    chat.sync();
    chat.back = Some(true);
    chat.frame();
    assert!(chat.left().abs() < 0.01);
    chat.ms += 100;
    chat.comes("m20", &["r20", "call1", "call2", "call3"]);
    chat.frames(3);
    assert!(chat.column.is_moving() && chat.left() > 300.);
}

/// Whoever sends something as soon as they are back sees it come into view.
#[test]
fn what_is_sent_just_after_a_chat_came_back_glides_into_view() {
    let mut chat = Chat::new(20);
    chat.returns();
    chat.comes("m20", &["r20", "call1", "call2"]);
    chat.sends();
    chat.frames(3);
    assert!(chat.column.is_moving() && chat.left() > 100.);
    is_quick(&mut chat);
}

/// What stood above a reader went, and the rest was coming up into its place as the window went, or had yet to.
#[test]
fn a_chat_that_was_coming_up_is_there_as_it_comes_back() {
    for sets_off in [false, true] {
        let mut chat = Chat::new(1);
        let names: Vec<String> = (0..20).map(|at| format!("call{at}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        chat.comes("m1", &names);
        chat.rest();
        chat.scroll(-600.);
        let read = chat.shows()[1].0.clone();
        let at = names.iter().position(|name| *name == read).unwrap();
        chat.says("m0", &[]);
        chat.comes("m1", &names[at..]);
        if sets_off {
            chat.frames(4);
            assert!(chat.column.is_moving() && chat.at(&read) > 10.);
        }
        chat.returns_after(100);
        assert!(!chat.column.is_moving());
        assert_eq!(chat.at(&read), 0.);
    }
}

/// A chat that was rewound out of sight, whose last message is another by then, with other rows, in a window that
/// has another size: none of what it was is asked for again.
#[test]
fn a_chat_that_was_rewound_out_of_sight_is_at_its_end_as_it_comes_back() {
    let mut chat = Chat::new(20);
    chat.words.insert("said".into());
    chat.comes("m18", &["r18", "said"]);
    chat.rest();
    chat.messages.truncate(19);
    chat.sync();
    chat.width = 700.;
    chat.high("text", 900.);
    chat.words.insert("text".into());
    chat.comes("m18", &["r18", "text"]);
    chat.returns();
    assert_eq!(chat.at("text"), BEGINS);
}

/// What was clicked before has done what it does, and holds nothing by then.
#[test]
fn a_click_before_the_window_went_holds_nothing_as_it_comes_back() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.column.press(100.);
    chat.frame();
    chat.column.touched(Some(100.));
    chat.column.let_go();
    chat.frame();
    chat.comes("m20", &["r20", "call1", "call2", "call3"]);
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
}

/// What its reader closed keeps its room below while nothing else comes.
#[test]
fn a_chat_nothing_came_to_shows_as_it_was_left() {
    let mut chat = Chat::new(20);
    chat.comes("m19", &["r19", "a", "b", "c"]);
    chat.rest();
    chat.column.touched(Some(10.));
    chat.opens("m19", &["r19"]);
    chat.rest();
    assert_eq!(chat.column.space, 300.);
    let left = chat.shows();
    chat.returns();
    assert_eq!(chat.shows(), left);
    // Nor does something that is a pixel lower since take that room away, and what comes fills it first.
    chat.turns_out("r19", 99.);
    chat.returns();
    assert!((chat.at("r18") - left[0].1).abs() <= 1.4, "{left:?}");
    chat.comes("m20", &["r20", "more"]);
    let place = chat.at("r18");
    chat.returns();
    assert_eq!(chat.at("r18"), place);
    chat.comes("m20", &["r20", "more", "still", "most"]);
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
    let mut chat = Chat::new(20);
    let left = chat.shows();
    chat.returns();
    assert_eq!(chat.shows(), left);
    assert!(chat.follows());
}

/// Nor does what turns out much lower than it was move it, though the room below becomes more by that.
#[test]
fn what_its_reader_made_room_below_stays_where_it_is_as_the_chat_comes_back() {
    let mut chat = Chat::new(20);
    chat.high("r19", 40.);
    chat.high("read", 250.);
    chat.comes("m19", &["r19", "read", "a", "b"]);
    chat.rest();
    chat.column.touched(Some(10.));
    chat.opens("m19", &["r19", "read"]);
    chat.rest();
    assert_eq!((chat.at("read"), chat.column.space), (50., 200.));
    chat.turns_out("read", 50.);
    chat.returns();
    assert_eq!((chat.at("read"), chat.column.space), (50., 400.));
    // So it does in a window of another width, for which the message at its top is made and measured anew.
    chat.width = 700.;
    chat.comes("m18", &["r18"]);
    chat.returns();
    assert_eq!((chat.at("read"), chat.column.space), (50., 400.));
    // Where what the view hung on is a line by now, with much below that came since, it is at its end, and
    // nothing in between was laid out for that.
    let mut chat = Chat::new(20);
    chat.high("read", 30_000.);
    chat.comes("m19", &["read", "a", "b"]);
    chat.column.follow_end();
    chat.frame();
    chat.column.touched(Some(10.));
    chat.opens("m19", &["read"]);
    chat.rest();
    assert_eq!(chat.column.space, 200.);
    let names: Vec<String> = (0..400).map(|at| format!("call{at}")).collect();
    let mut rows = vec!["read"];
    rows.extend(names.iter().map(String::as_str));
    chat.comes("m19", &rows);
    chat.turns_out("read", 40.);
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
    let measured = chat.measured.len();
    assert!(measured < 20, "{measured} of 400 rows were measured");
}

/// A window can come back smaller than it went, or its message box grow just then: the end goes along with that
/// as ever, whatever text it takes out of sight at the top.
#[test]
fn a_chat_is_at_its_end_in_a_window_that_comes_back_smaller() {
    let more = [400., 500., 900.];
    // One that shows its beginning still is read from there as it goes on.
    for (view, highs) in [(300., &more[..]), (425., &more[..]), (700., &more[..1])] {
        for later in [false, true] {
            let mut chat = Chat::new(20);
            chat.live = true;
            chat.high("now", 60.);
            chat.comes("m20", &["r20", "said", "now"]);
            chat.writes("said", 400.);
            chat.rest();
            assert_eq!(chat.at("said"), 40.);
            if later {
                chat.returns();
            }
            chat.view = view;
            match later {
                true => chat.frame(),
                false => chat.returns(),
            }
            for high in highs {
                chat.writes("said", *high);
                chat.rest();
                let left = chat.left();
                assert!(left.abs() < 0.5, "{left} short in {view}, {high} high");
            }
        }
    }
}

/// A text nobody has seen begins at the top, though what stood above it is so much less by then that it would
/// have begun further up. One they had gone past is behind them still, whatever is said before it.
#[test]
fn a_text_that_came_out_of_sight_is_never_behind_its_reader() {
    for stays in [false, true] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.high("result", 800.);
        chat.high("now", 50.);
        chat.comes("m20", &["result", "now"]);
        chat.rest();
        assert!(chat.left().abs() < 0.01);
        match stays {
            true => chat.comes("m20", &["result", "said", "now"]),
            false => chat.comes("m20", &["said", "now"]),
        }
        chat.high("result", 40.);
        chat.writes("said", 1100.);
        chat.returns();
        assert_eq!(chat.at("said"), BEGINS, "{stays}");
        assert!(chat.follows() && !chat.column.is_moving());
        chat.ms += 1000;
        chat.frame();
        assert_eq!(chat.at("said"), BEGINS, "{stays}");
    }
    // The step between two texts it had gone past is folded, so that both are one by now: it is behind them still.
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.high("said", 600.);
    chat.high("now", 50.);
    chat.words.extend(["said".into(), "more".into()]);
    let steps = ["a", "b", "c", "d", "e", "f", "now"];
    chat.comes("m20", &[&["said", "step", "more"][..], &steps].concat());
    chat.rest();
    assert!(chat.left().abs() < 0.01);
    chat.comes("m20", &[&["said", "more"][..], &steps].concat());
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
    // So is one that is another row by then.
    chat.texts.insert("said".into(), "text".into());
    chat.comes("m20", &[&["said"][..], &steps].concat());
    chat.rest();
    chat.texts.insert("part".into(), "text".into());
    chat.high("part", 600.);
    chat.words.insert("part".into());
    chat.comes("m20", &[&["part"][..], &steps].concat());
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
}

/// Whoever has their chats go nowhere by themselves has the end they asked for as they come back.
#[test]
fn a_chat_that_goes_nowhere_by_itself_is_at_the_end_its_reader_asked_for() {
    let mut chat = Chat::new(20);
    chat.column.follow_as(Follows::Off);
    chat.frame();
    chat.comes("m20", &["r20", "a", "b", "c", "d", "e", "f", "g", "h"]);
    chat.frame();
    chat.column.ride_to_end();
    chat.frames(4);
    assert!(chat.column.is_moving());
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
}

/// Who is back from another window finds nothing on its way: the work above what a reply came to has folded, and
/// that was coming up. It does not jump under the press that brought them there.
#[test]
fn an_answer_that_was_coming_up_is_there_for_who_comes_from_another_window() {
    for pressed in [false, true] {
        let (mut chat, _) = at_work_after(1, 9, Follows::End);
        chat.ends(150., &["after"]);
        chat.frames(4);
        assert!(chat.column.is_moving() && chat.at("answer0") > 200.);
        if pressed {
            chat.column.press(10.);
        }
        chat.back = Some(false);
        chat.frame();
        if pressed {
            assert!(chat.at("answer0") > 200., "it moved under the press");
            chat.column.let_go();
            chat.frames(4);
        }
        assert!(!chat.column.is_moving(), "it goes on");
        assert_eq!(chat.at("answer0"), 166.);
    }
}

/// Whoever asked for the end of a chat that goes by the page is there as they come back, however short a while they
/// were away.
#[test]
fn a_chat_that_goes_by_the_page_is_at_the_end_its_reader_asked_for() {
    for unseen in [false, true] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.column.follow_as(Follows::Page);
        chat.frame();
        let names: Vec<String> = (0..20).map(|at| format!("call{at}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        chat.comes("m20", &names);
        chat.frames(4);
        chat.column.ride_to_end();
        chat.frames(20);
        assert!(chat.column.is_moving() && chat.left() > 100.);
        chat.ms += 1400;
        chat.back = Some(unseen);
        chat.frame();
        assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
        assert!(!chat.column.is_moving());
    }
}

/// Nothing is left of what showed as the window went: the reply that filled it failed, and another took its place.
#[test]
fn what_took_the_place_of_a_reply_out_of_sight_shows_as_if_it_had_been_seen_to_come() {
    for more in [false, true] {
        let (mut chat, _) = at_work(9, Follows::End);
        chat.messages.pop();
        chat.live = false;
        chat.answers(1200.);
        chat.answers.insert("answer0".into());
        chat.says("again", &[&["who"], &Chat::ANSWER[..]].concat());
        if more {
            chat.begins_another();
        }
        chat.returns();
        assert_eq!(chat.at("answer0"), BEGINS, "more came: {more}");
        assert!(!chat.column.is_moving());
    }
    for (high, top) in [(1200., BEGINS), (200., 250.)] {
        let (mut chat, _) = at_work(9, Follows::End);
        chat.messages.pop();
        chat.words.insert("said".into());
        chat.high("said", high);
        chat.says("again", &["who", "said", "now"]);
        chat.returns();
        assert_eq!(chat.at("said"), top);
        assert!(chat.follows() && !chat.column.is_moving());
    }
}

/// However long they hold the button with which they came back, what came meanwhile shows at its end after it.
#[test]
fn a_chat_is_at_its_end_once_its_reader_lets_go_however_long_they_held_it() {
    for unseen in [false, true] {
        let mut chat = on_its_way();
        let rows: Vec<String> = (0..30).map(|at| format!("more{at}")).collect();
        let more = rows.iter().map(String::as_str);
        let rows: Vec<&str> = ["r20", "call1", "call2"].into_iter().chain(more).collect();
        chat.column.press(100.);
        chat.comes("m20", &rows);
        chat.ms += 2000;
        chat.back = Some(unseen);
        chat.frame();
        let read = chat.shows();
        for ms in [900, 400, 900] {
            chat.ms += ms;
            chat.frame();
            assert_eq!(chat.shows(), read, "it is held");
        }
        chat.column.touched(Some(100.));
        assert!(chat.column.let_go());
        chat.frames(4);
        assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
        assert!(!chat.column.is_moving());
    }
}

/// A text they had gone past is behind them, also where something shows by now between it and the one it was one with.
#[test]
fn a_text_that_is_parted_from_another_is_no_new_one() {
    let mut chat = Chat::new(20);
    chat.live = true;
    chat.words.extend(["said".into(), "more".into()]);
    chat.high("more", 900.);
    let steps = ["a", "b", "c", "d", "e", "f"];
    chat.comes("m20", &[&["said", "more"][..], &steps].concat());
    chat.column.follow_end();
    chat.frame();
    assert!(chat.left().abs() < 0.01);
    chat.comes("m20", &[&["said", "thought", "more"][..], &steps].concat());
    chat.returns();
    assert!(chat.left().abs() < 0.01, "{} short of it", chat.left());
}

/// A page that was turning as its window went has turned for who comes back soon, by no more than there is below it.
/// Whoever holds the chat, or looks at something in it, has it where it was.
#[test]
fn a_page_that_was_turning_has_turned_as_the_chat_comes_back() {
    let brings = |chat: &mut Chat, steps: usize| {
        let names: Vec<String> = (0..steps).map(|at| format!("call{at}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        chat.comes("m20", &names);
    };
    let paged = |steps: usize| {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.column.follow_as(Follows::Page);
        chat.frame();
        brings(&mut chat, steps);
        chat.frame();
        chat
    };
    let turning = |steps: usize| {
        let mut chat = paged(steps);
        chat.ms += 13_000;
        chat.frames(20);
        assert!(chat.column.turn.is_some(), "a page turns");
        chat
    };
    for (steps, more) in [(1, 1), (2, 2), (20, 40)] {
        let mut chat = turning(steps);
        let turns = chat.column.turn.unwrap().min(chat.left());
        let past = chat.column.past() + turns;
        // What its reader is back at is told as something that came by itself, though it may be all there was.
        brings(&mut chat, more.max(steps));
        chat.returns_after(2000);
        assert!((chat.column.past() - past).abs() < 0.5, "{steps}");
        assert!(!chat.column.is_moving() && chat.column.space == 0.);
    }
    // One that had yet to turn does so before them.
    let mut chat = paged(20);
    chat.returns_after(11_800);
    assert!(!chat.column.is_moving());
    chat.ms += 200;
    chat.frames(4);
    assert!(chat.column.turn.is_some() && chat.column.is_moving());
    let holds: [fn(&mut Chat); 2] = [
        |chat| chat.column.press(100.),
        |chat| {
            let at = chat.column.row(17, "r17").unwrap();
            chat.column.show(at, [40., 10.], 0.);
        },
    ];
    for (at, holds) in holds.into_iter().enumerate() {
        let mut chat = turning(20);
        holds(&mut chat);
        chat.frame();
        let read = chat.shows();
        chat.returns_after(2000);
        assert_eq!(chat.shows(), read, "held by {at}");
    }
}

/// What comes a while after its reader came back glides as ever, whatever they clicked: before that while or after
/// it, and with a frame since they let go or none.
#[test]
fn what_comes_a_while_after_its_reader_came_back_glides_whatever_they_clicked() {
    for (before, after, clicks, frames) in [
        (10_000, 200, true, 4),
        (0, 10_000, true, 4),
        (0, 10_000, true, 3),
        (0, 10_000, true, 1),
        (0, 10_000, false, 0),
    ] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.comes("m20", &["r20"]);
        chat.returns();
        chat.ms += before;
        chat.column.press(100.);
        if clicks {
            chat.column.touched(Some(100.));
        } else {
            // One they hold for a while and let go of beside the chat.
            chat.frames(6);
        }
        chat.column.let_go();
        chat.frames(frames);
        chat.ms += after;
        chat.comes("m20", &["r20", "call1", "call2", "call3"]);
        chat.frames(8);
        let left = chat.left();
        assert!(chat.column.is_moving() && left > 200., "{left}, {frames}");
    }
}

/// The pages of a chat that goes on by those were not read either.
#[test]
fn a_chat_that_goes_by_the_page_is_at_its_end_as_it_comes_back() {
    for turns in [false, true] {
        let mut chat = Chat::new(20);
        chat.live = true;
        chat.column.follow_as(Follows::Page);
        chat.frame();
        let names: Vec<String> = (0..20).map(|at| format!("call{at}")).collect();
        let mut rows = vec!["r20"];
        rows.extend(names.iter().map(String::as_str));
        chat.comes("m20", &rows[..12]);
        chat.frames(4);
        if turns {
            chat.ms += 13_000;
            chat.frames(30);
            assert!(chat.column.is_moving(), "a page turns");
            // It has turned for who looked elsewhere for a moment, by as much as it was to.
            let past = chat.column.past() + chat.column.turn.unwrap();
            chat.returns_after(2000);
            assert!((chat.column.past() - past).abs() < 0.5);
            assert!(!chat.column.is_moving() && chat.left() > 100.);
        }
        chat.comes("m20", &rows);
        chat.returns();
        assert!(chat.left().abs() < 0.01 && !chat.column.is_moving());
        // From there on it goes by the page again.
        chat.ms += 1000;
        rows.extend(["more", "still more"]);
        chat.comes("m20", &rows);
        chat.frames(20);
        assert!(!chat.column.is_moving() && chat.left() > 100.);
        // Whoever only looked elsewhere for a moment reads on, until the page had its time.
        let read = chat.shows();
        chat.returns_after(5000);
        chat.returns_after(5000);
        assert_eq!(chat.shows(), read);
        chat.returns_after(5000);
        assert!(chat.left().abs() < 0.01 && !chat.column.is_moving());
        // What shows then has a page's time of its own, though it stood there all along.
        rows.push("said");
        chat.writes_among("m20", &rows, 900.);
        chat.returns();
        chat.returns();
        chat.ms += 1000;
        chat.frame();
        assert_eq!(chat.at("said"), BEGINS);
        assert!(!chat.column.is_moving());
    }
}

#[test]
fn a_reader_comes_back_to_where_they_were() {
    let mut chat = Chat::new(60);
    chat.says("m30", &["r30", "deep", "deeper"]);
    chat.frame();
    assert_eq!(chat.column.place(), None, "the end is no place");
    chat.column.scroll_to(3130.);
    chat.frame();
    let (row, y) = chat.shows()[0].clone();
    let place = chat.column.place().unwrap();
    // Another column over the same chat, as another window of it.
    let mut again = Chat::new(60);
    again.says("m30", &["r30", "deep", "deeper"]);
    again.column.go_back(place.clone());
    again.frame();
    assert_eq!(again.at(&row), y);
    assert!(!again.follows());
    // One whose chat is not all there yet waits for the rest, and goes there as it comes.
    let mut late = Chat::new(60);
    late.messages.truncate(3);
    late.sync();
    late.column.go_back(place.clone());
    late.frame();
    late.messages = again.messages.clone();
    late.sync();
    late.column.go_back(place.clone());
    late.frame();
    assert_eq!(late.at(&row), y);
    // Where its row is gone its message stands for it, and where that is, the end.
    let mut closed = Chat::new(60);
    let deep = Place {
        message: "m30".into(),
        row: "deep".into(),
        text: None,
        folds: false,
        offset: -20.,
        message_offset: -120.,
        space: 0.,
        follows: false,
    };
    closed.column.go_back(deep.clone());
    closed.frame();
    assert_eq!(closed.at("r30"), 0.);
    assert_eq!(
        closed.column.place(),
        Some(deep.clone()),
        "it waits for the rest"
    );
    closed.says("m30", &["r30", "deep"]);
    closed.column.look_again();
    closed.frame();
    assert_eq!(closed.at("deep"), -20.);
    closed.column.go_back(Place {
        message: "gone".into(),
        ..deep
    });
    closed.frame();
    assert!(closed.follows());
}

/// What leads to a reply shows it from where it begins, and waits for nothing more of it.
#[test]
fn a_message_is_gone_to_where_it_begins() {
    let mut chat = Chat::new(60);
    chat.says("m30", &["r30", "deep", "deeper"]);
    chat.frame();
    chat.column.go_back(Place::start_of("m30".into()));
    chat.frame();
    assert_eq!(chat.at("r30"), 40.);
    chat.scroll(60.);
    let at = chat.at("deep");
    chat.says("m30", &["r30", "deep", "deeper", "deepest"]);
    chat.column.look_again();
    chat.frame();
    assert_eq!(chat.at("deep"), at);
}

#[test]
fn the_thumb_stays_under_the_pointer_while_heights_are_found() {
    let mut chat = Chat::new(1000);
    chat.column.start_drag();
    let length = chat.column.length();
    let most = length - VIEW;
    for share in [0.75, 0.5, 0.25] {
        chat.column.scroll_to(most * share);
        chat.frame();
        assert_eq!(chat.column.length(), length);
        assert!((chat.column.past() - most * share).abs() < 1e-6);
        assert_eq!(chat.shows().len(), 6);
    }
    chat.column.scroll_to(0.);
    chat.frame();
    assert_eq!(chat.at("r0"), 0.);
    chat.column.scroll_to(most);
    chat.frame();
    assert_eq!(chat.at("r999"), 400.);
    assert!(chat.follows(), "its end is the chat's");
    chat.column.end_drag();
}

#[test]
fn a_column_laid_out_whole_is_as_long_as_its_rows_from_the_first() {
    let mut chat = Chat::new(0);
    chat.column.lay_out_whole(true);
    chat.high("r0", 140.25);
    for at in 0..12 {
        chat.says(&format!("m{at}"), &[&format!("r{at}")]);
    }
    chat.frame();
    assert_eq!(chat.column.length(), 1240.25);
    // Its end rests on a whole pixel of the display, and its rows where that leaves them.
    assert_eq!(chat.at("r11"), 400.25);
    chat.scroll(-8.);
    assert!(
        chat.measured
            .is_subset(&chat.shows().into_iter().map(|(row, _)| row).collect())
    );
}

/// The rows that both frames had, by how many pixels of the display each was drawn further down.
fn went(before: &[(String, f64)], after: &[(String, f64)], scale: f64) -> Vec<(String, f64)> {
    let was = |row: &str| before.iter().find(|(own, _)| own == row);
    let both = after.iter().filter_map(|(row, y)| {
        let (_, was) = was(row)?;
        Some((row.clone(), (y - was) * scale))
    });
    both.collect()
}

fn is_whole(pixels: f64) -> bool {
    (pixels - pixels.round()).abs() < 1e-3
}

/// Only so does it stay as it was drawn: until 2026-12-28 every row in sight was drawn again as another came into
/// sight above them, for all of them were moved by a part of a pixel.
#[test]
fn rows_go_by_whole_pixels_however_high_those_that_come_into_sight_above_turn_out() {
    for scale in [1., 1.25, 1.5, 1.75] {
        let mut chat = Chat::new(120);
        chat.scale = scale;
        for at in 0..120 {
            chat.high(&format!("r{at}"), 30.13 + f64::from(at * 37 % 91) * 1.37);
        }
        chat.column.forget_heights();
        chat.rest();
        // Up through what nobody saw before, and down again.
        for by in [-13.3; 200].into_iter().chain([21.7; 60]) {
            let before = chat.drawn();
            chat.scroll(by);
            for (row, by) in went(&before, &chat.drawn(), scale) {
                assert!(is_whole(by), "{row} went by {by} pixels at {scale}");
            }
            assert!(chat.column.nudge().abs() * scale <= 1. + 1e-6);
        }
    }
}

/// How much lies above them may turn out otherwise while nobody moves anything, as while all of a chat is gathered to
/// be copied.
#[test]
fn rows_that_rest_stay_where_they_are_drawn_whatever_is_made_above_them() {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut chat = Chat::new(60);
        chat.scale = scale;
        for at in 0..60 {
            chat.high(&format!("r{at}"), 30.13 + f64::from(at * 37 % 91) * 1.37);
        }
        chat.column.forget_heights();
        chat.rest();
        chat.scroll(-333.3);
        chat.rest();
        let before = chat.drawn();
        let past = chat.column.past();
        for message in 0..40 {
            chat.make(message);
            chat.frame();
            let went = went(&before, &chat.drawn(), scale);
            assert!(went.iter().all(|(_, by)| by.abs() < 1e-6), "{went:?}");
        }
        assert!(
            (chat.column.past() - past).abs() > 1.,
            "it is another guess"
        );
        // From there they go on as ever.
        chat.scroll(-13.3);
        let went = went(&before, &chat.drawn(), scale);
        assert!(went.iter().all(|(_, by)| is_whole(*by)), "{went:?}");
        assert!(
            went.iter()
                .all(|(_, by)| (by / scale - 13.3).abs() <= 1. / scale)
        );
    }
}

/// Nor do they go the other way with the next small step, for what lies above them being another part of a pixel by then.
#[test]
fn rows_go_no_other_way_than_they_are_scrolled() {
    for scale in [1., 1.25, 1.5, 2.] {
        let mut chat = Chat::new(60);
        chat.scale = scale;
        chat.rest();
        chat.scroll(-9.6875);
        for message in 0..50 {
            chat.make(message);
            chat.frame();
            let step = if message % 3 == 0 { 0.25 } else { -0.25 };
            let before = chat.drawn();
            chat.scroll(step);
            for (row, by) in went(&before, &chat.drawn(), scale) {
                assert!(
                    by * step < 1e-6,
                    "{row} went by {by} pixels for {step} at {scale}"
                );
            }
        }
    }
}

/// One that comes to be higher among them parts them by a part of a pixel: as many as can be stay as they were.
#[test]
fn most_rows_go_by_whole_pixels_as_one_among_them_comes_to_be_higher() {
    let mut chat = Chat::new(40);
    chat.rest();
    chat.scroll(-1200.);
    for turn in 0..12 {
        let row = chat.shows()[if turn % 2 == 0 { 1 } else { 4 }].0.clone();
        let before = chat.drawn();
        chat.turns_out(&row, 100.31 + f64::from(turn) * 0.47);
        chat.frame();
        let went = went(&before, &chat.drawn(), chat.scale);
        let whole = went.iter().filter(|(_, by)| is_whole(*by)).count();
        assert!(whole * 2 >= went.len(), "{went:?}");
    }
}

#[test]
fn only_what_shows_is_measured_with_a_frame() {
    let mut chat = Chat::new(0);
    let rows: Vec<String> = (0..10_000).map(|at| format!("call{at}")).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    chat.says("m0", &rows);
    chat.frame();
    assert_eq!(chat.measured.len(), 5);
    chat.scroll(-20.);
    assert_eq!(chat.measured.len(), 6);
    assert!(chat.made.is_empty(), "nothing changed");
    // Many screens on, still no more than shows.
    let past = chat.column.past();
    chat.column.scroll_to(past / 2.);
    chat.frame();
    assert!(chat.measured.len() <= 7, "{}", chat.measured.len());
}
