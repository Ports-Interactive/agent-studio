//! What this device keeps of its interface, in app data (docs/RUST-MIGRATION.md, ticket 10): the
//! look chosen in Settings → Appearance, the widths of the sidebar and the panels, the accounts'
//! last usage readings, the agent workflows start with, and the other choices the page keeps for
//! this device alone. Each is kept by the name the page gives it, as the text the page wrote, and
//! never in the workspace, its exports or its sync.
//!
//! An interface reads them as it starts: the window hands its page what is kept before the page's
//! own scripts run (src-tauri/src/page_settings.rs), and the page asks for each change it makes
//! (`change`). Earlier releases kept them in WebView2's own storage, which nothing but the page
//! can read and a fresh WebView2 profile loses: the first page that finds nothing kept here copies
//! those over, once (src/lib/device-storage.ts).
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

/// The file in app data.
pub const FILE: &str = "device-settings.json";
const VERSION: u64 = 1;
const UNSAVED: &str = "Cannot keep this device's settings.";
const UNREADABLE: &str = "Cannot read this device's settings. Check your app data permissions.";

/// What is kept, by name: the text the page wrote.
pub type Values = BTreeMap<String, String>;
/// A change a page asks for: each name with its new text, or none to forget it.
pub type Changes = BTreeMap<String, Option<String>>;

/// What this device keeps of its interface, as its file holds it.
#[derive(Default)]
pub struct DeviceSettings(Mutex<Held>);

#[derive(Clone, Debug, Default, PartialEq)]
enum Held {
    /// The file has not been read yet.
    #[default]
    Unread,
    /// No page has asked for a change yet, or what the file held cannot be understood.
    Nothing,
    Kept(Values),
    /// The file is there and could not be read, so it is never written over: it is read again
    /// at the next look.
    Unreadable,
}

#[derive(Deserialize, Serialize)]
struct Saved {
    version: u64,
    values: Values,
}

fn read(root: &Path) -> Held {
    let bytes = match crate::chat_files::patiently(|| std::fs::read(root.join(FILE))) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Held::Nothing,
        Err(_) => return Held::Unreadable,
    };
    // A file this version cannot understand holds nothing it could show; the next change takes
    // its place.
    match serde_json::from_slice::<Saved>(&bytes) {
        Ok(saved) if saved.version == VERSION => Held::Kept(saved.values),
        _ => Held::Nothing,
    }
}

fn write(root: &Path, values: &Values) -> Result<(), String> {
    let bytes = serde_json::to_vec(&Saved {
        version: VERSION,
        values: values.clone(),
    })
    .map_err(|_| UNSAVED)?;
    std::fs::create_dir_all(root).map_err(|_| UNSAVED)?;
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| UNSAVED)?;
    file.write_all(&bytes).map_err(|_| UNSAVED)?;
    file.as_file().sync_all().map_err(|_| UNSAVED)?;
    crate::chat_files::replace(file, &root.join(FILE)).map_err(|_| UNSAVED.into())
}

impl DeviceSettings {
    /// What is held, read from the file in `root` first when it has not been, or could not be.
    fn held(&self, root: Option<&Path>) -> MutexGuard<'_, Held> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*held, Held::Unread | Held::Unreadable) {
            *held = root.map_or(Held::Unreadable, read);
        }
        held
    }

    /// What is kept: none until a page asked for a change, or while the file cannot be read.
    fn kept(&self, root: Option<&Path>) -> Option<Values> {
        match &*self.held(root) {
            Held::Kept(values) => Some(values.clone()),
            _ => None,
        }
    }

    /// Applies `changes`, in order, and keeps the result. `copied` changes are what an earlier
    /// release kept in WebView2's storage, which are taken only while nothing is kept here, so
    /// that they are copied over once. The first change keeps what it names even when that is
    /// nothing.
    fn change(&self, root: &Path, changes: Changes, copied: bool) -> Result<(), String> {
        let mut held = self.held(Some(root));
        let before = match &*held {
            Held::Kept(_) if copied => return Ok(()),
            Held::Kept(values) => Some(values),
            Held::Nothing => None,
            Held::Unread | Held::Unreadable => return Err(UNREADABLE.into()),
        };
        let mut values = before.cloned().unwrap_or_default();
        for (name, value) in changes {
            match value {
                Some(value) => values.insert(name, value),
                None => values.remove(&name),
            };
        }
        if before == Some(&values) {
            return Ok(());
        }
        write(root, &values)?;
        *held = Held::Kept(values);
        Ok(())
    }
}

