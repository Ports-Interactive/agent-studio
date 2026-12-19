//! Model identities. A print is full-color SVG (GPUI image, not a
//! monochrome icon). Reuse one decoded image for all marks of a line.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkShape {
    Sidebar,
    Chip,
    Tile,
    PhoneTile,
    Pill,
    Badge,
}
const CLAUDE: [&str; 5] = ["opus", "sonnet", "fable", "haiku", "mythos"];
const GPT: [&str; 4] = ["astra", "sol", "luna", "terra"];
const GEMINI: [&str; 6] = ["flash", "pro", "neon", "carbon", "hydrogen", "argon"];
static PRINTS: LazyLock<BTreeMap<&str, Arc<Image>>> = LazyLock::new(|| {
    CLAUDE
        .into_iter()
        .chain(GPT)
        .chain(GEMINI)
        .chain(["gpt", "gemini"])
        .map(|line| {
            let bytes = embedded(&format!("model-{line}")).expect("Bundled model print");
            (
                line,
                Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec())),
            )
        })
        .collect()
});

fn identity(provider: &str) -> (&'static str, u32) {
    if provider.eq_ignore_ascii_case("claude") {
        ("✳\u{fe0e}", token("model-opus"))
    } else if provider.eq_ignore_ascii_case("gemini") {
        ("✦", token("art-gemini-1"))
    } else {
        ("O", token("art-gpt-2"))
    }
}
/// Every registered account receives a named color. A newer name falls back to gray.
pub fn account_color(name: &str) -> u32 {
    match name {
        "red" | "orange" | "yellow" | "green" | "teal" | "blue" | "violet" | "pink" | "brown" => {
            token(&format!("account-{name}"))
        }
        _ => token("account-gray"),
    }
}
/// Catalog display names match model-marks.ts. Old/raw Claude ids are not
/// trustworthy enough to promote into display versions.
fn parts<'a>(name: &'a str, provider: &str) -> (Option<&'static str>, Option<&'a str>) {
    if provider.eq_ignore_ascii_case("claude") {
        let (family, version) = name
            .split_once(' ')
            .map_or((name, None), |(f, v)| (f, Some(v)));
        let mut letters = family.bytes();
        if family.len() < 2
            || !letters.next().is_some_and(|b| b.is_ascii_uppercase())
            || !letters.all(|b| b.is_ascii_lowercase())
            || version.is_some_and(|v| {
                !v.split('.')
                    .all(|p| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
            })
        {
            return (None, None);
        }
        return (
            CLAUDE
                .into_iter()
                .find(|line| family.eq_ignore_ascii_case(line)),
            version,
        );
    }
    let version = name.find(|c: char| c.is_ascii_digit()).and_then(|i| {
        let tail = &name[i..];
        let mut end = tail.bytes().take_while(u8::is_ascii_digit).count();
        if tail.as_bytes().get(end) == Some(&b'.')
            && tail.as_bytes().get(end + 1).is_some_and(u8::is_ascii_digit)
        {
            end += 1 + tail[end + 1..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
        }
        (end <= 4).then_some(&tail[..end])
    });
    let (names, fallback): (&[&'static str], &'static str) =
        if provider.eq_ignore_ascii_case("gemini") {
            (&GEMINI, "gemini")
        } else {
            (&GPT, "gpt")
        };
    let line = name
        .split(|c: char| !c.is_ascii_alphabetic())
        .find_map(|word| {
            names
                .iter()
                .copied()
                .find(|line| word.eq_ignore_ascii_case(line))
        })
        .or_else(|| {
            name.to_ascii_lowercase()
                .contains(fallback)
                .then_some(fallback)
        });
    (line, version)
}

/// The composer uses a CPU glyph instead of a print for an unknown family.
pub fn has_model_print(name: &str, provider: &str) -> bool {
    parts(name, provider).0.is_some()
}

const VERSION_PADDING: f32 = 5.5;
/// Keep a versioned composer mark completely inside its tap target. The
/// print scales with controls and the version with the selected text face.
pub(crate) fn badge_width(name: &str, provider: &str, w: &Window) -> Pixels {
    match parts(name, provider) {
        (None, _) => control_px(16.),
        (Some(_), None) => control_px(32.),
        (Some(_), Some(version)) => {
            control_px(32.)
                + zoom_px(2. * VERSION_PADDING)
                + px(crate::controls::text_width_at_weight(
                    version,
                    12.,
                    FontWeight::SEMIBOLD,
                    w,
                ))
        }
    }
}
fn glyph(mark: &'static str, color: u32, side: f32, large: bool) -> Div {
    // DirectWrite can select emoji for the asterisk. The web font has
    // neither the asterisk nor the four-point star in its bundled subset.
    let symbol = match mark {
        "✳\u{fe0e}" => Some("claude-text"),
        "✦" => Some("gemini-text"),
        _ => None,
    };
    if let Some(name) = symbol {
        return center().size(px(side)).child(
            svg()
                .data(embedded(name).expect("Bundled provider symbol"))
                // The large Claude text asterisk fills about 22px of a
                // 30px em. Other tiles keep their smaller glyph metrics.
                .size(px(side
                    * if large && name == "claude-text" {
                        0.42
                    } else {
                        0.56
                    }))
                .text_color(rgb(color)),
        );
    }
    let size = if large {
        f32::from(zoom_px(30.))
    } else if side <= 21. {
        side * 0.67
    } else {
        side * 0.58
    };
    center()
        .size(px(side))
        .font_family(SANS)
        .text_size(px(size))
        .line_height(px(side))
        .font_weight(if large {
            FontWeight::NORMAL
        } else {
            FontWeight::MEDIUM
        })
        .text_color(rgb(color))
        .child(mark)
}

fn ink(color: u32) -> u32 {
    if palette().dark {
        return color;
    }
    colors::Color::from_rgb(palette().txt)
        .mix(colors::Color::from_rgb(color), 0.58)
        .rgb()
}

const PRINT_TINT: u32 = 31;

// A sidebar fallback has the same account backing as a print. Account
// colors may be much lighter than the surrounding nav, so use the same
// inverse type as the account chip, measured against the composited fill.
fn account_ink(account: u32, tint: u32, inverse: u32) -> u32 {
    use colors::{BLACK, Color, WHITE};
    let mixed = Color::from_rgb(account).mix(Color::from_rgb(tint), f64::from(PRINT_TINT) / 255.);
    let fill = Color::from_rgb(mixed.rgb());
    if fill.contrast(Color::from_rgb(inverse)) >= 4.5 {
        inverse
    } else if fill.contrast(WHITE) >= 4.5 {
        WHITE.rgb()
    } else {
        BLACK.rgb()
    }
}

/// 20 for a chip, 28 for a tile, 52 for the welcome mark.
pub fn provider_mark(provider: &str, account: Option<&str>, size: f32) -> Div {
    let (mark, tint) = identity(provider);
    let (foreground, background) = account
        .map(|name| (token("text-inverse"), (account_color(name) << 8) | 255))
        .unwrap_or_else(|| (ink(tint), (tint << 8) | 28));
    let side = f32::from(zoom_px(size));
    center()
        .size(px(side))
        .flex_none()
        .bg(rgba(background))
        .rounded(radius(if size >= 50. {
            12.
        } else if size >= 28. {
            8.
        } else {
            6.
        }))
        .when(size >= 50. && account.is_none(), |d| {
            d.border_1().border_color(rgba((tint << 8) | 61))
        })
        .child(glyph(mark, foreground, side, size >= 50.))
}

/// The welcome halo is outside the colored tile. Using an opaque fill
/// behind a translucent provider mark would also tint the tile itself.
pub(crate) fn welcome_mark(provider: &str, account: Option<&str>) -> Div {
    let ring = match account {
        Some(color) => (account_color(color) << 8) | 36,
        None => (identity(provider).1 << 8) | 13,
    };
    let shade = |y, blur, opacity| BoxShadow {
        color: rgba(opacity).into(),
        offset: point(px(0.), zoom_px(y)),
        blur_radius: zoom_px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    let shadows = if palette().dark {
        vec![shade(6., 16., 0x47), shade(1., 3., 0x3d)]
    } else {
        vec![shade(4., 14., 0x12), shade(1., 3., 0x0f)]
    };
    center()
        .size(zoom_px(64.))
        .flex_none()
        .rounded(radius(12.) + zoom_px(6.))
        .border(zoom_px(6.))
        .border_color(rgba(ring))
        .child(provider_mark(provider, account, 52.).shadow(shadows))
}
/// Supplying an account color adds the sidebar's account frame. Other shapes
/// retain only the model identity, as in the picker and reply headings.
pub fn model_mark(name: &str, provider: &str, account: Option<&str>, shape: MarkShape) -> Div {
    let (line, version) = parts(name, provider);
    let (mark, provider_color) = identity(provider);
    let tint = line
        .filter(|id| !matches!(*id, "gemini" | "gpt"))
        .map(|id| token(&format!("model-{id}")))
        .unwrap_or(provider_color);
    let backing = account
        .filter(|_| shape == MarkShape::Sidebar)
        .map(account_color);
    let color = match (line, backing) {
        (None, Some(fill)) => account_ink(fill, tint, token("text-inverse")),
        _ => ink(tint),
    };
    let tile = matches!(shape, MarkShape::Tile | MarkShape::PhoneTile);
    let side = match shape {
        MarkShape::Sidebar => zoom_px(18. - 2. * (4. / 3. + 1.)),
        MarkShape::Chip => zoom_px(20.),
        MarkShape::Pill => zoom_px(26.),
        MarkShape::Badge => control_px(32.),
        MarkShape::Tile => zoom_px(28.),
        MarkShape::PhoneTile => zoom_px(26.),
    };
    let version = version.filter(|_| !matches!(shape, MarkShape::Sidebar | MarkShape::Chip));
    let r = match shape {
        MarkShape::Sidebar => (radius(5.4) - zoom_px(4. / 3. + 1.)).max(px(0.)),
        MarkShape::Chip => radius(6.),
        _ => radius(8.),
    };
    let mut art = center().size(side).relative().flex_none();
    if let Some(line) = line {
        let mut print = img(PRINTS[line].clone()).size_full().rounded(r);
        if version.is_some() || shape == MarkShape::Pill {
            print = if tile {
                print.rounded_b(px(0.))
            } else {
                print.rounded_r(px(0.))
            };
        }
        art = art.child(print);
    } else {
        art = art.child(glyph(mark, color, f32::from(side), false));
    }
    let mut body = center()
        .relative()
        .flex_none()
        .rounded(r)
        .bg(rgba((tint << 8) | PRINT_TINT))
        .overflow_hidden()
        .when(tile, |d| d.flex_col())
        .when(shape == MarkShape::Pill, |d| {
            d.min_w(zoom_px(38.) + ui_px(20.))
        })
        .when(shape == MarkShape::Pill && line.is_some(), |d| {
            d.justify_start()
        })
        .child(art);
    if let Some(v) = version {
        let mut number = center().child(
            title(v.to_owned(), if tile { 11. } else { 12. }, color)
                .line_height(ui_px(if tile { 12. } else { 14. }))
                .whitespace_nowrap(),
        );
        number = if tile {
            number.pt(zoom_px(3.)).pb(zoom_px(4.)).px(zoom_px(2.))
        } else {
            number
                .px(zoom_px(VERSION_PADDING))
                .when(shape == MarkShape::Pill, |d| d.flex_1())
        };
        body = body.child(number);
    }
    body = body.child(
        div()
            .absolute()
            .inset_0()
            .rounded(r)
            .border_1()
            .border_color(rgba((tint << 8) | 61)),
    );
    if shape != MarkShape::Sidebar {
        return body;
    }
    center()
        .flex_none()
        .size(zoom_px(18.))
        .rounded(radius(5.4))
        .when_some(backing, |d, fill| d.bg(rgb(fill)))
        .child(
            center()
                .flex_none()
                .size(side + zoom_px(2.))
                .rounded(r + zoom_px(1.))
                .when(backing.is_some(), |d| {
                    d.border(zoom_px(1.)).border_color(rgb(palette().nav))
                })
                .child(body),
        )
}

#[cfg(test)]
mod tests {
    use super::{GEMINI, PRINT_TINT, PRINTS, account_ink, colors::Color, parts};

    #[test]
    fn sidebar_fallback_contrasts_with_account_through_provider_tint() {
        // Synthetic light, dark, green and mid-tone account colors. A
        // readable inverse survives, including on a user-adjusted theme.
        for account in [0x7adf94, 0x171729, 0xfefefe, 0x797779] {
            for tint in [0x000000, 0xffffff, 0xb1d5c2, 0xe49345] {
                let fill = Color::from_rgb(account)
                    .mix(Color::from_rgb(tint), f64::from(PRINT_TINT) / 255.);
                let fill = Color::from_rgb(fill.rgb());
                for inverse in [0x131313, 0xf4f4f4, 0xb1d5c2] {
                    let ink = account_ink(account, tint, inverse);
                    assert!(fill.contrast(Color::from_rgb(ink)) >= 4.5);
                    if fill.contrast(Color::from_rgb(inverse)) >= 4.5 {
                        assert_eq!(ink, inverse);
                    }
                }
            }
        }
    }
    #[test]
    fn each_model_print_is_bundled_once() {
        assert_eq!(PRINTS.len(), 17);
        let ids = PRINTS
            .values()
            .map(|i| i.id)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids.len(), 17);
    }
    #[test]
    fn claude_display_names_preserve_unresolved_and_unknown_versions() {
        assert_eq!(parts("Opus", "claude"), (Some("opus"), None));
        assert_eq!(parts("Sonnet 5.5", "Claude"), (Some("sonnet"), Some("5.5")));
        assert_eq!(parts("Poet 5", "claude"), (None, Some("5")));
        for name in [
            "CLI default",
            "claude-3-5-sonnet-20241022",
            "Claude-3-5-Sonnet",
            "Opus 2026",
        ] {
            assert_eq!(parts(name, "claude"), (None, None));
        }
    }
    #[test]
    fn version_and_line_are_independent_and_word_scoped() {
        assert_eq!(parts("GPT-5.6 Sol", "codex"), (Some("sol"), Some("5.6")));
        assert_eq!(parts("gpt-6-luna-mini", "codex"), (Some("luna"), Some("6")));
        assert_eq!(
            parts("gpt-5.5-console", "Codex"),
            (Some("gpt"), Some("5.5"))
        );
        assert_eq!(parts("build-20260927", "codex"), (None, None));
        assert_eq!(
            parts("Gemini Experimental", "gemini"),
            (Some("gemini"), None)
        );
        for line in GEMINI {
            let name = format!("gemini-4-{line}");
            assert_eq!(parts(&name, "Gemini"), (Some(line), Some("4")));
        }
    }
}
