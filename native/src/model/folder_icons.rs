//! The icon of each project folder (src/lib/folder-icons.ts), which a small model chooses as the
//! folder's first chat starts. The workspace keeps one per folder, so every device shows it.
use super::{message::Location, settings::FolderIcon};
use crate::format::{self, Millis};
use gpui_kit::SharedString;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// Names a folder whatever its spelling: Windows paths ignore case and separator style, and no path
/// keeps a trailing separator.
pub fn key(environment: &str, path: &str) -> String {
    let folder = path.trim();
    let mut letters = folder.chars();
    let drive = letters
        .next()
        .is_some_and(|letter| letter.is_ascii_alphabetic())
        && letters.next() == Some(':')
        && letters.next().is_none_or(|next| matches!(next, '\\' | '/'));
    if drive || folder.starts_with(r"\\") {
        let windows = folder.replace('/', r"\");
        let windows = windows.trim_end_matches('\\');
        let root = if windows.ends_with(':') { r"\" } else { "" };
        return format!("{environment}:{}{root}", windows.to_lowercase());
    }
    let unix = folder.trim_end_matches('/');
    format!("{environment}:{}", if unix.is_empty() { "/" } else { unix })
}

/// The folder as the model that chooses its icon reads it: its name after up to two of its parents',
/// which often tell what it holds, rather than its whole path.
pub fn context(path: &str) -> String {
    let drive = |part: &str| part.len() == 2 && part.ends_with(':');
    let parts = path.split(['\\', '/']);
    let parts: Vec<&str> = parts
        .filter(|part| !part.is_empty() && !drive(part))
        .collect();
    let named = parts[parts.len().saturating_sub(3)..].join("/");
    if named.is_empty() {
        path.trim().to_owned()
    } else {
        named
    }
}

/// Gives a folder its icon in the settings as they are saved, in place of the one it had. They are
/// kept by folder, so that every device writes the same list.
pub fn put(raw: &mut Map<String, Value>, icon: Value) {
    let of = |icon: &Value| {
        let text = |name: &str| icon[name].as_str().unwrap_or_default().to_owned();
        key(&text("environmentId"), &text("path"))
    };
    let kept = raw.entry("folderIcons").or_insert_with(|| json!([]));
    if !kept.is_array() {
        *kept = json!([]);
    }
    let kept = kept.as_array_mut().expect("it was made a list");
    kept.retain(|one| of(one) != of(&icon));
    kept.push(icon);
    kept.sort_by_cached_key(of);
}

/// The icons by folder, so that a list of many folders looks each one up at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderIcons(HashMap<String, Chosen>);

#[derive(Clone, Debug, PartialEq)]
struct Chosen {
    icon: SharedString,
    at: Option<Millis>,
}

impl FolderIcons {
    pub fn new(icons: &[FolderIcon]) -> Self {
        let chosen = |icon: &FolderIcon| Chosen {
            icon: icon.icon.clone(),
            at: format::parse(&icon.chosen_at),
        };
        let icons = icons.iter();
        let icons = icons.map(|icon| (key(&icon.environment_id, &icon.path), chosen(icon)));
        Self(icons.collect())
    }

    fn get(&self, location: &Location) -> Option<&Chosen> {
        let chosen = location
            .has_folder()
            .then(|| key(&location.environment_id, &location.path));
        self.0.get(&chosen?)
    }

    /// The icon chosen for a folder: Standalone chats have no folder and so none.
    pub fn of(&self, location: &Location) -> Option<&SharedString> {
        Some(&self.get(location)?.icon)
    }

    /// When it was chosen, which is as the folder's first chat began.
    pub fn chosen_at(&self, location: &Location) -> Option<Millis> {
        self.get(location)?.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_goes_by_one_name_however_it_is_written() {
        assert_eq!(key("e", r"C:\Projects\App\"), key("e", "c:/projects/app"));
        assert_eq!(key("e", r"C:\"), r"e:c:\");
        assert_eq!(key("e", "/home/me/app/"), "e:/home/me/app");
        assert_eq!(key("e", "/"), "e:/");
        assert_ne!(key("e", "/home/App"), key("e", "/home/app"));
        assert_ne!(key("e", "/home/app"), key("f", "/home/app"));
    }

    #[test]
    fn a_model_reads_a_folder_s_name_after_its_parents() {
        assert_eq!(
            context(r"C:\Users\me\Unreal Projects\Bluevox"),
            "me/Unreal Projects/Bluevox"
        );
        assert_eq!(context("/home/app/"), "home/app");
        assert_eq!(
            context(r"\\wsl.localhost\Ubuntu\home\me\atlas"),
            "home/me/atlas"
        );
        assert_eq!((context(r"C:\"), context("/")), (r"C:\".into(), "/".into()));
    }

    #[test]
    fn a_folder_has_one_icon_and_the_list_keeps_an_order() {
        let icon =
            |path: &str, icon: &str| json!({ "environmentId": "e", "path": path, "icon": icon });
        let mut raw = Map::new();
        put(&mut raw, icon("/b", "rocket"));
        put(&mut raw, icon("/a", "leaf"));
        put(&mut raw, icon("/b/", "flower"));
        assert_eq!(
            raw["folderIcons"],
            json!([icon("/a", "leaf"), icon("/b/", "flower")])
        );
    }

    #[test]
    fn a_standalone_chat_has_no_icon() {
        let icons = FolderIcons::new(&[FolderIcon {
            environment_id: "win".into(),
            path: r"C:\Projects\App".into(),
            icon: "rocket".into(),
            ..FolderIcon::default()
        }]);
        let at = |path: &str| Location {
            environment_id: "win".into(),
            path: path.to_owned().into(),
            ..Location::default()
        };
        assert_eq!(icons.of(&at("c:/projects/app")).unwrap(), "rocket");
        assert_eq!(icons.of(&at("")), None);
        assert_eq!(icons.of(&at(r"C:\Other")), None);
    }
}
