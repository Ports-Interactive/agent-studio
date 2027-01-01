//! The chat's column as numbers: how high each of its rows is as far as that is known, which of them
//! show, and where the view stays while they change. The element (element.rs) makes and measures
//! what `step` asks for, frame by frame, so only what is on screen costs anything.
//!
//! The view hangs on the row at its top, never on a distance from the chat's beginning: whatever
//! changes above, what is read stays where it is. A chat that follows its end hangs on that instead
//! (.claude/rules/chat-view.md).
mod laying;
mod rows;
#[cfg(test)]
mod sessions;
#[cfg(test)]
mod tests;

use super::{
    super::{
        Piece,
        seen_end::{AT_END, SeenEnd},
    },
    glide::{Glide, Rise},
};
use gpui_kit::SharedString;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// Less than this is a rounding of the layout.
const HAIR: f64 = 1e-6;
/// Blank space below the end is held from this many pixels on.
const LEAST: f64 = 1.;
/// How far below the view the end lies before a way back to it is offered.
const FAR: f64 = 64.;
/// A move further than this many views goes to its place at once, through rows never measured.
const LEAP: f64 = 3.;
/// How many frames what a press or a key changes may take to show.
const ANSWERS: u8 = 3;
/// How far below the top of the view a text begins that is longer than that.
const BEGINS: f64 = 24.;
/// How far down the view, of all of it, what a reply came to begins at most as it takes the place of its work.
const LOWEST: f64 = 0.6;
/// How high at most what stands below a text is taken for its own: the line that says it is being written, and
/// the room under that.
const UNDER: f64 = 60.;
/// How long a page of a chat stays before it goes on by most of a view.
const STAYS: Duration = Duration::from_secs(12);
/// How long after its reader is back at a column more of what came meanwhile may still come: what a step printed
/// and the size of a picture are asked for only once they are drawn.
const CATCHES_UP: Duration = Duration::from_millis(500);

/// How a chat goes on by itself as more of a reply comes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Follows {
    /// Tied to its end.
    #[default]
    End,
    /// By most of a view, which then stays a while.
    Page,
    /// Not at all.
    Off,
    /// At its end at once, where nothing is to move.
    AtOnce,
}

/// A row, and where it begins below the top of the view.
type Spot = (At, f64);

/// A row by its message's name and its own, which it keeps wherever it goes.
type Name = [SharedString; 2];

/// A row's place: its message's, and its own there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct At {
    pub message: usize,
    pub row: usize,
}

impl At {
    /// A number of its own among all rows of the column, which grows from each to the next, whether or
    /// not those between are made.
    pub fn number(self) -> u64 {
        ((self.message as u64) << 32) | self.row as u64
    }

    fn numbered(number: u64) -> Self {
        Self {
            message: (number >> 32) as usize,
            row: (number & u64::from(u32::MAX)) as usize,
        }
    }
}

struct Row {
    piece: Piece,
    /// As it was last laid out, or a guess until it is.
    height: f64,
    known: bool,
    /// Nobody laid it out ever.
    guess: bool,
    /// The frame its reader's opening or closing something made it for, or made it another version for: what
    /// it turns out higher or lower by is theirs.
    asked: u64,
    /// The frame it came with, or the row did that began its text before it.
    since: u64,
    /// The frame it was last laid out for.
    frame: u64,
}

/// What a message's rows were made of, by the numbers the chat gives for it (`Messages`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// Of all of it.
    pub generation: u64,
    /// How often it changed by itself.
    pub changes: u64,
    /// How often its reader opened or closed something in it.
    pub opened: u64,
    /// How often something they opened brought what it had to read first.
    pub arrived: u64,
}

impl Made {
    /// Whether its reader opened or closed something in it since `before`, or what they had opened came.
    fn opens(&self, before: &Self) -> bool {
        self.opened != before.opened || self.arrived != before.arrived
    }

    /// Whether what changed since `before` is the message's own doing, as what a running reply
    /// brings is, and not its reader's.
    fn is_by_itself(&self, before: &Self) -> bool {
        self.changes != before.changes && !self.opens(before)
    }
}

/// A message's rows, made once it comes near the view.
struct Group {
    id: SharedString,

    /// What its rows were made of last, and whether they have to be made again.
    made: Made,
    stale: bool,
    rows: Vec<Row>,
    /// The row with which what its reply came to begins, once that ended.
    answer: Option<usize>,
    /// All its rows', or a guess until they are made.
    height: f64,
}

