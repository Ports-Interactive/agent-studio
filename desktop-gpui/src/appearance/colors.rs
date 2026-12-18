//! Theme math is performed on unquantized sRGB values (same convention as
//! src/lib/colors.ts). Quantize at each output, including contrast checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Color(pub [f64; 3]);

#[derive(Clone, Copy, Debug)]
pub(super) struct Hsv {
    pub h: f64,
    pub s: f64,
    pub v: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

pub(super) const BLACK: Color = Color([0.; 3]);
pub(super) const WHITE: Color = Color([255.; 3]);

/// Interpolate two opaque 0xRRGGBB colors in Oklab, as in CSS color-mix.
/// The second color's share is 0 to 1. Output uses Studio's gamut mapping.
pub fn mix_oklab(a: u32, b: u32, t: f32) -> u32 {
    if t <= 0. || t.is_nan() || a == b {
        return a & 0xffffff;
    }
    if t >= 1. {
        return b & 0xffffff;
    }
    let from = Color::from_rgb(a).lab();
    let to = Color::from_rgb(b).lab();
    let [l, x, y] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * f64::from(t));
    Oklch {
        l,
        c: x.hypot(y),
        h: y.atan2(x),
    }
    .color()
    .rgb()
}

fn linear(channel: f64) -> f64 {
    let value = channel.clamp(0., 255.) / 255.;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(value: f64) -> f64 {
    let value = value.clamp(0., 1.);
    255. * if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1. / 2.4) - 0.055
    }
}

impl Color {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        let hex = value.strip_prefix('#').unwrap_or(value);
        if matches!(hex.len(), 3 | 6) && hex.bytes().all(|ch| ch.is_ascii_hexdigit()) {
            let n = u32::from_str_radix(hex, 16).ok()?;
            return Some(Self::from_rgb(if hex.len() == 6 {
                n
            } else {
                ((((n >> 8) & 15) << 16) | (((n >> 4) & 15) << 8) | (n & 15)) * 17
            }));
        }
        let channels = value.get(4..)?.strip_suffix(')')?.trim();
        if !value.get(..4)?.eq_ignore_ascii_case("rgb(")
            || channels.starts_with(',')
            || channels.ends_with(',')
        {
            return None;
        }
        let mut numbers = channels
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty());
        let mut channel = || {
            let s = numbers.next()?;
            if s.len() > 3 || !s.as_bytes().iter().all(u8::is_ascii_digit) {
                return None;
            }
            Some(f64::from(s.parse::<u8>().ok()?))
        };
        let channels = [channel()?, channel()?, channel()?];
        numbers.next().is_none().then_some(Self(channels))
    }
    pub fn from_rgb(n: u32) -> Self {
        Self([16, 8, 0].map(|s| f64::from((n >> s) & 255u32)))
    }
    pub fn rgb(self) -> u32 {
        let [r, g, b] = self.0.map(|v| v.round().clamp(0., 255.) as u32);
        (r << 16) | (g << 8) | b
    }
    pub fn hex(self) -> String {
        format!("#{:06x}", self.rgb())
    }
    pub fn alpha(self, opacity: f64) -> u32 {
        // CSS tokens have three decimal places of opacity.
        let alpha = (opacity.clamp(0., 1.) * 1000.).round() / 1000.;
        self.rgb() << 8 | (alpha * 255.).round() as u32
    }
    pub fn mix(self, to: Self, t: f64) -> Self {
        Self(std::array::from_fn(|i| {
            self.0[i] + (to.0[i] - self.0[i]) * t
        }))
    }
    pub fn luminance(self) -> f64 {
        let [r, g, b] = self.0.map(linear);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsv(self) -> Hsv {
        let [r, g, b] = self.0.map(|c| c / 255.);
        let high = r.max(g).max(b);
        let range = high - r.min(g).min(b);
        let sixth = if range == 0. {
            0.
        } else if high == r {
            (g - b) / range
        } else if high == g {
            (b - r) / range + 2.
        } else {
            (r - g) / range + 4.
        };
        Hsv {
            h: (sixth * 60. + 360.) % 360.,
            s: if high == 0. { 0. } else { range / high },
            v: high,
        }
    }
    fn lab(self) -> [f64; 3] {
        let [r, g, b] = self.0.map(linear);
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        [
            0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        ]
    }
    pub fn oklch(self) -> Oklch {
        let [l, a, b] = self.lab();
        Oklch {
            l,
            c: a.hypot(b),
            h: b.atan2(a),
        }
    }
    pub fn difference(self, other: Self) -> f64 {
        let [l, a, b] = self.lab();
        let [ll, aa, bb] = other.lab();
        (l - ll).hypot(a - aa).hypot(b - bb)
    }
    /// Search lightness in OKLCH, preserving hue and as much chroma as fits.
    pub fn readable(self, grounds: &[Self], ratio: f64) -> Self {
        let reads = |color: Self| {
            grounds
                .iter()
                .all(|&ground| color.contrast(ground) >= ratio)
        };
        if reads(self) {
            return self;
        }
        let average = grounds.iter().map(|c| c.luminance()).sum::<f64>() / grounds.len() as f64;
        let (end, target) = if average < 0.179 {
            (WHITE, 1.)
        } else {
            (BLACK, 0.)
        };
        let start = self.oklch();
        let (mut low, mut high, mut best) = (0., 1., end);
        for _ in 0..16 {
            let t = (low + high) / 2.;
            let candidate = Self::from_rgb(
                Oklch {
                    l: start.l + (target - start.l) * t,
                    ..start
                }
                .color()
                .rgb(),
            );
            if reads(candidate) {
                high = t;
                best = candidate;
            } else {
                low = t;
            }
        }
        best
    }
    pub fn ink(self) -> Self {
        let contrast = WHITE.contrast(self);
        if contrast >= 4.5 {
            return WHITE;
        }
        let Oklch { c, h, .. } = self.oklch();
        let ink = Oklch {
            l: 0.23,
            c: (c * 0.5).min(0.05),
            h,
        }
        .color();
        if ink.contrast(self) >= 4.5 || contrast < 3.5 {
            ink
        } else {
            WHITE
        }
    }
}

