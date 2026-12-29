//! The window's part of Settings → Appearance: the background and zoom its page shows and whether
//! it is dark or light, and the fonts this computer has. The page keeps what the user chose
//! (src/lib/appearance.svelte.ts) and tells the window, which app data keeps for the next start:
//! the window then opens that way, instead of showing another color until the page has loaded.
//! See docs/standards/design-system.md.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard, PoisonError,
    },
};
use tauri::{
    utils::config::{Color, WindowConfig},
    AppHandle, Manager, Theme, WebviewWindow,
};

const FILE: &str = "window-look.json";
const UNSAVED: &str = "Cannot keep the window's look";
const UNREADABLE: &str = "Cannot read this computer's fonts";

/// What the window shows of its page's appearance.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Look {
    /// `#rrggbb`.
    background: String,
    zoom: f64,
    /// What the menus of the window and its page are, and what its frames' pages take the system
    /// for. Without one, all follow the system.
    theme: Option<Theme>,
}

impl Look {
    fn checked(self) -> Result<Self, String> {
        // What WebView2 zooms to.
        if self.color().is_none() || !(0.25..=5.0).contains(&self.zoom) {
            return Err("Unknown look".into());
        }
        Ok(self)
    }

    fn color(&self) -> Option<Color> {
        let digits = self.background.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
        Some(Color(red, green, blue, 255))
    }
}

/// The look the window has, once a page told it or the last start kept one.
#[derive(Default)]
pub struct Appearance {
    look: Mutex<Option<Look>>,
    /// Whether the window still shows through WebView2, as it opens (`opening`).
    clear: AtomicBool,
    /// What the file holds. Held while a change is made, so that changes keep their order.
    saved: tokio::sync::Mutex<Option<Look>>,
}

impl Appearance {
    /// The look the last start kept, read before the window is made.
    pub fn saved(identifier: &str) -> Self {
        let look = folder(identifier).and_then(|folder| read(&folder));
        Self {
            look: Mutex::new(look.clone()),
            saved: tokio::sync::Mutex::new(look),
            ..Self::default()
        }
    }

    fn look(&self) -> MutexGuard<'_, Option<Look>> {
        self.look.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The page's background, unless none is known.
    pub fn background(&self) -> Option<Color> {
        self.look().as_ref().and_then(Look::color)
    }

    pub fn zoom(&self) -> f64 {
        self.look().as_ref().map_or(1.0, |look| look.zoom)
    }

    /// Gives a window that is about to be made its page's background and theme.
    pub fn opening(&self, window: &mut WindowConfig) {
        if let Some(look) = self.look().as_ref() {
            window.background_color = look.color();
            window.theme = look.theme;
        }
        // In a dark window WebView2 shows #121212 until its page's first frame, whatever background
        // it has but a clear one, through which the window's own shows.
        #[cfg(windows)]
        if let Some(color) = &mut window.background_color {
            color.3 = 0;
            self.clear.store(true, Ordering::SeqCst);
        }
    }

    /// Shows a window just made at its page's zoom.
    pub fn opened(&self, window: &WebviewWindow) {
        let _ = window.set_zoom(self.zoom());
    }
}

/// This app's data folder, which is known before the app is built.
fn folder(identifier: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        crate::startup::data_root(identifier).ok()
    }
    #[cfg(not(windows))]
    {
        dirs::data_local_dir().map(|folder| folder.join(identifier))
    }
}

fn read(folder: &Path) -> Option<Look> {
    let bytes = std::fs::read(folder.join(FILE)).ok()?;
    serde_json::from_slice::<Look>(&bytes).ok()?.checked().ok()
}

fn write(folder: &Path, look: &Look) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|_| UNSAVED)?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|_| UNSAVED)?;
    file.write_all(&serde_json::to_vec(look).map_err(|_| UNSAVED)?)
        .map_err(|_| UNSAVED)?;
    file.persist(folder.join(FILE)).map_err(|_| UNSAVED)?;
    Ok(())
}

/// Shows the window as its page looks, with its claude.ai panes, and keeps that for the next start.
/// A page that has just loaded calls this once its first frame shows.
#[tauri::command]
pub async fn set_window_look(
    app: AppHandle,
    call: crate::calls::Call,
    look: Look,
) -> Result<(), String> {
    crate::panics::caught(async move {
        call.once(async move {
            let look = look.checked()?;
            let appearance = app.state::<Appearance>();
            let mut saved = appearance.saved.lock().await;
            let shown = appearance.look().replace(look.clone());
            let clear = appearance.clear.swap(false, Ordering::SeqCst);
            if clear || shown.as_ref() != Some(&look) {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_background_color(look.color());
                    let _ = window.set_zoom(look.zoom);
                    // On Linux none would be light, whatever the system is.
                    #[cfg(not(target_os = "linux"))]
                    let _ = window.set_theme(look.theme);
                }
                crate::claude_pages::restyle(&app);
            }
            if saved.as_ref() == Some(&look) {
                return Ok(());
            }
            let folder = folder(&app.config().identifier).ok_or(UNSAVED)?;
            let kept = look.clone();
            crate::panics::spawn_blocking(move || write(&folder, &kept))
                .await
                .map_err(|_| UNSAVED)??;
            *saved = Some(look);
            Ok(())
        })
        .await
    })
    .await
}