/// What `Column::step` needs before the frame is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The rows of the message at this place (`Column::made`).
    Make(usize),
    /// How high this row is (`Column::measured`).
    Measure(At),
    /// The rows of `Column::shown` are laid out.
    Done,
}

/// A frame, as the element is about to draw it.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub width: f32,
    pub height: f64,
    /// How many of the display's pixels one of these takes.
    pub scale: f64,
    pub now: Instant,
    /// A reply of the chat runs, whose work folds as it goes.
    pub live: bool,
}

/// Where a reader was in a chat, to come back to (src/lib/chat-places.ts).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub message: SharedString,
    pub row: SharedString,
    /// The text that row is of, and how far below the top of the view that began: it can be other rows by then.
    pub text: Option<(SharedString, f64)>,
    /// Whether it is of the work of a reply, which can have folded by then.
    pub folds: bool,
    /// How far below the top of the view the row began, and the message.
    offset: f64,
    message_offset: f64,
    /// The blank space there was below the chat's end, which showed, and whether the chat followed that.
    space: f64,
    pub follows: bool,
}

impl Place {
    /// How far below the top of the view its message began: above that where it is less than nothing.
    pub fn above(&self) -> f64 {
        self.message_offset
    }

    /// Where the message `message` begins, a little below the top of the view.
    pub fn start_of(message: SharedString) -> Self {
        Self {
            message,
            row: SharedString::default(),
            text: None,
            folds: false,
            offset: 40.,
            message_offset: 40.,
            space: 0.,
            follows: false,
        }
    }
}

/// Where the next frame goes, when that is not where the last one was.
#[derive(Clone, Debug, PartialEq)]
enum Goes {
    /// To the end, which it follows from then on.
    End,
    /// By so many pixels, as the reader scrolls.
    By(f64),
    /// To this far from the beginning, as far as that is known, for which its reader goes up or down.
    To { past: f64, up: bool },
    /// Back to where its reader was.
    Back(Place),
    /// To where what this reply came to begins, or the next that did if that shows whole above more.
    Answer(SharedString),
}

/// A press or a key in the column, which may open or close something, or what something opened waited
/// for: what was at the top of the view, and what was pressed.
struct Touch {
    anchors: [Option<Spot>; 2],
    /// Where what was pressed closed over itself, the row before it takes its place.
    instead: Option<Spot>,
    /// How much longer the chat became by what its reader opened, or shorter by what they closed, once
    /// they did.
    opened: Option<f64>,
    left: u8,
}

/// Its reader is back at it: they could not see it, or were in another window beside it.
#[derive(Clone, Copy, Debug)]
struct Back {
    /// The first frame for them since.
    frame: u64,
    /// Until when what is new came while they were away, unless they press something: it waits for that.
    until: Option<Instant>,
    unseen: bool,
    /// The page they read is yet to have its time before them.
    page: bool,
}

/// The reader holds the scrollbar's thumb: how long the column was as they took it, where they put it
/// last, and whether that is anywhere else than where they took it.
struct Drag {
    content: f64,
    past: f64,
    moved: bool,
}

/// Its reader sent something that shows by now, since when, and whether a frame had it: the first has all of it,
/// however late it is.
struct Sent {
    at: Instant,
    drawn: bool,
}

/// Its reader asked for the end, while which text is last there is yet to be seen: since which frame, and the message
/// that was last then, up to which all is passed on the way there.
struct Asks {
    since: u64,
    last: Option<SharedString>,
}

/// The frame as it was laid out.
#[derive(Clone, Debug, Default)]
struct Laid {
    /// The rows on screen, with where each begins from the top of the view.
    rows: Vec<Spot>,
    /// Where the column's end lies, when its last row is among them.
    end: Option<f64>,
    space: f64,
    following: bool,
    /// How far it was moved down again, off its end or its beginning.
    shift: f64,
    /// Its end was put at the bottom of the view.
    at_end: bool,
    /// The frame of a glide it is, and how much of a page's turn is left.
    step: Option<super::glide::Step>,
    turn: Option<f64>,
    /// It is on its way to its end and stays here for this frame, from which it goes on so.
    rests: Option<Glide>,
    /// The text whose beginning it goes to, or stands at, and no further.
    begins: Option<At>,
}

/// How much blank space may show below the column's end.
#[derive(Clone, Copy, Debug)]
enum Blank {
    Any,
    UpTo(f64),
}

