//! What the values of a stylesheet come to: `var()` filled in, `calc()` worked out, colors mixed.
use crate::{
    names::Name,
    split::{split, words},
};
use gpui_kit::{Hsla, Rgba};
use rustc_hash::FxHashMap;
use std::{borrow::Cow, rc::Rc};

/// The sheet's own values (`--name`) an element and what is in it go by.
#[derive(Clone, Debug, Default)]
pub struct Own {
    here: FxHashMap<Name, Rc<str>>,
    around: Option<Rc<Own>>,
}

impl Own {
    pub fn new(values: impl IntoIterator<Item = (Name, Rc<str>)>, around: Option<Rc<Own>>) -> Self {
        Self {
            here: values.into_iter().collect(),
            around,
        }
    }

    pub fn get(&self, name: Name) -> Option<&Rc<str>> {
        let here = self.here.get(&name);
        here.or_else(|| self.around.as_ref()?.get(name))
    }
}

/// `text` with each `var()` as `own` has it.
pub fn filled<'a>(text: &'a str, own: &Own) -> Cow<'a, str> {
    let Some(from) = text.find("var(") else {
        return Cow::Borrowed(text);
    };
    let inside = &text[from + 4..];
    let mut depth = 1;
    let end = inside.char_indices().find_map(|(at, letter)| {
        depth += match letter {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        (depth == 0).then_some(at)
    });
    let Some(end) = end else {
        return Cow::Borrowed(text);
    };
    let (name, otherwise) = match inside[..end].split_once(',') {
        Some((name, otherwise)) => (name.trim(), Some(otherwise.trim())),
        None => (inside[..end].trim(), None),
    };
    let value = own.get(Name::of(name)).map(|value| value.as_ref());
    let value = value.or(otherwise).unwrap_or_default();
    let mut out = String::with_capacity(text.len() + value.len());
    out.push_str(&text[..from]);
    out.push_str(&filled(value, own));
    out.push_str(&filled(&inside[end + 1..], own));
    Cow::Owned(out)
}

/// What lengths go by.
#[derive(Clone, Copy, Debug)]
pub struct Units {
    /// The size of the letters.
    pub em: f32,
    /// How wide a zero is among them.
    pub ch: f32,
    /// How much larger a pixel is than it says.
    pub zoom: f32,
}

/// A length: so many pixels, and a share of what it is a part of.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    pub px: f32,
    pub share: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Auto,
    None,
    MinContent,
    MaxContent,
    FitContent,
    Of(Sum),
    /// The smaller of the two.
    Least(Sum, Sum),
    Most(Sum, Sum),
}

impl Length {
    pub fn px(self) -> Option<f32> {
        match self {
            Self::Of(Sum { px, share: 0. }) => Some(px),
            _ => None,
        }
    }
}

/// What a `calc()` counts with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Amount {
    number: f32,
    px: f32,
    share: f32,
}

impl Amount {
    fn is_number(&self) -> bool {
        self.px == 0. && self.share == 0.
    }

    fn times(self, by: f32) -> Self {
        Self {
            number: self.number * by,
            px: self.px * by,
            share: self.share * by,
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            number: self.number + other.number,
            px: self.px + other.px,
            share: self.share + other.share,
        }
    }

    fn sum(self) -> Sum {
        // A bare zero is a length too.
        Sum {
            px: self.px,
            share: self.share,
        }
    }
}

struct Calculation<'a> {
    rest: &'a str,
    units: Units,
}

