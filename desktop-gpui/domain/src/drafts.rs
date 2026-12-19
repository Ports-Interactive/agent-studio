//! Device drafts live outside the exported workspace. A clean scratch choice
//! exists in memory until the user starts typing or switches away.
use crate::{Fields, Location, Settings, decode, new_id, uuid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

const CLEARED_KEPT: u64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Default, Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scratch {
    pub computer_id: String,
    pub created_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    #[serde(flatten)]
    pub extra: Fields,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub key: String,
    pub text: String,
    pub updated_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scratch: Option<Scratch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<u64>,
    #[serde(flatten)]
    pub extra: Fields,
}
impl Draft {
    pub fn id(&self) -> &str {
        self.key
            .split_once(':')
            .map(|(_, id)| id)
            .unwrap_or_default()
    }
    pub fn title(&self) -> String {
        self.text
            .lines()
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .chars()
            .take(120)
            .collect()
    }
    pub fn details(&self) -> Value {
        let mut details = Value::Object(self.extra.clone());
        if let Some(s) = &self.scratch {
            details["scratch"] = json!(s);
        }
        details
    }
    fn normalize(&mut self) -> Result<(), String> {
        retain_references(&mut self.extra);
        let Some((prefix, id)) = self.key.split_once(':') else {
            return Err("Invalid draft key.".into());
        };
        match prefix {
            "chat" => {
                uuid(id)?;
                self.scratch = None;
            }
            "scratch" => {
                uuid(id)?;
                self.scratch.get_or_insert_with(|| Scratch {
                    created_at: self.updated_at,
                    ..Scratch::default()
                });
            }
            "folder" | "computer" => {
                let mut scratch = Scratch {
                    computer_id: id.into(),
                    created_at: self.updated_at,
                    ..Scratch::default()
                };
                if prefix == "folder" {
                    let mut parts = id.splitn(4, '/');
                    let (Some(computer), Some(execution), Some(environment), Some(path)) =
                        (parts.next(), parts.next(), parts.next(), parts.next())
                    else {
                        return Err("Invalid saved folder.".into());
                    };
                    uuid(computer)?;
                    uuid(execution)?;
                    uuid(environment)?;
                    scratch.computer_id = computer.into();
                    scratch.location = Some(Location {
                        computer_id: computer.into(),
                        environment_id: environment.into(),
                        execution_environment_id: (execution != environment)
                            .then(|| execution.into()),
                        path: path.into(),
                        extra: Fields::new(),
                    });
                }
                self.key = format!("scratch:{}", new_id());
                self.scratch = Some(scratch);
            }
            _ => return Err("Unknown draft key.".into()),
        }
        Ok(())
    }
}

// Drafts may keep selected Codex identities, but never attachment data,
// transient search results or arbitrary fields supplied by a remote writer.
fn retain_references(fields: &mut Fields) {
    fields.retain(|key, value| match key.as_str() {
        "mentions" => value.as_array().is_some_and(|items| {
            !items.is_empty()
                && items.iter().all(|item| {
                    item.as_object().is_some_and(|o| o.len() == 4)
                        && matches!(item["kind"].as_str(), Some("file" | "app"))
                        && ["token", "name", "path"]
                            .iter()
                            .all(|&field| item[field].as_str().is_some_and(|s| !s.is_empty()))
                })
        }),
        "mentionScope" => value.as_str().is_some_and(|s| !s.is_empty()),
        "staleMentions" => value.as_array().is_some_and(|items| {
            !items.is_empty()
                && items
                    .iter()
                    .all(|item| item.as_str().is_some_and(|s| !s.is_empty()))
        }),
        _ => false,
    });
    if !fields.contains_key("mentions") {
        fields.remove("mentionScope");
    }
}

#[derive(Clone, Debug)]
struct Edit {
    revision: u64,
    // The version the editor actually saw before local changes. A later
    // reload must not treat a concurrent edit by another tab as that base.
    before: u64,
}

#[derive(Default, Clone, Debug)]
pub struct Drafts {
    items: HashMap<String, Arc<Draft>>,
    cleared: HashMap<String, (u64, Option<u64>)>,
    stamp: u64,
    revision: u64,
    navigation: u64,
    edited: HashMap<String, Edit>,
}
impl Drafts {
    pub fn open(mut data: Value, now: u64) -> Result<Self, String> {
        let mut drafts = Self::default();
        if data.is_null() {
            return Ok(drafts);
        }
        if data["version"] != 1 {
            return Err("Unsupported draft format.".into());
        }
        for item in data["drafts"]
            .as_array_mut()
            .ok_or("Invalid drafts.")?
            .drain(..)
        {
            let mut draft: Draft = decode(item)?;
            let original = draft.key.clone();
            draft.normalize()?;
            if draft.key != original {
                drafts.revision += 1;
            }
            if !draft.text.is_empty()
                && drafts
                    .get(&draft.key)
                    .is_none_or(|v| v.updated_at < draft.updated_at)
            {
                drafts.stamp = drafts.stamp.max(draft.updated_at);
                drafts.items.insert(draft.key.clone(), Arc::new(draft));
            }
        }
        for entry in data["cleared"].as_array().into_iter().flatten() {
            let (Some(key), Some(at)) = (entry["key"].as_str(), entry["updatedAt"].as_u64()) else {
                continue;
            };
            if now.saturating_sub(at) > CLEARED_KEPT || drafts.known_at(key) > at {
                continue;
            }
            drafts.stamp = drafts.stamp.max(at);
            drafts.items.remove(key);
            drafts
                .cleared
                .insert(key.into(), (at, entry["shared"].as_u64()));
        }
        Ok(drafts)
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The unfiltered sidebar reads scratch text on paint. Its layout and
    /// ordering depend only on membership, creation time and destination.
    /// Search uses the full revision since typing can also change a match.
    pub fn navigation_revision(&self) -> u64 {
        self.navigation
    }

    fn track_position(&mut self, key: &str, next: Option<&Scratch>) {
        fn place(s: &Scratch) -> (&str, Option<&Location>, u64, bool) {
            (
                &s.computer_id,
                s.location.as_ref(),
                s.created_at,
                s.extra.contains_key("workflow"),
            )
        }
        let old = self.get(key).and_then(|d| d.scratch.as_ref());
        if old.map(place) != next.map(place) {
            self.navigation += 1;
        }
    }
    fn known_at(&self, key: &str) -> u64 {
        self.get(key)
            .map(|d| d.updated_at)
            .or_else(|| self.cleared.get(key).map(|v| v.0))
            .unwrap_or_default()
    }
    pub fn get(&self, key: &str) -> Option<&Draft> {
        self.items.get(key).map(Arc::as_ref)
    }
    pub fn text(&self, key: &str) -> &str {
        self.get(key).map(|d| d.text.as_str()).unwrap_or_default()
    }
    pub fn scratches(&self) -> impl Iterator<Item = &Draft> {
        self.items
            .values()
            .filter(|d| d.scratch.is_some())
            .map(Arc::as_ref)
    }
    pub fn latest(&self) -> Option<&Draft> {
        self.scratches().max_by_key(|d| d.updated_at)
    }
    pub fn set(&mut self, key: &str, text: String, scratch: Option<Scratch>, now: u64) -> bool {
        self.change(key, text, scratch, None, now)
    }
    /// An explicit set replaces the mention selection even when the displayed
    /// text does not change (e.g. a new account's app with the same token).
    pub fn set_with_details(
        &mut self,
        key: &str,
        text: String,
        scratch: Option<Scratch>,
        mut details: Fields,
        now: u64,
    ) -> bool {
        retain_references(&mut details);
        self.change(key, text, scratch, Some(details), now)
    }
    fn change(
        &mut self,
        key: &str,
        text: String,
        scratch: Option<Scratch>,
        details: Option<Fields>,
        now: u64,
    ) -> bool {
        let old = self.get(key);
        if old.is_none_or(|d| d.text.is_empty()) && text.is_empty()
            || old.is_some_and(|d| {
                d.text == text
                    && d.scratch == scratch
                    && details.as_ref().is_none_or(|extra| d.extra == *extra)
            })
        {
            return false;
        }
        let shared = old
            .and_then(|d| d.shared)
            .or_else(|| self.cleared.get(key).and_then(|v| v.1));
        let extra = details.unwrap_or_else(|| old.map(|d| d.extra.clone()).unwrap_or_default());
        self.track_position(
            key,
            if text.is_empty() {
                None
            } else {
                scratch.as_ref()
            },
        );
        self.stamp = self.stamp.saturating_add(1).max(now);
        self.revision += 1;
        let before = self.known_at(key);
        self.edited
            .entry(key.to_owned())
            .or_insert(Edit {
                before,
                revision: self.revision,
            })
            .revision = self.revision;
        if text.is_empty() {
            self.items.remove(key);
            self.cleared.insert(key.into(), (self.stamp, shared));
        } else {
            self.cleared.remove(key);
            self.items.insert(
                key.into(),
                Arc::new(Draft {
                    key: key.into(),
                    text,
                    updated_at: self.stamp,
                    scratch,
                    shared,
                    extra,
                }),
            );
        }
        true
    }
    /// Relay conflict resolution occurs before delivery. Local attachments are
    /// held by the editor and never travel with these entries.
    pub fn received(&mut self, mut entry: Value) -> Result<bool, String> {
        let Some(key) = entry["key"].as_str().map(str::to_string) else {
            return Err("Invalid draft.".into());
        };
        let Some(at) = entry["updatedAt"].as_u64() else {
            return Err("Invalid draft time.".into());
        };
        if self.known_at(&key) > at {
            return Ok(false);
        }
        let shared = entry["shared"].as_u64().filter(|stamp| *stamp <= at);
        self.edited.remove(&key);
        if entry["cleared"] == true {
            if self.cleared.get(&key) == Some(&(at, shared)) {
                return Ok(false);
            }
            self.track_position(&key, None);
            self.items.remove(&key);
            self.cleared.insert(key, (at, shared));
        } else {
            entry["shared"] = json!(shared);
            let mut item: Draft = decode(entry)?;
            item.normalize()?;
            if self.get(&key) == Some(&item) {
                return Ok(false);
            }
            self.track_position(&key, item.scratch.as_ref());
            self.cleared.remove(&key);
            self.items.insert(key, Arc::new(item));
        }
        self.revision += 1;
        self.stamp = self.stamp.max(at);
        Ok(true)
    }
    pub fn saved(&self, now: u64) -> Value {
        let mut items = self.items.values().collect::<Vec<_>>();
        items.sort_by(|a, b| (&b.updated_at, &b.key).cmp(&(&a.updated_at, &a.key)));
        let mut data = json!({"version":1,"drafts":items});
        let mut cleared = self
            .cleared
            .iter()
            .filter(|(_, pair)| now.saturating_sub(pair.0) <= CLEARED_KEPT)
            .map(|(key, (at, shared))| {
                let mut record = json!({"key":key,"updatedAt":at});
                if let Some(known) = shared {
                    record["shared"] = json!(known);
                }
                record
            })
            .collect::<Vec<_>>();
        if !cleared.is_empty() {
            cleared.sort_by_key(|item| std::cmp::Reverse(item["updatedAt"].as_u64()));
            data["cleared"] = Value::Array(cleared);
        }
        data
    }
    /// Last version observed before this sequence of local edits.
    pub fn edit_base(&self, key: &str) -> Option<u64> {
        self.edited.get(key).map(|edit| edit.before)
    }

    /// Only user edits go to the bridge. Imported drafts and acknowledged clears
    /// already belong to the replica. Sending another edit would advance its clock.
    pub fn edits_after(&self, after: u64) -> Vec<Draft> {
        let mut changes = self
            .edited
            .iter()
            .filter(|(_, edit)| edit.revision > after)
            .filter_map(|(key, _)| {
                if let Some(item) = self.get(key) {
                    return Some(item.clone());
                }
                let &(updated_at, shared) = self.cleared.get(key)?;
                Some(Draft {
                    key: key.clone(),
                    text: String::new(),
                    updated_at,
                    shared,
                    extra: Fields::new(),
                    scratch: None,
                })
            })
            .collect::<Vec<_>>();
        changes.sort_by_key(|d| d.updated_at);
        changes
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn departure_retains_the_first_base_until_an_authoritative_receipt() {
        let mut drafts = Drafts::default();
        let key = format!("scratch:{}", new_id());
        let receipt = |at| json!({"key":key, "text":"Saved", "shared":at, "updatedAt":at});
        drafts.received(receipt(10)).unwrap();
        assert!(drafts.set(&key, "Typing".into(), None, 11));
        assert!(drafts.set(&key, String::new(), None, 12));
        assert_eq!(drafts.edit_base(&key), Some(10));
        assert_eq!(drafts.edits_after(1)[0].updated_at, 12);
        assert!(!drafts.received(receipt(11)).unwrap());
        assert_eq!(drafts.edit_base(&key), Some(10));
        drafts.received(receipt(13)).unwrap();
        assert_eq!(drafts.edit_base(&key), None);
        assert!(drafts.set(&key, "Again".into(), None, 14));
        assert_eq!(drafts.edit_base(&key), Some(13));
    }
    #[test]
    fn editing_keeps_sidebar_structure_and_preserves_live_scratch_labels() {
        let mut drafts = Drafts::default();
        let key = format!("scratch:{}", new_id());
        let chat = format!("chat:{}", new_id());
        for text in ["A", "A longer draft", ""] {
            assert!(drafts.set(&chat, text.into(), None, 10));
            assert_eq!(drafts.navigation_revision(), 0);
            assert_eq!(drafts.text(&chat), text);
        }
        let mut scratch = Scratch {
            computer_id: "a".into(),
            created_at: 100,
            ..Default::default()
        };
        assert!(drafts.set(&key, "Before".into(), Some(scratch.clone()), 10));
        let layout = drafts.navigation_revision();
        assert!(layout > 0);
        let search = drafts.revision();
        assert!(drafts.set(&key, "\nNew title\nMore".into(), Some(scratch.clone()), 20));
        assert_eq!(drafts.navigation_revision(), layout);
        assert!(drafts.revision() > search);
        assert_eq!(drafts.latest().unwrap().title(), "New title");
        let mut change = |s: &Scratch, structural: bool| {
            let before = drafts.navigation_revision();
            assert!(drafts.set(&key, "Text".into(), Some(s.clone()), 25));
            assert_eq!(drafts.navigation_revision() > before, structural);
        };
        scratch.extra.insert("branch".into(), json!("feature"));
        change(&scratch, false);
        scratch.computer_id = "b".into();
        change(&scratch, true);
        scratch.location = Some(Location {
            computer_id: "b".into(),
            environment_id: "wsl".into(),
            ..Default::default()
        });
        change(&scratch, true);
        scratch.location.as_mut().unwrap().path = "/work".into();
        change(&scratch, true);
        scratch.created_at += 1;
        change(&scratch, true);
        scratch.extra.insert("workflow".into(), json!({}));
        change(&scratch, true);
        scratch.extra.remove("workflow");
        change(&scratch, true);
        let before = drafts.navigation_revision();
        assert!(drafts.set(&key, String::new(), Some(scratch), 50));
        assert!(drafts.navigation_revision() > before);
        assert!(drafts.latest().is_none());
    }
    #[test]
    fn synced_drafts_invalidate_layout_only_when_membership_or_place_changes() {
        let mut drafts = Drafts::default();
        let key = format!("scratch:{}", new_id());
        let incoming = |at: u64, host: &str, text: &str| {
            json!({
                "key":key,"updatedAt":at,"text":text,
                "scratch":{"computerId":host,"createdAt":10}
            })
        };
        assert!(drafts.received(incoming(20, "A", "alpha")).unwrap());
        let initial = drafts.navigation_revision();
        assert!(initial > 0);
        assert!(drafts.received(incoming(30, "A", "beta")).unwrap());
        assert_eq!(drafts.navigation_revision(), initial);
        assert_eq!(drafts.latest().unwrap().title(), "beta");
        assert!(drafts.received(incoming(40, "B", "beta")).unwrap());
        let moved = drafts.navigation_revision();
        assert!(moved > initial);
        assert!(!drafts.received(incoming(25, "A", "stale")).unwrap());
        assert_eq!(drafts.navigation_revision(), moved);
        assert!(
            drafts
                .received(json!({"key":key,"updatedAt":55,"cleared":true}))
                .unwrap()
        );
        assert!(drafts.navigation_revision() > moved);
        assert!(drafts.latest().is_none());
        let removed = drafts.navigation_revision();
        assert!(drafts.received(incoming(60, "B", "again")).unwrap());
        assert!(drafts.navigation_revision() > removed);
    }
    #[test]
    fn selecting_another_reference_with_the_same_text_is_a_local_draft_edit() {
        let mut drafts = Drafts::default();
        let key = format!("chat:{}", new_id());
        let text = "Use $desk";
        let item = json!({"kind":"app","token":"$desk","name":"Desk","path":"app://desk"});
        drafts.received(json!({"key":key,"updatedAt":820,"shared":800,"text":text,"mentions":[item],"mentionScope":"old"})).unwrap();
        let known = drafts.revision();
        let current = json!({"staleMentions":["$desk"],"images":["data"],"search":["secret"],"mentionScope":"old"});
        let details = current.as_object().unwrap().clone();
        assert!(drafts.set_with_details(&key, text.into(), None, details.clone(), 5));
        assert!(!drafts.set_with_details(&key, text.into(), None, details, 6));
        let edits = drafts.edits_after(known);
        assert_eq!(edits.len(), 1);
        assert_eq!((edits[0].updated_at, edits[0].shared), (821, Some(800)));
        assert_eq!(edits[0].details(), json!({"staleMentions":["$desk"]}));
        let next = json!({"mentions":[item],"mentionScope":"new"});
        assert!(drafts.set_with_details(
            &key,
            text.into(),
            None,
            next.as_object().unwrap().clone(),
            7
        ));
        let saved = Drafts::open(drafts.saved(10), 10).unwrap();
        assert_eq!(saved.get(&key).unwrap().details(), next);
        assert!(drafts.set(&key, "Use $desk now".into(), None, 8));
        assert_eq!(drafts.get(&key).unwrap().details(), next);
        assert!(drafts.set_with_details(&key, String::new(), None, Fields::new(), 9));
        assert_eq!(drafts.edits_after(known)[0].details(), json!({}));
    }
    #[test]
    fn untrusted_reference_metadata_does_not_replace_text_or_store_embedded_attachments() {
        let key = format!("chat:{}", new_id());
        let entry = json!({"key":key,"updatedAt":1,"text":"$desk","mentions":[{"kind":"app","token":"$desk","name":"Desk","path":"app://desk","images":[1,2,3]}],"mentionScope":"x","staleMentions":[{"bytes":[1]}]});
        let drafts = Drafts::open(json!({"version":1,"drafts":[entry]}), 1).unwrap();
        assert_eq!(drafts.get(&key).unwrap().details(), json!({}));
        assert_eq!(drafts.text(&key), "$desk");
    }
    #[test]
    fn scratch_scope_and_clear_survive_an_older_clock() {
        let mut d = Drafts::default();
        let a = format!("scratch:{}", new_id());
        let b = format!("chat:{}", new_id());
        d.set(&a, " A\nB".into(), Some(Scratch::default()), 900);
        d.set(&b, "reply".into(), None, 100);
        assert_eq!(d.latest().unwrap().title(), "A");
        let mut stored = d.saved(0);
        assert_eq!(stored["drafts"][0]["key"], b);
        stored["drafts"][0]["images"] = json!(["not saved"]);
        let mut restored = Drafts::open(stored, 100).unwrap();
        assert!(!restored.saved(100).to_string().contains("images"));
        restored.set(&a, "".into(), None, 101);
        assert!(restored.latest().is_none());
        assert!(
            !restored
                .received(json!({"key":a,"updatedAt":901,"text":"obsolete"}))
                .unwrap()
        );
        let reopened = Drafts::open(restored.saved(102), 102).unwrap();
        assert_eq!(reopened.text(&a), "");
        assert_eq!(reopened.text(&b), "reply");
        assert!(reopened.saved(CLEARED_KEPT + 2000).get("cleared").is_none());
    }
    #[test]
    fn migrate_paths_with_slashes_without_merging_new_chats() {
        let sys = new_id();
        let env = new_id();
        let old = json!({"version":1,"drafts":[{"key":format!("folder:{sys}/{env}/{env}//home/me/src"),"text":"A","updatedAt":2},{"key":format!("computer:{sys}"),"text":"B","updatedAt":1}]});
        let drafts = Drafts::open(old, 3).unwrap();
        assert_eq!(drafts.scratches().count(), 2);
        let first = drafts.latest().unwrap();
        assert!(first.key.starts_with("scratch:"));
        assert_eq!(
            first
                .scratch
                .as_ref()
                .unwrap()
                .location
                .as_ref()
                .unwrap()
                .path,
            "/home/me/src"
        );
    }
}
