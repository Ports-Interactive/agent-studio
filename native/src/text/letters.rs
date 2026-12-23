//! Which font each character of a text is drawn with. The files 1.x's page has of its fonts bring a few
//! alphabets, so that a browser draws arrows, mathematics and most signs with the system's fonts. Here
//! the fonts are whole, and for the signs they lack Windows would take emoji: what a browser takes is
//! found the way it finds it.
use super::shaper::Shaper;
use gpui_kit::{Font, SharedString};
use icu_properties::{
    CodePointSetData,
    props::{Emoji, EmojiPresentation},
};

/// What 1.x names after the app's own font, for text and for code: the first to have a character
/// draws it.
const NAMED: [[&str; 2]; 2] = [["Segoe UI", "Arial"], ["Cascadia Code", "Consolas"]];

const EMOJI: &str = "Segoe UI Emoji";
const SIGNS: &str = "Segoe UI Symbol";
const CHINESE: &str = "Microsoft YaHei";
const JAPANESE: &str = "Yu Gothic";
const KOREAN: &str = "Malgun Gothic";

/// What Windows draws the rest with, each font up to a last character, and none where what the text
/// system finds by itself is as good.
const SYSTEM: [(u32, &str); 48] = [
    (0x08ff, ""),
    (0x0dff, "Nirmala UI"),
    (0x0e7f, "Tahoma"),
    (0x10ff, ""),
    (0x11ff, KOREAN),
    (0x1fff, ""),
    (0x218f, "Times New Roman"),
    (0x232a, "Cambria Math"),
    (0x232f, SIGNS),
    (0x23ce, "Cambria Math"),
    (0x23db, SIGNS),
    (0x23e0, "Cambria Math"),
    (0x23ff, SIGNS),
    (0x2424, "Lucida Sans Unicode"),
    (0x245f, SIGNS),
    (0x24ff, "MS PGothic"),
    (0x2595, "Lucida Sans Unicode"),
    (0x259f, SIGNS),
    (0x25ff, "Cambria Math"),
    (0x27bf, SIGNS),
    (0x27ff, "Cambria Math"),
    (0x28ff, SIGNS),
    (0x2aff, "Cambria Math"),
    (0x2bff, SIGNS),
    (0x2dff, ""),
    (0x2e42, "Times New Roman"),
    (0x2e7f, SIGNS),
    (0x303f, CHINESE),
    (0x30ff, JAPANESE),
    (0x312f, "Microsoft JhengHei"),
    (0x318f, KOREAN),
    (0x31ff, ""),
    (0x33ff, "MS PGothic"),
    (0xa4cf, CHINESE),
    (0xabff, ""),
    (0xd7ff, KOREAN),
    (0xf8ff, ""),
    (0xfaff, CHINESE),
    (0xfe2f, ""),
    (0xfe4f, "SimSun"),
    (0xfeff, ""),
    (0xff65, CHINESE),
    (0xff9f, JAPANESE),
    (0xffef, KOREAN),
    (0x1d3ff, ""),
    (0x1d7ff, "Cambria Math"),
    (0x1efff, ""),
    (0x1faff, SIGNS),
];

/// What makes one character of those around it.
const JOINER: char = '\u{200d}';
/// What has the character before it drawn as text, or as an emoji.
const AS_TEXT: char = '\u{fe0e}';
const AS_EMOJI: char = '\u{fe0f}';

