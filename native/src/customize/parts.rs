//! Where the parts of the window lie while Customize is open, which the picker and the drawing of the window
//! go by. Nothing is told of that otherwise.
use super::bars::Bar;
use crate::{frame::Fit, kit::El};
use gpui_kit::{Bounds, Pixels, Point, Styled as _, canvas};
use std::cell::{Cell, RefCell};

/// What of Customize the parts of the window go by as they are drawn.
#[derive(Clone, Copy, Default, PartialEq)]
struct Turned {
    edits: bool,
    /// The bar whose buttons can be moved.
    arranges: Option<Bar>,
}

/// A part as it was drawn last.
#[derive(Clone, Copy)]
struct Lies {
    part: &'static str,
    /// Which of several it is, as the rows of a list are.
    of: u64,
    /// It is the one that shows, as the row of the open chat.
    on: bool,
    at: Bounds<Pixels>,
}

thread_local! {
    static TURNED: Cell<Turned> = Cell::default();
    static LIE: RefCell<Vec<Lies>> = RefCell::default();
    static FIT: Cell<Fit> = const { Cell::new(Fit { wide: 1280., high: 800. }) };
}

/// Answers whether anything is another than before.
pub(super) fn turn(edits: bool, arranges: Option<Bar>) -> bool {
    let now = Turned { edits, arranges };
    let before = TURNED.replace(now);
    if before.edits != edits {
        LIE.with_borrow_mut(Vec::clear);
    }
    before != now
}

pub(super) fn edits() -> bool {
    TURNED.get().edits
}

pub(super) fn arranges(bar: Bar) -> bool {
    TURNED.get().arranges == Some(bar)
}

/// The window is as large as this.
pub fn note_fit(fit: Fit) {
    FIT.set(fit);
}

pub(super) fn fit() -> Fit {
    FIT.get()
}

/// Which of several parts the one of `id` is.
pub fn of(id: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut hash = DefaultHasher::new();
    id.hash(&mut hash);
    hash.finish()
}

/// `own` as the part `id` of the window, which Customize names and frames. `of` tells one of several from
/// the others, and `on` says that it is the one that shows.
pub fn part(own: El, id: &'static str, of: u64, on: bool) -> El {
    let own = own.attr("data-part", id);
    if !TURNED.get().edits {
        return own;
    }
    let notes = canvas(
        move |at, _, _| {
            LIE.with_borrow_mut(|all| {
                all.retain(|own| (own.part, own.of) != (id, of));
                all.push(Lies {
                    part: id,
                    of,
                    on,
                    at,
                });
            });
        },
        |_, _, _, _| {},
    );
    own.still(notes.absolute().inset_0())
}

/// The part of the window at `at`, the innermost where one lies in another.
pub(super) fn under(at: Point<Pixels>) -> Option<(&'static str, Bounds<Pixels>)> {
    LIE.with_borrow(|all| {
        let size = |own: &Lies| own.at.size.width.as_f32() * own.at.size.height.as_f32();
        let there = all.iter().filter(|own| own.at.contains(&at));
        let least = there.min_by(|one, other| size(one).total_cmp(&size(other)));
        least.map(|own| (own.part, own.at))
    })
}

/// Where the part `id` lies: of several the one that shows, or else the first.
pub(super) fn place_of(id: &str) -> Option<Bounds<Pixels>> {
    LIE.with_borrow(|all| {
        let own = all.iter().filter(|own| own.part == id);
        let first = own.min_by(|one, other| {
            let key = |own: &Lies| (!own.on, own.at.top());
            let (one, other) = (key(one), key(other));
            one.0
                .cmp(&other.0)
                .then(one.1.as_f32().total_cmp(&other.1.as_f32()))
        });
        first.map(|own| own.at)
    })
}
