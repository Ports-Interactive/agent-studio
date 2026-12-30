//! The fonts of interface, chat and code text (`src/lib/fonts.ts`): the app's own, those bundled
//! beside it, the system's, and the ones installed on this computer. A chosen font is kept as its
//! family name as 1.x knows it, empty for the app's own, or one of the system keywords.
use gpui_kit::{
    App, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Pixels, SharedString,
    TextSystem, px,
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

/// A font the app brings, under the name 1.x keeps it by, with what its picker calls it and the family
/// its files name.
pub struct Bundled {
    pub kept: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub mono: bool,
    files: &'static [&'static [u8]],
}

macro_rules! files {
    ($($file:literal),+) => {
        &[$(include_bytes!(concat!("../../fonts/", $file)).as_slice()),+]
    };
}

/// The features the font `family` needs beside those `asked` of it. The files 1.x's page has of
/// Source Serif are drawn for text of 14 pixels at any size, and the whole font here for one of 20.
pub fn drawn_for_text(family: &str, asked: &FontFeatures) -> FontFeatures {
    match family {
        "Source Serif 4" => asked.with_optical_size(14.),
        _ => asked.clone(),
    }
}

const GEIST: Bundled = Bundled {
    kept: "Geist Variable",
    name: "Geist",
    family: "Geist",
    mono: false,
    files: files!["Geist.ttf", "Geist-Italic.ttf"],
};
/// The file of the app's own font, with every weight it has: the wordmark's, and the badge's on the app's icon.
#[cfg(windows)]
pub fn brand() -> &'static [u8] {
    GEIST.files[0]
}
const GEIST_MONO: Bundled = Bundled {
    kept: "Geist Mono Variable",
    name: "Geist Mono",
    family: "Geist Mono",
    mono: true,
    files: files!["GeistMono.ttf", "GeistMono-Italic.ttf"],
};

/// The fonts offered beside the app's own.
pub const BUNDLED: [Bundled; 9] = [
    Bundled {
        kept: "Inter Variable",
        name: "Inter",
        family: "Inter",
        mono: false,
        files: files!["Inter.ttf", "Inter-Italic.ttf"],
    },
    Bundled {
        kept: "Atkinson Hyperlegible Next Variable",
        name: "Atkinson Hyperlegible",
        family: "Atkinson Hyperlegible Next",
        mono: false,
        files: files![
            "AtkinsonHyperlegibleNext.ttf",
            "AtkinsonHyperlegibleNext-Italic.ttf"
        ],
    },
    Bundled {
        kept: "OpenDyslexic",
        name: "OpenDyslexic",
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
        name: "Source Serif",
        family: "Source Serif 4",
        mono: false,
        files: files!["SourceSerif4.ttf", "SourceSerif4-Italic.ttf"],
    },
    Bundled {
        kept: "JetBrains Mono Variable",
        name: "JetBrains Mono",
        family: "JetBrains Mono",
        mono: true,
        files: files!["JetBrainsMono.ttf", "JetBrainsMono-Italic.ttf"],
    },
    Bundled {
        kept: "Fira Code Variable",
        name: "Fira Code",
        family: "Fira Code",
        mono: true,
        files: files!["FiraCode.ttf"],
    },
    // Those of the look drawn in pixels, which 1.x has not.
    Bundled {
        kept: "Saira",
        name: "Saira",
        family: "Saira",
        mono: false,
        files: files!["Saira.ttf", "Saira-Italic.ttf"],
    },
    Bundled {
        kept: "Chakra Petch",
        name: "Chakra Petch",
        family: "Chakra Petch",
        mono: false,
        files: files![
            "ChakraPetch-Regular.ttf",
            "ChakraPetch-Italic.ttf",
            "ChakraPetch-Medium.ttf",
            "ChakraPetch-SemiBold.ttf",
            "ChakraPetch-Bold.ttf",
            "ChakraPetch-BoldItalic.ttf"
        ],
    },
    Bundled {
        kept: "Quantico",
        name: "Quantico",
        family: "Quantico",
        mono: false,
        files: files![
            "Quantico-Regular.ttf",
            "Quantico-Italic.ttf",
            "Quantico-Bold.ttf",
            "Quantico-BoldItalic.ttf"
        ],
    },
];

/// Loads the app's own fonts, which everything starts with.
pub fn load_own(cx: &App) {
    load(&GEIST, cx.text_system());
    load(&GEIST_MONO, cx.text_system());
}

/// Loads a bundled font's files, once: the text system keeps them.
fn load(font: &Bundled, text: &TextSystem) {
    static LOADED: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Mutex::default);
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    if !loaded.insert(font.kept) {
        return;
    }
    let files = font.files.iter().map(|file| Cow::Borrowed(*file)).collect();
    if let Err(error) = text.add_fonts(files) {
        eprintln!("{} could not be loaded: {error:#}", font.family);
    }
}

/// Loads every font the app brings into a text system that is not the one of a window, whatever was loaded before.
#[cfg(test)]
pub fn load_all(text: &dyn gpui_kit::PlatformTextSystem) {
    for font in [&GEIST, &GEIST_MONO].into_iter().chain(&BUNDLED) {
        let files = font.files.iter().map(|file| Cow::Borrowed(*file)).collect();
        text.add_fonts(files)
            .expect("the app's own fonts are fonts");
    }
}

