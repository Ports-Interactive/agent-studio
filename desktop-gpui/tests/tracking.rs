//! The two targets use the same shaped clusters, even when a fallback
//! font contributes the combining marks.
use gpui_kit::{FontId, GlyphId, LineLayout, ShapedGlyph, ShapedRun, WrappedLineLayout, point, px};
use std::sync::Arc;

fn run(id: usize, glyphs: &[(usize, f32)]) -> ShapedRun {
    ShapedRun {
        font_id: FontId(id),
        glyphs: glyphs
            .iter()
            .map(|&(index, x)| ShapedGlyph {
                id: GlyphId(index as u32 + 1),
                position: point(px(x), px(3.)),
                index,
                is_emoji: false,
            })
            .collect(),
    }
}

fn line(text: &str, runs: Vec<ShapedRun>) -> Arc<WrappedLineLayout> {
    Arc::new(WrappedLineLayout {
        unwrapped_layout: Arc::new(LineLayout {
            runs,
            width: px(28.),
            len: text.len(),
            ..LineLayout::default()
        }),
        wrap_width: Some(px(29.)),
        ..WrappedLineLayout::default()
    })
}

#[test]
fn shaped_spacing_is_local_and_uses_visual_clusters() {
    let text = "a\u{301}fiV";
    // Same source index for a pair, fallback for the mark, single fi ligature.
    let source = line(
        text,
        vec![
            run(1, &[(0, 0.), (0, 2.)]),
            run(2, &[(1, 0.5)]),
            run(1, &[(3, 7.5), (5, 19.)]),
        ],
    );
    assert!(Arc::ptr_eq(
        &source,
        &source.with_tracking(text, px(0.), None)
    ));
    let tracked = source.with_tracking(text, px(-1.), None);
    assert_eq!(tracked.width(), px(26.));
    assert_eq!(source.width(), px(28.));
    let adjusted = &tracked.unwrapped_layout.runs;
    assert_eq!(adjusted[0].glyphs[0].position.x, px(0.));
    assert_eq!(adjusted[0].glyphs[1].position.x, px(2.));
    assert_eq!(adjusted[1].glyphs[0].position.x, px(0.5));
    assert_eq!(adjusted[2].glyphs[0].position.x, px(6.5));
    assert_eq!(adjusted[2].glyphs[1].position.x, px(17.));
    assert_eq!(
        source.unwrapped_layout.runs[2].glyphs[1].position.x,
        px(19.)
    );
    for (before, after) in source.unwrapped_layout.runs.iter().zip(adjusted) {
        assert_eq!(before.font_id, after.font_id);
        for (before, after) in before.glyphs.iter().zip(&after.glyphs) {
            assert_eq!(before.index, after.index);
            assert_eq!(before.id, after.id);
            assert_eq!(before.position.y, after.position.y);
        }
    }
}

#[test]
fn visual_order_wraps_and_reflows_without_touching_the_cached_measurement() {
    let text = "abc";
    let source = line(text, vec![run(1, &[(0, 0.), (1, 9.), (2, 18.)])]);
    let expanded = source.with_tracking(text, px(2.), None);
    assert_eq!(expanded.wrap_boundaries.len(), 1);
    assert!(source.wrap_boundaries.is_empty());
    let shrunk = expanded.with_tracking(text, px(-2.), None);
    assert!(shrunk.wrap_boundaries.is_empty());
    assert_eq!(shrunk.width(), source.width());
    let rtl = line("אבג", vec![run(1, &[(4, 0.), (2, 9.), (0, 18.)])]);
    let tracked = rtl.with_tracking("אבג", px(-0.5), None);
    let glyphs = &tracked.unwrapped_layout.runs[0].glyphs;
    assert_eq!(glyphs[0].index, 4);
    assert_eq!(glyphs[1].position.x, px(8.5));
    assert_eq!(glyphs[2].position.x, px(17.));
}
