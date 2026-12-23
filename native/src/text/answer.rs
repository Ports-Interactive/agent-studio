//! A reply's answer in the pieces a chat's column lays out one by one: each of its blocks, and what its
//! markers place between them (`answerParts` in markdown.ts). However long it is, only the pieces on
//! screen cost anything.
use super::{
    Artifacts, Blocks, Markdown, Said,
    document::{Document, Documents, Marker, Part},
    markdown,
};
use gpui_kit::{App, ElementId, SharedString};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    rc::Rc,
};

/// A piece of an answer.
pub enum Segment {
    /// One of its blocks.
    Text(TextBlock),
    /// Some of its blocks, where it is only gone through (`text::Passing`).
    Passed(Blocks),
    /// What stands at one of its markers.
    Placed(Marker),
}

/// A block of the text between two of the markers, with the room between it and the one before it.
#[derive(Clone)]
pub struct TextBlock {
    pub(super) parts: Rc<[Rc<Part>]>,
    pub(super) number: usize,
    /// How many pieces of text the answer has before this one's.
    group: usize,
}

impl TextBlock {
    /// A name for it that stays while the answer grows.
    pub fn key(&self) -> SharedString {
        format!("text:{}:{}", self.group, self.number).into()
    }

    /// A number that changes with what it shows and how high it is.
    pub fn version(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        let around = self.number.saturating_sub(1)..=self.number;
        for part in around.filter_map(|number| self.parts.get(number)) {
            part.number.hash(&mut hasher);
        }
        (self.number + 1 == self.parts.len()).hash(&mut hasher);
        hasher.finish()
    }

    /// It begins a text, as an answer or what follows something placed in it.
    pub fn is_first(&self) -> bool {
        self.number == 0
    }

    /// What it says.
    pub fn said(&self) -> Said {
        Said::blocks(std::slice::from_ref(&self.parts[self.number]))
    }

    /// Draws it, with everything [`Markdown`] offers for a text's own look.
    pub fn draw(&self, id: impl Into<ElementId>) -> Markdown {
        let mut drawn = markdown(id, "");
        drawn.block = Some(self.clone());
        drawn
    }
}

/// `source`, an answer, in its pieces. A marker whose id `places` does not know is left out, and the
/// text goes on over it.
pub fn segments(
    source: &SharedString,
    artifacts: Artifacts,
    places: impl FnMut(&Marker) -> bool,
    cx: &mut App,
) -> Vec<Segment> {
    let passed = cx.default_global::<Documents>().passed(source, artifacts);
    if let Some(passed) = passed {
        let text = |own: Range<usize>, group: usize| {
            vec![Segment::Passed(Blocks {
                name: format!("text:{group}").into(),
                said: passed.said.clone(),
                own,
            })]
        };
        return divided(&passed.markers, passed.said.len(), places, text);
    }
    let document = Document::of(source, artifacts, cx);
    let text = |own: Range<usize>, group: usize| {
        let parts: Rc<[Rc<Part>]> = document.parts[own].into();
        let block = |number| {
            Segment::Text(TextBlock {
                parts: parts.clone(),
                number,
                group,
            })
        };
        (0..parts.len()).map(block).collect()
    };
    divided(&document.markers, document.parts.len(), places, text)
}