impl Hsv {
    pub fn color(self) -> Color {
        let channel = |offset: f64| {
            let at = (offset + self.h / 60.).rem_euclid(6.);
            255. * (self.v - self.v * self.s * at.min(4. - at).clamp(0., 1.))
        };
        Color([channel(5.), channel(3.), channel(1.)])
    }
}

impl Oklch {
    pub fn color(self) -> Color {
        let l = self.l.clamp(0., 1.);
        let (sin, cos) = self.h.sin_cos();
        let channels = |c: f64| {
            let (a, b) = (c * cos, c * sin);
            let long = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
            let medium = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
            let short = (l - 0.0894841775 * a - 1.291485548 * b).powi(3);
            [
                4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
                -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
                -0.0041960863 * long - 0.7034186147 * medium + 1.707614701 * short,
            ]
        };
        let fits = |c| channels(c).into_iter().all(|v| v > -0.0005 && v < 1.0005);
        let mut c = self.c;
        if !fits(c) {
            let (mut low, mut high) = (0., c);
            for _ in 0..24 {
                let middle = (low + high) / 2.;
                if fits(middle) {
                    low = middle
                } else {
                    high = middle
                }
            }
            c = low;
        }
        Color(channels(c).map(encoded))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oklab_mixtures_follow_the_css_chart_colors() {
        // Canvas pixels of color-mix(in oklab, a, b t%) on Chromium and WebKit.
        for (a, b, t, expected) in [
            (0x000000, 0xffffff, 0.50, 0x636363),
            (0xff0000, 0x0000ff, 0.50, 0x8c53a2),
            (0xc3e88a, 0x111113, 0.65, 0x48533a),
            (0xffd08a, 0x818cf8, 0.25, 0xdec2ae),
            (0xa5b3ce, 0x05e496, 0.83, 0x4adca1),
            (0xe7b770, 0xd58eba, 0.50, 0xdea49a),
        ] {
            assert_eq!(mix_oklab(a, b, t), expected);
            assert_eq!(mix_oklab(b, a, 1. - t), expected);
            assert_eq!(mix_oklab(a, b, 0.), a);
            assert_eq!(mix_oklab(a, b, 1.), b);
        }
    }
    #[test]
    fn colors_from_picker_and_chat_only() {
        for value in [
            "FF8",
            "#Ff8",
            "ffff88",
            " RGB(255,255, 136) ",
            "rgb(255 255 136)",
        ] {
            assert_eq!(Color::parse(value).unwrap().hex(), "#ffff88");
        }
        for value in [
            "",
            "#FF",
            "#00000000",
            "rgb(0 -1 0)",
            "RGB(0 0 256)",
            "rgb(1,2,3,4)",
            "rgb(0,1,2,)",
            "RGB(1 2 +3)",
            "🎨😃😅",
            "red",
            "url(x)",
            "var(--text)",
        ] {
            assert!(Color::parse(value).is_none(), "{value}");
        }
    }
    #[test]
    fn color_spaces_round_trip_without_shifting_channels() {
        for color in (0..0xffffff).step_by(6037).map(Color::from_rgb) {
            assert_eq!(color.hsv().color().rgb(), color.rgb());
            assert_eq!(color.oklch().color().rgb(), color.rgb());
            assert_eq!(Color::parse(&color.hex()), Some(color));
        }
    }
    #[test]
    fn contrast_on_a_dark_or_light_fill() {
        assert_eq!(WHITE.contrast(BLACK), 21.);
        for color in (0..0xffffff).step_by(37813).map(Color::from_rgb) {
            assert!(color.ink().contrast(color) >= 3.5);
            assert!(color.readable(&[color], 4.5).contrast(color) >= 4.5);
        }
    }
}