pub struct Column {
    groups: Vec<Group>,
    width: f32,
    view: f64,
    scale: f64,
    /// The room above its first row and below its last.
    pads: [f64; 2],
    frame: u64,
    now: Option<Instant>,
    live: bool,
    /// Every row is laid out, not only what shows.
    whole: bool,
    /// Since the last frame a message has other rows, or brought something by itself.
    brings: bool,
    /// The row the view hangs on, and where it begins from the top of the view.
    anchor: Option<Spot>,
    pub(super) following: bool,
    /// Blank space below the end that keeps the view in its place.
    space: f64,
    /// Where the end lay from the top of the view, while that is known.
    end: Option<f64>,
    goes: Option<Goes>,
    /// A place whose rows are not all there yet.
    waits: Option<Place>,
    touch: Option<Touch>,
    /// A button of the mouse is down in it.
    held: bool,
    /// Its reader looks at something in it that showed as they went to it, a match of Find: it stays until they are
    /// done with that.
    looks: bool,
    /// The messages its reader opened something in since they last went anywhere: what that waits for
    /// is theirs as well, once it comes.
    opened_in: HashSet<SharedString>,
    pub(super) glide: Option<Glide>,
    /// Its reader has just sent something: where that leads the chat it goes quickly.
    sent: Option<Sent>,
    /// The last text while its beginning is yet to come or shows, by its first row. It stays that until its
    /// reader or the chat itself goes on below the beginning, or the end of all shows without that: whatever
    /// else takes it out of sight, such as what gives way above, is no reason to go on.
    stays: Option<Name>,
    /// Its reader has asked for the end just now.
    asks: Option<Asks>,
    /// The text its reader reads on in, however long it is, by the row it begins with: they asked for its end, or
    /// went down past that row.
    reads: Option<Name>,
    /// What a reply came to, by its first row, while the chat is on its way there, or shows all of it at its end:
    /// from the one on it is read, and nothing but its reader moves the chat any more, and in the other it may
    /// yet turn out higher, as a picture in it does.
    answer: Option<Name>,
    /// That came since the last frame, or while its reader pressed something, and is yet to be gone to.
    comes: bool,
    /// The last message as the chat was laid out last, and the one before it.
    last: Option<[Option<SharedString>; 2]>,
    /// How much is left of a turn by a page.
    turn: Option<f64>,
    /// It comes up into its place, for what stood above it went.
    rise: Option<Rise>,
    back: Option<Back>,
    follows: Follows,
    /// Nothing is to move: it is at once wherever it goes.
    still: bool,
    /// Since when the view stands as it does, by which a page of it stays a while.
    stands: Option<Instant>,
    /// How high the view was as it was last laid out, and how long all of the column.
    was_high: f64,
    was_long: f64,
    drag: Option<Drag>,
    shown: Vec<Spot>,
    /// How far from the beginning the view is, as far as that is known.
    past: f64,
    /// How far all of it is drawn from where it lies, and how far it was as the first of the rows were that led to
    /// those on screen by now: where they lie by that is where they are drawn, but for less than a pixel.
    nudge: f64,
    phase: f64,
    /// How much further that came to be since it was last asked, without the view having moved.
    drift: f64,
    seen: SeenEnd,
    /// The mean height of the rows that were measured, and how many they are.
    mean: (f64, u32),
}

impl Default for Column {
    fn default() -> Self {
        Self {
            groups: Vec::new(),
            width: 0.,
            view: 0.,
            scale: 1.,
            pads: [0.; 2],
            frame: 0,
            now: None,
            live: false,
            whole: false,
            brings: false,
            anchor: None,
            following: true,
            space: 0.,
            end: None,
            goes: Some(Goes::End),
            waits: None,
            touch: None,
            held: false,
            looks: false,
            opened_in: HashSet::new(),
            glide: None,
            sent: None,
            stays: None,
            asks: None,
            reads: None,
            answer: None,
            comes: false,
            last: None,
            turn: None,
            rise: None,
            back: None,
            follows: Follows::End,
            still: false,
            stands: None,
            was_high: 0.,
            was_long: 0.,
            drag: None,
            shown: Vec::new(),
            past: 0.,
            nudge: 0.,
            phase: 0.,
            drift: 0.,
            seen: SeenEnd::default(),
            mean: (24., 1),
        }
    }
}