impl Calculation<'_> {
    fn takes(&mut self, token: &str) -> bool {
        let rest = self.rest.trim_start();
        match rest.strip_prefix(token) {
            Some(after) => {
                self.rest = after;
                true
            }
            None => false,
        }
    }

    fn sum(&mut self) -> Option<Amount> {
        let mut value = self.product()?;
        loop {
            if self.takes("+") {
                value = value.plus(self.product()?);
            } else if self.takes("-") {
                value = value.plus(self.product()?.times(-1.));
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<Amount> {
        let mut value = self.single()?;
        loop {
            if self.takes("*") {
                let by = self.single()?;
                value = match value.is_number() {
                    true => by.times(value.number),
                    false => value.times(by.number),
                };
            } else if self.takes("/") {
                value = value.times(1. / self.single()?.number);
            } else {
                return Some(value);
            }
        }
    }

    fn single(&mut self) -> Option<Amount> {
        for (name, smaller) in [("min(", true), ("max(", false)] {
            if self.takes(name) {
                let mut value = self.sum()?;
                while self.takes(",") {
                    let other = self.sum()?;
                    // Only what can be told apart without knowing what a share is of.
                    let own = value.px + value.number + value.share * 1e4;
                    let takes = other.px + other.number + other.share * 1e4 < own;
                    if takes == smaller {
                        value = other;
                    }
                }
                return self.takes(")").then_some(value);
            }
        }
        if self.takes("clamp(") {
            let low = self.sum()?;
            let value = self.takes(",").then(|| self.sum())??;
            let high = self.takes(",").then(|| self.sum())??;
            // A share is known only as it is laid out: that is what a least and a most width are for.
            if [low, value, high].iter().any(|own| own.share != 0.) {
                return None;
            }
            let within = |low: f32, value: f32, high: f32| value.min(high).max(low);
            return self.takes(")").then_some(Amount {
                number: within(low.number, value.number, high.number),
                px: within(low.px, value.px, high.px),
                share: value.share,
            });
        }
        if self.takes("calc(") || self.takes("(") {
            let value = self.sum()?;
            return self.takes(")").then_some(value);
        }
        if self.takes("-") {
            return Some(self.single()?.times(-1.));
        }
        let rest = self.rest.trim_start();
        let digits = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let number: f32 = rest[..digits].parse().ok()?;
        let unit = rest[digits..]
            .find(|c: char| !(c.is_ascii_alphabetic() || c == '%'))
            .map_or(rest.len(), |at| digits + at);
        let of_px = |px: f32| Amount {
            px: number * px,
            ..Amount::default()
        };
        let value = match &rest[digits..unit] {
            "" => Amount {
                number,
                ..Amount::default()
            },
            "px" => of_px(self.units.zoom),
            "em" => of_px(self.units.em),
            "ch" => of_px(self.units.ch),
            "%" => Amount {
                share: number / 100.,
                ..Amount::default()
            },
            // Times and turns are numbers of their own unit.
            "s" => Amount {
                number: number * 1000.,
                ..Amount::default()
            },
            "turn" => Amount {
                number: number * 360.,
                ..Amount::default()
            },
            "ms" | "deg" | "fr" => Amount {
                number,
                ..Amount::default()
            },
            _ => return None,
        };
        self.rest = &rest[unit..];
        Some(value)
    }
}

fn amount(text: &str, units: Units) -> Option<Amount> {
    let mut calculation = Calculation {
        rest: text.trim(),
        units,
    };
    let value = calculation.sum()?;
    calculation.rest.trim().is_empty().then_some(value)
}

pub fn number(text: &str) -> Option<f32> {
    let units = Units {
        em: 0.,
        ch: 0.,
        zoom: 1.,
    };
    let amount = amount(text, units)?;
    Some(amount.number + amount.share)
}

/// Milliseconds.
pub fn time(text: &str) -> Option<f32> {
    number(text)
}

pub fn length(text: &str, units: Units) -> Option<Length> {
    let text = text.trim();
    match text {
        "auto" | "normal" => return Some(Length::Auto),
        "none" => return Some(Length::None),
        "min-content" => return Some(Length::MinContent),
        "max-content" => return Some(Length::MaxContent),
        "fit-content" => return Some(Length::FitContent),
        _ => {}
    }
    // `min()` and `max()` of a share and pixels stay two.
    for (name, least) in [("min(", true), ("max(", false)] {
        if let Some(inside) = text.strip_prefix(name)
            && let Some(inside) = inside.strip_suffix(')')
            && let [first, second] = split(inside, ',').as_slice()
        {
            let [first, second] = [amount(first, units)?.sum(), amount(second, units)?.sum()];
            if first.share == 0. && second.share == 0. {
                let px = match least {
                    true => first.px.min(second.px),
                    false => first.px.max(second.px),
                };
                return Some(Length::Of(Sum { px, share: 0. }));
            }
            if first.px == 0. && second.px == 0. {
                let share = match least {
                    true => first.share.min(second.share),
                    false => first.share.max(second.share),
                };
                return Some(Length::Of(Sum { px: 0., share }));
            }
            return Some(match least {
                true => Length::Least(first, second),
                false => Length::Most(first, second),
            });
        }
    }
    amount(text, units).map(|amount| Length::Of(amount.sum()))
}

/// A length in pixels alone.
pub fn px(text: &str, units: Units) -> Option<f32> {
    length(text, units)?.px()
}

// ---------- colors ----------
const CLEAR: Rgba = Rgba {
    r: 0.,
    g: 0.,
    b: 0.,
    a: 0.,
};

/// The color `text` writes; `current` is the one of the letters.
pub fn color(text: &str, current: Hsla) -> Option<Hsla> {
    shade(text, current.into()).map(Hsla::from)
}

fn shade(text: &str, current: Rgba) -> Option<Rgba> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return hex_shade(hex);
    }
    let named = |r: u8, g: u8, b: u8| Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: 1.,
    };
    match text {
        "transparent" | "none" => return Some(CLEAR),
        "currentColor" | "currentcolor" => return Some(current),
        "white" => return Some(named(255, 255, 255)),
        "black" => return Some(named(0, 0, 0)),
        "red" => return Some(named(255, 0, 0)),
        _ => {}
    }
    let (name, inside) = text.split_once('(')?;
    let inside = inside.strip_suffix(')')?;
    match name {
        "rgb" | "rgba" => {
            let spaced = inside.replace([',', '/'], " ");
            let parts = words(&spaced);
            let channel = |at: usize| -> Option<f32> {
                let part = parts.get(at)?;
                match part.strip_suffix('%') {
                    Some(share) => Some(share.parse::<f32>().ok()? / 100.),
                    None => Some(part.parse::<f32>().ok()? / 255.),
                }
            };
            let alpha = match parts.get(3) {
                Some(part) => match part.strip_suffix('%') {
                    Some(share) => share.parse::<f32>().ok()? / 100.,
                    None => part.parse().ok()?,
                },
                None => 1.,
            };
            Some(Rgba {
                r: channel(0)?,
                g: channel(1)?,
                b: channel(2)?,
                a: alpha,
            })
        }
        "color-mix" => {
            let parts = split(inside, ',');
            let [_, first, second] = parts.as_slice() else {
                return None;
            };
            let (first, first_share) = part_of_mix(first, current)?;
            let (second, second_share) = part_of_mix(second, current)?;
            let (one, two) = match (first_share, second_share) {
                (Some(one), Some(two)) => (one, two),
                (Some(one), None) => (one, 1. - one),
                (None, Some(two)) => (1. - two, two),
                (None, None) => (0.5, 0.5),
            };
            let all = (one + two).max(f32::EPSILON);
            Some(mixed(first, one / all, second, two / all, all.min(1.)))
        }
        _ => None,
    }
}

