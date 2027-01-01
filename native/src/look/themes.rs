//! Themes: the colors a theme names and the design tokens they become, as 1.x works them out
//! (`src/lib/themes.ts`, compared by `differential_tests.rs`). The stylesheet holds the two
//! built-in looks whole (`sheet.rs`), and every other theme writes over one of them only the tokens
//! its colors decide. See docs/standards/design-system.md.
use super::{
    appearance::written,
    colors::{BLACK, Oklch, Rgb, WHITE, contrast, ink_on, readable},
    sheet::{Mode, Values, sheet},
};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, sync::LazyLock};

/// The colors every theme names.
pub const MAIN: [&str; 3] = ["accent", "background", "text"];
/// The colors a theme may name, which otherwise follow the main ones.
pub const OTHERS: [&str; 19] = [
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
    "model",
    "commands",
];

/// The colors a theme names, by the names `MAIN` and `OTHERS` give them.
#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    pub accent: Rgb,
    pub background: Rgb,
    pub text: Rgb,
    pub others: BTreeMap<&'static str, Rgb>,
}

impl Colors {
    pub fn get(&self, name: &str) -> Option<Rgb> {
        match name {
            "accent" => Some(self.accent),
            "background" => Some(self.background),
            "text" => Some(self.text),
            other => self.others.get(other).copied(),
        }
    }

    fn mode(&self) -> Mode {
        if self.background.is_dark() {
            Mode::Dark
        } else {
            Mode::Light
        }
    }

    /// Reads the colors a device keeps. One this release cannot read follows the main ones instead
    /// of refusing the theme, whose main ones it needs.
    fn read(value: &Value) -> Option<Self> {
        let color = |name: &str| value.get(name)?.as_str().and_then(Rgb::parse);
        Some(Self {
            accent: color("accent")?,
            background: color("background")?,
            text: color("text")?,
            others: OTHERS
                .into_iter()
                .filter_map(|name| Some((name, color(name)?)))
                .collect(),
        })
    }

    fn write(&self) -> Value {
        let named = MAIN
            .iter()
            .chain(&OTHERS)
            .filter_map(|name| Some((name.to_string(), self.get(name)?.hex().into())));
        Value::Object(named.collect())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: String,
    pub name: String,
    /// Whether it is chosen for the dark or the light appearance.
    pub mode: Mode,
    pub colors: Colors,
    /// How far text, lines and surfaces stand apart, from -1 to 1, with 0 as the sheet has them.
    pub contrast: f64,
    /// The built-in theme one of the user's own began as.
    pub from: Option<String>,
}

fn name(value: Option<&Value>) -> Option<String> {
    let name = value?.as_str()?;
    let shown: String = name
        .split(|c: char| c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let shown = shown.trim();
    (!shown.is_empty()).then(|| shown.to_string())
}

fn mode(value: Option<&Value>) -> Option<Mode> {
    match value?.as_str()? {
        "dark" => Some(Mode::Dark),
        "light" => Some(Mode::Light),
        _ => None,
    }
}

fn contrast_of(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|contrast| (-1.0..=1.0).contains(contrast))
        .unwrap_or(0.0)
}

impl Theme {
    /// Reads one of the user's own themes, as a device keeps it.
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            id: value
                .get("id")?
                .as_str()
                .filter(|id| !id.is_empty())?
                .into(),
            name: name(value.get("name"))?,
            mode: mode(value.get("mode"))?,
            colors: Colors::read(value.get("colors")?)?,
            contrast: contrast_of(value.get("contrast")),
            from: value.get("from").and_then(Value::as_str).map(Into::into),
        })
    }

    pub fn write(&self) -> Value {
        let mut theme = Map::new();
        theme.insert("id".into(), self.id.clone().into());
        theme.insert("name".into(), self.name.clone().into());
        theme.insert("mode".into(), self.mode.name().into());
        theme.insert("colors".into(), self.colors.write());
        if self.contrast != 0.0 {
            theme.insert("contrast".into(), written(self.contrast));
        }
        if let Some(from) = &self.from {
            theme.insert("from".into(), from.clone().into());
        }
        Value::Object(theme)
    }

    /// The theme as text to paste on another device.
    pub fn text(&self) -> String {
        let mut theme = self.write();
        if let Some(theme) = theme.as_object_mut() {
            theme.remove("id");
            theme.remove("from");
        }
        serde_json::to_string_pretty(&theme).unwrap_or_default()
    }

    /// The theme a pasted text holds, under `id`, or none when it holds none. One copied from a
    /// chat may come in its code fence.
    pub fn from_text(text: &str, id: String) -> Option<Self> {
        let text = text.trim();
        let body = text
            .strip_prefix("```")
            .and_then(|fenced| fenced.split_once('\n'))
            .and_then(|(_, body)| body.strip_suffix("```"))
            .unwrap_or(text);
        let value: Value = serde_json::from_str(body).ok()?;
        let colors = Colors::read(value.get("colors")?)?;
        Some(Self {
            id,
            name: name(value.get("name")).unwrap_or_else(|| "Imported theme".into()),
            mode: mode(value.get("mode")).unwrap_or_else(|| colors.mode()),
            contrast: contrast_of(value.get("contrast")),
            colors,
            from: None,
        })
    }
}

