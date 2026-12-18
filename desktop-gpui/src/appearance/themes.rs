//! Shared theme editor and design tokens. Values in appearance.json come from
//! theme.css and themes.ts. See qa/appearance-reference.mjs for the parity test.
use super::colors::{BLACK, Color, Oklch, WHITE};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

pub(super) const KEYS: [&str; 20] = [
    "accent",
    "background",
    "text",
    "sidebar",
    "surface",
    "border",
    "bubble",
    "secondary",
    "muted",
    "success",
    "warning",
    "danger",
    "info",
    "code",
    "keyword",
    "string",
    "number",
    "title",
    "type",
    "comment",
];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Dark,
    Light,
}
impl Mode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
    pub fn of(background: Color) -> Self {
        if background.luminance() < 0.179 {
            Self::Dark
        } else {
            Self::Light
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
    pub fn default_id(self) -> &'static str {
        match self {
            Self::Dark => "graphite",
            Self::Light => "paper",
        }
    }
}
type Colors = BTreeMap<&'static str, Color>;
type Tokens = BTreeMap<&'static str, u32>;

pub(super) struct Design {
    pub presets: Vec<Theme>,
    pub accents: BTreeMap<String, Vec<(String, Color)>>,
    dark: Tokens,
    light: Tokens,
}

fn read_sheet(sheet: &BTreeMap<&'static str, &'static str>) -> Tokens {
    sheet
        .iter()
        .filter_map(|(&key, &value)| {
            // The message bubble inherits its theme's surface, text and line tokens.
            if value.starts_with("var(") {
                return None;
            }
            let token = if let Some((rgb, alpha)) = value.split_once(" / ") {
                Color::parse(&format!("{rgb})"))
                    .unwrap()
                    .alpha(alpha.trim_end_matches(')').parse().unwrap())
            } else {
                Color::parse(value).unwrap().alpha(1.)
            };
            Some((key, token))
        })
        .collect()
}
pub(super) static DESIGN: LazyLock<Design> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Source<'a> {
        #[serde(borrow)]
        dark: BTreeMap<&'a str, &'a str>,
        #[serde(borrow)]
        light: BTreeMap<&'a str, &'a str>,
        presets: Vec<Value>,
        accents: BTreeMap<String, Vec<Value>>,
    }
    let source: Source<'static> =
        serde_json::from_str(include_str!("../../assets/appearance.json")).unwrap();
    let dark = read_sheet(&source.dark);
    let mut light = dark.clone();
    light.extend(read_sheet(&source.light));
    Design {
        dark,
        light,
        presets: source
            .presets
            .iter()
            .map(|v| Theme::saved(v).unwrap())
            .collect(),
        accents: source
            .accents
            .into_iter()
            .map(|(key, rows)| {
                let swatches = rows
                    .into_iter()
                    .map(|row| {
                        (
                            row["name"].as_str().unwrap().into(),
                            Color::parse(row["color"].as_str().unwrap()).unwrap(),
                        )
                    })
                    .collect();
                (key, swatches)
            })
            .collect(),
    }
});
pub(super) fn preset(id: &str) -> Option<&'static Theme> {
    DESIGN.presets.iter().find(|t| t.id == id)
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Theme {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub colors: Colors,
    pub contrast: f64,
    pub from: Option<String>,
}

pub(super) fn clean_name(s: &str) -> String {
    let mut result = String::new();
    let mut control = false;
    for ch in s.chars() {
        if ch.is_control() {
            if !control {
                result.push(' ');
            }
            control = true;
        } else {
            result.push(ch);
            control = false;
        }
    }
    result.trim().to_owned()
}