/// Loads the font whose family is `family` if the app brings it, for what is drawn in a font that was
/// not chosen, such as its name in a picker.
pub fn ready(family: &str, text: &TextSystem) {
    let own = [&GEIST, &GEIST_MONO].into_iter();
    if let Some(font) = own.chain(&BUNDLED).find(|font| font.family == family) {
        load(font, text);
    }
}

/// Whether this computer has the font `family`. One that is there stays there; one that is not may be
/// installed at any time, so it is looked for each time.
fn installed(family: &str, cx: &App) -> bool {
    static FOUND: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
    let mut found = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if found.contains(family) {
        return true;
    }
    let mut names = cx.text_system().all_font_names().into_iter();
    let has = names.any(|name| name.eq_ignore_ascii_case(family));
    if has {
        found.insert(family.to_owned());
    }
    has
}

/// The families that stand in for a system keyword, the first this computer has.
pub fn system(kept: &str, code: bool) -> Option<&'static [&'static str]> {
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

/// Whether text in `font` is code: it is the app's own font for it, or takes what it lacks from that.
pub fn is_code(font: &Font) -> bool {
    let own = GEIST_MONO.family;
    let lends = |fallbacks: &FontFallbacks| fallbacks.fallback_list().iter().any(|it| it == own);
    font.family == own || font.fallbacks.as_ref().is_some_and(lends)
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
pub fn kerned(more: &[(&str, u32)]) -> FontFeatures {
    let mut features = vec![("kern".to_string(), 1)];
    features.extend(more.iter().map(|(name, value)| (name.to_string(), *value)));
    FontFeatures(Arc::new(features))
}

impl Face {
    /// The font `kept` names for `role`, loaded if the app brings it, or the app's own.
    pub fn new(kept: &str, role: Role, ligatures: bool, cx: &App) -> Self {
        let code = role == Role::Code;
        let own = if code { &GEIST_MONO } else { &GEIST };
        load(own, cx.text_system());
        let family: SharedString = if kept.is_empty() {
            own.family.into()
        } else if let Some(font) = BUNDLED.iter().find(|font| font.kept == kept) {
            load(font, cx.text_system());
            font.family.into()
        } else if let Some(families) = system(kept, code) {
            let installed: HashSet<String> =
                cx.text_system().all_font_names().into_iter().collect();
            let has = |family: &&&str| family.starts_with('.') || installed.contains(**family);
            let family = families.iter().find(has).unwrap_or(&own.family);
            (*family).into()
        } else if installed(kept, cx) {
            SharedString::from(kept.to_string())
        } else {
            // Chosen on another device, or typed by hand.
            own.family.into()
        };
        let features = if code && !ligatures {
            kerned(&[("calt", 0), ("liga", 0), ("clig", 0)])
        } else {
            kerned(&[])
        };
        let features = drawn_for_text(&family, &features);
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

    /// The font of the wordmark and the agents' glyphs. The signs among those that Geist lacks are
    /// drawn as text, where the system would take the emoji of them.
    pub fn brand(cx: &App) -> Self {
        let own = Self::new("", Role::Interface, true, cx);
        Self {
            fallbacks: FontFallbacks::from_fonts(vec!["Segoe UI Symbol".into()]),
            ..own
        }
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

    /// Its features with letters set `em` further apart, or closer below zero. No two are drawn as one
    /// then, as in a browser, which leaves them their kerning.
    pub fn spaced(&self, em: f32) -> FontFeatures {
        let apart = match em == 0. {
            true => self.features.clone(),
            false => self.with(&[("liga", 0), ("clig", 0)]),
        };
        apart.with_letter_spacing(em)
    }
}

/// How macOS draws the fonts the app brings, most of which hold all of their weights in one file.
#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;
    use gpui_kit::{FontRun, GlyphId, PlatformTextSystem as _};
    use gpui_platform_apple::AppleTextSystem;

    /// macOS lists such a file as a font of the weight it was made around, and until 2.0.4 the window drew all of
    /// its text in that: nothing was bold, Fira Code came out light and Saira as a hairline.
    #[test]
    fn each_is_as_heavy_as_it_is_asked_for() {
        let fonts = AppleTextSystem::new();
        for own in [&GEIST, &GEIST_MONO].into_iter().chain(&BUNDLED) {
            let files = own.files.iter().map(|file| Cow::Borrowed(*file)).collect();
            fonts.add_fonts(files).unwrap();
            let features = drawn_for_text(own.family, &FontFeatures::default());
            // How wide the stem of a letter is, which grows with its weight in every font, and what drew it.
            let stem = |weight: f32| {
                let font_id = fonts
                    .font_id(&Font {
                        family: own.family.into(),
                        features: features.clone(),
                        fallbacks: None,
                        weight: FontWeight(weight),
                        style: FontStyle::Normal,
                    })
                    .unwrap();
                let runs = [FontRun { len: 1, font_id }];
                let line = fonts.layout_line("|", px(14.), &runs);
                assert_eq!(line.runs[0].font_id, font_id, "{} at {weight}", own.name);
                let glyph: GlyphId = line.runs[0].glyphs[0].id;
                fonts.typographic_bounds(font_id, glyph).unwrap().size.width
            };
            let [regular, medium, bold] = [400., 500., 700.].map(stem);
            assert!(regular < bold, "{}: {regular} and {bold}", own.name);
            let varies = own.files.len() < 3;
            if varies {
                assert!(regular < medium && medium < bold, "{}: {medium}", own.name);
            }
        }
    }
}
