//! What the window holds of the chats the sync changed, so that a change it asks for meanwhile is
//! merged with the sync's rather than written over it.
//!
//! The window still changes chats itself, though the app records their replies (reply_record.rs) and
//! sends their messages (sends.rs): it keeps each chat as it last read or sent it, and asks for what
//! changed since (chats.rs). When the sync saves a chat over that copy, or the app sends a message by
//! itself in it, the window's next change of it builds on a copy that is gone. So the sync keeps the
//! copy the window builds on until the window takes the new one (`adopted`), and a change the window
//! asks for meanwhile is applied to that copy and merged with what is saved by the sync's own rules,
//! as two devices' changes are. The same goes for the chats the sync added or removed, which the
//! window's order of its chats does not know of, and for the replicated settings, which come with
//! every change it asks for.
//!
//! Each interface the app serves keeps a view of its own (docs/decisions/one-core.md): what
//! another interface changes reaches it as what the sync saves does, so two that hold the chats at
//! once each merge their changes with the other's rather than write over them.
use super::{chats, json::same, settings};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// A copy of a chat the window read to take it: the file it was read from and its text, or neither
/// for a chat that was not saved.
type Read = (Option<String>, Option<String>);

/// What an interface holds of the chats once a change it asks for is saved, beside what the change
/// saved.
#[derive(Default)]
pub struct Sent {
    /// Its copies of the chats that were merged with others, which its next changes build on.
    pub chats: Vec<(String, String)>,
    /// The conflict copies that made, which it has yet to take.
    pub added: Vec<String>,
    /// The settings it sent.
    pub meta: Option<Value>,
}

/// The view of each interface that holds the chats, by the id it listens to the app under.
#[derive(Default)]
pub struct Views(HashMap<u64, View>);

impl Views {
    /// The view of the interface `interface`.
    pub fn of(&mut self, interface: u64) -> &mut View {
        self.0.entry(interface).or_default()
    }

    /// The views of every interface but `except`: all of them for what the sync or the app
    /// changed, the others' for what one interface changed.
    pub fn others(&mut self, except: Option<u64>) -> impl Iterator<Item = &mut View> {
        self.0
            .iter_mut()
            .filter(move |(interface, _)| Some(**interface) != except)
            .map(|(_, view)| view)
    }

    /// Whether another interface than `except` holds the chats.
    pub fn others_hold(&self, except: u64) -> bool {
        self.0
            .iter()
            .any(|(interface, view)| *interface != except && view.open)
    }

    /// An interface that went holds nothing any more.
    pub fn forget(&mut self, interface: u64) {
        self.0.remove(&interface);
    }
}

/// What the sync changed since the window last took the app's copies.
#[derive(Default)]
pub struct View {
    /// Whether a window holds the chats: one opened them since the app started.
    open: bool,
    /// The chats the sync changed: the copy the window's next change of each builds on, or `None`
    /// for one the window does not hold, which the sync added.
    chats: HashMap<String, Option<String>>,
    /// The chats the sync removed, with the copy the window holds.
    removed: HashMap<String, String>,
    /// The replicated settings as the window holds them, once the sync changed them.
    meta: Option<Value>,
    /// The copies of chats the window read to take them, by the file each was read from, until
    /// its next change tells which it took (`acknowledge`); the last few of each.
    reads: HashMap<String, Vec<Read>>,
    /// The settings it read to take them, by the number of each reading, until its next change tells
    /// which it took (`acknowledge_meta`); the last few.
    meta_reads: Vec<(u64, Value)>,
    /// How many readings of the settings there were.
    readings: u64,
}

impl View {
    /// A window opened the chats, reading each as it is saved.
    pub fn opened(&mut self) {
        *self = Self {
            open: true,
            ..Self::default()
        };
    }

    /// The sync saved `id` over `before`, the copy saved until then, or added it.
    pub fn synced(&mut self, id: &str, before: Option<&str>) {
        if self.open && !self.chats.contains_key(id) {
            if let Some(gone) = self.removed.remove(id) {
                self.chats.insert(id.to_owned(), Some(gone));
            } else {
                self.chats.insert(id.to_owned(), before.map(str::to_owned));
            }
        }
    }

