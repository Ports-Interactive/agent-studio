//! The stylesheet every look stands on, which is the page's (`src/lib/theme.css`), so that both draw
//! from one set of values: its design tokens, dark and light, with what a theme or the user's sizes
//! write over them (`themes.rs`, `appearance.rs`), and the arithmetic CSS does with them.
use super::colors::Rgb;
use gpui_kit::{BoxShadow, Hsla, Rgba, point, px};
use std::{collections::BTreeMap, sync::LazyLock, time::Duration};

/// Design tokens by their CSS names, `--` included, each with its value as CSS writes it.
pub type Values = BTreeMap<String, String>;

/// Whether a look is dark or light, by its background.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

impl Mode {
    pub const BOTH: [Self; 2] = [Self::Dark, Self::Light];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

static DARK: LazyLock<Values> = LazyLock::new(|| read(false));
static LIGHT: LazyLock<Values> = LazyLock::new(|| read(true));

/// Every token theme.css gives a dark or a light window.
pub fn sheet(mode: Mode) -> &'static Values {
    match mode {
        Mode::Dark => &DARK,
        Mode::Light => &LIGHT,
    }
}

fn read(light: bool) -> Values {
    let text = without_comments(include_str!("../../../src/lib/theme.css"));
    let mut values = Values::new();
    for (selector, body) in blocks(&text) {
        let applies = selector.split(',').any(|each| {
            let each = each.trim();
            each == ":root" || (light && each == ":root[data-theme='light']")
        });
        if applies {
            values.extend(declarations(body));
        }
    }
    values
}

fn without_comments(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        kept.push_str(&rest[..start]);
        rest = rest[start..]
            .split_once("*/")
            .map_or("", |(_, after)| after);
    }
    kept.push_str(rest);
    kept
}

/// Each rule's selector and body. The sheet nests none.
fn blocks(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split('}').filter_map(|rule| {
        let (selector, body) = rule.split_once('{')?;
        // An @import stands before the first rule's selector.
        let selector = selector.rsplit(';').next().unwrap_or(selector);
        Some((selector.trim(), body))
    })
}

fn declarations(body: &str) -> impl Iterator<Item = (String, String)> {
    body.split(';').filter_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        let name = name.trim();
        name.starts_with("--").then(|| {
            let value: Vec<_> = value.split_whitespace().collect();
            (name.to_string(), value.join(" "))
        })
    })
}

/// The tokens of a look: the sheet's own, with those written over them.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub mode: Mode,
    pub over: &'a Values,
}

impl<'a> Look<'a> {
    /// A token's value as it is written, its references to other tokens included.
    pub fn written(&self, name: &str) -> Result<&'a str, String> {
        self.over
            .get(name)
            .or_else(|| sheet(self.mode).get(name))
            .map(String::as_str)
            .ok_or_else(|| format!("The look has no token {name}."))
    }

    /// `text` with every `var(--name)` replaced by what it stands for.
    fn resolved(&self, text: &str) -> Result<String, String> {
        let mut resolved = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("var(") {
            resolved.push_str(&rest[..start]);
            let inside = &rest[start + 4..];
            let end = inside
                .find(')')
                .ok_or_else(|| format!("{text} never ends a var()."))?;
            // A reference's own arithmetic stays whole within what it is used in.
            let value = self.resolved(self.written(inside[..end].trim())?)?;
            resolved.push_str(&value);
            rest = &inside[end + 1..];
        }
        resolved.push_str(rest);
        Ok(resolved)
    }

    pub fn value(&self, name: &str) -> Result<String, String> {
        self.resolved(self.written(name)?)
            .map_err(|error| format!("{name}: {error}"))
    }

    pub fn color(&self, name: &str) -> Result<Hsla, String> {
        let value = self.value(name)?;
        color(&value).ok_or_else(|| format!("{name} is no color: {value}."))
    }

    /// A length in pixels, a share of one (`1.7`), or a size in em (`-0.011em`): the number alone.
    pub fn number(&self, name: &str) -> Result<f32, String> {
        let value = self.value(name)?;
        calculated(&value).ok_or_else(|| format!("{name} is no number: {value}."))
    }

    /// Lengths written one after another, such as the radii of four corners.
    pub fn numbers(&self, name: &str) -> Result<Vec<f32>, String> {
        let value = self.value(name)?;
        words(&value)
            .into_iter()
            .map(calculated)
            .collect::<Option<_>>()
            .ok_or_else(|| format!("{name} are no numbers: {value}."))
    }

    pub fn duration(&self, name: &str) -> Result<Duration, String> {
        let value = self.value(name)?;
        value
            .strip_suffix("ms")
            .and_then(|ms| ms.parse().ok())
            .map(Duration::from_millis)
            .ok_or_else(|| format!("{name} is no duration: {value}."))
    }

    /// The control points of a `cubic-bezier()`.
    pub fn curve(&self, name: &str) -> Result<[f32; 4], String> {
        let value = self.value(name)?;
        value
            .strip_prefix("cubic-bezier(")
            .and_then(|points| points.strip_suffix(')'))
            .and_then(|points| {
                let points: Option<Vec<f32>> = points
                    .split(',')
                    .map(|each| each.trim().parse().ok())
                    .collect();
                points?.try_into().ok()
            })
            .ok_or_else(|| format!("{name} is no curve: {value}."))
    }

    pub fn shadows(&self, name: &str) -> Result<Vec<BoxShadow>, String> {
        let value = self.value(name)?;
        shadows(&value).ok_or_else(|| format!("{name} is no shadow: {value}."))
    }
}

