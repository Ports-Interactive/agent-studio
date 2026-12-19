//! Relate GPUI's visual order to user-perceived characters. The native
//! shaper supplies the baseline, bidirectional order, and ligature clusters.
//! A CSS face replaces only a complete, contiguous visual span. Keep the
//! original bytes and glyphs for tabs and ambiguous spans.
use gpui::{FontId, FontRun, LineLayout, Pixels};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct Cluster {
    pub source: Range<usize>,
    pub glyphs: Range<usize>,
    pub font: FontId,
    pub x: Pixels,
    pub end_x: Pixels,
    fragmented: bool,
}

/// 'runs' indexes UTF-8 bytes, the line contains glyphs in paint order.
/// Adjacent paint-only style changes must not split a single grapheme.
pub(super) fn spans(
    text: &str,
    runs: &[FontRun],
    layout: &LineLayout,
    is_css: impl Fn(FontId) -> bool,
) -> Vec<Cluster> {
    let mut runs = runs.iter().peekable();
    let mut current = runs.next();
    let mut end = current.map_or(0, |run| run.len);
    let mut spans = Vec::new();
    for (start, grapheme) in text.grapheme_indices(true) {
        while end <= start {
            current = runs.next();
            let Some(run) = current else { break };
            end += run.len;
        }
        let Some(run) = current else { break };
        if !is_css(run.font_id) || grapheme.starts_with(char::is_control) {
            continue;
        }
        while let Some(next) = runs.next_if(|next| next.font_id == run.font_id) {
            end += next.len;
        }
        if start + grapheme.len() <= end {
            spans.push(Cluster {
                source: start..start + grapheme.len(),
                glyphs: 0..0,
                font: run.font_id,
                x: Pixels::ZERO,
                end_x: Pixels::ZERO,
                fragmented: false,
            });
        }
    }
    if spans.is_empty() {
        return spans;
    }
    let mut glyphs = layout
        .runs
        .iter()
        .flat_map(|r| &r.glyphs)
        .enumerate()
        .peekable();
    let mut index = 0;
    while let Some((i, glyph)) = glyphs.next() {
        // The common left-to-right case advances one cluster. Look up
        // reordered runs by byte offset, never by sorting source text.
        if spans
            .get(index)
            .is_none_or(|c| !c.source.contains(&glyph.index))
        {
            if spans
                .get(index + 1)
                .is_some_and(|c| c.source.contains(&glyph.index))
            {
                index += 1;
            } else {
                index = spans.partition_point(|c| c.source.end <= glyph.index);
            }
        }
        let Some(span) = spans
            .get_mut(index)
            .filter(|c| c.source.contains(&glyph.index))
        else {
            continue;
        };
        if span.glyphs.is_empty() {
            span.glyphs = i..i + 1;
            span.x = glyph.position.x;
        } else {
            span.fragmented |= span.glyphs.end != i;
            span.glyphs.end = i + 1;
        }
        span.end_x = glyphs
            .peek()
            .map_or(layout.width, |(_, next)| next.position.x);
    }

    // A native ligature can supply one glyph for multiple graphemes
    // (e.g. "fi"). Include every source byte in the Canvas request.
    let mut previous: Option<usize> = None;
    for i in 0..spans.len() {
        if !spans[i].glyphs.is_empty() {
            previous = Some(i);
            continue;
        }
        if let Some(p) = previous
            && spans[p].font == spans[i].font
            && spans[p].source.end == spans[i].source.start
        {
            spans[p].source.end = spans[i].source.end;
        }
    }
    spans.retain(|s| !s.glyphs.is_empty() && !s.fragmented && s.end_x >= s.x);
    spans.sort_unstable_by_key(|s| s.glyphs.start);
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{GlyphId, ShapedGlyph, ShapedRun, point, px};

    fn line(text: &str, indexes: &[usize]) -> LineLayout {
        let glyphs = indexes
            .iter()
            .enumerate()
            .map(|(i, &index)| ShapedGlyph {
                index,
                id: GlyphId(1),
                position: point(px(i as f32 * 7.), px(0.)),
                is_emoji: false,
            })
            .collect();
        LineLayout {
            len: text.len(),
            width: px(indexes.len() as f32 * 7.),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs,
            }],
            ..Default::default()
        }
    }

    fn face(len: usize) -> FontRun {
        FontRun {
            len,
            font_id: FontId(2),
        }
    }

    #[test]
    fn combining_marks_emoji_ligatures_and_cjk_keep_their_byte_indexes() {
        let text = "a\u{301}fi👩🏽‍💻東京";
        let tokyo = text.find('東').unwrap();
        let source = line(text, &[0, 1, 3, 5, 9, 13, 16, tokyo, tokyo + 3]);
        let result = spans(text, &[face(1), face(text.len() - 1)], &source, |_| true);
        let displayed: Vec<_> = result.iter().map(|s| &text[s.source.clone()]).collect();
        assert_eq!(displayed, ["a\u{301}", "fi", "👩🏽‍💻", "東", "京"]);
        assert_eq!(result[0].glyphs, 0..2);
        assert_eq!(result[2].glyphs, 3..7);
        assert_eq!(result[2].x, px(21.));
        assert_eq!(result[2].end_x, px(49.));
        assert_eq!(result[3].source.start, tokyo);
        assert_eq!(result[4].end_x, source.width);
    }

    #[test]
    fn preserve_visual_order_and_do_not_replace_tabs_or_neighboring_faces() {
        let text = "AV\tאב!";
        let source = line(text, &[0, 1, 2, 5, 3, 7]);
        let runs = [
            face(text.len() - 1),
            FontRun {
                len: 1,
                font_id: FontId(1),
            },
        ];
        let result = spans(text, &runs, &source, |id| id == FontId(2));
        let displayed: Vec<_> = result.iter().map(|s| &text[s.source.clone()]).collect();
        assert_eq!(displayed, ["A", "V", "ב", "א"]);
        assert_eq!(result[2].source.start, 5);
        assert_eq!(result[2].glyphs, 3..4);
        assert_eq!(result[3].end_x, px(35.));
    }

    #[test]
    fn disjoint_glyphs_and_different_font_boundaries_stay_with_native_shape() {
        let text = "a\u{301}Z";
        let source = line(text, &[0, 3, 1]);
        let split = [
            face(1),
            FontRun {
                len: 2,
                font_id: FontId(0),
            },
            face(1),
        ];
        for runs in [&split[..], &[face(text.len())][..]] {
            let result = spans(text, runs, &source, |id| id == FontId(2));
            assert_eq!(result.len(), 1);
            assert_eq!(&text[result[0].source.clone()], "Z");
        }
    }
}
