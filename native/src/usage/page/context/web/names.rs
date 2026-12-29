//! Where the names of a web's dots have room: beside their dots, clear of one another and of every other dot.
use std::{collections::HashMap, rc::Rc};
use unicode_segmentation::UnicodeSegmentation as _;

/// A part of the room, by its left, top, right and foot.
pub type Part = [f32; 4];

/// How large the squares are by which what has its place is found again.
const SQUARE: f32 = 48.;
/// How far a name is from its dot, beside it and below.
const BESIDE: f32 = 5.;
const BELOW: f32 = 2.;

/// On which side of its dot a name stands, in the order in which they are tried.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Right,
    Left,
    Below,
    Above,
}

/// What has its place in a room so wide and high.
#[derive(Default)]
pub struct Places {
    room: [f32; 2],
    squares: HashMap<(i32, i32), Vec<Taken>>,
    /// What had its place before all that, and stays there as others come and go.
    beneath: Vec<Rc<Places>>,
    /// A number of all that has one but dots, which whoever draws these knows.
    told: u64,
}

/// A part that is taken, with the dot it is of where it is one.
type Taken = (Part, Option<usize>);

fn meet(one: Part, other: Part) -> bool {
    one[0] < other[2] && other[0] < one[2] && one[1] < other[3] && other[1] < one[3]
}

/// The squares a part lies in.
fn squares(part: Part) -> impl Iterator<Item = (i32, i32)> {
    let [left, top, right, foot] = part.map(|at| (at / SQUARE).floor() as i32);
    (left..=right).flat_map(move |x| (top..=foot).map(move |y| (x, y)))
}

impl Places {
    pub fn new(wide: f32, high: f32) -> Self {
        Self {
            room: [wide, high],
            ..Self::default()
        }
    }

    /// Beside all that has its place in one of `beneath`, in the same room.
    pub fn over(beneath: Vec<Rc<Self>>) -> Self {
        Self {
            room: beneath.first().map(|own| own.room).unwrap_or_default(),
            beneath,
            ..Self::default()
        }
    }

    pub fn told(&self) -> u64 {
        self.told
    }

    /// Nothing else comes where `part` is, but for the name of `of` where that is a dot.
    pub fn takes(&mut self, part: Part, of: Option<usize>) {
        if of.is_none() {
            self.told = crate::ui::made_of((self.told, part.map(f32::to_bits)));
        }
        for square in squares(part) {
            self.squares.entry(square).or_default().push((part, of));
        }
    }

    /// Whether nothing is where `part` is, but for dots that are `own`.
    pub fn has_room(&self, part: Part, own: &dyn Fn(usize) -> bool) -> bool {
        let near = squares(part).filter_map(|square| self.squares.get(&square));
        let taken = |(other, by): &Taken| !by.is_some_and(own) && meet(*other, part);
        let mut beneath = self.beneath.iter();
        !near.flatten().any(taken) && beneath.all(|other| other.has_room(part, own))
    }

    /// Whether `part` is in the room, with nothing there but the dot `of`.
    fn is_free(&self, part: Part, of: usize) -> bool {
        let [wide, high] = self.room;
        let is_in = part[0] >= 0. && part[1] >= 0. && part[2] <= wide && part[3] <= high;
        is_in && self.has_room(part, &|dot| dot == of)
    }

    /// The side of the dot `of` where its name, `wide` and `high`, has room, which it takes: the one it `had` where
    /// that is free still, so that no name goes to and fro as the dots move.
    pub fn name(
        &mut self,
        of: usize,
        ((x, y), radius): ((f32, f32), f32),
        [wide, high]: [f32; 2],
        had: Option<Side>,
    ) -> Option<Side> {
        let (beside, below) = (radius + BESIDE, radius + BELOW);
        let part = |side: Side| {
            let (left, top) = match side {
                Side::Right => (x + beside, y - high / 2.),
                Side::Left => (x - beside - wide, y - high / 2.),
                Side::Below => (x - wide / 2., y + below),
                Side::Above => (x - wide / 2., y - below - high),
            };
            [left, top, left + wide, top + high]
        };
        let sides = [Side::Right, Side::Left, Side::Below, Side::Above];
        let mut sides = had.into_iter().chain(sides);
        let side = sides.find(|side| self.is_free(part(*side), of))?;
        self.takes(part(side), None);
        Some(side)
    }
}

/// From where a name so `wide` begins, on that side of the dot at `x` and `y`, and its middle.
pub fn begins((x, y): (f32, f32), radius: f32, side: Side, [wide, high]: [f32; 2]) -> (f32, f32) {
    let middle = high / 2.;
    match side {
        Side::Right => (x + radius + BESIDE, y - middle),
        Side::Left => (x - radius - BESIDE - wide, y - middle),
        Side::Below => (x - wide / 2., y + radius + BELOW),
        Side::Above => (x - wide / 2., y - radius - BELOW - high),
    }
}