/// What the reader does.
impl Column {
    /// Goes to `past` from the beginning, as the wheel, a key or the scrollbar asks.
    pub fn scroll_to(&mut self, past: f64) {
        self.waits = None;
        // Whoever scrolls has its place in 32 bits, a hair above or below where it is. That is no step up.
        let hair = (past.abs() * f64::from(f32::EPSILON) * 2.).max(HAIR);
        if let Some(drag) = &mut self.drag {
            // Held still it tells of its place too, and goes nowhere.
            let by = past - drag.past;
            if by.abs() < if drag.moved { hair } else { 1. } {
                return;
            }
            // The thumb goes along the column as it was when it was taken, whatever came below meanwhile.
            let most = (drag.content - self.view).max(1.);
            (drag.past, drag.moved) = (past, true);
            self.goes = Some(Goes::To {
                past: (past / most).max(0.) * (self.content() - self.view).max(0.),
                up: by < 0.,
            });
            return;
        }
        let by = past - self.past;
        let by = if by.abs() <= hair { 0. } else { by };
        // Further than is known of there is no place yet: rows are gone through one after another.
        let is_known = past >= 0. && past <= self.range();
        self.goes = Some(match is_known && by.abs() > self.view * LEAP {
            true => Goes::To { past, up: by < 0. },
            false => Goes::By(by),
        });
    }

    /// The reader asked to go down, with the wheel, a key or the scrollbar. A chat at its end goes
    /// no further, and follows it again.
    pub fn asks_down(&mut self, now: Instant) {
        self.waits = None;
        self.seen
            .down(self.knows_below().then(|| self.range()), now);
        if self.goes.is_none() && self.range() - self.past < AT_END {
            self.following = true;
        }
    }

    /// The reader turned back up. Going there is what has the chat follow its end no longer (`scrolled`), and
    /// not that they asked: something within it may take the turn, and at its beginning it goes nowhere.
    pub fn turns_up(&mut self) {
        self.waits = None;
        self.seen.up();
    }

    /// The reader does something here, and so waits no longer for the rest of the place they came back to.
    pub fn waits_no_more(&mut self) {
        self.waits = None;
    }

    /// Something was pressed `y` below the top of the view, or a key was in a row there, which may
    /// open or close something.
    pub fn touched(&mut self, y: Option<f64>) {
        self.waits = None;
        let pressed = y.and_then(|y| {
            let mut rows = self.shown.iter().rev();
            rows.find(|(_, top)| *top <= y).copied()
        });
        self.touch = Some(Touch {
            anchors: [self.shown.first().copied(), pressed],
            instead: None,
            opened: None,
            left: ANSWERS,
        });
    }

    /// A button of the mouse went down `y` below the top of the view. Until it comes up the chat does not
    /// go on by itself, so that a press meets what it was meant for.
    pub fn press(&mut self, y: f64) {
        self.held = true;
        self.touched(Some(y));
    }

    /// The button came up, wherever that was, on its scrollbar as well. Answers whether the chat goes on now,
    /// and has to be drawn.
    pub fn let_go(&mut self) -> bool {
        let was_held = self.is_held();
        (self.held, self.drag) = (false, None);
        let goes_on = self.comes || self.following && self.range() - self.past > HAIR;
        if was_held && !goes_on {
            // Nothing that came while they were away waited for that.
            self.back = None;
        }
        was_held && goes_on
    }

    /// Whether its reader holds it where it is, with the mouse in it or on its scrollbar, or looks at something.
    fn is_held(&self) -> bool {
        self.held || self.drag.is_some() || self.looks
    }

    /// Whether they look at something that showed as they went to it.
    pub fn is_looked_at(&self) -> bool {
        self.looks
    }

    /// They are done with that, and the chat goes on as it did.
    pub fn looks_away(&mut self) {
        self.looks = false;
    }

    /// Whether they do, or pressed something just now that may open yet.
    fn is_pressed(&self) -> bool {
        self.is_held() || self.touch.is_some()
    }

    /// The first frame shows the beginning, and not the end.
    pub fn begin_at_start(&mut self) {
        self.goes = Some(Goes::To {
            past: 0.,
            up: false,
        });
        self.following = false;
    }

