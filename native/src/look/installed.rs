//! The fonts installed on this computer that have Latin letters, by family, as 1.x's window lists them
//! (src-tauri/src/appearance.rs).
use crate::format::name_order;
use serde::Deserialize;
use std::collections::BTreeMap;

const UNREADABLE: &str = "Cannot read this computer's fonts";

/// One of this computer's font families.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Installed {
    pub family: String,
    /// Whether its letters all have one width, as code needs.
    pub mono: bool,
}

/// Reads them, off the window's thread.
pub fn installed() -> Result<Vec<Installed>, String> {
    system::read().map(listed)
}

/// Each family once, by name, without those a system keeps to itself: macOS names them with a dot,
/// and Windows names a font's sideways twin with an @.
fn listed(fonts: Vec<Installed>) -> Vec<Installed> {
    let mut families = BTreeMap::<String, Installed>::new();
    for Installed { family, mono } in fonts {
        let family = family.trim();
        if family.is_empty() || family.starts_with(['.', '@']) {
            continue;
        }
        families
            .entry(family.to_lowercase())
            .and_modify(|known| known.mono |= mono)
            .or_insert_with(|| Installed {
                family: family.into(),
                mono,
            });
    }
    let mut families: Vec<Installed> = families.into_values().collect();
    families.sort_by_cached_key(|font| name_order(&font.family));
    families
}

/// DirectWrite's families, under the names GPUI finds them by.
#[cfg(windows)]
mod system {
    use super::{Installed, UNREADABLE};
    use windows::{
        Win32::Graphics::DirectWrite::{
            DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_WEIGHT_NORMAL, DWriteCreateFactory, IDWriteFactory, IDWriteFont1,
            IDWriteFontFamily,
        },
        core::{BOOL, Interface, Result, w},
    };

    pub fn read() -> std::result::Result<Vec<Installed>, String> {
        let read = || -> Result<Vec<Installed>> {
            // SAFETY: DirectWrite fills in the collection it is handed, and each object is used on
            // this thread while it is held.
            unsafe {
                let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
                let mut collection = None;
                // Fonts installed since the app started included.
                factory.GetSystemFontCollection(&mut collection, true)?;
                let Some(collection) = collection else {
                    return Ok(Vec::new());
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
    fn family(family: &IDWriteFontFamily) -> Result<Option<Installed>> {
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
            Ok(Some(Installed {
                family: String::from_utf16_lossy(&name[..name.len() - 1]),
                mono: font.cast::<IDWriteFont1>()?.IsMonospacedFont().as_bool(),
            }))
        }
    }
}

/// AppKit's families, read by a script since no window thread is free to ask here. A member's
/// fourth part is its traits, where 1024 is one width for every letter.
#[cfg(target_os = "macos")]
mod system {
    use super::{Installed, UNREADABLE};
    use std::process::{Command, Stdio};

    const LIST: &str = r#"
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

    pub fn read() -> Result<Vec<Installed>, String> {
        let output = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", LIST])
            .stdin(Stdio::null())
            .output()
            .map_err(|_| UNREADABLE)?;
        serde_json::from_slice(&output.stdout).map_err(|_| UNREADABLE.into())
    }
}

/// fontconfig's families with an "a" (U+0061), each with its spacing. From 90 on, letters have one
/// width: wide characters may take two (90), or none do (100, 110).
#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::{Installed, UNREADABLE};
    use std::process::{Command, Stdio};

    pub fn read() -> Result<Vec<Installed>, String> {
        let output = Command::new("fc-list")
            .args(["-f", "%{family[0]}\t%{spacing}\n", ":charset=61"])
            .stdin(Stdio::null())
            .output()
            .map_err(|_| UNREADABLE)?;
        if !output.status.success() {
            return Err(UNREADABLE.into());
        }
        let list = String::from_utf8_lossy(&output.stdout);
        let fonts = list.lines().filter_map(|line| {
            let (family, spacing) = line.split_once('\t')?;
            Some(Installed {
                family: family.into(),
                mono: spacing
                    .trim()
                    .parse()
                    .is_ok_and(|spacing: u32| spacing >= 90),
            })
        });
        Ok(fonts.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_family_is_listed_once_by_its_name() {
        let font = |family: &str, mono| Installed {
            family: family.into(),
            mono,
        };
        let fonts = vec![
            font("Verdana", false),
            font(" Consolas", false),
            font("@Malgun Gothic", false),
            font(".SF NS", false),
            font("consolas", true),
            font("", false),
        ];
        assert_eq!(
            listed(fonts),
            [font("Consolas", true), font("Verdana", false)]
        );
    }

    #[cfg(windows)]
    #[test]
    fn this_computers_fonts_are_read_with_which_are_for_code() {
        let fonts = installed().unwrap();
        let mono = |family: &str| {
            let mut fonts = fonts.iter();
            fonts
                .find(|font| font.family == family)
                .map(|font| font.mono)
        };
        // Every Windows has both.
        assert_eq!(mono("Consolas"), Some(true));
        assert_eq!(mono("Segoe UI"), Some(false));
        assert_eq!(mono("Segoe MDL2 Assets"), None, "it has no letters");
    }
}