    /// The sync removed `id`, saved as `before` until then.
    pub fn unsaved(&mut self, id: &str, before: &str) {
        if !self.open {
            return;
        }
        match self.chats.remove(id) {
            // One the window never held is gone for it too.
            Some(None) => {}
            Some(Some(held)) => drop(self.removed.insert(id.to_owned(), held)),
            None => drop(self.removed.insert(id.to_owned(), before.to_owned())),
        }
    }

    /// The sync saved the replicated settings over `before`.
    pub fn meta_synced(&mut self, before: &Value) {
        if self.open && self.meta.is_none() {
            self.meta = Some(before.clone());
        }
    }

    /// The window read the chat `id` to take it: `text` as the list named `file`, or neither for one
    /// that is not saved.
    pub fn remember(&mut self, id: &str, file: Option<&str>, text: Option<&str>) {
        if !self.open {
            return;
        }
        let reads = self.reads.entry(id.to_owned()).or_default();
        reads.retain(|(read, _)| read.as_deref() != file);
        reads.push((file.map(str::to_owned), text.map(str::to_owned)));
        if reads.len() > 4 {
            reads.remove(0);
        }
    }

    /// The window took the copy of `id` it read from `file`, and `current` is the file saved now.
    /// Its next change builds on that copy: on the one saved, or, where the sync saved another
    /// since, on the copy it read, which the change is merged from.
    pub fn acknowledge(&mut self, id: &str, file: Option<&str>, current: Option<&str>) {
        let Some(reads) = self.reads.get_mut(id) else {
            return;
        };
        let Some(at) = reads.iter().position(|(read, _)| read.as_deref() == file) else {
            return;
        };
        let (_, text) = reads.remove(at);
        self.reads.remove(id);
        if file == current {
            self.chats.remove(id);
            self.removed.remove(id);
        } else if let (Some(text), None) = (&text, current) {
            // It took a copy the sync removed since: the chat stays gone from its order, and what it
            // took is what a change of it builds on.
            self.chats.remove(id);
            self.removed.insert(id.to_owned(), text.clone());
        } else if let Some(text) = text {
            self.removed.remove(id);
            self.chats.insert(id.to_owned(), Some(text));
        } else {
            // It took the chat as gone, and the sync added it again since.
            self.chats.insert(id.to_owned(), None);
        }
    }

    /// The window read the settings to take them. Answers the number of that reading, by which it
    /// tells that it took them.
    pub fn remember_meta(&mut self, meta: &Value) -> u64 {
        self.readings += 1;
        if self.open {
            self.meta_reads.push((self.readings, meta.clone()));
            if self.meta_reads.len() > 4 {
                self.meta_reads.remove(0);
            }
        }
        self.readings
    }

    /// The window took the settings of the reading `read`, and `saved` are those saved now. A later
    /// reading it could not take, as it had changed its own meanwhile, counts for nothing: its change
    /// builds on what it took.
    pub fn acknowledge_meta(&mut self, read: u64, saved: &Value) {
        let of = |(known, _): &(u64, Value)| *known == read;
        let Some(at) = self.meta_reads.iter().position(of) else {
            return;
        };
        let (_, taken) = self.meta_reads.remove(at);
        self.meta_reads.retain(|(known, _)| *known > read);
        self.meta = (!settings::same_meta(&taken, saved)).then_some(taken);
    }

    /// Whether the window holds every chat as the sync left it.
    pub fn current(&self) -> bool {
        self.chats.is_empty() && self.removed.is_empty() && self.meta.is_none()
    }

    /// The copy the window's change of `id` builds on, where the sync saved another since.
    pub fn base(&self, id: &str) -> Option<&str> {
        self.chats.get(id).and_then(Option::as_deref)
    }

    /// Whether the sync removed `id` since the window read it.
    pub fn gone(&self, id: &str) -> Option<&str> {
        self.removed.get(id).map(String::as_str)
    }