/// Tells the runs of `text`, which is set in `font`: how long each is, and its own font.
pub fn runs(
    text: &str,
    font: &Font,
    is_code: bool,
    shaper: &dyn Shaper,
    mut run: impl FnMut(usize, Font),
) {
    if text.is_empty() {
        return;
    }
    if text.is_ascii() || cfg!(not(windows)) {
        return run(text.len(), font.clone());
    }
    let mut own = |len: usize, family: Option<&'static str>| {
        let family = family.map(SharedString::from);
        run(
            len,
            Font {
                family: family.unwrap_or_else(|| font.family.clone()),
                ..font.clone()
            },
        );
    };
    let (mut from, mut last, mut is_joined) = (0, None, false);
    let mut characters = text.char_indices().peekable();
    while let Some((at, c)) = characters.next() {
        let next = characters.peek().map(|(_, next)| *next);
        let family = if at > 0 && (is_joined || goes_with_the_last(c)) {
            last
        } else if next == Some(AS_EMOJI) || is_emoji(c) && next != Some(AS_TEXT) {
            Some(EMOJI)
        } else if c.is_ascii() {
            None
        } else if is_mark(c) && matches!(last, Some(CHINESE | JAPANESE | KOREAN)) {
            last
        } else {
            family(c, &font.family, is_code, shaper)
        };
        is_joined = c == JOINER;
        if family != last && at > from {
            own(at - from, last);
            from = at;
        }
        last = family;
    }
    own(text.len() - from, last);
}

/// Whether `c` is no character of its own after another: an accent, a color of skin, a keycap.
fn goes_with_the_last(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036f | 0x200d | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0x1f3fb..=0x1f3ff
        | 0xe0020..=0xe007f)
}

/// Whether `c` is an emoji unless something says otherwise.
fn is_emoji(c: char) -> bool {
    !c.is_ascii() && CodePointSetData::new::<EmojiPresentation>().contains(c)
}

/// Marks that Chinese, Japanese and Korean share, each drawn with the letters before it.
fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x3003 | 0x3008..=0x3020 | 0x3030 | 0xff01..=0xff0f | 0xff1a..=0xff20
        | 0xff3b..=0xff40 | 0xff5b..=0xff65)
}

/// The font `c` is drawn with, unless that is the text's `own`.
fn family(c: char, own: &str, is_code: bool, shaper: &dyn Shaper) -> Option<&'static str> {
    if c.is_whitespace() || matches!(c as u32, 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f)
    {
        // Nothing of it shows.
        return None;
    }
    let has = |family: &str| brings(family, c) && shaper.has(family, c);
    let is_theirs = matches!(c as u32, 0x2e80..=0xa4cf | 0xac00..=0xd7ff | 0xff00..=0xffef);
    if !is_theirs {
        if has(own) {
            return None;
        }
        // The app's own font comes after one the user chose.
        let next = if is_code { "Geist Mono" } else { "Geist" };
        if next != own && has(next) {
            return Some(next);
        }
        let mut named = NAMED[usize::from(is_code)].into_iter();
        if let Some(named) = named.find(|family| shaper.is_there(family) && has(family)) {
            return Some(named);
        }
        // Signs that can be emoji stay signs.
        if c >= '\u{2190}' && CodePointSetData::new::<Emoji>().contains(c) {
            return Some(SIGNS);
        }
    }
    let system = SYSTEM.partition_point(|(last, _)| *last < c as u32);
    let system = SYSTEM.get(system).map(|(_, family)| *family);
    system.filter(|family| !family.is_empty())
}

