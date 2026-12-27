use super::*;
use crate::{
    look::fonts::Face,
    text::tree::{Lines, Link},
};
use gpui_kit::{FontFallbacks, FontFeatures, LineLayout, ShapedGlyph, ShapedRun, point, px};

/// Letters half as wide as they are high, for tests that count them.
pub struct Even;

impl Shaper for Even {
    fn shape(&self, text: &str, size: f32, _: &[(usize, Font)]) -> Arc<LineLayout> {
        let glyphs = text
            .char_indices()
            .enumerate()
            .map(|(count, (at, _))| ShapedGlyph {
                id: GlyphId(1),
                position: point(px(count as f32 * size / 2.), px(0.)),
                index: at,
                is_emoji: false,
            });
        Arc::new(LineLayout {
            font_size: px(size),
            width: px(text.chars().count() as f32 * size / 2.),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs: glyphs.collect(),
            }],
            len: text.len(),
            ..LineLayout::default()
        })
    }

    fn has(&self, _: &str, _: char) -> bool {
        true
    }

    fn is_there(&self, _: &str) -> bool {
        true
    }
}

pub fn sheet() -> Sheet {
    let face = Face {
        family: "Even".into(),
        fallbacks: FontFallbacks::from_fonts(Vec::new()),
        features: FontFeatures::default(),
        ascent: 1.,
        descent: 0.25,
    };
    Sheet {
        scale: 1.,
        size: 10.,
        weight: 400.,
        chat_scale: 1.,
        code_size: 10.,
        note: (8., 1.5),
        leading: 2.,
        tight: 1.2,
        tracking: 0.,
        leans: true,
        flat: false,
        chat: face.clone(),
        code: face,
    }
}

fn broken(text: Inline, width: i32) -> Paragraph {
    let sheet = sheet();
    let shaped = Shaped::new(&Arc::new(text), &sheet.plain(), &sheet, &Even);
    Rc::new(shaped).broken(Unit::whole(width))
}

fn plain(text: &str) -> Inline {
    let mut lines = Lines::new();
    lines.text(text, Style::default());
    lines.finish()
}

fn shown(lines: &Paragraph) -> Vec<String> {
    let text = &lines.shaped.text.text;
    let shows = |line: &Line| {
        let pieces = lines.pieces[line.pieces.clone()].iter();
        pieces.map(|piece| &text[piece.text.clone()]).collect()
    };
    lines.lines.iter().map(shows).collect()
}

#[test]
fn words_go_to_the_next_line_and_long_ones_are_cut() {
    // Ten letters fit.
    let lines = broken(plain("one two three four"), 50);
    assert_eq!(shown(&lines), ["one two", "three four"]);
    assert_eq!(lines.width, Unit::whole(50));
    assert_eq!(lines.height, Unit::whole(40));
    let lines = broken(plain("a abcdefghijklmnopqrstuvwx yz"), 50);
    assert_eq!(shown(&lines), ["a", "abcdefghij", "klmnopqrst", "uvwx yz"]);
    // One character stands in a line however narrow it is.
    assert_eq!(shown(&broken(plain("abc"), 1)), ["a", "b", "c"]);
}

#[test]
fn a_chip_keeps_its_edges_with_its_first_and_last_letters() {
    let mut text = Lines::new();
    text.text("run ", Style::default());
    text.code("cargo test", Style::default());
    text.text(" now", Style::default());
    // 4 letters of 5, an edge of 6, 5 letters of 4.3.
    let lines = broken(text.finish(), 48);
    assert_eq!(shown(&lines), ["run cargo", "test now"]);
    let [first, second] = &lines.chips[..] else {
        panic!("the chip stands in two lines");
    };
    assert_eq!((first.begins, first.ends), (true, false));
    assert_eq!((second.begins, second.ends), (false, true));
    assert_eq!((first.left, second.left), (Unit::whole(20), Unit::ZERO));
    assert_eq!(first.right, Unit::whole(26) + Unit::holding(21.5));
    // One pixel less, and its first word follows.
    let mut text = Lines::new();
    text.text("run ", Style::default());
    text.code("cargo test", Style::default());
    assert_eq!(shown(&broken(text.finish(), 47)), ["run", "cargo", "test"]);
}

#[test]
fn a_broken_line_ends_where_it_was_broken() {
    let mut text = Lines::new();
    text.text("a", Style::default());
    text.line_break(Style::default());
    text.line_break(Style::default());
    text.text("b", Style::default());
    text.line_break(Style::default());
    let lines = broken(text.finish(), 100);
    assert_eq!(shown(&lines), ["a", "", "b"]);
    assert_eq!(lines.height, Unit::whole(60));
}

#[test]
fn a_links_mark_is_as_large_as_its_text() {
    let mut text = Lines::new();
    let style = text.link(
        Link {
            address: Some("https://example.com/".into()),
            title: None,
            site: Some("https://example.com".into()),
            within: None,
        },
        Style::default(),
    );
    text.text("page", style);
    let lines = broken(text.finish(), 100);
    let line = &lines.lines[0];
    assert_eq!(lines.pieces[1].x, Unit::new(10.2) + Unit::new(3.4));
    assert_eq!(line.height, Unit::whole(20));
}

#[test]
fn places_in_the_text_and_in_the_line_answer_each_other() {
    let lines = broken(plain("one two three four"), 50);
    let second = &lines.lines[1];
    assert_eq!(lines.x_of(second, 8), 0.);
    assert_eq!(lines.x_of(second, 14), 30.);
    assert_eq!(lines.index_at(second, 29.), 14);
    assert_eq!(lines.index_at(second, 500.), 18);
    assert_eq!(lines.index_at(&lines.lines[0], 500.), 7);
    assert_eq!(lines.index_at(second, -5.), 8);
}
