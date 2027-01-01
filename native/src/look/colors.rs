//! Color maths for themes (`themes.rs`) and the color picker, as 1.x has it
//! (`src/lib/colors.ts`): a color is sRGB with channels from 0 to 255, as theme.css writes them.
use gpui_kit::{Hsla, Rgba};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

/// Hue in degrees, saturation and value from 0 to 1, as a color picker moves through them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

/// Lightness from 0 to 1, chroma and hue in degrees: steps in lightness look even in any hue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

/// Accents to start from, the app's own first, as bright or as deep as each look carries them.
pub const ACCENTS: [(&str, [&str; 2]); 10] = [
    ("Lime", ["#c4e88c", "#bde37c"]),
    ("Green", ["#7cdd93", "#1b9247"]),
    ("Teal", ["#5fd3cf", "#048c89"]),
    ("Blue", ["#71b2fb", "#0075d2"]),
    ("Violet", ["#aa94fd", "#7850da"]),
    ("Pink", ["#f79cd0", "#cd3f9b"]),
    ("Red", ["#fb8276", "#d73431"]),
    ("Orange", ["#fca864", "#ce7005"]),
    ("Yellow", ["#eed469", "#f2c94c"]),
    ("Silver", ["#ced2db", "#33363d"]),
];

pub const WHITE: Rgb = Rgb::new(255.0, 255.0, 255.0);
pub const BLACK: Rgb = Rgb::new(0.0, 0.0, 0.0);