/// A color as theme.css writes one: `#rrggbb` or `rgb(r g b / a)`.
pub fn color(value: &str) -> Option<Hsla> {
    let value = value.trim();
    let Some((channels, alpha)) = value.split_once('/') else {
        return Rgb::parse(value).map(Hsla::from);
    };
    let color = Rgb::parse(&format!("{})", channels.trim()))?;
    let alpha = alpha.trim().strip_suffix(')')?.trim().parse().ok()?;
    Some(
        Rgba {
            a: alpha,
            ..color.into()
        }
        .into(),
    )
}

/// Parts of a value between spaces outside its parentheses.
fn words(value: &str) -> Vec<&str> {
    split(value, ' ')
}

fn split(value: &str, by: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (at, character) in value.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if character == by && depth == 0 => {
                parts.push(value[start..at].trim());
                start = at + by.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(value[start..].trim());
    parts.retain(|part| !part.is_empty());
    parts
}

/// `box-shadow`'s value as GPUI takes it: the shadow nearest the viewer last, where CSS writes it
/// first, and a blur by its standard deviation, half of what CSS writes.
fn shadows(value: &str) -> Option<Vec<BoxShadow>> {
    split(value, ',')
        .into_iter()
        .rev()
        .map(|shadow| {
            let mut words = words(shadow);
            let inset = words.first() == Some(&"inset");
            if inset {
                words.remove(0);
            }
            let color = color(words.pop()?)?;
            let lengths: Vec<f32> = words.into_iter().map(calculated).collect::<Option<_>>()?;
            let length = |at: usize| px(lengths.get(at).copied().unwrap_or(0.0));
            (2..=4).contains(&lengths.len()).then(|| BoxShadow {
                color,
                offset: point(length(0), length(1)),
                blur_radius: length(2) / 2.,
                spread_radius: length(3),
                inset,
            })
        })
        .collect()
}

/// What an expression of CSS lengths and numbers comes to: `calc()`, `max()`, `min()`, `clamp()`,
/// `+`, `-`, `*`, `/` and parentheses, whose units are dropped, since the sheet mixes none.
pub fn calculated(text: &str) -> Option<f32> {
    let mut calculation = Calculation { rest: text.trim() };
    let value = calculation.sum()?;
    calculation.rest.trim().is_empty().then_some(value as f32)
}

struct Calculation<'a> {
    rest: &'a str,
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

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.takes("+") {
                value += self.product()?;
            } else if self.takes("-") {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.single()?;
        loop {
            if self.takes("*") {
                value *= self.single()?;
            } else if self.takes("/") {
                value /= self.single()?;
            } else {
                return Some(value);
            }
        }
    }

    fn single(&mut self) -> Option<f64> {
        type Choice = fn(f64, f64) -> f64;
        let choices: [(&str, Choice); 2] = [("max(", f64::max), ("min(", f64::min)];
        for (name, choose) in choices {
            if self.takes(name) {
                let mut value = self.sum()?;
                while self.takes(",") {
                    value = choose(value, self.sum()?);
                }
                return self.takes(")").then_some(value);
            }
        }
        if self.takes("clamp(") {
            let low = self.sum()?;
            let value = self.takes(",").then(|| self.sum())??;
            let high = self.takes(",").then(|| self.sum())??;
            return self.takes(")").then_some(value.min(high).max(low));
        }
        if self.takes("calc(") || self.takes("(") {
            let value = self.sum()?;
            return self.takes(")").then_some(value);
        }
        let rest = self.rest.trim_start();
        let digits = rest
            .char_indices()
            .find(|(at, c)| !(c.is_ascii_digit() || *c == '.' || (*at == 0 && "+-".contains(*c))))
            .map_or(rest.len(), |(at, _)| at);
        let value = rest[..digits].parse().ok()?;
        let unit = rest[digits..]
            .find(|c: char| !(c.is_ascii_alphabetic() || c == '%'))
            .unwrap_or(rest.len() - digits);
        self.rest = &rest[digits + unit..];
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::rgb;

    fn look(mode: Mode, over: &Values) -> Look<'_> {
        Look { mode, over }
    }

    #[test]
    fn reads_every_token_of_the_sheet() {
        for mode in Mode::BOTH {
            let (values, over) = (sheet(mode), Values::new());
            assert!(values.len() > 200, "{} tokens", values.len());
            for name in values.keys() {
                look(mode, &over).value(name).unwrap();
            }
        }
        // The light sheet writes its own over the dark one's, and leaves the others.
        assert_eq!(sheet(Mode::Dark)["--bg"], "#111113");
        assert_eq!(sheet(Mode::Light)["--bg"], "#ffffff");
        assert_eq!(
            sheet(Mode::Light)["--art-opus-0"],
            sheet(Mode::Dark)["--art-opus-0"]
        );
        // Nothing of `.unscaled`, which holds the sizes of the workflow graph alone.
        assert_eq!(sheet(Mode::Dark)["--text-scale"], "1");
    }

    #[test]
    fn follows_references_and_does_css_arithmetic() {
        let mut over = Values::new();
        let number = |over: &Values, name: &str| look(Mode::Dark, over).number(name).unwrap();
        assert_eq!(number(&over, "--text-base"), 13.0);
        assert_eq!(number(&over, "--control-md"), 32.0);
        assert_eq!(number(&over, "--tracking-tighter"), -0.022);
        assert_eq!(number(&over, "--page-width"), 960.0);
        over.insert("--text-scale".into(), "1.53846154".into());
        assert!((number(&over, "--text-base") - 20.0).abs() < 1e-4);
        assert!((number(&over, "--control-scale") - 1.323_077).abs() < 1e-5);
        assert!((number(&over, "--control-md") - 42.338_46).abs() < 1e-3);
        assert!((number(&over, "--page-width") - 1_476.923).abs() < 1e-2);
        over.insert("--text-scale".into(), "0.9".into());
        assert_eq!(number(&over, "--page-width"), 960.0);
        for (text, value) in [
            ("calc(0.4 + 0.6 * 1)", 1.0),
            ("max(1, 0.9)", 1.0),
            ("clamp(360px, 36%, 640px)", 360.0),
            ("calc((10px - 4px) / 2 - -1px)", 4.0),
            ("-0.5em", -0.5),
        ] {
            assert_eq!(calculated(text), Some(value), "{text}");
        }
        for text in ["", "calc(1px", "red", "1px 2px", "calc()"] {
            assert_eq!(calculated(text), None, "{text}");
        }
    }

    #[test]
    fn reads_colors_shadows_and_motion_as_the_sheet_writes_them() {
        let over = Values::new();
        let dark = look(Mode::Dark, &over);
        assert_eq!(dark.color("--accent").unwrap(), Hsla::from(rgb(0xc4e88c)));
        assert_eq!(
            dark.color("--bubble-bg").unwrap(),
            dark.color("--surface-2").unwrap()
        );
        assert_eq!(dark.color("--border").unwrap().a, 0.075);
        let shadows = dark.shadows("--shadow-xl").unwrap();
        assert_eq!(shadows.len(), 2);
        assert_eq!(shadows[1].offset, point(px(0.), px(28.)));
        assert_eq!(shadows[1].blur_radius, px(45.));
        assert_eq!(shadows[0].color.a, 0.3);
        assert!(dark.shadows("--shine").unwrap()[0].inset);
        assert_eq!(
            dark.duration("--duration-fast").unwrap(),
            Duration::from_millis(120)
        );
        assert_eq!(dark.curve("--ease-out").unwrap(), [0.22, 1.0, 0.36, 1.0]);
        assert_eq!(
            dark.numbers("--bubble-radius").unwrap(),
            [18.0, 18.0, 6.0, 18.0]
        );
        assert!(dark.color("--text-base").is_err() && dark.color("--no-such").is_err());
    }
}