impl Theme {
    fn read(value: &Value, saved: bool) -> Option<Self> {
        let colors: Colors = KEYS
            .into_iter()
            .filter_map(|key| Some((key, Color::parse(value["colors"][key].as_str()?)?)))
            .collect();
        if !KEYS[..3].iter().all(|key| colors.contains_key(key)) {
            return None;
        }
        let mut name = clean_name(value["name"].as_str().unwrap_or(""));
        let mode = value["mode"].as_str().and_then(Mode::parse);
        let (id, from) = if saved {
            let id = value["id"].as_str()?;
            if name.is_empty() || mode.is_none() || id.is_empty() {
                return None;
            }
            (id.to_string(), value["from"].as_str().map(str::to_owned))
        } else {
            if name.is_empty() {
                name = "Imported theme".into();
            }
            (String::new(), None)
        };
        Some(Self {
            id,
            name,
            mode: mode.unwrap_or_else(|| Mode::of(colors["background"])),
            colors,
            from,
            contrast: value["contrast"]
                .as_f64()
                .filter(|v| (-1.0..=1.0).contains(v))
                .unwrap_or_default(),
        })
    }
    pub fn saved(value: &Value) -> Option<Self> {
        Self::read(value, true)
    }
    pub fn import(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let body = trimmed
            .strip_prefix("~~~")
            .and_then(|s| s.split_once('\n')?.1.strip_suffix("~~~"))
            .or_else(|| {
                trimmed
                    .strip_prefix("```")
                    .and_then(|s| s.split_once('\n')?.1.strip_suffix("```"))
            })
            .unwrap_or(trimmed);
        Self::read(&serde_json::from_str(body).ok()?, false)
    }
    pub fn value(&self, saved: bool) -> Value {
        let mut out = json!({"name":self.name,"mode":self.mode.name(),"colors":{}});
        for (key, color) in &self.colors {
            out["colors"][key] = color.hex().into();
        }
        if self.contrast != 0. {
            out["contrast"] = self.contrast.into();
        }
        if saved {
            out["id"] = self.id.clone().into();
            if let Some(ref from) = self.from {
                out["from"] = from.clone().into();
            }
        }
        out
    }
    pub fn export(&self) -> String {
        serde_json::to_string_pretty(&self.value(false)).unwrap()
    }
    pub fn origin(&self) -> Option<&'static Self> {
        preset(self.from.as_deref().unwrap_or(&self.id))
    }
    pub fn set_color(&mut self, key: &'static str, value: Option<Color>) {
        if let Some(value) = value {
            self.colors.insert(key, value);
            if let Some(first) = self.origin() {
                let followers: &[&'static str] = match key {
                    "background" => &["sidebar", "surface", "border", "code"],
                    "text" => &["secondary", "muted"],
                    _ => &[],
                };
                for &other in followers {
                    if Some(&value) == first.colors.get(key) {
                        if let Some(&original) = first.colors.get(other) {
                            self.colors.entry(other).or_insert(original);
                        }
                    } else if self.colors.get(other) == first.colors.get(other) {
                        self.colors.remove(other);
                    }
                }
            }
        } else if KEYS[3..].contains(&key) {
            self.colors.remove(key);
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Look {
    pub base: Mode,
    /// Resolved CSS colors as 0xRRGGBBAA, including semantic aliases.
    pub tokens: Tokens,
    /// Values actually drawn by the pickers after readability adjustments, as 0xRRGGBB.
    pub shown: BTreeMap<&'static str, u32>,
}

impl Look {
    pub fn color(&self, token: &str) -> u32 {
        self.tokens[token] >> 8
    }
    pub fn over_bg(&self, token: &str) -> u32 {
        let color = self.tokens[token];
        Color::from_rgb(self.color("bg"))
            .mix(Color::from_rgb(color >> 8), f64::from(color & 255) / 255.)
            .rgb()
    }
    pub fn new(theme: &Theme) -> Self {
        let colors = &theme.colors;
        let background = colors["background"];
        let base = Mode::of(background);
        let dark = base == Mode::Dark;
        let defaults = if dark { &DESIGN.dark } else { &DESIGN.light };
        let default = |name: &str| Color::from_rgb(defaults[name] >> 8);
        let text = colors["text"].readable(&[background], 4.5);
        let pick = |dark_value: f64, light_value: f64| if dark { dark_value } else { light_value };
        let k = theme.contrast;
        let level = |share: f64| {
            if k >= 0. {
                share + (1. - share) * k * 0.6
            } else {
                share * (1. + k * 0.3)
            }
        };
        let layer = |share: f64| share * if k >= 0. { 1. + k } else { 1. + k * 0.7 };
        let line = |alpha: f64| alpha * if k >= 0. { 1. + k * 1.6 } else { 1. + k * 0.6 };
        let over = |share| background.mix(text, share);
        let wash = |alpha| text.alpha(line(alpha));
        let own = |key: &str, ground| colors.get(key).map(|color| color.readable(&[ground], 3.));
        let below = |share: f64| {
            if !dark {
                over(share * 0.135)
            } else if background.luminance() < 0.002 {
                over(share * 0.13)
            } else {
                background.mix(BLACK, share)
            }
        };
        let mut sidebar = colors
            .get("sidebar")
            .copied()
            .unwrap_or_else(|| below(0.28));
        for _ in 0..12 {
            if text.contrast(sidebar) >= 4.5 {
                break;
            }
            sidebar = sidebar.mix(background, 0.25);
        }
        let named_surface = colors.get("surface").copied();
        let surface = named_surface.unwrap_or_else(|| over(layer(pick(0.023, 0.))));
        let above = |share| {
            if named_surface.is_some() {
                surface.mix(text, layer(share) * 0.75)
            } else {
                over(layer(share))
            }
        };
        let raised = above(pick(0.05, 0.048));
        let high = above(pick(0.085, 0.091));
        let overlay = named_surface.unwrap_or_else(|| over(layer(pick(0.041, 0.))));
        let code = colors.get("code").copied().unwrap_or_else(|| below(0.28));
        let grounds = [background, sidebar, surface, raised];
        let secondary = own("secondary", background)
            .unwrap_or_else(|| over(level(pick(0.748, 0.831))).readable(&grounds, 4.5));
        let muted = own("muted", background)
            .unwrap_or_else(|| over(level(pick(0.565, 0.641))).readable(&grounds, 4.5));
        let faint = over(level(pick(0.392, 0.424))).readable(&[background], 2.6);
        let border = colors.get("border").copied();
        let accent = colors["accent"];
        let Oklch { l, c, h } = accent.oklch();
        let deeper = |onto: &[Color], ratio| {
            let color = accent.readable(onto, ratio);
            if dark || color.rgb() == accent.rgb() {
                return color;
            }
            let tone = color.oklch();
            let gain = 1. + ((l - tone.l) * 1.5).clamp(0., 0.3);
            Oklch {
                l: tone.l,
                c: c * gain,
                h,
            }
            .color()
            .readable(onto, ratio)
        };
        let strong = deeper(&[background], 3.);
        let accent_text = if dark {
            accent.mix(WHITE, 0.12).readable(&grounds, 4.5)
        } else {
            deeper(&grounds, 4.6)
        };
        let ring = if dark { strong } else { accent_text };
        let border_alpha = pick(0.08, 0.093);
        let mut tokens = defaults.clone();
        let solid = |c: Color| c.alpha(1.);
        for (key, color) in [
            ("bg", background),
            ("bg-sidebar", sidebar),
            ("surface-1", surface),
            ("surface-2", raised),
            ("surface-3", high),
            ("surface-overlay", overlay),
            ("surface-sunken", below(0.27)),
            ("surface-inverse", text),
            ("text", text),
            (
                "text-prose",
                over(level(pick(0.92, 0.935))).readable(&[background], 4.5),
            ),
            ("text-secondary", secondary),
            ("text-muted", muted),
            ("text-faint", faint),
            ("text-inverse", background),
            ("accent", accent),
            (
                "accent-hover",
                Oklch {
                    l: l + pick(0.035, -0.045),
                    c: c * pick(0.8, 1.06),
                    h,
                }
                .color(),
            ),
            ("accent-fg", accent.ink()),
            ("accent-strong", strong),
            ("accent-text", accent_text),
            (
                "pace-muted",
                over(level(pick(0.645, 0.494))).readable(&[background], 3.),
            ),
            ("time-overhead", over(pick(0.495, 0.494))),
            ("time-unknown", over(pick(0.265, 0.234))),
            ("chart-rest", over(pick(0.32, 0.27))),
            ("chart-even", over(pick(0.195, 0.163))),
            ("code-bg", code),
            (
                "code-text",
                over(level(pick(0.93, 0.935))).readable(&[code], 4.5),
            ),
            ("viz-1", strong),
        ] {
            tokens.insert(key, solid(color));
        }
        tokens.extend([
            ("hover", wash(pick(0.05, 0.044))),
            ("active", wash(pick(0.08, 0.077))),
            ("selected", wash(pick(0.075, 0.066))),
            (
                "input-bg",
                if dark {
                    wash(0.03)
                } else {
                    solid(background.mix(WHITE, 0.5))
                },
            ),
            ("border", border.map_or_else(|| wash(border_alpha), solid)),
            (
                "border-strong",
                border.map_or_else(|| wash(pick(0.128, 0.143)), |b| solid(b.mix(text, 0.08))),
            ),
            (
                "border-hover",
                border.map_or_else(|| wash(pick(0.21, 0.264)), |b| solid(b.mix(text, 0.2))),
            ),
            ("accent-soft", strong.alpha(pick(0.1, 0.12))),
            ("accent-soft-hover", strong.alpha(pick(0.16, 0.2))),
            ("accent-border", ring.alpha(pick(0.34, 0.42))),
            ("focus-ring", ring.alpha(0.7)),
            ("focus-glow", strong.alpha(pick(0.14, 0.22))),
            ("selection", strong.alpha(0.28)),
            ("meter-track", wash(pick(0.08, 0.088))),
            ("meter-unmeasured", wash(pick(0.1, 0.132))),
            (
                "quota-share-stripe",
                if dark {
                    below(0.16).alpha(0.6)
                } else {
                    background.alpha(0.68)
                },
            ),
            ("code-inline-bg", wash(pick(0.07, 0.055))),
            ("scrollbar", wash(pick(0.1, 0.176))),
            ("scrollbar-hover", wash(pick(0.2, 0.33))),
        ]);
        let bubble = colors.get("bubble").copied().unwrap_or(raised);
        let mut shown = BTreeMap::new();
        for (key, color) in [
            ("accent", accent),
            ("background", background),
            ("text", text),
            ("sidebar", sidebar),
            ("surface", surface),
            ("border", border.unwrap_or_else(|| over(line(border_alpha)))),
            ("bubble", bubble),
            ("secondary", secondary),
            ("muted", muted),
            ("code", code),
        ] {
            shown.insert(key, color.rgb());
        }
        for key in ["success", "warning", "danger", "info"] {
            let custom = own(key, background);
            let color = custom.unwrap_or_else(|| default(key).readable(&[background], 4.2));
            shown.insert(key, color.rgb());
            if custom.is_none() && color.rgb() == default(key).rgb() {
                continue;
            }
            tokens.insert(key, solid(color));
            match key {
                "success" => tokens.extend([
                    ("success-soft", color.alpha(pick(0.12, 0.1))),
                    ("diff-add-bg", color.alpha(0.1)),
                    (
                        "diff-add-text",
                        solid(color.mix(text, pick(0.48, 0.36)).readable(&[code], 4.5)),
                    ),
                    ("pace-good", solid(color)),
                    ("quota-guide", solid(background.mix(color, pick(0.5, 0.4)))),
                ]),
                "warning" => tokens.extend([
                    ("warning-soft", color.alpha(pick(0.12, 0.1))),
                    ("warning-border", color.alpha(pick(0.3, 0.32))),
                    ("pace-watch", solid(color)),
                    ("quota-guide-over", solid(color)),
                ]),
                "danger" => {
                    let fill = color.readable(&[WHITE], 4.2);
                    let tone = fill.oklch();
                    tokens.extend([
                        ("danger-soft", color.alpha(pick(0.11, 0.08))),
                        ("danger-border", color.alpha(pick(0.32, 0.3))),
                        ("danger-solid", solid(fill)),
                        (
                            "danger-solid-hover",
                            solid(
                                Oklch {
                                    l: tone.l + pick(0.04, -0.05),
                                    ..tone
                                }
                                .color(),
                            ),
                        ),
                        ("diff-remove-bg", color.alpha(pick(0.1, 0.08))),
                        (
                            "diff-remove-text",
                            solid(color.mix(text, pick(0.5, 0.3)).readable(&[code], 4.5)),
                        ),
                        ("syntax-deletion", solid(color.readable(&[code], 3.))),
                        ("pace-danger", solid(color)),
                        ("quota-excess", solid(color)),
                    ]);
                }
                _ => tokens.extend([
                    ("info-soft", color.alpha(pick(0.12, 0.1))),
                    ("diff-hunk-bg", color.alpha(pick(0.08, 0.07))),
                    (
                        "diff-hunk-text",
                        solid(color.mix(text, 0.3).readable(&[code], 4.5)),
                    ),
                    ("pace-steady", solid(color)),
                ]),
            }
        }
        for (key, token) in [
            ("keyword", "syntax-keyword"),
            ("string", "syntax-string"),
            ("number", "syntax-number"),
            ("title", "syntax-title"),
            ("type", "syntax-type"),
            ("comment", "syntax-comment"),
        ] {
            let color = own(key, code).unwrap_or_else(|| {
                if key == "comment" {
                    over(level(pick(0.5, 0.506))).readable(&[code], pick(4., 3.))
                } else {
                    default(token).readable(&[code], 4.5)
                }
            });
            tokens.insert(token, solid(color));
            shown.insert(key, color.rgb());
        }
        // If an accent is already one of the secondary visualization series,
        // swap it with the default first series to retain six distinct colors.
        let (nearest, distance) = ["viz-2", "viz-3", "viz-4", "viz-5", "viz-6"]
            .into_iter()
            .map(|key| (key, strong.difference(default(key))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        if distance < 0.1 && distance < strong.difference(default("viz-1")) {
            tokens.insert(nearest, defaults["viz-1"]);
        }
        // Graphite and Paper use the exact design sheet values.
        if theme.id == theme.mode.default_id() {
            tokens.clone_from(defaults);
        }
        if colors.contains_key("bubble") {
            let border = if WHITE.contrast(bubble) > 4.5 {
                WHITE
            } else {
                BLACK
            };
            tokens.extend([
                ("bubble-bg", solid(bubble)),
                (
                    "bubble-text",
                    solid(if text.contrast(bubble) >= 4.5 {
                        text
                    } else {
                        bubble.ink()
                    }),
                ),
                ("bubble-border", border.alpha(0.1)),
            ]);
        } else {
            for (key, base) in [
                ("bubble-bg", "surface-2"),
                ("bubble-text", "text"),
                ("bubble-border", "border"),
            ] {
                tokens.insert(key, tokens[base]);
            }
        }
        Self {
            base,
            tokens,
            shown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    fn fingerprint(look: &Look) -> String {
        let mut stream = format!("{}\n", look.base.name());
        for (key, value) in &look.tokens {
            writeln!(stream, "{key}={value:08x}").unwrap();
        }
        for (key, value) in &look.shown {
            writeln!(stream, "{key}={value:06x}ff").unwrap();
        }
        let hash = stream.bytes().fold(0xcbf29ce484222325u64, |hash, b| {
            (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        format!("{hash:016x}")
    }
    #[test]
    fn all_resolved_colors_match_1x() {
        let mut golden: BTreeMap<String, String> =
            serde_json::from_str(include_str!("../../qa/appearance-golden.json")).unwrap();
        let mut check = |theme: &Theme| {
            let look = Look::new(theme);
            assert_eq!(look.tokens.len(), 213);
            assert_eq!(look.shown.len(), 20);
            let actual = fingerprint(&look);
            assert_eq!(
                golden.remove(&theme.id).as_deref(),
                Some(actual.as_str()),
                "{}",
                theme.id
            );
        };
        for theme in &DESIGN.presets {
            check(theme);
            for contrast in [-1., 1.] {
                check(&Theme {
                    id: format!("{}/{contrast}", theme.id),
                    contrast,
                    ..theme.clone()
                });
            }
        }
        for hex in [
            "#000000", "#ffffff", "#333333", "#777777", "#ff2600", "#8fbdf0", "#82c49a",
        ] {
            let color = Color::parse(hex).unwrap();
            check(&Theme {
                id: hex.into(),
                colors: KEYS.into_iter().map(|k| (k, color)).collect(),
                ..DESIGN.presets[0].clone()
            });
        }
        assert!(golden.is_empty());
    }
    #[test]
    fn roundtrip_and_immutable_origin() {
        for theme in &DESIGN.presets {
            let look = Look::new(theme);
            assert_eq!(look.base, theme.mode);
            assert_eq!(Theme::saved(&theme.value(true)).as_ref(), Some(theme));
            let imported = Theme::import(&theme.export()).unwrap();
            assert_eq!(imported.colors, theme.colors);
            assert!(imported.id.is_empty() && imported.from.is_none());
            for (&key, &value) in &theme.colors {
                assert_eq!(look.shown[key], value.rgb(), "{} {key}", theme.id);
            }
            let ink = Color::from_rgb(look.color("text"));
            for surface in ["bg", "bg-sidebar", "surface-1"] {
                assert!(ink.contrast(Color::from_rgb(look.color(surface))) >= 5.);
            }
        }
    }
    #[test]
    fn invalid_imports_and_user_supplied_values() {
        for text in [
            "",
            "nord",
            "[]",
            "null",
            "{}",
            r##"{"colors":{"accent":"#fff","background":"#000","text":"red"}}"##,
        ] {
            assert!(Theme::import(text).is_none());
        }
        let t=Theme::import("```json\n{\"colors\":{\"accent\":\"F80\",\"background\":\"rgb(250 250 250)\",\"text\":\"#222\"}}\n```").unwrap();
        assert_eq!(t.name, "Imported theme");
        assert_eq!(t.mode, Mode::Light);
        assert_eq!(t.colors["accent"].hex(), "#ff8800");
        let t=Theme::import(r##"{"name":" Night\nshift ","id":"nord","from":"nord","contrast":9,"colors":{"accent":"fff","text":"111","background":"fff","sidebar":"url(bad)","unknown":"#ccc"}}"##).unwrap();
        assert!(t.id.is_empty() && t.from.is_none());
        assert_eq!(t.contrast, 0.);
        assert_eq!(t.name, "Night shift");
        assert_eq!(t.colors.len(), 3);
    }
    #[test]
    fn each_edited_color_retains_only_deliberate_overrides() {
        let origin = preset("nord").unwrap();
        let mut theme = Theme {
            id: "mine".into(),
            from: Some("nord".into()),
            ..origin.clone()
        };
        theme.set_color("sidebar", Some(BLACK));
        theme.set_color("background", Some(WHITE));
        assert_eq!(theme.colors["sidebar"], BLACK);
        assert!(!theme.colors.contains_key("code"));
        theme.set_color("background", Some(origin.colors["background"]));
        assert_eq!(theme.colors["code"], origin.colors["code"]);
        assert_eq!(theme.colors["sidebar"], BLACK);
        theme.set_color("text", None);
        assert_eq!(theme.colors["text"], origin.colors["text"]);
    }
}
