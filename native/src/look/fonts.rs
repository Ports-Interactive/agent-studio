//! The fonts of interface, chat and code text (`src/lib/fonts.ts`): the app's own, those bundled
//! beside it, the system's, and the ones installed on this computer. A chosen font is kept as its
//! family name as 1.x knows it, empty for the app's own, or one of the system keywords.
use gpui_kit::{
    App, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Pixels, SharedString, px,
};
use std::{
    borrow::Cow,
    collections::HashSet,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

/// A kind of text.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Role {
    Interface,
    Chat,
    Code,
}

/// A kind of text's usual size, as the sheet has it, and the sizes the interface holds.
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    pub usual: f64,
    pub least: f64,
    pub most: f64,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Interface => "interface",
            Self::Chat => "chat",
            Self::Code => "code",
        }
    }

    pub fn size(self) -> Sizes {
        let (usual, least, most) = match self {
            Self::Interface => (13.0, 11.0, 20.0),
            Self::Chat => (14.0, 11.0, 28.0),
            Self::Code => (12.5, 9.0, 24.0),
        };
        Sizes { usual, least, most }
    }
}

/// A font the app brings, under the name 1.x keeps it by, with the family its files name.
pub struct Bundled {
    pub kept: &'static str,
    pub family: &'static str,
    pub mono: bool,
    files: &'static [&'static [u8]],
}

macro_rules! files {
    ($($file:literal),+) => {
        &[$(include_bytes!(concat!("../../fonts/", $file)).as_slice()),+]
    };
}

const GEIST: Bundled = Bundled {
    kept: "Geist Variable",
    family: "Geist",
    mono: false,
    files: files!["Geist.ttf", "Geist-Italic.ttf"],
};
const GEIST_MONO: Bundled = Bundled {
    kept: "Geist Mono Variable",
    family: "Geist Mono",
    mono: true,
    files: files!["GeistMono.ttf", "GeistMono-Italic.ttf"],
};

/// The fonts offered beside the app's own.
pub const BUNDLED: [Bundled; 6] = [
    Bundled {
        kept: "Inter Variable",
        family: "Inter",
        mono: false,
        files: files!["Inter.ttf", "Inter-Italic.ttf"],
    },
    Bundled {
        kept: "Atkinson Hyperlegible Next Variable",
        family: "Atkinson Hyperlegible Next",
        mono: false,
        files: files![
            "AtkinsonHyperlegibleNext.ttf",
            "AtkinsonHyperlegibleNext-Italic.ttf"
        ],
    },
    Bundled {
        kept: "OpenDyslexic",
        family: "OpenDyslexic",
        mono: false,
        files: files![
            "OpenDyslexic-Regular.otf",
            "OpenDyslexic-Italic.otf",
            "OpenDyslexic-Bold.otf",
            "OpenDyslexic-BoldItalic.otf"
        ],
    },
    Bundled {
        kept: "Source Serif 4 Variable",
        family: "Source Serif 4",
        mono: false,
        files: files!["SourceSerif4.ttf", "SourceSerif4-Italic.ttf"],
    },
    Bundled {
        kept: "JetBrains Mono Variable",
        family: "JetBrains Mono",
        mono: true,
        files: files!["JetBrainsMono.ttf", "JetBrainsMono-Italic.ttf"],
    },
    Bundled {
        kept: "Fira Code Variable",
        family: "Fira Code",
        mono: true,
        files: files!["FiraCode.ttf"],
    },
];

/// What the wordmark and the agents' glyphs keep whatever the rest uses.
pub const BRAND: &str = GEIST.family;

/// Loads the app's own fonts, which everything starts with.
pub fn load_own(cx: &App) {
    load(&GEIST, cx);
    load(&GEIST_MONO, cx);
}

/// Loads a bundled font's files, once: the text system keeps them.
fn load(font: &Bundled, cx: &App) {
    static LOADED: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Mutex::default);
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    if !loaded.insert(font.kept) {
        return;
    }
    let files = font.files.iter().map(|file| Cow::Borrowed(*file)).collect();
    if let Err(error) = cx.text_system().add_fonts(files) {
        eprintln!("{} could not be loaded: {error:#}", font.family);
    }
}