/// A color of a mix, and how much of it there is.
fn part_of_mix(text: &str, current: Rgba) -> Option<(Rgba, Option<f32>)> {
    let parts = words(text);
    let is_share = |word: &&str| word.ends_with('%') || word.starts_with("calc(");
    let share = parts.iter().find(|word| is_share(word));
    let color = parts.iter().find(|word| !is_share(word))?;
    let share = match share {
        Some(share) => Some(number(share)?.clamp(0., 1.)),
        None => None,
    };
    Some((shade(color, current)?, share))
}

/// Two colors mixed as CSS mixes them in sRGB: each by how much of it shows.
fn mixed(first: Rgba, one: f32, second: Rgba, two: f32, shows: f32) -> Rgba {
    let alpha = first.a * one + second.a * two;
    let channel = |first_: f32, second_: f32| match alpha == 0. {
        true => 0.,
        false => (first_ * first.a * one + second_ * second.a * two) / alpha,
    };
    Rgba {
        r: channel(first.r, second.r),
        g: channel(first.g, second.g),
        b: channel(first.b, second.b),
        a: alpha * shows,
    }
}

/// A color `share` of the way from one to the other, as a transition shows it.
pub fn between(from: Hsla, to: Hsla, share: f32) -> Hsla {
    mixed(from.into(), 1. - share, to.into(), share, 1.).into()
}