    /// Its reader is back at it with the frame that began: `unseen` where they could not see it since the one
    /// before, else from another window. What came meanwhile shows at once, where that led a chat that follows its
    /// end, and nothing of the way there (`caught_up`). Whether they were at it before.
    pub fn comes_back(&mut self, unseen: bool) -> bool {
        // One that shows for the first time begins wherever it is told to.
        if self.last.is_none() {
            return false;
        }
        let now = self.now.expect("a frame began");
        // A page that had its time while nobody saw it is behind them, and what shows from now on has its own.
        let stood = self
            .stands
            .map(|since| now.saturating_duration_since(since));
        let is_over = unseen && stood.is_some_and(|stood| stood >= STAYS);
        if is_over {
            self.stands = Some(now);
        }
        // On the way to the end they asked for they read no page.
        let reads = self.glide.is_none() || self.turn.is_some();
        let page = self.follows == Follows::Page && self.live && reads && !is_over;
        if unseen {
            // What was pressed before has long done what it does, once a frame showed that.
            self.touch
                .take_if(|touch| !self.held && touch.left < ANSWERS);
            self.rise = None;
        }
        self.back = Some(Back {
            frame: self.frame,
            until: Some(now + CATCHES_UP),
            unseen,
            page,
        });
        true
    }

    /// Whether it is where what is new leads at once: that came while its reader was away, who holds it nowhere, reads
    /// no page of it and has it go on by itself.
    fn catches_up(&self) -> bool {
        let Some(back) = self.back.filter(|_| self.following && !self.is_pressed()) else {
            return false;
        };
        let goes = self.follows != Follows::Off || self.glide.is_some();
        goes && (!back.page || self.answer_at().is_some())
    }

    /// The next frame shows what `reply` came to from where that begins, or the next that did if that shows whole and
    /// more came after it; or the end, where all of it shows there or none came to anything.
    pub fn show_answer(&mut self, reply: SharedString) {
        self.goes = Some(Goes::Answer(reply));
    }

    /// Goes to the end and follows it.
    pub fn follow_end(&mut self) {
        (self.waits, self.touch, self.looks) = (None, None, false);
        self.goes = Some(Goes::End);
        self.space = 0.;
        self.following = true;
    }

    /// Whether the chat follows its end, or shows it: a message sent now glides there.
    pub fn is_at_its_end(&self) -> bool {
        self.following || self.range() - self.past < AT_END
    }

    /// Whether its reader turned up since the last frame, which the next one shows.
    pub fn is_left(&self) -> bool {
        match self.goes {
            Some(Goes::By(by)) => by < 0.,
            Some(Goes::To { up, .. }) => up,
            _ => false,
        }
    }

    /// Goes on to its very end from wherever it is, slowly, and follows it: its reader asked for that.
    pub fn ride_to_end(&mut self) {
        if self.anchor.is_none() {
            return;
        }
        // Nothing pressed before that has it stay, nor a page that was turning, nor an answer to read.
        (self.waits, self.goes, self.touch, self.turn) = (None, None, None, None);
        (self.answer, self.comes, self.looks) = (None, false, false);
        // Whoever asks looks on.
        (self.back, self.sent) = (None, None);
        self.glide = Some(Glide::default());
        let last = self.groups.last().map(|group| group.id.clone());
        let since = self.frame;
        (self.following, self.asks) = (true, Some(Asks { since, last }));
        self.opened_in.clear();
    }

    /// Does so quickly, for its reader sends something at `now`, which comes into view there.
    pub fn hurry_to_end(&mut self, now: Instant) {
        self.ride_to_end();
        self.hurries(now);
    }

    /// What its reader sent shows as of `now`. That leads the chat nowhere it does not go by itself, but quickly
    /// where it does. What comes after it is followed as slowly as ever.
    pub fn hurries(&mut self, now: Instant) {
        self.sent = Some(Sent {
            at: now,
            drawn: false,
        });
    }

    /// The row at `at` by its name.
    fn named(&self, at: At) -> Name {
        let group = &self.groups[at.message];
        [group.id.clone(), group.rows[at.row].piece.key.clone()]
    }

    /// Whether the row at `at` has this name.
    fn is_named(&self, name: &Option<Name>, at: At) -> bool {
        let group = &self.groups[at.message];
        name.as_ref().is_some_and(|[message, row]| {
            group.id == *message && group.rows[at.row].piece.key == *row
        })
    }

    /// The first row of what a reply came to, while the chat goes there. One that the view shows whole is passed
    /// by what comes after it.
    fn answer_at(&self) -> Option<At> {
        let at = self.answer_row()?;
        let is_last = at.message + 1 == self.groups.len();
        (is_last || self.reaches_past(at)).then_some(at)
    }