impl Rgb {
    pub const fn new(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b }
    }

    /// Reads `#abc`, `#aabbcc` (with or without the #) and `rgb(1 2 3)` or `rgb(1, 2, 3)`.
    pub fn parse(text: &str) -> Option<Self> {
        let value = text.trim().to_lowercase();
        let digits = value.strip_prefix('#').unwrap_or(&value);
        if matches!(digits.len(), 3 | 6) && digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            let full: String = if digits.len() == 3 {
                digits.chars().flat_map(|digit| [digit, digit]).collect()
            } else {
                digits.into()
            };
            let [_, r, g, b] = u32::from_str_radix(&full, 16).ok()?.to_be_bytes();
            return Some(Self::new(r.into(), g.into(), b.into()));
        }
        let channels: Vec<f64> = value
            .strip_prefix("rgb(")?
            .strip_suffix(')')?
            .split([',', ' '])
            .filter(|channel| !channel.is_empty())
            .map(|channel| match channel.len() {
                1..=3 => channel.parse::<u8>().ok().map(f64::from),
                _ => None,
            })
            .collect::<Option<_>>()?;
        match channels[..] {
            [r, g, b] => Some(Self::new(r, g, b)),
            _ => None,
        }
    }

    fn rounded(self) -> [u8; 3] {
        [self.r, self.g, self.b].map(|channel| channel.round().clamp(0.0, 255.0) as u8)
    }

    /// As `#rrggbb`.
    pub fn hex(self) -> String {
        let [r, g, b] = self.rounded();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// The color at an opacity, as theme.css writes one.
    pub fn with_alpha(self, alpha: f64) -> String {
        let [r, g, b] = self.rounded();
        format!("rgb({r} {g} {b} / {})", thousandths(alpha.clamp(0.0, 1.0)))
    }

    /// `share` of `to` in this color, as `color-mix(in srgb, …)` mixes them.
    pub fn mix(self, to: Self, share: f64) -> Self {
        let mixed = |from: f64, to: f64| from + (to - from) * share;
        Self::new(
            mixed(self.r, to.r),
            mixed(self.g, to.g),
            mixed(self.b, to.b),
        )
    }

    /// WCAG relative luminance, from 0 (black) to 1 (white).
    pub fn luminance(self) -> f64 {
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// Whether white reads better on it than black does.
    pub fn is_dark(self) -> bool {
        self.luminance() < 0.179
    }

    pub fn hsv(self) -> Hsv {
        let [red, green, blue] = [self.r / 255.0, self.g / 255.0, self.b / 255.0];
        let high = red.max(green).max(blue);
        let range = high - red.min(green).min(blue);
        let sixth = if range == 0.0 {
            0.0
        } else if high == red {
            (green - blue) / range
        } else if high == green {
            (blue - red) / range + 2.0
        } else {
            (red - green) / range + 4.0
        };
        Hsv {
            h: (sixth * 60.0 + 360.0) % 360.0,
            s: if high == 0.0 { 0.0 } else { range / high },
            v: high,
        }
    }

    // Björn Ottosson's OKLab.
    fn oklab(self) -> [f64; 3] {
        let [r, g, b] = [linear(self.r), linear(self.g), linear(self.b)];
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        [
            0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
        ]
    }

    pub fn oklch(self) -> Oklch {
        let [l, a, b] = self.oklab();
        Oklch {
            l,
            c: a.hypot(b),
            h: (b.atan2(a) * 180.0 / std::f64::consts::PI + 360.0) % 360.0,
        }
    }

    /// `share` of `to` in this color, as `color-mix(in oklab, …)` mixes them.
    pub fn blend(self, to: Self, share: f64) -> Self {
        let (from, to) = (self.oklab(), to.oklab());
        let mixed = |at: usize| from[at] + (to[at] - from[at]) * share;
        let (a, b) = (mixed(1), mixed(2));
        Self::from(Oklch {
            l: mixed(0),
            c: a.hypot(b),
            h: b.atan2(a).to_degrees(),
        })
    }

    /// How different two colors look: 0 is the same, about 0.02 just noticeable.
    pub fn difference(self, other: Self) -> f64 {
        let (one, other) = (self.oklab(), other.oklab());
        let apart = |at: usize| (one[at] - other[at]).powi(2);
        (apart(0) + apart(1) + apart(2)).sqrt()
    }
}

impl From<Rgb> for Rgba {
    fn from(color: Rgb) -> Self {
        let channel = |value: f64| (value / 255.0) as f32;
        Self {
            r: channel(color.r),
            g: channel(color.g),
            b: channel(color.b),
            a: 1.0,
        }
    }
}

impl From<Hsla> for Rgb {
    /// The color without what shows through it.
    fn from(color: Hsla) -> Self {
        let color = Rgba::from(color);
        let [r, g, b] = [color.r, color.g, color.b].map(|value| f64::from(value) * 255.0);
        Self { r, g, b }
    }
}

impl From<Rgb> for Hsla {
    fn from(color: Rgb) -> Self {
        Rgba::from(color).into()
    }
}

impl From<Hsv> for Rgb {
    fn from(Hsv { h, s, v }: Hsv) -> Self {
        let channel = |offset: f64| {
            let at = (offset + h / 60.0) % 6.0;
            255.0 * (v - v * s * at.min(4.0 - at).clamp(0.0, 1.0))
        };
        Self::new(channel(5.0), channel(3.0), channel(1.0))
    }
}

/// `Number(value.toFixed(3))`, as JavaScript writes it: rounded by the number's exact value, and up
/// from the middle, which only odd sixteenths are exactly.
fn thousandths(value: f64) -> f64 {
    let sixteenths = value * 16.0;
    if sixteenths.fract() == 0.0 && sixteenths % 2.0 == 1.0 {
        return (value * 1000.0).ceil() / 1000.0;
    }
    format!("{value:.3}").parse().unwrap_or(value)
}

fn linear(channel: f64) -> f64 {
    let value = channel.clamp(0.0, 255.0) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(value: f64) -> f64 {
    255.0
        * if value <= 0.0031308 {
            value * 12.92
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        }
}

/// WCAG contrast, from 1 (the same) to 21 (black on white).
impl Rgb {
    /// This color, darker or lighter, whichever goes further, until it stands out from itself by
    /// `apart` and from black by `lit`.
    pub fn told_apart(self, apart: f64, lit: f64) -> Self {
        let towards = if contrast(self, BLACK) > contrast(self, WHITE) {
            BLACK
        } else {
            WHITE
        };
        let does = |color: Self| contrast(color, self) >= apart && contrast(color, BLACK) >= lit;
        // In steps a byte of opacity can take.
        let mut steps = (0..=255).map(|step| self.mix(towards, f64::from(step) / 255.));
        steps.find(|color| does(*color)).unwrap_or(towards)
    }
}

pub fn contrast(one: Rgb, other: Rgb) -> f64 {
    let (one, other) = (one.luminance(), other.luminance());
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn channels(Oklch { l, c, h }: Oklch) -> [f64; 3] {
    let angle = h * std::f64::consts::PI / 180.0;
    let (a, b) = (c * angle.cos(), c * angle.sin());
    let long = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let medium = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let short = (l - 0.0894841775 * a - 1.291485548 * b).powi(3);
    [
        4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
        -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
        -0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short,
    ]
}

impl From<Oklch> for Rgb {
    /// The sRGB color, with as much of its chroma as a screen can show at that lightness and hue.
    fn from(color: Oklch) -> Self {
        let l = color.l.clamp(0.0, 1.0);
        let shown = |c: f64| {
            channels(Oklch { l, c, ..color })
                .iter()
                .all(|value| (-0.0005..1.0005).contains(value) && *value != -0.0005)
        };
        let mut c = color.c;
        if !shown(c) {
            let (mut low, mut high) = (0.0, c);
            for _ in 0..24 {
                let middle = (low + high) / 2.0;
                if shown(middle) {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            c = low;
        }
        let [r, g, b] =
            channels(Oklch { l, c, ..color }).map(|value| encoded(value.clamp(0.0, 1.0)));
        Self::new(r, g, b)
    }
}

fn lowest(color: Rgb, grounds: &[Rgb]) -> f64 {
    grounds
        .iter()
        .map(|ground| contrast(color, *ground))
        .fold(f64::INFINITY, f64::min)
}

/// The color itself when it reads on every ground at `ratio`, else the nearest lightness of its
/// hue that does, or black or white when none does.
pub fn readable(color: Rgb, grounds: &[Rgb], ratio: f64) -> Rgb {
    if lowest(color, grounds) >= ratio {
        return color;
    }
    let ground = grounds.iter().map(|each| each.luminance()).sum::<f64>() / grounds.len() as f64;
    // Where black and white read equally well.
    let end = if ground < 0.179 { WHITE } else { BLACK };
    let start = color.oklch();
    let at = |share: f64| {
        let shown = if share >= 1.0 {
            end
        } else {
            let to = if end == WHITE { 1.0 } else { 0.0 };
            Rgb::from(Oklch {
                l: start.l + (to - start.l) * share,
                ..start
            })
        };
        // Rounded as it is written, so what is checked is what shows.
        let [r, g, b] = shown.rounded();
        Rgb::new(r.into(), g.into(), b.into())
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if lowest(at(middle), grounds) >= ratio {
            high = middle;
        } else {
            low = middle;
        }
    }
    at(high)
}

/// Text for a filled control: white where it reads, else a near-black of the fill's own hue. On the
/// few fills between the two, white, which reads better there than its contrast says.
pub fn ink_on(fill: Rgb) -> Rgb {
    if contrast(WHITE, fill) >= 4.5 {
        return WHITE;
    }
    let Oklch { c, h, .. } = fill.oklch();
    let ink = Rgb::from(Oklch {
        l: 0.23,
        c: (c * 0.5).min(0.05),
        h,
    });
    if contrast(ink, fill) >= 4.5 || contrast(WHITE, fill) < 3.5 {
        ink
    } else {
        WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_scrollbar_is_as_bright_as_a_browsers() {
        // Pairs Edge shows for `scrollbar-color`, December 2026.
        for (color, held) in [
            ("#ffffff", "#c1c1c1"),
            ("#000000", "#5a5a5a"),
            ("#ededf0", "#b2b2b5"),
            ("#3b2f22", "#62584e"),
            ("#1f2328", "#565a5e"),
            ("#4c4f69", "#75778b"),
            ("#a9b7b7", "#7c8686"),
        ] {
            let got = Rgb::parse(color).unwrap().told_apart(1.8, 3.);
            let want = Rgb::parse(held).unwrap();
            let off = [got.r - want.r, got.g - want.g, got.b - want.b];
            assert!(
                off.iter().all(|off| off.abs() <= 1.6),
                "{color}: {got:?} for {held}"
            );
        }
    }

    #[test]
    fn reads_colors_as_people_write_them() {
        let lime = Rgb::new(196.0, 232.0, 140.0);
        for text in [
            "#c4e88c",
            "C4E88C",
            " #C4E88C ",
            "rgb(196, 232, 140)",
            "rgb(196 232 140)",
        ] {
            assert_eq!(Rgb::parse(text), Some(lime), "{text}");
        }
        assert_eq!(Rgb::parse("#abc").unwrap().hex(), "#aabbcc");
        for text in [
            "",
            "#",
            "#12",
            "#12345g",
            "red",
            "rgb(1 2)",
            "rgb(1 2 256)",
            "rgb(1 2 3 4)",
        ] {
            assert_eq!(Rgb::parse(text), None, "{text}");
        }
        assert_eq!(lime.with_alpha(0.1), "rgb(196 232 140 / 0.1)");
        assert_eq!(lime.with_alpha(1.0), "rgb(196 232 140 / 1)");
    }

    #[test]
    fn a_color_comes_back_from_the_pickers_and_the_themes_spaces() {
        for text in [
            "#c4e88c", "#111113", "#f4877d", "#000000", "#ffffff", "#0150fb",
        ] {
            let color = Rgb::parse(text).unwrap();
            assert_eq!(Rgb::from(color.hsv()).hex(), text);
            assert_eq!(Rgb::from(color.oklch()).hex(), text);
        }
        // More chroma than a screen has at that lightness is as much as it has.
        let vivid = Rgb::from(Oklch {
            l: 0.7,
            c: 0.9,
            h: 140.0,
        });
        assert!(
            [vivid.r, vivid.g, vivid.b]
                .iter()
                .all(|v| (0.0..=255.0).contains(v))
        );
    }

    #[test]
    fn text_is_made_readable_by_as_little_as_it_takes() {
        let ground = Rgb::parse("#111113").unwrap();
        let faint = Rgb::parse("#333338").unwrap();
        let shown = readable(faint, &[ground], 4.5);
        assert!(contrast(shown, ground) >= 4.5 && contrast(shown, ground) < 4.8);
        let light = Rgb::parse("#ececee").unwrap();
        assert_eq!(readable(light, &[ground], 4.5), light);
        assert_eq!(ink_on(Rgb::parse("#d8453c").unwrap()), WHITE);
        assert!(ink_on(Rgb::parse("#c4e88c").unwrap()).luminance() < 0.05);
    }
}
