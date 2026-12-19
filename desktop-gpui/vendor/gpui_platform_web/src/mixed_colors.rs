//! Cosmic's color hint describes the face, but the GPUI atlas format is
//! selected per glyph. A COLR face may include ordinary foreground outlines
//! alongside color glyphs. Cache just the latter by glyph index on import.

use ttf_parser::{Face, GlyphId, RawFace, Tag, name_id};

pub(crate) struct ColorFace {
    families: Vec<String>,
    weight: u16,
    italic: bool,
    coverage: Vec<u64>,
}

impl ColorFace {
    pub(crate) fn read(data: &[u8], index: u32) -> Option<Self> {
        // Avoid parsing all tables for the common case of a plain font.
        RawFace::parse(data, index)
            .ok()?
            .table(Tag::from_bytes(b"COLR"))?;
        let face = Face::parse(data, index).ok()?;
        let tables = face.tables();
        if tables.colr.is_none() || tables.cbdt.is_some() || tables.sbix.is_some() {
            // Bitmap emoji fonts still use the platform's color policy.
            return None;
        }
        let mut families = Vec::new();
        for name in face.names() {
            if matches!(name.name_id, name_id::FAMILY | name_id::TYPOGRAPHIC_FAMILY)
                && let Some(name) = name.to_string()
                && !families.contains(&name)
            {
                families.push(name);
            }
        }
        let count = face.number_of_glyphs();
        let mut coverage = vec![0u64; usize::from(count).div_ceil(64)];
        for id in 0..count {
            if face.is_color_glyph(GlyphId(id)) {
                coverage[usize::from(id / 64)] |= 1 << (id % 64);
            }
        }
        Some(Self {
            families,
            weight: face.weight().to_number(),
            italic: face.is_italic() || face.is_oblique(),
            coverage,
        })
    }

    pub(crate) fn matches(&self, family: &str, weight: u16, italic: bool) -> bool {
        self.weight == weight
            && self.italic == italic
            && self.families.iter().any(|n| n.eq_ignore_ascii_case(family))
    }

    pub(crate) fn color(&self, glyph: u32) -> bool {
        self.coverage
            .get((glyph / 64) as usize)
            .is_some_and(|bits| *bits & (1 << (glyph % 64)) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_mixed_faces_preserve_color_layers_and_foreground_letters() {
        for (bytes, weight, italic) in [
            (
                include_bytes!("../../../assets/fonts/opendyslexic.otf").as_slice(),
                400,
                false,
            ),
            (
                include_bytes!("../../../assets/fonts/opendyslexic-bold.otf").as_slice(),
                800,
                false,
            ),
            (
                include_bytes!("../../../assets/fonts/opendyslexic-italic.otf").as_slice(),
                400,
                true,
            ),
            (
                include_bytes!("../../../assets/fonts/opendyslexic-bold-italic.otf").as_slice(),
                800,
                true,
            ),
        ] {
            let face = Face::parse(bytes, 0).unwrap();
            let color = ColorFace::read(bytes, 0).unwrap();
            assert!(
                color.matches("OpenDyslexic", weight, italic),
                "families {:?}, weight {}, italic {}",
                color.families,
                color.weight,
                color.italic
            );
            assert!(!color.matches("A different face", weight, italic));
            assert!(!color.matches("OpenDyslexic", weight, !italic));
            let mut count = 0;
            for glyph in 0..face.number_of_glyphs() {
                let expected = face.is_color_glyph(GlyphId(glyph));
                assert_eq!(color.color(glyph.into()), expected);
                count += usize::from(expected);
            }
            assert!(count > 0);
            assert!(!color.color(u32::MAX));
            for c in "Read 1234?".chars() {
                let glyph = face.glyph_index(c).unwrap();
                assert!(!color.color(glyph.0.into()));
            }
        }
    }

    #[test]
    fn plain_font_and_malformed_data_need_no_cache() {
        assert!(ColorFace::read(include_bytes!("../../../assets/fonts/inter.ttf"), 0).is_none());
        assert!(ColorFace::read(b"bad font", 0).is_none());
    }
}
