//! Marks in the text of a region, for whoever looks for words in it (chat/find): each piece is told
//! what is looked for in it, and the elements that draw its text mark that where it stands.
use super::{
    chosen::{self, Place, Spot, Told},
    sought::Sought,
};
use gpui_kit::{App, Bounds, GlobalElementId, Pixels, Point, Window, point, px, size};
use std::{ops::Range, sync::Arc};

/// Some words in a piece: in which of its texts, in which run of that, and where there.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hit {
    pub text: usize,
    pub run: usize,
    pub from: usize,
    pub to: usize,
}

impl Hit {
    /// Whether it begins where `other` does, or after that.
    pub fn begins_from(&self, other: &Self) -> bool {
        let begins = |own: &Self| (own.text, own.run, own.from);
        begins(self) >= begins(other)
    }
}

/// What is marked in a piece: the words that are looked for, and which of them the reader is at, if
/// that is among them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Found {
    pub sought: Arc<Sought>,
    pub at: Option<Hit>,
}

/// What is marked in the text of one element.
pub struct Marks {
    sought: Arc<Sought>,
    at: Option<(Place, Range<usize>)>,
}

/// Some words that are marked, and whether they are those the reader is at.
#[derive(Clone, Debug, PartialEq)]
pub struct Marked {
    pub within: Range<usize>,
    pub is_at: bool,
}

impl Marks {
    /// Those of `told`, if anything in its piece is marked.
    pub fn of(told: &Told) -> Option<Self> {
        told.found(|found, runs, nth| {
            let at = found.at.as_ref();
            let at = at.filter(|at| at.text == nth && at.run < runs.count());
            Self {
                sought: found.sought.clone(),
                at: at.map(|at| (runs.place(at.run), at.from..at.to)),
            }
        })
    }

    /// What is marked of the run at `place`, of whose text `text` is what begins at its byte `from`.
    pub fn within(&self, place: Place, text: &str, from: usize) -> Vec<Marked> {
        let found = self.sought.within(text).into_iter();
        let marked = found.map(|own| {
            let within = own.start + from..own.end + from;
            let is_at = |at: &(Place, Range<usize>)| *at == (place, within.clone());
            Marked {
                is_at: self.at.as_ref().is_some_and(is_at),
                within,
            }
        });
        marked.collect()
    }
}

/// Whether the byte `at` is in any of `marked`, which stand one after another.
pub fn is_marked(marked: &[Marked], at: usize) -> bool {
    let next = marked.partition_point(|own| own.within.end <= at);
    marked.get(next).is_some_and(|own| own.within.contains(&at))
}

/// Where some words of a region lie, and what of the element that draws them is in sight, both in the
/// window's pixels.
#[derive(Clone, Copy, Debug)]
pub struct Lies {
    pub bounds: Bounds<Pixels>,
    pub sight: Bounds<Pixels>,
}

/// Where `hit` lies, in the piece `piece` of the region that is laid out now, once that piece was.
pub fn lies(piece: u64, hit: &Hit, window: &Window, cx: &mut App) -> Option<Lies> {
    let choice = chosen::of(window, cx);
    let told = choice.text(&choice.within()?, piece, hit.text)?;
    told.lies(hit.run, hit.from..hit.to, window)
}

/// The two ends of some words, by which they can be chosen, whether or not they are drawn by then.
#[derive(Clone)]
pub struct Ends {
    region: GlobalElementId,
    ends: (Spot, Spot),
}

/// The ends of `hit`, as `lies` finds it.
pub fn ends(piece: u64, hit: &Hit, window: &Window, cx: &mut App) -> Option<Ends> {
    let choice = chosen::of(window, cx);
    let region = choice.within()?;
    let ends = choice.text(&region, piece, hit.text)?.ends(hit)?;
    Some(Ends { region, ends })
}

impl Ends {
    /// Chooses the words, as a reader does who drags over them.
    pub fn choose(self, window: &mut Window, cx: &mut App) {
        chosen::of(window, cx).choose(self.region, self.ends);
        window.refresh();
    }
}

/// A region as one finds it by its name, wherever it is drawn: what its reader chose in it, and which
/// place in it is nearest to one in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct InRegion(GlobalElementId);

impl InRegion {
    /// The region that is laid out now.
    pub fn now(window: &Window, cx: &mut App) -> Option<Self> {
        chosen::of(window, cx).within().map(Self)
    }

    /// The place nearest to `at`: in which piece, and as words of no length there.
    pub fn nearest(&self, at: Point<Pixels>, window: &Window, cx: &mut App) -> Option<(u64, Hit)> {
        chosen::of(window, cx).nearest(&self.0, at, window)
    }

    /// Where its reader pressed last, or what they chose where it begins, while that is drawn.
    pub fn begun(&self, window: &Window, cx: &mut App) -> Option<(u64, Hit)> {
        chosen::of(window, cx).begun(&self.0)
    }

    /// The words its reader chose, where they stand in one line of one text.
    pub fn words(&self, window: &Window, cx: &mut App) -> Option<String> {
        chosen::of(window, cx).words(&self.0)
    }

    /// Each text drawn of the piece `piece`, by its runs.
    #[cfg(test)]
    pub fn texts(&self, piece: u64, window: &Window, cx: &mut App) -> Vec<Vec<String>> {
        let choice = chosen::of(window, cx);
        let texts = (0..).map_while(|nth| choice.text(&self.0, piece, nth));
        texts.map(|told| told.runs()).collect()
    }

    /// Where `hit` lies in the piece `piece`, as that was drawn last.
    #[cfg(test)]
    pub fn lies(&self, piece: u64, hit: &Hit, window: &Window, cx: &mut App) -> Option<Lies> {
        let told = chosen::of(window, cx).text(&self.0, piece, hit.text)?;
        told.lies(hit.run, hit.from..hit.to, window)
    }

    /// Lets go of what its reader chose.
    pub fn let_go(&self, window: &mut Window, cx: &mut App) {
        let choice = chosen::of(window, cx);
        if choice.has_begun(Some(&self.0)) && choice.clear() {
            window.refresh();
        }
    }
}

/// A place on the display as one in the window, which shows `scale` of its pixels in one.
pub fn in_window(corner: Point<f32>, own: Bounds<f32>, scale: f32) -> Bounds<Pixels> {
    let place = |at: f32| px(at / scale);
    Bounds::new(
        point(
            place(corner.x + own.origin.x),
            place(corner.y + own.origin.y),
        ),
        size(place(own.size.width), place(own.size.height)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_marked_where_any_of_the_words_is() {
        let marks = Marks {
            sought: Arc::new(Sought::new("an").unwrap()),
            at: Some(((0, 2, 0), 8..10)),
        };
        // The end of "a banana", as it stands in a longer run.
        let marked = marks.within((0, 2, 0), "a banana", 5);
        let own = |from: usize, is_at: bool| Marked {
            within: from..from + 2,
            is_at,
        };
        assert_eq!(marked, [own(8, true), own(10, false)]);
        assert!(!marks.within((0, 3, 0), "a banana", 5)[0].is_at);
        let letters = (5..13).filter(|at| is_marked(&marked, *at));
        assert_eq!(letters.collect::<Vec<_>>(), [8, 9, 10, 11]);
    }
}