/// What the window begins with.
pub fn default_theme(mode: Mode) -> &'static str {
    match mode {
        Mode::Dark => "leaf-dark",
        Mode::Light => "leaf-light",
    }
}

/// The looks the sheet holds whole, which write nothing over it. Releases before 2.0.6 began with them.
pub fn sheet_theme(mode: Mode) -> &'static str {
    match mode {
        Mode::Dark => "graphite",
        Mode::Light => "paper",
    }
}

/// The built-in themes: Agent Studio's own, then well-known editor palettes by their authors.
/// 1.x records them (`src/lib/native-look.test.ts`).
pub static PRESETS: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    let presets: Vec<Value> = serde_json::from_str(include_str!("presets.json"))
        .expect("presets.json is what 1.x recorded");
    let presets: Vec<Theme> = presets.iter().filter_map(Theme::read).collect();
    assert!(
        !presets.is_empty(),
        "presets.json names the built-in themes"
    );
    presets
});

pub fn preset(id: &str) -> Option<&'static Theme> {
    PRESETS.iter().find(|theme| theme.id == id)
}

/// How much of the text color each neutral holds over the background, and how opaque the text color
/// is in lines and washes, as the sheet draws the two built-in looks.
struct Neutrals {
    surface: f64,
    raised: f64,
    high: f64,
    overlay: f64,
    prose: f64,
    secondary: f64,
    muted: f64,
    faint: f64,
    comment: f64,
    code_text: f64,
    pace_muted: f64,
    overhead: f64,
    unknown: f64,
    rest: f64,
    even: f64,
    hover: f64,
    active: f64,
    selected: f64,
    border: f64,
    strong: f64,
    border_hover: f64,
    input: f64,
    inline_code: f64,
    track: f64,
    unmeasured: f64,
    scrollbar: f64,
    scrollbar_hover: f64,
}

const DARK: Neutrals = Neutrals {
    surface: 0.023,
    raised: 0.05,
    high: 0.085,
    overlay: 0.041,
    prose: 0.92,
    secondary: 0.748,
    muted: 0.565,
    faint: 0.392,
    comment: 0.5,
    code_text: 0.93,
    pace_muted: 0.645,
    overhead: 0.495,
    unknown: 0.265,
    rest: 0.32,
    even: 0.195,
    hover: 0.05,
    active: 0.08,
    selected: 0.075,
    border: 0.08,
    strong: 0.128,
    border_hover: 0.21,
    input: 0.03,
    inline_code: 0.07,
    track: 0.08,
    unmeasured: 0.1,
    scrollbar: 0.1,
    scrollbar_hover: 0.2,
};

const LIGHT: Neutrals = Neutrals {
    surface: 0.0,
    raised: 0.048,
    high: 0.091,
    overlay: 0.0,
    prose: 0.935,
    secondary: 0.831,
    muted: 0.641,
    faint: 0.424,
    comment: 0.506,
    code_text: 0.935,
    pace_muted: 0.494,
    overhead: 0.494,
    unknown: 0.234,
    rest: 0.27,
    even: 0.163,
    hover: 0.044,
    active: 0.077,
    selected: 0.066,
    border: 0.093,
    strong: 0.143,
    border_hover: 0.264,
    input: 0.0,
    inline_code: 0.055,
    track: 0.088,
    unmeasured: 0.132,
    scrollbar: 0.176,
    scrollbar_hover: 0.33,
};