    /// Where the row is with which that begins.
    fn answer_row(&self) -> Option<At> {
        let [id, key] = self.answer.as_ref()?;
        let message = self.groups.iter().rposition(|group| group.id == *id)?;
        self.row(message, key)
    }

    /// Whether a message goes on below the view from the row at `at` on, where that begins at its top.
    fn reaches_past(&self, at: At) -> bool {
        let room = self.view - BEGINS - self.pads[1];
        let rows = self.groups[at.message].rows[at.row..].iter();
        let mut high = 0.;
        let mut bottoms = rows.map(|row| {
            high += row.height;
            high
        });
        bottoms.any(|bottom| bottom > room)
    }

    /// How it goes on by itself from now on.
    pub fn follow_as(&mut self, follows: Follows) {
        self.follows = follows;
    }

    /// Whether nothing is to move from now on, for one that does not go on by itself either.
    pub fn keep_still(&mut self, still: bool) {
        self.still = still;
    }

    /// Whether it is at once wherever it goes.
    fn is_still(&self) -> bool {
        self.still || self.follows == Follows::AtOnce
    }

    /// Whether its reader has just asked for the end, and passes the message at `message`, which was there by then.
    fn passes(&self, message: usize) -> bool {
        let last = self.asks.as_ref().and_then(|asks| asks.last.as_ref());
        let is_it = |last: &SharedString| self.groups.iter().rposition(|own| own.id == *last);
        last.and_then(is_it).is_some_and(|last| message <= last)
    }

    /// Whether its reader reads on in a text that begins with the row at `from` or one below it in its message.
    fn reads_on(&self, from: At) -> bool {
        let group = &self.groups[from.message];
        let mut below = group.rows[from.row..].iter();
        self.reads.as_ref().is_some_and(|[message, row]| {
            group.id == *message && below.any(|own| own.piece.key == *row)
        })
    }

    /// Whether the text that begins with the row at `at` came while its reader was away.
    fn is_new(&self, at: At) -> bool {
        self.catches_up() && self.groups[at.message].rows[at.row].since == self.frame
    }

    /// The row the last text of its last message begins with, or the last comment of those that follow one
    /// another there.
    fn last_begun(&self) -> Option<At> {
        let (first, _) = self.last_text()?;
        let mut rows = self.groups[first.message].rows.iter();
        let named = rows.rposition(|row| row.piece.begins);
        let row = named.map_or(first.row, |named| named.max(first.row));
        Some(At { row, ..first })
    }

    /// Where the last text of its last message begins, and how high it is: the rows of words that follow one
    /// another last. Those of the work above what a reply came to are none of it.
    fn last_text(&self) -> Option<Spot> {
        let message = self.groups.len().checked_sub(1)?;
        let group = &self.groups[message];
        let (rows, from) = (&group.rows, group.answer.unwrap_or(0));
        let last = from + rows[from..].iter().rposition(|row| row.piece.words)?;
        let before = rows[from..last].iter().rposition(|row| !row.piece.words);
        let row = before.map_or(from, |at| from + at + 1);
        let high = rows[row..=last].iter().map(|row| row.height).sum();
        Some((At { message, row }, high))
    }

    /// Whether it moves by itself, so another frame has to follow.
    pub fn is_moving(&self) -> bool {
        (self.glide.is_some() || self.comes) && !self.is_held() || self.rise.is_some()
    }

    /// The first row that reaches down to `above` pixels over the top of the view, with its message, while
    /// that follows its end.
    pub fn first_in_sight(&self, above: f64) -> Option<(usize, SharedString)> {
        let (first, mut top) = *self.shown.first()?;
        let mut at = first;
        while at.row > 0 && top > -above {
            at.row -= 1;
            top -= self.groups[at.message].rows[at.row].height;
        }
        Some((
            at.message,
            self.groups[at.message].rows.get(at.row)?.piece.key.clone(),
        ))
    }

    /// The message that shows at `y` below the top of the view.
    pub fn message_at(&self, y: f64) -> Option<SharedString> {
        let (at, _) = self.shown.iter().rev().find(|(_, top)| *top <= y)?;
        Some(self.groups[at.message].id.clone())
    }

    /// Goes to the row `key` of the message `message`, which its reader reads from there on.
    pub fn seek(&mut self, message: SharedString, key: SharedString) {
        self.go_back(Place {
            message,
            row: key,
            text: None,
            folds: false,
            offset: 40.,
            message_offset: 40.,
            space: 0.,
            follows: false,
        });
        self.following = false;
    }