/// Whether the files 1.x's page has of a font bring `c` (their `unicode-range` in the packages of
/// `@fontsource-variable`). OpenDyslexic, whose one file has no range, and a font of the system bring
/// all they have.
fn brings(family: &str, c: char) -> bool {
    let (has_greek, has_boxes) = match family {
        "Geist" | "Atkinson Hyperlegible Next" => (false, false),
        "Geist Mono" => (false, true),
        "Inter" | "Source Serif 4" | "JetBrains Mono" => (true, false),
        "Fira Code" => (true, true),
        _ => return true,
    };
    match c as u32 {
        0x0370..=0x03ff | 0x1f00..=0x1fff => has_greek,
        0x23b8..=0x23bd | 0x2500..=0x259f => has_boxes,
        0x2070..=0x209f => false,
        0x2113 | 0x2116 | 0x2122 | 0x2191 | 0x2193 | 0x2212 | 0x2215 => true,
        0x2c60..=0x2c7f | 0x2de0..=0x2dff | 0xa640..=0xa69f | 0xa720..=0xa7ff => true,
        0xfe2e | 0xfe2f | 0xfeff | 0xfffd => true,
        code => code < 0x2100,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use gpui_kit::{LineLayout, font};
    use std::sync::Arc;

    /// Fonts that have a few characters each.
    struct Fonts;

    impl Shaper for Fonts {
        fn shape(&self, _: &str, _: f32, _: &[(usize, Font)]) -> Arc<LineLayout> {
            Arc::default()
        }

        fn has(&self, family: &str, c: char) -> bool {
            let has = |characters: &str| characters.contains(c);
            match family {
                "Geist" => has("éł…“”↑→≤ω") || c.is_ascii(),
                "Geist Mono" => has("é…↑→≤├─") || c.is_ascii(),
                "Segoe UI" => has("é→≤ωμ♥₂"),
                "Cascadia Code" => has("→≤ω✓∈"),
                "Consolas" => has("→≤✓"),
                "Arial" => has("→↕─├"),
                "Chosen" => has("é→"),
                _ => false,
            }
        }

        fn is_there(&self, family: &str) -> bool {
            matches!(family, "Segoe UI" | "Arial" | "Consolas")
        }
    }

    fn told(text: &str, family: &'static str, is_code: bool) -> String {
        let mut from = 0;
        let mut told = Vec::new();
        runs(text, &font(family), is_code, &Fonts, |len, font| {
            let own = &text[from..from + len];
            from += len;
            told.push(match font.family == family {
                true => own.to_owned(),
                false => format!("[{}: {own}]", font.family),
            });
        });
        assert_eq!(from, text.len());
        told.concat()
    }

    #[test]
    fn what_a_page_has_no_letters_for_comes_from_the_fonts_a_browser_takes() {
        for (text, shown) in [
            ("plain", "plain"),
            ("é “ł”…", "é “ł”…"),
            ("a → b ↑", "a [Segoe UI: →] b ↑"),
            ("↕ ω₂", "[Arial: ↕] [Segoe UI: ω₂]"),
            (
                "∈ ‣ ✗ ◆",
                "[Cambria Math: ∈] [Times New Roman: ‣] [Segoe UI Symbol: ✗] [Cambria Math: ◆]",
            ),
            // Signs are text, and emoji where the text says so.
            (
                "⚠ ♥ ✅",
                "[Segoe UI Symbol: ⚠] [Segoe UI: ♥] [Segoe UI Emoji: ✅]",
            ),
            (
                "⚠\u{fe0f} 1\u{fe0f}\u{20e3} ✅\u{fe0e}",
                "[Segoe UI Emoji: ⚠\u{fe0f}] [Segoe UI Emoji: 1\u{fe0f}\u{20e3}] [Segoe UI Symbol: ✅\u{fe0e}]",
            ),
            ("👩\u{200d}💻👍🏽🇧🇷!", "[Segoe UI Emoji: 👩\u{200d}💻👍🏽🇧🇷]!"),
            ("你好，世界。a", "[Microsoft YaHei: 你好，世界。]a"),
            (
                "日本語も、한국어。",
                "[Microsoft YaHei: 日本語][Yu Gothic: も、][Malgun Gothic: 한국어。]",
            ),
        ] {
            assert_eq!(told(text, "Geist", false), shown, "{text}");
        }
        // Cascadia Code, which would come first, is not on every computer.
        assert_eq!(
            told("├─ → ✓ ∈", "Geist Mono", true),
            "├─ [Consolas: →] [Consolas: ✓] [Cambria Math: ∈]"
        );
        // A font the user chose brings all it has, and the app's own comes after it.
        assert_eq!(told("é→“ł”↕", "Chosen", false), "é→[Geist: “ł”][Arial: ↕]");
    }
}
