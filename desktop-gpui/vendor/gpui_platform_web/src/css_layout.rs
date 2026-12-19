//! Optional browser-selected fonts. Ordinary registered fonts never enter
//! this path. Keep the native layout's line metrics, glyph order and UTF-8
//! source offsets. Only replace complete clusters and their advances.
use super::{
    CANVAS_FONT_BIT, CanvasFont, MAX_MEASUREMENTS, WebTextSystem, css_clusters, css_family::CssFace,
};
use crate::canvas_fallback::classify_canvas_fallback;
use crate::canvas_text;
use crate::run_replacements::{Replacement, apply_replacements};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    Font, FontId, FontRun, GlyphId, LineLayout, Pixels, PlatformTextSystem, ShapedGlyph, point, px,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct PairMember<'a> {
    id: GlyphId,
    text: &'a str,
    advance: f32,
}

impl WebTextSystem {
    pub(super) fn browser_font_id(&self, font: &Font, face: CssFace<'_>) -> Result<FontId> {
        if let Some(id) = self.state.read().browser_fonts.get(font) {
            return Ok(*id);
        }
        let mut basis = font.clone();
        basis.family = face.basis.to_owned().into();
        let native_id = self.font_id(&basis)?;
        ensure!(
            native_id.0 & CANVAS_FONT_BIT == 0,
            "expected a loaded metric face"
        );
        let mut state = self.state.write();
        if let Some(id) = state.browser_fonts.get(font) {
            return Ok(*id);
        }
        ensure!(
            state.canvas_fonts.len() < CANVAS_FONT_BIT,
            "Canvas font ID space exhausted"
        );
        let id = FontId(CANVAS_FONT_BIT | state.canvas_fonts.len());
        state.canvas_fonts.push(Arc::new(CanvasFont {
            native_id,
            descriptor: font.clone(),
            monospace: face.monospace(),
            css_stack: Some(face.stack()),
        }));
        state.browser_fonts.insert(font.clone(), id);
        Ok(id)
    }

    // Canvas exposes advances, not kerning tables. Measure each distinct
    // adjacent pair once. Avoid storing words or lines in the glyph atlas.
    fn pair_shift(
        &self,
        font_id: FontId,
        size: Pixels,
        left: PairMember<'_>,
        right: PairMember<'_>,
    ) -> Result<f32> {
        let key = (font_id, left.id, right.id, size);
        if let Some(shift) = self.state.read().pair_shifts.get(&key) {
            return Ok(*shift);
        }
        let font = self
            .canvas_font(font_id)
            .context("expected a browser face")?;
        let mut pair = String::with_capacity(left.text.len() + right.text.len());
        pair.push_str(left.text);
        pair.push_str(right.text);
        let combined = canvas_text::measure(&pair, &font.css_font(size, false)?)?.advance;
        let shift = combined - (left.advance + right.advance);
        ensure!(
            shift.is_finite() && shift >= -left.advance,
            "invalid Canvas pair advance"
        );
        let mut state = self.state.write();
        if state.pair_shifts.len() >= MAX_MEASUREMENTS {
            state.pair_shifts.clear();
        }
        state.pair_shifts.insert(key, shift);
        Ok(shift)
    }

    pub(super) fn apply_browser_fonts(
        &self,
        text: &str,
        runs: &[FontRun],
        layout: &mut LineLayout,
    ) {
        let spans = css_clusters::spans(text, runs, layout, |id| id.0 & CANVAS_FONT_BIT != 0);
        let mut output = Vec::with_capacity(spans.len());
        let mut previous: Option<(FontId, usize, PairMember<'_>)> = None;
        let mut active = None;
        for span in spans {
            if active.as_ref().is_none_or(|(id, _)| *id != span.font) {
                let Some(font) = self
                    .canvas_font(span.font)
                    .filter(|f| f.css_stack.is_some())
                else {
                    continue;
                };
                active = Some((span.font, font));
            }
            let Some((_, font)) = &active else { continue };
            let fragment = &text[span.source.clone()];
            let color = classify_canvas_fallback(fragment).is_some_and(|f| f.emoji_presentation);
            let Ok(id) = self.register_glyph(span.font, fragment, color) else {
                continue;
            };
            let Ok(metrics) = self.measure(span.font, id, layout.font_size) else {
                continue;
            };
            let glyph = PairMember {
                id,
                text: fragment,
                advance: metrics.advance,
            };
            let kerning = if font.monospace || color || fragment.starts_with(char::is_whitespace) {
                previous = None;
                0.
            } else {
                let left = previous.replace((span.font, span.source.end, glyph));
                if let Some((id, end, left)) = left
                    && id == span.font
                    && end == span.source.start
                {
                    self.pair_shift(id, layout.font_size, left, glyph)
                        .unwrap_or_default()
                } else {
                    0.
                }
            };
            output.push(Replacement {
                glyph_range: span.glyphs,
                font_id: span.font,
                glyph: ShapedGlyph {
                    id,
                    position: point(span.x + px(kerning), px(0.)),
                    index: span.source.start,
                    is_emoji: color,
                },
                width_delta: px(metrics.advance + kerning) - (span.end_x - span.x),
            });
        }
        apply_replacements(layout, output);
    }
}