/// One of this computer's font families.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Font {
    family: String,
    /// Whether its letters all have one width, as code needs.
    mono: bool,
}

/// The fonts of this computer that have Latin letters, by family.
#[tauri::command]
pub async fn installed_fonts() -> Result<Vec<Font>, String> {
    crate::panics::caught(async move {
        crate::panics::spawn_blocking(|| installed().map(listed))
            .await
            .map_err(|_| UNREADABLE)?
    })
    .await
}

/// Each family once, by name, without those a system keeps to itself: macOS names them with a
/// dot, and Windows names a font's sideways twin with an @.
fn listed(fonts: Vec<Font>) -> Vec<Font> {
    let mut families = BTreeMap::<String, Font>::new();
    for Font { family, mono } in fonts {
        let family = family.trim();
        if family.is_empty() || family.starts_with(['.', '@']) {
            continue;
        }
        families
            .entry(family.to_lowercase())
            .and_modify(|known| known.mono |= mono)
            .or_insert_with(|| Font {
                family: family.into(),
                mono,
            });
    }
    families.into_values().collect()
}

/// DirectWrite's families, under the names WebView2 finds them by.
#[cfg(windows)]
fn installed() -> Result<Vec<Font>, String> {
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
    };
    let read = || -> windows::core::Result<Vec<Font>> {
        // SAFETY: DirectWrite fills in the collection it is handed, and each object is used on
        // this thread while it is held.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut collection = None;
            // Fonts installed since the app started included.
            factory.GetSystemFontCollection(&mut collection, true)?;
            let Some(collection) = collection else {
                return Ok(vec![]);
            };
            // A family that cannot be read is left out, and the others stay.
            Ok((0..collection.GetFontFamilyCount())
                .filter_map(|index| family(&collection.GetFontFamily(index).ok()?).ok()?)
                .collect())
        }
    };
    read().map_err(|_| UNREADABLE.into())
}

/// A family with Latin letters by its English name, or its first when it has none.
#[cfg(windows)]
fn family(
    family: &windows::Win32::Graphics::DirectWrite::IDWriteFontFamily,
) -> windows::core::Result<Option<Font>> {
    use windows::{
        core::{w, Interface, BOOL},
        Win32::Graphics::DirectWrite::{
            IDWriteFont1, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_WEIGHT_NORMAL,
        },
    };
    // SAFETY: the family and what it returns are live DirectWrite objects of this thread, and
    // the buffer has the length DirectWrite reported, with its final NUL.
    unsafe {
        let font = family.GetFirstMatchingFont(
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
        )?;
        // Symbols and icons in the letters' place, or no letters at all.
        if font.IsSymbolFont().as_bool() || !font.HasCharacter('a' as u32)?.as_bool() {
            return Ok(None);
        }
        let names = family.GetFamilyNames()?;
        let (mut index, mut known) = (0, BOOL::default());
        names.FindLocaleName(w!("en-us"), &mut index, &mut known)?;
        let index = if known.as_bool() { index } else { 0 };
        let mut name = vec![0; names.GetStringLength(index)? as usize + 1];
        names.GetString(index, &mut name)?;
        Ok(Some(Font {
            family: String::from_utf16_lossy(&name[..name.len() - 1]),
            mono: font.cast::<IDWriteFont1>()?.IsMonospacedFont().as_bool(),
        }))
    }
}

/// AppKit's families, read by a script since no window thread is free to ask here. A member's
/// fourth part is its traits, where 1024 is one width for every letter.
#[cfg(target_os = "macos")]
const LIST_FONTS: &str = r#"
ObjC.import('AppKit');
const manager = $.NSFontManager.sharedFontManager;
const fonts = [];
for (const family of ObjC.deepUnwrap(manager.availableFontFamilies)) {
  const members = ObjC.deepUnwrap(manager.availableMembersOfFontFamily(family)) || [];
  if (!members.length) continue;
  try {
    const font = $.NSFont.fontWithNameSize(members[0][0], 12);
    if (font.coveredCharacterSet.characterIsMember(97) === false) continue;
  } catch (error) {
    // Listed all the same.
  }
  fonts.push({ family, mono: members.some((member) => (member[3] & 1024) !== 0) });
}
JSON.stringify(fonts);
"#;

#[cfg(target_os = "macos")]
fn installed() -> Result<Vec<Font>, String> {
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", LIST_FONTS])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|_| UNREADABLE)?;
    serde_json::from_slice(&output.stdout).map_err(|_| UNREADABLE.into())
}