fn root(app: &crate::App) -> Option<PathBuf> {
    app.path().app_local_data_dir().ok()
}

/// What this device keeps of its interface, for a page about to start: none until a page asked
/// for a change, or while the file cannot be read. Reads the file the first time, which is small.
pub fn kept(app: &crate::App) -> Option<Values> {
    app.state::<DeviceSettings>().kept(root(app).as_deref())
}

/// Applies a change a page asked for and keeps the result, off the window's thread.
pub async fn change(app: crate::App, changes: Changes, copied: bool) -> Result<(), String> {
    crate::panics::spawn_blocking(move || {
        let root = root(&app).ok_or(UNSAVED)?;
        app.state::<DeviceSettings>().change(&root, changes, copied)
    })
    .await
    .map_err(|_| UNSAVED)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> Values {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }
    fn changes(pairs: &[(&str, Option<&str>)]) -> Changes {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.map(String::from)))
            .collect()
    }
    fn saved(root: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(root.join(FILE)).unwrap()).unwrap()
    }

    #[test]
    fn nothing_is_kept_until_a_page_asks_and_its_first_change_keeps_even_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let settings = DeviceSettings::default();
        assert_eq!(settings.kept(Some(root)), None);
        assert!(!root.join(FILE).exists());
        // A fresh install copies nothing over, and from then on nothing more.
        settings.change(root, Changes::new(), true).unwrap();
        assert_eq!(settings.kept(Some(root)), Some(Values::new()));
        assert_eq!(saved(root), serde_json::json!({"version": 1, "values": {}}));
        settings
            .change(
                root,
                changes(&[("agent-studio.theme", Some("light"))]),
                true,
            )
            .unwrap();
        assert_eq!(settings.kept(Some(root)), Some(Values::new()));
        // A new start reads the same.
        assert_eq!(
            DeviceSettings::default().kept(Some(root)),
            Some(Values::new())
        );
    }

    #[test]
    fn what_an_earlier_release_kept_is_copied_over_once_and_changes_apply_in_order() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let settings = DeviceSettings::default();
        let copied = changes(&[
            ("agent-studio.theme", Some("light")),
            ("agent-studio.sidebar-width", Some("312")),
            ("studio-folder-browser-hidden", Some("1")),
        ]);
        settings.change(root, copied.clone(), true).unwrap();
        let kept = values(&[
            ("agent-studio.theme", "light"),
            ("agent-studio.sidebar-width", "312"),
            ("studio-folder-browser-hidden", "1"),
        ]);
        assert_eq!(settings.kept(Some(root)), Some(kept.clone()));
        // The page changes one, forgets another and adds a third.
        settings
            .change(
                root,
                changes(&[
                    ("agent-studio.theme", Some("system")),
                    ("agent-studio.sidebar-width", None),
                    ("agent-studio.model-lighting", Some("flat")),
                ]),
                false,
            )
            .unwrap();
        let later = values(&[
            ("agent-studio.theme", "system"),
            ("agent-studio.model-lighting", "flat"),
            ("studio-folder-browser-hidden", "1"),
        ]);
        assert_eq!(settings.kept(Some(root)), Some(later.clone()));
        // A copy that comes again, as from a page whose first answer was lost, changes nothing.
        settings.change(root, copied, true).unwrap();
        assert_eq!(settings.kept(Some(root)), Some(later.clone()));
        let restarted = DeviceSettings::default();
        assert_eq!(restarted.kept(Some(root)), Some(later));
        // Only the saved file remains; its temporary files are renamed into place.
        assert_eq!(std::fs::read_dir(root).unwrap().count(), 1);
    }

    #[test]
    fn a_change_that_changes_nothing_writes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let settings = DeviceSettings::default();
        settings
            .change(
                root,
                changes(&[("agent-studio.theme", Some("light"))]),
                false,
            )
            .unwrap();
        // The same values in other words than the app writes, which a write would replace.
        let other = r#"{ "values": { "agent-studio.theme": "light" }, "version": 1 }"#;
        std::fs::write(root.join(FILE), other).unwrap();
        // The same text, and a name forgotten that was never kept.
        settings
            .change(
                root,
                changes(&[
                    ("agent-studio.theme", Some("light")),
                    ("agent-studio.appearance", None),
                ]),
                false,
            )
            .unwrap();
        assert_eq!(std::fs::read_to_string(root.join(FILE)).unwrap(), other);
    }

    #[test]
    fn keeps_text_of_any_size_and_any_characters() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let settings = DeviceSettings::default();
        let large = "x".repeat(3_000_000);
        let odd = "\u{2028}</script>\"\\\u{0}é€😀";
        settings
            .change(
                root,
                changes(&[
                    ("agent-studio.usage-readings", Some(&large)),
                    (odd, Some(odd)),
                ]),
                false,
            )
            .unwrap();
        let kept = DeviceSettings::default().kept(Some(root)).unwrap();
        assert_eq!(kept["agent-studio.usage-readings"], large);
        assert_eq!(kept[odd], odd);
    }

    #[test]
    fn a_file_this_version_cannot_understand_is_replaced_by_the_next_copy() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for unknown in [
            "",
            "{damaged",
            "[]",
            r#"{"values":{}}"#,
            r#"{"version":2,"values":{"agent-studio.theme":"light"}}"#,
            r#"{"version":1,"values":{"agent-studio.sidebar-width":312}}"#,
        ] {
            std::fs::write(root.join(FILE), unknown).unwrap();
            let settings = DeviceSettings::default();
            assert_eq!(settings.kept(Some(root)), None, "{unknown}");
            settings
                .change(root, changes(&[("agent-studio.theme", Some("dark"))]), true)
                .unwrap();
            assert_eq!(
                settings.kept(Some(root)),
                Some(values(&[("agent-studio.theme", "dark")])),
                "{unknown}"
            );
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over_and_is_read_again() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let settings = DeviceSettings::default();
        // A folder in the file's place reads as no file can.
        std::fs::create_dir(root.join(FILE)).unwrap();
        assert_eq!(settings.kept(Some(root)), None);
        assert_eq!(*settings.0.lock().unwrap(), Held::Unreadable);
        for copied in [true, false] {
            assert_eq!(
                settings.change(
                    root,
                    changes(&[("agent-studio.theme", Some("light"))]),
                    copied
                ),
                Err(UNREADABLE.into())
            );
        }
        assert!(root.join(FILE).is_dir());
        // Once it reads again, what it holds stands, and a copy waiting meanwhile is not taken.
        std::fs::remove_dir(root.join(FILE)).unwrap();
        write(root, &values(&[("agent-studio.theme", "system")])).unwrap();
        settings
            .change(
                root,
                changes(&[("agent-studio.theme", Some("light"))]),
                true,
            )
            .unwrap();
        assert_eq!(
            settings.kept(Some(root)),
            Some(values(&[("agent-studio.theme", "system")]))
        );
        // Without app data at all, nothing reads.
        assert_eq!(DeviceSettings::default().kept(None), None);
    }

    #[test]
    fn saves_while_the_file_is_open_elsewhere() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let settings = DeviceSettings::default();
        settings
            .change(
                root,
                changes(&[("agent-studio.theme", Some("light"))]),
                false,
            )
            .unwrap();
        // A plain replace fails on Windows while another program has the file open.
        let reading = std::fs::File::open(root.join(FILE)).unwrap();
        settings
            .change(
                root,
                changes(&[("agent-studio.theme", Some("dark"))]),
                false,
            )
            .unwrap();
        drop(reading);
        assert_eq!(
            DeviceSettings::default().kept(Some(root)),
            Some(values(&[("agent-studio.theme", "dark")]))
        );
    }

    #[test]
    fn the_app_keeps_them_in_its_data_folder() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::App::headless(folder.path());
        app.manage(DeviceSettings::default());
        assert_eq!(kept(&app), None);
        crate::runtime::handle()
            .block_on(change(
                app.clone(),
                changes(&[(
                    "agent-studio.workflow-agent",
                    Some(r#"{"provider":"codex"}"#),
                )]),
                false,
            ))
            .unwrap();
        assert_eq!(
            kept(&app),
            Some(values(&[(
                "agent-studio.workflow-agent",
                r#"{"provider":"codex"}"#
            )]))
        );
        assert!(folder.path().join(FILE).is_file());
    }
}