/// A theme's look: which of the sheet's two it writes over, the tokens it writes, and the colors it
/// shows, the ones it leaves to the main ones worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeLook {
    pub base: Mode,
    pub tokens: Values,
    pub shown: BTreeMap<&'static str, Rgb>,
}

/// The tokens a theme's colors become. The main colors decide the neutrals, in the proportions the
/// sheet draws them, and everything tinted by the accent; a color the theme names wins over the one
/// worked out for it. Text stays readable whatever was picked (4.5:1, and 3:1 for a color named for
/// one kind of text), so no choice can hide the controls that change it back.
fn worked_out(theme: &Theme) -> ThemeLook {
    let colors = &theme.colors;
    let background = colors.background;
    let base = colors.mode();
    let dark = base == Mode::Dark;
    let either = |on_dark: f64, on_light: f64| if dark { on_dark } else { on_light };
    let text = readable(colors.text, &[background], 4.5);
    let step = if dark { &DARK } else { &LIGHT };
    let k = theme.contrast;
    // Text levels move towards the text color, surfaces and lines apart from the background.
    let level = |share: f64| {
        if k >= 0.0 {
            share + (1.0 - share) * k * 0.6
        } else {
            share * (1.0 + k * 0.3)
        }
    };
    let layer = |share: f64| share * if k >= 0.0 { 1.0 + k } else { 1.0 + k * 0.7 };
    let line = |alpha: f64| {
        alpha
            * if k >= 0.0 {
                1.0 + k * 1.6
            } else {
                1.0 + k * 0.6
            }
    };
    let over = |share: f64| background.mix(text, share);
    let wash = |alpha: f64| text.with_alpha(line(alpha));
    // A color the theme names, kept readable where it is drawn.
    let own =
        |name: &str, grounds: &[Rgb]| colors.get(name).map(|color| readable(color, grounds, 3.0));

    // Below the background: darker, or lighter where nothing is darker than black.
    let below = |share: f64| {
        if !dark {
            over(share * 0.135)
        } else if background.luminance() < 0.002 {
            over(share * 0.13)
        } else {
            background.mix(BLACK, share)
        }
    };
    // The sidebar holds the same text as the rest, so it stays light or dark enough for it.
    let mut sidebar = colors.get("sidebar").unwrap_or_else(|| below(0.28));
    for _ in 0..12 {
        if contrast(text, sidebar) >= 4.5 {
            break;
        }
        sidebar = sidebar.mix(background, 0.25);
    }
    let named_surface = colors.get("surface");
    let surface = named_surface.unwrap_or_else(|| over(layer(step.surface)));
    // Cards a theme colors itself carry the layers above them.
    let above = |share: f64| match named_surface {
        Some(surface) => surface.mix(text, layer(share) * 0.75),
        None => over(layer(share)),
    };
    let raised = above(step.raised);
    let high = above(step.high);
    let overlay = named_surface.unwrap_or_else(|| over(layer(step.overlay)));
    let code = colors.get("code").unwrap_or_else(|| below(0.28));
    let grounds = [background, sidebar, surface, raised];

    let secondary = own("secondary", &[background])
        .unwrap_or_else(|| readable(over(level(step.secondary)), &grounds, 4.5));
    let muted = own("muted", &[background, sidebar])
        .unwrap_or_else(|| readable(over(level(step.muted)), &grounds, 4.5));
    let faint = readable(over(level(step.faint)), &[background], 2.6);
    // The greyest that still reads on the sidebar, and never brighter than the muted text.
    let quiet = readable(
        muted.mix(faint, 0.47),
        &[sidebar],
        contrast(muted, sidebar).min(4.5),
    );
    let border = colors.get("border");

    let accent = colors.accent;
    let Oklch { l, c, h } = accent.oklch();
    // A pale accent darkened for a light ground gains the chroma a deeper color can carry.
    let deeper = |onto: &[Rgb], ratio: f64| {
        let color = readable(accent, onto, ratio);
        if dark || color.hex() == accent.hex() {
            return color;
        }
        let tone = color.oklch();
        let gain = 1.0 + ((l - tone.l) * 1.5).clamp(0.0, 0.3);
        let vivid = Oklch {
            c: c * gain,
            h,
            ..tone
        };
        readable(vivid.into(), onto, ratio)
    };
    let strong = deeper(&[background], 3.0);
    // Each of `onto`, and each of them under a wash of `color`, as what is chosen or tells of a status lies on.
    let washed = |onto: &[Rgb], color: Rgb, alpha: f64| -> Vec<Rgb> {
        let washes = onto.iter().map(|ground| ground.mix(color, alpha));
        onto.iter().copied().chain(washes).collect()
    };
    let chosen_on = washed(&grounds, strong, either(0.1, 0.12));
    let accent_text = if dark {
        readable(accent.mix(WHITE, 0.12), &chosen_on, 4.5)
    } else {
        deeper(&chosen_on, 4.6)
    };
    // The same as it is pointed at, on the stronger wash that has then.
    let pointed_on = washed(&[background, sidebar, surface], strong, either(0.16, 0.2));
    let pointed_text = readable(accent_text.mix(text, 0.3), &pointed_on, 4.5);
    // What tints behind and around text: on a light ground, the darker accent keeps it visible.
    let ring = if dark { strong } else { accent_text };

    let mut tokens = Values::new();
    let mut set = |name: &str, value: String| {
        tokens.insert(name.into(), value);
    };
    set("--bg", background.hex());
    set("--bg-sidebar", sidebar.hex());
    set("--surface-1", surface.hex());
    set("--surface-2", raised.hex());
    set("--surface-3", high.hex());
    set("--surface-overlay", overlay.hex());
    set("--surface-sunken", below(0.27).hex());
    set("--surface-inverse", text.hex());
    set("--hover", wash(step.hover));
    set("--active", wash(step.active));
    set("--selected", wash(step.selected));
    let input = if dark {
        wash(step.input)
    } else {
        background.mix(WHITE, 0.5).hex()
    };
    set("--input-bg", input);
    let edge = |share: f64, alpha: f64| match border {
        Some(border) => border.mix(text, share).hex(),
        None => wash(alpha),
    };
    set("--border", edge(0.0, step.border));
    set("--border-strong", edge(0.08, step.strong));
    set("--border-hover", edge(0.2, step.border_hover));

    set("--text", text.hex());
    set(
        "--text-prose",
        readable(over(level(step.prose)), &[background], 4.5).hex(),
    );
    set("--text-secondary", secondary.hex());
    set("--text-muted", muted.hex());
    set("--text-faint", faint.hex());
    set("--text-quiet", quiet.hex());
    set("--text-inverse", background.hex());

    set("--accent", accent.hex());
    let hovered = Oklch {
        l: l + either(0.035, -0.045),
        c: c * either(0.8, 1.06),
        h,
    };
    set("--accent-hover", Rgb::from(hovered).hex());
    set("--accent-fg", ink_on(accent).hex());
    set("--accent-strong", strong.hex());
    set("--accent-text", accent_text.hex());
    set("--accent-text-hover", pointed_text.hex());
    set("--accent-soft", strong.with_alpha(either(0.1, 0.12)));
    set("--accent-soft-hover", strong.with_alpha(either(0.16, 0.2)));
    set("--accent-border", ring.with_alpha(either(0.34, 0.42)));
    set("--focus-ring", ring.with_alpha(0.7));
    set("--focus-glow", strong.with_alpha(either(0.14, 0.22)));
    set("--selection", strong.with_alpha(0.28));

    // Status colors stay the sheet's until the theme names its own or they stop being readable.
    let base_color = |name: &str| {
        let value = sheet(base).get(name).map_or("", String::as_str);
        Rgb::parse(value).unwrap_or(text)
    };
    let pages = [background, sidebar, surface];
    // A color as text on each of `onto`, and on a wash of itself over those of `under`.
    let told = |color: Rgb, onto: &[Rgb], under: &[Rgb], alpha: f64| {
        let mut shown = color;
        // The wash goes with the color, which that hardly moves again.
        for _ in 0..3 {
            let mut onto = onto.to_vec();
            onto.extend(washed(under, shown, alpha));
            shown = readable(color, &onto, 4.5);
        }
        shown
    };
    let status = |key: &str, name: &str| {
        let chosen = own(key, &[background]);
        let usual = base_color(name);
        let color = chosen.unwrap_or_else(|| told(usual, &[raised], &pages, either(0.12, 0.1)));
        (color, chosen.is_some() || color.hex() != usual.hex())
    };
    let success = status("success", "--success");
    let warning = status("warning", "--warning");
    let danger = status("danger", "--danger");
    let info = status("info", "--info");
    // The same in code, which stands on a ground of its own: each reads there, and neither ground says anything of the other.
    let coded = |key: &str, name: &str, alpha: f64| {
        let usual = base_color(name);
        let color = own(key, &[code]).unwrap_or_else(|| told(usual, &[], &[code], alpha));
        (color, color.hex() != usual.hex())
    };
    let added = coded("success", "--success", 0.1);
    let removed = coded("danger", "--danger", either(0.1, 0.08));
    let hunk = coded("info", "--info", either(0.08, 0.07));
    if let (color, true) = added {
        set("--code-success", color.hex());
        set("--diff-add-bg", color.with_alpha(0.1));
        let line = color.mix(text, either(0.48, 0.36));
        let onto = washed(&[code], color, 0.1);
        set("--diff-add-text", readable(line, &onto, 4.5).hex());
    }
    if let (color, true) = removed {
        set("--code-danger", color.hex());
        set("--diff-remove-bg", color.with_alpha(either(0.1, 0.08)));
        let line = color.mix(text, either(0.5, 0.3));
        let onto = washed(&[code], color, either(0.1, 0.08));
        set("--diff-remove-text", readable(line, &onto, 4.5).hex());
        set("--syntax-deletion", readable(color, &onto, 4.5).hex());
    }
    if let (color, true) = hunk {
        set("--diff-hunk-bg", color.with_alpha(either(0.08, 0.07)));
        let onto = washed(&[code], color, either(0.08, 0.07));
        set(
            "--diff-hunk-text",
            readable(color.mix(text, 0.3), &onto, 4.5).hex(),
        );
    }
    // A limit's pace has the colors of the statuses. It is told in small words too, so they read as
    // well as any text does, also in the row one points at.
    let lit = overlay.mix(text, line(step.active));
    let [one, two, three, four] = grounds;
    let under_words = [one, two, three, four, lit];
    for (name, (color, changed)) in [
        ("--pace-good", success),
        ("--pace-steady", info),
        ("--pace-watch", warning),
        ("--pace-danger", danger),
    ] {
        let usual = base_color(name);
        let color = readable(if changed { color } else { usual }, &under_words, 4.5);
        if color.hex() != usual.hex() {
            set(name, color.hex());
        }
    }
    if let (color, true) = success {
        set("--success", color.hex());
        set("--success-soft", color.with_alpha(either(0.12, 0.1)));
    }
    if let (color, true) = warning {
        set("--warning", color.hex());
        set("--warning-soft", color.with_alpha(either(0.12, 0.1)));
        set("--warning-border", color.with_alpha(either(0.3, 0.32)));
    }
    // What Ctrl+F finds in a chat, and the match its reader is at, under text that stays readable.
    let found = match warning {
        (color, true) => color,
        _ if dark => Rgb::new(242.0, 189.0, 107.0),
        _ => Rgb::new(217.0, 119.0, 6.0),
    };
    let mut share = 0.5;
    while share > 0.25 && contrast(text, background.mix(found, share)) < 4.5 {
        share -= 0.05;
    }
    set("--find-match", found.with_alpha(share * 0.4));
    set("--find-current", found.with_alpha(share));
    if let (color, true) = danger {
        set("--danger", color.hex());
        set("--danger-soft", color.with_alpha(either(0.11, 0.08)));
        set("--danger-border", color.with_alpha(either(0.32, 0.3)));
        // A filled button under white text.
        let solid = readable(color, &[WHITE], 4.5);
        set("--danger-solid", solid.hex());
        let tone = solid.oklch();
        // Darker as it is pointed at, in the dark too: its text reads by no more than it needs.
        let pressed = Oklch {
            l: tone.l - 0.05,
            ..tone
        };
        set("--danger-solid-hover", Rgb::from(pressed).hex());
    }
    if let (color, true) = info {
        set("--info", color.hex());
        set("--info-soft", color.with_alpha(either(0.12, 0.1)));
    }

    set(
        "--pace-muted",
        readable(over(level(step.pace_muted)), &[background], 3.0).hex(),
    );
    set("--meter-track", wash(step.track));
    set("--meter-unmeasured", wash(step.unmeasured));
    let stripe = if dark {
        below(0.16).with_alpha(0.6)
    } else {
        background.with_alpha(0.68)
    };
    set("--quota-share-stripe", stripe);
    // What a reply's time went to: the model and its commands.
    let mut spent = |key: &str, name: &str| {
        let usual = base_color(name);
        let color = own(key, &[background]).unwrap_or(usual);
        if color.hex() != usual.hex() {
            set(name, color.hex());
        }
        color
    };
    let model = spent("model", "--time-model");
    let commands = spent("commands", "--time-work");
    set("--time-overhead", over(step.overhead).hex());
    set("--time-unknown", over(step.unknown).hex());
    set("--chart-rest", over(step.rest).hex());
    set("--chart-even", over(step.even).hex());

    set("--code-bg", code.hex());
    set("--code-inline-bg", wash(step.inline_code));
    // Code stands on its own ground, and in a change on the washes of what was added and taken out.
    let lines = [
        code,
        code.mix(added.0, 0.1),
        code.mix(removed.0, either(0.1, 0.08)),
        code.mix(hunk.0, either(0.08, 0.07)),
    ];
    set(
        "--code-text",
        readable(over(level(step.code_text)), &lines, 4.5).hex(),
    );
    let comment =
        own("comment", &[code]).unwrap_or_else(|| readable(over(level(step.comment)), &lines, 4.5));
    set("--syntax-comment", comment.hex());
    let mut syntax = |key: &str| {
        let name = format!("--syntax-{key}");
        let usual = base_color(&name);
        let color = own(key, &[code]).unwrap_or_else(|| readable(usual, &lines, 4.5));
        if color.hex() != usual.hex() {
            set(&name, color.hex());
        }
        color
    };
    let written = ["keyword", "string", "number", "title", "type"].map(|key| (key, syntax(key)));

    set("--scrollbar", wash(step.scrollbar));
    set("--scrollbar-hover", wash(step.scrollbar_hover));
    let bubble = colors.get("bubble").unwrap_or(raised);
    if colors.get("bubble").is_some() {
        set("--bubble-bg", bubble.hex());
        let ink = if contrast(text, bubble) >= 4.5 {
            text
        } else {
            ink_on(bubble)
        };
        set("--bubble-text", ink.hex());
        let edge = if contrast(WHITE, bubble) > 4.5 {
            WHITE
        } else {
            BLACK
        };
        set("--bubble-border", edge.with_alpha(0.1));
    }

    // A chart's first series is the accent. The series it looks like takes the accent the sheet
    // gives the first one, so six series stay six colors.
    set("--viz-1", strong.hex());
    let first = base_color("--viz-1");
    let nearest = ["--viz-2", "--viz-3", "--viz-4", "--viz-5", "--viz-6"]
        .map(|name| (name, strong.difference(base_color(name))))
        .into_iter()
        .reduce(|a, b| if b.1 < a.1 { b } else { a });
    if let Some((name, apart)) = nearest
        && apart < strong.difference(first)
        && apart < 0.1
    {
        set(name, first.hex());
    }

    let mut shown = BTreeMap::from([
        ("accent", accent),
        ("background", background),
        ("text", text),
        ("sidebar", sidebar),
        ("surface", surface),
        (
            "border",
            border.unwrap_or_else(|| background.mix(text, line(step.border))),
        ),
        ("bubble", bubble),
        ("secondary", secondary),
        ("muted", muted),
        ("success", success.0),
        ("warning", warning.0),
        ("danger", danger.0),
        ("info", info.0),
        ("code", code),
        ("comment", comment),
        ("model", model),
        ("commands", commands),
    ]);
    shown.extend(written);
    ThemeLook {
        base,
        tokens,
        shown,
    }
}