/// The families that stand in for a system keyword, the first this computer has.
fn system(kept: &str, code: bool) -> Option<&'static [&'static str]> {
    match (kept, code) {
        ("system", false) => Some(&[".SystemUIFont"]),
        ("serif", false) => Some(&[
            "Iowan Old Style",
            "Georgia",
            "Cambria",
            "Times New Roman",
            "Noto Serif",
            "DejaVu Serif",
            ".SystemUIFont",
        ]),
        ("system" | "serif", true) => Some(&[
            "Cascadia Code",
            "SF Mono",
            "Menlo",
            "Consolas",
            "DejaVu Sans Mono",
            "Liberation Mono",
            "Geist Mono",
        ]),
        _ => None,
    }
}

/// How a kind of text is set: its font, whose letters it lacks come from others.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub family: SharedString,
    pub fallbacks: FontFallbacks,
    pub features: FontFeatures,
    /// How far it reaches above and below the line letters stand on, for a size of 1.
    pub ascent: f32,
    pub descent: f32,
}

/// Pair kerning, which browsers always ask for: Geist sets every pair of letters closer with it.
/// Without it DirectWrite lays text out about 2% wider than Chromium.
fn kerned(more: &[(&str, u32)]) -> FontFeatures {
    let mut features = vec![("kern".to_string(), 1)];
    features.extend(more.iter().map(|(name, value)| (name.to_string(), *value)));
    FontFeatures(Arc::new(features))
}

impl Face {
    /// The font `kept` names for `role`, loaded if the app brings it, or the app's own.
    pub fn new(kept: &str, role: Role, ligatures: bool, cx: &App) -> Self {
        let code = role == Role::Code;
        let own = if code { &GEIST_MONO } else { &GEIST };
        load(own, cx);
        let family: SharedString = if kept.is_empty() {
            own.family.into()
        } else if let Some(font) = BUNDLED.iter().find(|font| font.kept == kept) {
            load(font, cx);
            font.family.into()
        } else if let Some(families) = system(kept, code) {
            let installed: HashSet<String> =
                cx.text_system().all_font_names().into_iter().collect();
            let has = |family: &&&str| family.starts_with('.') || installed.contains(**family);
            let family = families.iter().find(has).unwrap_or(&own.family);
            (*family).into()
        } else {
            SharedString::from(kept.to_string())
        };
        let features = if code && !ligatures {
            kerned(&[("calt", 0), ("liga", 0), ("clig", 0)])
        } else {
            kerned(&[])
        };
        // What the app's own font lacks, such as Chinese, comes from the system's.
        let fallbacks = if family == own.family {
            Vec::new()
        } else {
            vec![own.family.to_string()]
        };
        let mut face = Self {
            family,
            fallbacks: FontFallbacks::from_fonts(fallbacks),
            features,
            ascent: 1.0,
            descent: 0.0,
        };
        let text = cx.text_system();
        let font = text.resolve_font(&face.font(FontWeight(400.)));
        let em = px(1000.);
        face.ascent = text.ascent(font, em) / em;
        face.descent = text.descent(font, em).abs() / em;
        face
    }

    /// How high a line of `size` is when nothing says otherwise, CSS's `normal`: what the font
    /// takes above and below, each in whole pixels of a display that shows `scale` of them for one.
    pub fn line(&self, size: Pixels, scale: f32) -> Pixels {
        let below = (size.as_f32() * self.descent * scale).round();
        self.baseline(size, scale) + px(below / scale)
    }

    /// How far beneath the top of such a line its letters stand.
    pub fn baseline(&self, size: Pixels, scale: f32) -> Pixels {
        px((size.as_f32() * self.ascent * scale).round() / scale)
    }

    pub fn font(&self, weight: FontWeight) -> Font {
        Font {
            family: self.family.clone(),
            features: self.features.clone(),
            fallbacks: Some(self.fallbacks.clone()),
            weight,
            style: FontStyle::Normal,
        }
    }

    /// Its features and `more`, such as `tnum` for figures of one width.
    pub fn with(&self, more: &[(&str, u32)]) -> FontFeatures {
        let more = more.iter().map(|(name, value)| (name.to_string(), *value));
        FontFeatures(Arc::new(
            self.features.0.iter().cloned().chain(more).collect(),
        ))
    }

    /// Its features with letters set `em` further apart, or closer below zero.
    pub fn spaced(&self, em: f32) -> FontFeatures {
        self.features.with_letter_spacing(em)
    }
}