    /// How far its end lies below the view, as far as that is known.
    #[cfg(feature = "checks")]
    pub fn short_of_end(&self) -> f64 {
        self.range() - self.past
    }

    /// Whether there is more of it than its view shows.
    pub fn scrolls(&self) -> bool {
        self.range() > 0.5
    }

    /// Whether a way back to the end is offered: the chat does not follow it, and it lies more than
    /// a few lines below.
    pub fn offers_end(&self) -> bool {
        let stays = !self.following || self.looks;
        stays && self.content() - self.past - self.view > FAR
    }

    /// Where the reader is, unless that is the end with nothing blank below it.
    pub fn place(&self) -> Option<Place> {
        if let Some(waits) = &self.waits {
            return Some(waits.clone());
        }
        // On its way to what its reply came to it is as good as there.
        let goes = self.glide.is_some() || self.comes;
        let answer = self.answer_at().filter(|_| goes);
        let answer = answer.map(|at| (at, BEGINS));
        let is_blank = self.space > HAIR;
        if answer.is_none() && self.is_at_its_end() && !is_blank {
            return None;
        }
        let (at, offset) = answer.or(self.anchor)?;
        let group = &self.groups[at.message];
        let above = |from: usize| -> f64 {
            let rows = group.rows[from..at.row].iter();
            rows.map(|row| row.height).sum()
        };
        let piece = &group.rows.get(at.row)?.piece;
        let begins = |row: &Row| row.piece.begins && row.piece.text == piece.text;
        let text = piece.text.clone().and_then(|text| {
            let from = group.rows[..=at.row].iter().rposition(begins)?;
            Some((text, offset - above(from)))
        });
        Some(Place {
            message: group.id.clone(),
            row: piece.key.clone(),
            text,
            folds: piece.folds,
            offset,
            message_offset: offset - above(0),
            space: self.space,
            follows: is_blank && answer.is_none() && self.is_at_its_end(),
        })
    }

    /// Goes to something in the row at `at`, which begins so far into it and is so high: it lies a third
    /// down the view then, unless the view shows it already, below the first `covered` of it.
    pub fn show(&mut self, at: At, [into, height]: [f64; 2], covered: f64) {
        let shown = self.shown.iter().find(|(row, _)| *row == at).copied();
        let shows = |(_, y): &Spot| y + into >= covered && y + into + height <= self.view;
        if let Some(spot) = shown.filter(shows)
            && self.goes.is_none()
        {
            (self.looks, self.anchor) = (true, Some(spot));
            return;
        }
        let group = &self.groups[at.message];
        let own = group.rows[..at.row].iter().map(|row| row.height);
        let offset = self.view / 3. - into;
        self.go_back(Place {
            message: group.id.clone(),
            row: group.rows[at.row].piece.key.clone(),
            text: None,
            folds: false,
            message_offset: offset - own.sum::<f64>(),
            offset,
            space: 0.,
            follows: false,
        });
        self.following = false;
    }

    /// Goes back to where the reader was, or to the end where that is gone.
    pub fn go_back(&mut self, place: Place) {
        (self.goes, self.looks) = (Some(Goes::Back(place)), false);
    }

    /// What a place waited for may have come.
    pub fn look_again(&mut self) {
        if self.goes.is_none()
            && let Some(place) = self.waits.take()
        {
            self.goes = Some(Goes::Back(place));
        }
    }

    pub fn past(&self) -> f64 {
        match (&self.drag, &self.goes) {
            (Some(drag), _) => drag.past,
            (_, Some(Goes::By(by))) => self.past + by,
            (_, Some(Goes::To { past, .. })) => *past,
            _ => self.past,
        }
    }

    /// How long the scrollbar has it, blank space included.
    pub fn length(&self) -> f64 {
        let content = self.drag.as_ref().map(|drag| drag.content);
        content.unwrap_or_else(|| self.content() + self.space)
    }

    pub fn take_drift(&mut self) -> f64 {
        std::mem::take(&mut self.drift)
    }

    /// The reader took the scrollbar's thumb: until they let go of it the chat goes where that does.
    pub fn start_drag(&mut self) {
        self.waits = None;
        self.drag = Some(Drag {
            content: self.content() + self.space,
            past: self.past,
            moved: false,
        });
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }
}