    /// The change that `sent` was worked out for is saved.
    pub fn took(&mut self, sent: Sent) {
        for (id, text) in sent.chats {
            self.chats.insert(id, Some(text));
        }
        // A conflict copy is one the window does not hold yet: its next change, whose order cannot name
        // it, keeps it until the window took it (`acknowledge`), as one the sync added.
        for id in &sent.added {
            self.synced(id, None);
        }
        // What it did not change since the sync did it still has to take.
        if let (Some(base), Some(sent)) = (&mut self.meta, sent.meta) {
            if !settings::same_meta(base, &sent) {
                *base = sent;
            }
        }
    }

    /// The window's order of its chats, with those the sync added that it does not know of, and
    /// without those the sync removed.
    pub fn order(&self, order: &[String], saved: &[String]) -> Vec<String> {
        let mut result: Vec<String> = order
            .iter()
            .filter(|id| !self.removed.contains_key(*id))
            .cloned()
            .collect();
        let listed: HashSet<String> = result.iter().cloned().collect();
        for id in saved {
            if matches!(self.chats.get(id), Some(None)) && !listed.contains(id) {
                result.push(id.clone());
            }
        }
        result
    }

    /// The replicated settings a change of the window's leaves saved: the saved ones where the
    /// window did not change its copy since the sync changed them, else the two merged.
    pub fn settings(&self, sent: &Value, saved: &Value) -> Result<Value, String> {
        let Some(base) = &self.meta else {
            return Ok(sent.clone());
        };
        if settings::same_meta(base, sent) {
            return Ok(saved.clone());
        }
        settings::merge_since(base, sent, saved).map(Value::Object)
    }
}

/// The window's change of a chat the sync saved over the copy it builds on, merged: `base` that
/// copy, `sent` the window's copy now, `saved` what the sync saved, or nothing where it removed the
/// chat. Gives the conversations to save in its place, a conflict copy among them where both
/// changed the same thing.
pub fn merged(base: &str, sent: &str, saved: Option<&str>) -> Result<Vec<Value>, String> {
    let read = |text: &str| -> Result<Value, String> {
        serde_json::from_str(text).map_err(|_| "Invalid workspace".to_owned())
    };
    let (base, sent) = (read(base)?, read(sent)?);
    let saved = saved.map(read).transpose()?;
    if saved.as_ref().is_some_and(|saved| same(saved, &sent)) {
        return Ok(vec![sent]);
    }
    let remote: Vec<&Value> = saved.iter().collect();
    Ok(chats::merge_since(&[&base], &[&sent], &remote))
}

/// The replicated settings of a window's index.
pub fn shared(index: &Map<String, Value>) -> Value {
    let mut meta = Map::new();
    for key in settings::FIELDS {
        if let Some(value) = index.get(key).filter(|v| !v.is_null()) {
            meta.insert(key.into(), value.clone());
        }
    }
    Value::Object(meta)
}