fn hex_shade(hex: &str) -> Option<Rgba> {
    let digit = |at: usize| {
        hex.get(at..at + 1)
            .and_then(|c| u8::from_str_radix(c, 16).ok())
    };
    let pair = |at: usize| {
        hex.get(at..at + 2)
            .and_then(|c| u8::from_str_radix(c, 16).ok())
    };
    let [r, g, b, a] = match hex.len() {
        3 => [digit(0)? * 17, digit(1)? * 17, digit(2)? * 17, 255],
        4 => [
            digit(0)? * 17,
            digit(1)? * 17,
            digit(2)? * 17,
            digit(3)? * 17,
        ],
        6 => [pair(0)?, pair(2)?, pair(4)?, 255],
        8 => [pair(0)?, pair(2)?, pair(4)?, pair(6)?],
        _ => return None,
    };
    let of = |value: u8| value as f32 / 255.;
    Some(Rgba {
        r: of(r),
        g: of(g),
        b: of(b),
        a: of(a),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNITS: Units = Units {
        em: 14.,
        ch: 8.,
        zoom: 1.,
    };

    fn of(px: f32, share: f32) -> Length {
        Length::Of(Sum { px, share })
    }

    #[test]
    fn lengths_come_to_pixels_and_shares() {
        for (text, value) in [
            ("12px", of(12., 0.)),
            ("0", of(0., 0.)),
            ("50%", of(0., 0.5)),
            ("calc(100% - 16px)", of(-16., 1.)),
            ("calc(9px * 1.25)", of(11.25, 0.)),
            ("calc(-1 * 2px + 1em)", of(12., 0.)),
            ("2ch", of(16., 0.)),
            ("min(2px, 1px)", of(1., 0.)),
            ("min(100%, 82%)", of(0., 0.82)),
            ("auto", Length::Auto),
        ] {
            assert_eq!(length(text, UNITS), Some(value), "{text}");
        }
        let least = Length::Least(
            Sum { px: 0., share: 1. },
            Sum {
                px: 420.,
                share: 0.,
            },
        );
        assert_eq!(length("min(100%, 420px)", UNITS), Some(least));
        assert_eq!(length("12apples", UNITS), None);
        assert_eq!(time("0.24s"), Some(240.));
        assert_eq!(number("calc(0.75 * 4)"), Some(3.));
    }

    #[test]
    fn own_values_fill_in_and_fall_back() {
        let around = Own::new(
            [
                (Name::of("--a"), "4px".into()),
                (Name::of("--b"), "var(--a)".into()),
            ],
            None,
        );
        let own = Own::new(
            [(Name::of("--c"), "calc(var(--b) * 2)".into())],
            Some(Rc::new(around)),
        );
        assert_eq!(
            filled("var(--c) solid var(--d, var(--a))", &own),
            "calc(4px * 2) solid 4px"
        );
        assert_eq!(filled("1px", &own), "1px");
    }

    #[test]
    fn colors_are_read_and_mixed_as_a_page_has_them() {
        let current = Hsla::from(Rgba {
            r: 1.,
            g: 0.,
            b: 0.,
            a: 1.,
        });
        let is = |text: &str, r: f32, g: f32, b: f32, a: f32| {
            let got: Rgba = color(text, current).unwrap().into();
            let close = |x: f32, y: f32| (x - y).abs() < 2e-3;
            assert!(
                close(got.r, r) && close(got.g, g) && close(got.b, b) && close(got.a, a),
                "{text}: {got:?}"
            );
        };
        is("#c4e88c", 0.769, 0.910, 0.549, 1.);
        is("rgb(255 255 255 / 0.08)", 1., 1., 1., 0.08);
        is("rgba(0, 0, 0, 0.4)", 0., 0., 0., 0.4);
        is("currentColor", 1., 0., 0., 1.);
        is(
            "color-mix(in srgb, #ffffff 25%, #000000)",
            0.25,
            0.25,
            0.25,
            1.,
        );
        is(
            "color-mix(in srgb, #ff0000 40%, transparent)",
            1.,
            0.,
            0.,
            0.4,
        );
        is("color-mix(in srgb, white, black)", 0.5, 0.5, 0.5, 1.);
        assert_eq!(color("nonsense", current), None);
    }
}
