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
    live: bool,
    start: Instant,
    ms: u64,
    /// How often its messages changed by themselves.
    changes: u64,
    /// How often something its reader opened of them brought what it had to read first.
    arrived: u64,
    /// How often each row became another version of itself.
    versions: BTreeMap<String, u64>,
    /// The rows that grow at their end by themselves.
    go_on: HashSet<String>,
    /// The rows that were measured by the last frame.
    measured: HashSet<String>,
    made: Vec<String>,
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
            live: false,
            start: Instant::now(),
            ms: 0,
            changes: 0,
            arrived: 0,
            versions: BTreeMap::new(),
            go_on: HashSet::new(),
            measured: HashSet::new(),
            made: Vec::new(),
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

    fn high(&mut self, row: &str, height: f64) {
        self.heights.insert(row.into(), height);
    }

    /// The row becomes another version of itself, so high: what a call opens is in its own row.
    fn becomes(&mut self, row: &str, height: f64) {
        self.high(row, height);
        *self.versions.entry(row.into()).or_default() += 1;
        let holds = |(_, rows): &(String, Vec<String>)| rows.iter().any(|own| own == row);
        let message = self.messages.iter().position(holds).unwrap();
        self.column.stale(message);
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
            piece.goes_on(self.go_on.contains(row))
        };
        let pieces = rows.iter().map(piece);
        let made = Made {
            changes: self.changes,
            arrived: self.arrived,
            ..Made::default()
        };
        self.column.made(message, pieces.collect(), made);
    }

    /// Draws a frame, 8 ms after the last.
    fn frame(&mut self) {
        self.ms += 8;
        self.column.begin(Frame {
            width: self.width,
            height: self.view,
            scale: 1.5,
            now: self.now(),
            live: self.live,
        });
        self.measured.clear();
        self.made.clear();
        for _ in 0..100_000 {
            match self.column.step() {
                Step::Done => return,
                Step::Make(message) => self.make(message),
                Step::Measure(at) => {
                    let row = self.column.piece(at).key.to_string();
                    let height = self.heights.get(&row).copied().unwrap_or(100.);
                    self.measured.insert(row);
                    self.column.measured(at, height as f32);
                }
            }
        }
        panic!("the frame never came to its end");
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
    chat.says("m19", &["r19", "more", "a", "b", "c"]);
    chat.frame();
    assert_eq!((chat.at("r19"), chat.at("more")), (400., 460.));
    assert!(!chat.follows(), "what it opened lies below");
    // Closed again, the view stays, over blank space.
    chat.column.touched(Some(470.));
    chat.says("m19", &["r19", "more"]);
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
        chat.arrived += 1;
        chat.becomes("r1", 700.);
        chat.frame();
        assert_eq!((chat.at("r0"), chat.at("r1")), (0., 100.), "live {live}");
        assert!(!chat.follows(), "the end lies below now");
        // What the reply writes meanwhile moves nothing.
        chat.changes += 1;
        chat.says("m2", &["r2", "more"]);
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
        chat.arrived += 1;
        chat.becomes("r1", height);
        chat.rest();
        assert_eq!(chat.at("r1"), 100.);
        assert!(chat.follows());
    }
    chat.changes += 1;
    chat.says("m2", &["r2", "a", "b", "c"]);
    chat.rest();
    assert_eq!(chat.at("c"), 400.);
    assert!(chat.follows());
}

/// A chat shown again at its end reads again what its reader left open there, and stays at its end; so
/// does one whose reader went there after they pressed.
#[test]
fn what_arrives_unasked_is_followed() {
    let mut chat = Chat::new(20);
    chat.arrived += 1;
    chat.becomes("r18", 300.);
    chat.rest();
    assert_eq!(chat.at("r19"), 400.);
    assert!(chat.follows());
    chat.column.touched(Some(350.));
    chat.becomes("r18", 340.);
    chat.rest();
    assert!(!chat.follows(), "it opened further");
    chat.scroll(500.);
    assert!(chat.follows());
    chat.arrived += 1;
    chat.becomes("r18", 390.);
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
    chat.says("m19", &["r19"]);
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
    chat.says("m10", &["heading"]);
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
    chat.changes += 1;
    chat.says("m20", &["r20", "call1"]);
    chat.rest();
    assert_eq!(chat.at("call1"), 400.);
    assert!(chat.follows());
    // What the reader opens is theirs, as before.
    chat.column.touched(Some(100.));
    chat.says("m20", &["r20", "call1", "opened"]);
    chat.rest();
    assert_eq!(chat.at("call1"), 400.);
    assert!(!chat.follows());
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

#[test]
fn a_message_sent_from_the_end_glides_there() {
    let mut chat = Chat::new(20);
    chat.column.ride_to_end();
    chat.says("m20", &["mine"]);
    chat.says("m21", &["reply"]);
    let mut places = Vec::new();
    for _ in 0..1200 {
        chat.frame();
        places.push(chat.at("r19"));
        if chat.column.glide.is_none() {
            break;
        }
    }
    assert!(places.len() > 10, "it takes its time: {places:?}");
    assert!(
        places.is_sorted_by(|a, b| a >= b),
        "and never turns: {places:?}"
    );
    assert_eq!(chat.at("reply"), 400.);
    assert!(chat.follows());
    // The wheel takes it over, where it is.
    chat.column.ride_to_end();
    chat.says("m22", &["again"]);
    chat.frame();
    chat.frame();
    let at = chat.at("reply");
    chat.column.takes_over();
    chat.frame();
    assert_eq!(chat.at("reply"), at);
    assert!(!chat.follows());
    // From above the end it goes there too: what its reader sent comes into view.
    chat.column.ride_to_end();
    chat.rest();
    assert_eq!(chat.at("again"), 400.);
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
        offset: -20.,
        message_offset: -120.,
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