/// An index with these replicated settings in place of its own.
pub fn with_shared(index: &Map<String, Value>, meta: &Value) -> Map<String, Value> {
    let mut index = index.clone();
    for key in settings::FIELDS {
        match meta.get(key).filter(|v| !v.is_null()) {
            Some(value) => {
                index.insert(key.into(), value.clone());
            }
            None => {
                index.remove(key);
            }
        }
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_window_that_never_opened_the_chats_keeps_no_copies() {
        let mut view = View::default();
        view.synced("a", Some("{}"));
        assert!(view.current());
        view.opened();
        view.synced("a", Some(r#"{"v":1}"#));
        // A second save keeps the copy the window builds on.
        view.synced("a", Some(r#"{"v":2}"#));
        assert_eq!(view.base("a"), Some(r#"{"v":1}"#));
        view.synced("b", None);
        assert_eq!(
            view.order(&["a".into()], &["a".into(), "b".into()]),
            ["a", "b"]
        );
        view.unsaved("a", r#"{"v":2}"#);
        assert_eq!(view.gone("a"), Some(r#"{"v":1}"#));
        assert_eq!(view.order(&["a".into()], &["b".into()]), ["b"]);
        view.remember("b", Some("b.2.json"), Some("{}"));
        view.acknowledge("b", Some("b.2.json"), Some("b.2.json"));
        view.remember("a", None, None);
        view.acknowledge("a", None, None);
        assert!(view.current());
        // A copy taken after the sync saved it again is the base of the window's next change.
        view.synced("c", Some(r#"{"v":1}"#));
        view.remember("c", Some("c.2.json"), Some(r#"{"v":2}"#));
        view.acknowledge("c", Some("c.2.json"), Some("c.3.json"));
        assert_eq!(view.base("c"), Some(r#"{"v":2}"#));
        // A copy taken of a chat the sync removed since stays gone from the window's order, with
        // what it took as the base of a change it makes of it.
        view.remember("d", Some("d.4.json"), Some(r#"{"v":4}"#));
        view.acknowledge("d", Some("d.4.json"), None);
        assert_eq!(view.gone("d"), Some(r#"{"v":4}"#));
        assert_eq!(view.base("d"), None);
        assert_eq!(view.order(&["d".into(), "c".into()], &["c".into()]), ["c"]);
    }

    #[test]
    fn settings_read_and_not_taken_are_merged_with_the_window_s() {
        let fleet = json!({"computers": [], "environments": [], "accounts": [], "connections": []});
        let pin = |chat: &str| json!({"conversationId": chat, "at": "2026-12-20T00:00:00Z"});
        let with = |pins: &[&str]| {
            let pins: Vec<Value> = pins.iter().map(|chat| pin(chat)).collect();
            json!({"fleet": fleet, "pins": pins})
        };
        let mut view = View::default();
        view.opened();
        view.meta_synced(&with(&[]));
        let taken = view.remember_meta(&with(&["a"]));
        view.remember_meta(&with(&["a", "b"]));
        let (sent, saved) = (with(&["a", "c"]), with(&["a", "b"]));
        view.acknowledge_meta(taken, &saved);
        assert!(!view.current(), "it holds an older copy");
        assert_eq!(
            view.settings(&sent, &saved).unwrap()["pins"],
            json!([pin("a"), pin("b"), pin("c")])
        );
        // The last one it took is what is saved.
        let taken = view.remember_meta(&saved);
        view.acknowledge_meta(taken, &saved);
        assert!(view.current());
        // One that is not among the last few leaves what it builds on as it was.
        view.meta_synced(&with(&["a"]));
        view.acknowledge_meta(taken, &saved);
        assert!(!view.current());
    }

    #[test]
    fn settings_the_window_did_not_change_stay_as_the_sync_saved_them() {
        let fleet = json!({"computers": [], "environments": [], "accounts": [], "connections": []});
        let pin = |chat: &str| json!({"conversationId": chat, "at": "2026-12-20T00:00:00Z"});
        let base = json!({"fleet": fleet, "pins": []});
        let saved = json!({"fleet": fleet, "pins": [pin("a")]});
        let mut view = View::default();
        view.opened();
        view.meta_synced(&base);
        assert_eq!(view.settings(&base, &saved).unwrap(), saved);
        // One it changed too keeps both changes.
        let sent = json!({"fleet": fleet, "pins": [pin("b")]});
        assert_eq!(
            view.settings(&sent, &saved).unwrap()["pins"],
            json!([pin("a"), pin("b")])
        );
        // A computer that got another name on both sides has the window's, and all else that came stays.
        let named = |name: &str, pins: &Value| {
            let mut fleet = fleet.clone();
            fleet["computers"] = json!([{"id": "c", "name": name}]);
            json!({"fleet": fleet, "pins": pins})
        };
        let mut view = View::default();
        view.opened();
        view.meta_synced(&named("Before", &json!([])));
        let sent = named("Here", &json!([]));
        let saved = named("There", &json!([pin("a")]));
        let merged = view.settings(&sent, &saved).unwrap();
        assert_eq!(merged, named("Here", &json!([pin("a")])));
    }
}
