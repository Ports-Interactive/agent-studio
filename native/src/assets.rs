//! The drawings the window shows from its own binary: Lucide's icons, those 1.x uses
//! (`scripts/native-icons.mjs`), under `icons/<name>.svg`, the app's own marks under `marks/`, and the
//! model lines' prints, in their own colors, under `prints/` (`scripts/native-prints.mjs`).
use gpui_kit::{AssetSource, SharedString};
use std::borrow::Cow;

/// Each drawing's file, by path.
static DRAWINGS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/drawings.rs"));

pub struct Assets;

fn drawing(path: &str) -> Option<&'static [u8]> {
    let found = DRAWINGS.binary_search_by_key(&path, |(name, _)| name);
    found.ok().map(|at| DRAWINGS[at].1)
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        Ok(drawing(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let names = DRAWINGS.iter().map(|(name, _)| *name);
        Ok(names
            .filter(|name| name.starts_with(path))
            .map(Into::into)
            .collect())
    }
}

/// Whether the binary has the icon `name`, which every icon a control names must be.
pub fn has_icon(name: &str) -> bool {
    drawing(&format!("icons/{name}.svg")).is_some()
}