/// About how many lines a text takes that is broken between its words, each line as wide as `most` letters.
pub fn rows(text: &str, most: usize) -> usize {
    let most = most.max(1);
    let (mut rows, mut used) = (0, most);
    for word in text.split_whitespace() {
        let long = word.chars().count();
        if used + 1 + long <= most {
            used += 1 + long;
            continue;
        }
        // One longer than a line goes on in the next.
        rows += long.div_ceil(most);
        used = (long - 1) % most + 1;
    }
    rows
}

/// As much of a name as is written, of one that is longer than so many letters, each with its accents.
pub fn cut(name: &str, most: usize) -> String {
    match name.grapheme_indices(true).nth(most) {
        Some((at, _)) => format!("{}…", name[..at].trim_end()),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: [f32; 2] = [60., 14.];

    fn room() -> Places {
        let mut places = Places::new(400., 200.);
        for (at, x) in [100., 190., 390.].into_iter().enumerate() {
            places.takes([x - 5., 95., x + 5., 105.], Some(at));
        }
        places
    }

    #[test]
    fn a_name_stands_clear_of_other_dots_and_names() {
        let mut places = room();
        let mut name =
            |of: usize, x: f32, had: Option<Side>| places.name(of, ((x, 100.), 5.), NAME, had);
        assert_eq!(name(0, 100., None), Some(Side::Right));
        // The room to the left of the second is taken by the name of the first.
        assert_eq!(name(1, 190., Some(Side::Left)), Some(Side::Right));
        // At the end of the room.
        assert_eq!(name(2, 390., None), Some(Side::Left));
        // Below and above it, once both of its sides are taken.
        assert_eq!(name(0, 100., None), Some(Side::Left));
        assert_eq!(name(0, 100., None), Some(Side::Below));
        assert_eq!(name(0, 100., None), Some(Side::Above));
        assert_eq!(name(0, 100., None), None);
        // It keeps to the side it had.
        let had = room().name(0, ((100., 100.), 5.), NAME, Some(Side::Above));
        assert_eq!(had, Some(Side::Above));
    }

    #[test]
    fn a_text_is_broken_between_its_words() {
        let of = |text: &str| rows(text, 10);
        assert_eq!((of(""), of("the wind"), of("the winds up")), (0, 1, 2));
        // Two of these have no room beside one another, though all letters would have it in fewer lines.
        assert_eq!(of("harbours harbours harbours"), 3);
        assert_eq!((of("0123456789"), of("0123456789 a")), (1, 2));
        assert_eq!(
            (of("0123456789abcde a b c"), of("0123456789abcde abcde")),
            (3, 3)
        );
        assert_eq!(rows("any", 0), 3);
    }

    #[test]
    fn a_long_name_is_cut_between_two_of_its_letters() {
        assert_eq!(cut("wind", 4), "wind");
        assert_eq!(cut("the wind", 4), "the…");
        assert_eq!(cut("ééééé", 3), "ééé…");
        assert_eq!(cut("e\u{301}e\u{301}e\u{301}", 2), "e\u{301}e\u{301}…");
    }

    #[test]
    fn what_stays_keeps_its_place_as_others_come() {
        let mut names = Places::new(400., 200.);
        names.takes([80., 93., 94., 107.], None);
        let mut places = Places::over(vec![Rc::new(room()), Rc::new(names)]);
        let at = |x: f32| ((x, 100.), 5.);
        // On the second dot there is room for what is that one's own alone.
        let on = [185., 90., 195., 110.];
        assert!(places.has_room(on, &|dot| dot == 1) && !places.has_room(on, &|dot| dot == 7));
        // A dot and a name leave no room at the right.
        assert_eq!(places.name(7, at(60.), [30., 14.], None), Some(Side::Left));
        assert_eq!(places.name(8, at(20.), [30., 14.], None), Some(Side::Below));
        // Which of its names and buttons there are tells one from another, and no dot.
        let mut other = room();
        assert_eq!(other.told(), room().told());
        other.takes([0., 0., 9., 9.], None);
        assert_ne!(other.told(), room().told());
    }

    #[test]
    fn a_name_begins_where_its_side_is() {
        let at = |side: Side| begins((100., 50.), 5., side, NAME);
        assert_eq!(at(Side::Right), (110., 43.));
        assert_eq!(at(Side::Left), (30., 43.));
        assert_eq!(at(Side::Below), (70., 57.));
        assert_eq!(at(Side::Above), (70., 29.));
    }
}