/// fontconfig's families with an "a" (U+0061), which WebKitGTK shows.
#[cfg(all(unix, not(target_os = "macos")))]
fn installed() -> Result<Vec<Font>, String> {
    let output = std::process::Command::new("fc-list")
        .args(["-f", "%{family[0]}\t%{spacing}\n", ":charset=61"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|_| UNREADABLE)?;
    if !output.status.success() {
        return Err(UNREADABLE.into());
    }
    Ok(fontconfig(&String::from_utf8_lossy(&output.stdout)))
}

/// A family and its spacing a line. From 90 on, letters have one width: wide characters may take
/// two (90), or none do (100, 110).
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn fontconfig(text: &str) -> Vec<Font> {
    text.lines()
        .filter_map(|line| {
            let (family, spacing) = line.split_once('\t')?;
            Some(Font {
                family: family.into(),
                mono: spacing
                    .trim()
                    .parse::<u32>()
                    .is_ok_and(|spacing| spacing >= 90),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(background: &str, zoom: f64) -> Look {
        Look {
            background: background.into(),
            zoom,
            theme: None,
        }
    }
    fn font(family: &str, mono: bool) -> Font {
        Font {
            family: family.into(),
            mono,
        }
    }
    const OPENING_ALPHA: u8 = if cfg!(windows) { 0 } else { 255 };

    #[test]
    fn a_window_opens_as_its_page_looked() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("data");
        assert_eq!(read(&folder), None);
        let chosen = Look {
            theme: Some(Theme::Light),
            ..look("#F8f1e3", 1.25)
        };
        write(&folder, &chosen).unwrap();
        assert_eq!(read(&folder), Some(chosen));
        let appearance = Appearance {
            look: Mutex::new(read(&folder)),
            ..Default::default()
        };
        let mut window = WindowConfig::default();
        appearance.opening(&mut window);
        assert_eq!(
            window.background_color,
            Some(Color(0xf8, 0xf1, 0xe3, OPENING_ALPHA))
        );
        assert_eq!(window.theme, Some(Theme::Light));
        assert_eq!(appearance.clear.load(Ordering::SeqCst), cfg!(windows));
        assert_eq!(appearance.zoom(), 1.25);
        // A later look takes its place, and one without a theme follows the system.
        write(&folder, &look("#ffffff", 1.0)).unwrap();
        assert_eq!(read(&folder), Some(look("#ffffff", 1.0)));
        *appearance.look() = read(&folder);
        appearance.opening(&mut window);
        assert_eq!(window.theme, None);
    }

    #[test]
    fn without_a_look_the_window_keeps_its_own_background() {
        let mut window = WindowConfig {
            background_color: Some(Color(17, 17, 19, 255)),
            ..Default::default()
        };
        let appearance = Appearance::default();
        appearance.opening(&mut window);
        assert_eq!(
            window.background_color,
            Some(Color(17, 17, 19, OPENING_ALPHA))
        );
        assert_eq!(appearance.zoom(), 1.0);
    }

    #[test]
    fn a_look_the_window_cannot_show_is_refused_and_one_kept_that_way_ignored() {
        for background in ["", "#fff", "111113", "#11111g", "#1111133", "#é€a", "red"] {
            assert!(look(background, 1.0).checked().is_err(), "{background}");
        }
        for zoom in [0.0, -1.0, 0.2, 5.5, f64::NAN, f64::INFINITY] {
            assert!(look("#111113", zoom).checked().is_err(), "{zoom}");
        }
        let folder = tempfile::tempdir().unwrap();
        for kept in [
            "",
            "{}",
            r##"{"background":"#111113"}"##,
            r#"{"background":"blue","zoom":1}"#,
        ] {
            std::fs::write(folder.path().join(FILE), kept).unwrap();
            assert_eq!(read(folder.path()), None, "{kept}");
        }
    }

    #[test]
    fn each_family_is_listed_once_by_name_without_a_systems_own() {
        let fonts = listed(vec![
            font("Verdana", false),
            font("consolas", false),
            font("Consolas", true),
            font(" Arial ", false),
            font(".SF NS", false),
            font("@MS Gothic", true),
            font("", false),
        ]);
        assert_eq!(
            fonts,
            [
                font("Arial", false),
                font("consolas", true),
                font("Verdana", false)
            ]
        );
        assert_eq!(
            serde_json::to_value(&fonts[0]).unwrap(),
            serde_json::json!({"family": "Arial", "mono": false})
        );
    }

    #[test]
    fn fontconfig_says_which_families_have_one_width() {
        assert_eq!(
            fontconfig("DejaVu Sans\t\nDejaVu Sans Mono\t100\nNoto Sans Mono CJK JP\t90\nOdd\n"),
            [
                font("DejaVu Sans", false),
                font("DejaVu Sans Mono", true),
                font("Noto Sans Mono CJK JP", true)
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn lists_the_fonts_windows_brings() {
        let fonts = listed(installed().unwrap());
        for known in [
            font("Arial", false),
            font("Consolas", true),
            font("Segoe UI", false),
        ] {
            assert!(fonts.contains(&known), "{known:?}");
        }
        // Symbols and icons, which would show no letters.
        for hidden in ["Wingdings", "Webdings", "Segoe MDL2 Assets"] {
            assert!(
                !fonts.iter().any(|font| font.family == hidden),
                "{hidden} has no letters"
            );
        }
    }
}