/// `count` blocks divided by those of the markers between them that `places` knows: `text` makes the
/// segments of the blocks between two of them, which are the group so many of the text.
fn divided(
    markers: &[(usize, Marker)],
    count: usize,
    mut places: impl FnMut(&Marker) -> bool,
    text: impl Fn(Range<usize>, usize) -> Vec<Segment>,
) -> Vec<Segment> {
    let (mut segments, mut from, mut group) = (Vec::new(), 0, 0);
    let placed = markers.iter().filter(|(_, marker)| places(marker));
    let placed = placed.map(|(at, marker)| (*at, Some(marker)));
    for (at, marker) in placed.chain([(count, None)]) {
        if from < at {
            segments.extend(text(from..at, group));
            group += 1;
        }
        segments.extend(marker.cloned().map(Segment::Placed));
        from = at;
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Passage, Passing};
    use gpui_kit::TestAppContext;

    fn told(segments: &[Segment]) -> Vec<String> {
        let tell = |segment: &Segment| match segment {
            Segment::Text(text) => text.key().to_string(),
            Segment::Passed(blocks) => blocks.name().to_string(),
            Segment::Placed(marker) => marker.id.to_string(),
        };
        segments.iter().map(tell).collect()
    }

    /// Gone through, it says under the same names what its blocks do once they are drawn.
    #[gpui_kit::test]
    fn an_answer_that_is_gone_through_says_what_its_blocks_do(cx: &mut TestAppContext) {
        let source = "# One\n\nTwo **words**.\n\n<!-- visualize:chart -->\n\n- a\n- b\n\n\
                      | c | d |\n| --- | --- |\n| e | f |\n\n```rust\ng\nh\n```\n\n\
                      <!-- files:unknown -->\n\nLast.";
        let source = SharedString::from(source);
        let known = |marker: &Marker| &*marker.id != "unknown";
        let runs = |said: &Said| said.runs().map(str::to_owned).collect::<Vec<_>>();
        cx.update(|cx| {
            let mut drawn = Vec::new();
            for segment in segments(&source, Artifacts::Cards, known, cx) {
                match segment {
                    Segment::Text(text) => drawn.push((text.key(), runs(&text.said()))),
                    Segment::Placed(marker) => drawn.push((marker.id, Vec::new())),
                    Segment::Passed(_) => panic!("nobody goes through it"),
                }
            }
            let passing = Passing::new(vec![(source.clone(), Artifacts::Cards)]);
            let (segments, _) =
                passing.during(cx, |cx| segments(&source, Artifacts::Cards, known, cx));
            let mut passed = Vec::new();
            for segment in segments {
                match segment {
                    Segment::Passed(blocks) => {
                        let passage = Passage::Blocks(blocks);
                        for number in 0..passage.count() {
                            let name = passage.name(number);
                            assert_eq!(passage.number(&name), Some(number));
                            passed.push((name, runs(&passage.said(number)[0])));
                        }
                    }
                    Segment::Placed(marker) => passed.push((marker.id, Vec::new())),
                    Segment::Text(_) => panic!("it is only gone through"),
                }
            }
            assert_eq!(passed, drawn);
            assert_eq!(passed.len(), 7);
        });
    }

    #[gpui_kit::test]
    fn an_answer_is_split_at_its_markers_and_blocks(cx: &mut TestAppContext) {
        let source = "One.\n\nTwo.\n\n<!-- visualize:chart -->\n\nThree.\n\n\
                      <!-- files:unknown -->\n\nFour.\n\n<!-- artifact:page -->";
        cx.update(|cx| {
            let known = |marker: &Marker| &*marker.id != "unknown";
            let answer = segments(&source.into(), Artifacts::Cards, known, cx);
            let pieces = [
                "text:0:0", "text:0:1", "chart", "text:1:0", "text:1:1", "page",
            ];
            assert_eq!(told(&answer), pieces);
        });
    }

    #[gpui_kit::test]
    fn only_the_blocks_that_change_get_another_version(cx: &mut TestAppContext) {
        let version = |source: &str, number: usize, cx: &mut App| {
            let known = |_: &Marker| true;
            let answer = segments(&source.to_owned().into(), Artifacts::Cards, known, cx);
            match &answer[number] {
                Segment::Text(text) => text.version(),
                _ => 0,
            }
        };
        cx.update(|cx| {
            let before = "One.\n\nTwo.\n\nThree.\n\nFour";
            let after = "One.\n\nTwo.\n\nThree.\n\nFour goes on";
            assert_eq!(version(before, 0, cx), version(after, 0, cx));
            assert_eq!(version(before, 1, cx), version(after, 1, cx));
            assert_ne!(version(before, 3, cx), version(after, 3, cx));
        });
    }
}