impl Theme {
    /// The theme's look, which writes nothing over the sheet for the two it holds whole.
    pub fn look(&self) -> ThemeLook {
        let mut look = worked_out(self);
        if self.id == sheet_theme(self.mode) {
            look.tokens.clear();
        }
        look
    }

    /// The theme's colors with one changed, or an optional one given back to the main colors.
    /// Changing the background or the text lets go of the colors that came with the built-in theme
    /// to suit the old one, and keeps the ones the user picked; giving the theme its first
    /// background or text again brings them back.
    pub fn with_color(&self, name: &str, value: Option<Rgb>) -> Colors {
        let mut colors = self.colors.clone();
        match (name, value) {
            ("accent", Some(color)) => colors.accent = color,
            ("background", Some(color)) => colors.background = color,
            ("text", Some(color)) => colors.text = color,
            (other, value) => {
                if let Some(other) = OTHERS.into_iter().find(|known| *known == other) {
                    match value {
                        Some(color) => colors.others.insert(other, color),
                        None => colors.others.remove(other),
                    };
                }
            }
        }
        let origin = preset(self.from.as_deref().unwrap_or(&self.id)).map(|theme| &theme.colors);
        let (Some(value), Some(origin)) = (value, origin) else {
            return colors;
        };
        let follows: &[&'static str] = match name {
            "background" => &["sidebar", "surface", "border", "code"],
            "text" => &["secondary", "muted"],
            _ => &[],
        };
        for other in follows {
            let first = origin.get(other);
            if Some(value) == origin.get(name) {
                if let Some(first) = first {
                    colors.others.entry(other).or_insert(first);
                }
            } else if colors.get(other) == first {
                colors.others.remove(other);
            }
        }
        colors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_looks_are_the_sheets_own() {
        for mode in Mode::BOTH {
            let theme = preset(sheet_theme(mode)).unwrap();
            assert_eq!(theme.mode, mode);
            let look = theme.look();
            assert_eq!(look.base, mode);
            assert!(look.tokens.is_empty());
            assert_eq!(look.shown["background"].hex(), sheet(mode)["--bg"]);
        }
        assert!(preset("nord").unwrap().look().tokens.len() > 50);
    }

    #[test]
    fn a_theme_travels_as_text_with_or_without_its_fence() {
        let mut theme = preset("nord").unwrap().clone();
        theme.contrast = 0.25;
        let text = theme.text();
        assert!(!text.contains("\"id\""));
        for pasted in [text.clone(), format!("  ```json\n{text}\n```\n")] {
            let read = Theme::from_text(&pasted, "own".into()).unwrap();
            assert_eq!((read.name.as_str(), read.id.as_str()), ("Nord", "own"));
            assert_eq!(read.colors, theme.colors);
            assert_eq!(read.contrast, 0.25);
        }
        // Without its mode it is what its background says, and without a name it gets one.
        let bare =
            r##"{"colors":{"accent":"#123456","background":"#fff","text":"#000","code":"?"}}"##;
        let read = Theme::from_text(bare, "own".into()).unwrap();
        assert_eq!(
            (read.mode, read.name.as_str()),
            (Mode::Light, "Imported theme")
        );
        assert!(read.colors.others.is_empty());
        for text in [
            "",
            "{}",
            "not a theme",
            r##"{"colors":{"accent":"#123456"}}"##,
        ] {
            assert!(Theme::from_text(text, "own".into()).is_none(), "{text}");
        }
    }

    #[test]
    fn another_background_lets_go_of_the_colors_that_suited_the_first() {
        let nord = preset("nord").unwrap();
        let picked = Rgb::parse("#102030").unwrap();
        let mut own = nord.clone();
        own.from = Some("nord".into());
        own.colors.others.insert("surface", picked);
        own.colors = own.with_color("background", Some(BLACK));
        assert_eq!(own.colors.get("sidebar"), None);
        assert_eq!(own.colors.get("surface"), Some(picked));
        assert_eq!(own.colors.get("keyword"), nord.colors.get("keyword"));
        own.colors = own.with_color("background", Some(nord.colors.background));
        assert_eq!(own.colors.get("sidebar"), nord.colors.get("sidebar"));
        own.colors = own.with_color("surface", None);
        assert_eq!(own.colors.get("surface"), None);
    }
}
