//! Legacy Viewer copies can still name inline photos. Never replace the
//! only copy of their bytes with a reference until the relay acknowledges it.
use super::*;
use crate::images::{image_hash, image_type};
use base64::{
    Engine, alphabet,
    engine::{GeneralPurpose, GeneralPurposeConfig},
};
use std::{borrow::Cow, collections::HashMap};

// Browser atob and the 1.x schema accept any unused bits in the final byte.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true),
);

struct Content {
    kind: &'static str,
    hash: String,
    size: usize,
}
impl Content {
    fn inspect(data: &str) -> Result<Self> {
        let bytes = BASE64.decode(data).map_err(|_| Error::Integrity)?;
        Ok(Self {
            kind: image_type(&bytes).ok_or(Error::Integrity)?,
            hash: image_hash(&bytes),
            size: bytes.len(),
        })
    }
    fn check(&self, image: &Value) -> Result<()> {
        if image["mediaType"] != self.kind
            || image["name"].as_str().is_none_or(str::is_empty)
            || wire::id(image).is_err()
            || image.get("hash").is_some_and(|h| h != &self.hash)
            || image
                .get("bytes")
                .is_some_and(|n| n.as_u64() != Some(self.size as u64))
        {
            return Err(Error::Integrity);
        }
        Ok(())
    }
    fn reference(&self, image: &Value) -> Value {
        json!({"id": image["id"], "name": image["name"], "mediaType": self.kind,
            "hash": self.hash, "bytes": self.size})
    }
}
fn inline(chat: &Value) -> impl Iterator<Item = (&Value, &str)> {
    wire::array(&chat["messages"])
        .iter()
        .chain(wire::array(&chat["rewind"]["removed"]))
        .flat_map(|m| wire::array(&m["images"]))
        .filter_map(|image| image["data"].as_str().map(|data| (image, data)))
}
pub(super) fn present(chat: &Value) -> bool {
    inline(chat).next().is_some()
}

#[derive(Default)]
struct Pictures<'a>(HashMap<&'a str, Content>);
impl<'a> Pictures<'a> {
    fn add(&mut self, chat: &'a Value) -> Result<()> {
        for (image, data) in inline(chat) {
            match self.0.entry(data) {
                std::collections::hash_map::Entry::Occupied(held) => held.get().check(image)?,
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let content = Content::inspect(data)?;
                    content.check(image)?;
                    slot.insert(content);
                }
            }
        }
        Ok(())
    }
    fn replace(&self, chat: &mut Value) {
        let apply = |messages: &mut Value| {
            for message in messages.as_array_mut().into_iter().flatten() {
                let Some(images) = message.get_mut("images").and_then(Value::as_array_mut) else {
                    continue;
                };
                for image in images {
                    if let Some(content) = image["data"].as_str().and_then(|d| self.0.get(d)) {
                        *image = content.reference(image);
                    }
                }
            }
        };
        apply(&mut chat["messages"]);
        if let Some(removed) = chat.get_mut("rewind").and_then(|r| r.get_mut("removed")) {
            apply(removed);
        }
    }
    fn update(&self, copy: &mut Option<Chat>) -> bool {
        let Some(chat) = copy else { return false };
        if !inline(chat).any(|(_, data)| self.0.contains_key(data)) {
            return false;
        }
        self.replace(Arc::make_mut(chat));
        true
    }
    fn update_row(&self, row: &mut Row) -> (bool, bool) {
        let shared = matches!((&row.base, &row.local), (Some(a), Some(b)) if Arc::ptr_eq(a,b));
        let before = self.update(&mut row.base);
        if shared {
            if before {
                row.local = row.base.clone();
            }
            return (before, before);
        }
        let changed = self.update(&mut row.local);
        (before || changed, changed)
    }
    #[cfg(target_family = "wasm")]
    async fn confirmed(&mut self, relay: &Relay, known: &mut HashSet<String>) -> Result<()> {
        let sources: BTreeMap<_, _> = self
            .0
            .iter()
            .filter(|(_, value)| !known.contains(&value.hash))
            .map(|(data, value)| (value.hash.as_str(), *data))
            .collect();
        let hashes: Vec<_> = sources.keys().copied().collect();
        // This batches network requests, never the number of attachments.
        for batch in hashes.chunks(1000) {
            let missing = relay
                .missing_images(batch)
                .await?
                .into_iter()
                .collect::<HashSet<_>>();
            for &hash in batch {
                if missing.contains(hash) {
                    let bytes = BASE64.decode(sources[hash]).map_err(|_| Error::Integrity)?;
                    match relay.upload_image(hash, bytes).await {
                        Ok(()) => {}
                        Err(e) if e.session_ended() => return Err(e),
                        Err(_) => continue,
                    }
                }
                known.insert(hash.into());
            }
        }
        self.0.retain(|_, content| known.contains(&content.hash));
        Ok(())
    }
}

/// For the three-way check only. A legacy checkpoint and the current
/// relay can hold the same message with different image representations.
/// The accepted chat itself retains all inline bytes until after consent.
pub(super) fn comparable(chat: &Value) -> Result<Cow<'_, Value>> {
    if !present(chat) {
        return Ok(Cow::Borrowed(chat));
    }
    let mut images = Pictures::default();
    images.add(chat)?;
    let mut canonical = chat.clone();
    images.replace(&mut canonical);
    Ok(Cow::Owned(canonical))
}

#[cfg(target_family = "wasm")]
impl Replica {
    /// Called at load and when old data arrives. Ordinary revision polls
    /// examine only this set, never scan unaffected conversations.
    pub(super) async fn reference_photos(&mut self, relay: &Relay) -> Result<()> {
        if self.inline.is_empty() {
            return Ok(());
        }
        self.guard(relay)?;
        let rows: Vec<_> = self
            .inline
            .iter()
            .filter_map(|id| self.rows.get(id).map(|row| (id.clone(), row.clone())))
            .collect();
        let mut images = Pictures::default();
        let mut valid = BTreeSet::new();
        for (id, row) in &rows {
            if row
                .base
                .iter()
                .chain(row.local.iter())
                .all(|chat| images.add(chat).is_ok())
            {
                valid.insert(id.clone());
            }
        }
        images.confirmed(relay, &mut self.uploaded).await?;
        self.guard(relay)?;
        for id in valid {
            let Some(row) = self.rows.get_mut(&id) else {
                continue;
            };
            let (dirty, visible) = images.update_row(row);
            if dirty {
                if row.local == row.base {
                    row.local = row.base.clone();
                    self.changed.remove(&id);
                }
                self.unsaved.row(&id);
            }
            if visible {
                self.notices.changed.insert(id);
            }
        }
        // A refused photo remains inline in both copies, as in 1.x. Retry at
        // the next verified load instead of hammering the server while idle.
        self.inline.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn inline_image(body: &[u8]) -> Value {
        json!({
            "name":"image", "mediaType":image_type(body).unwrap(),
            "id":Uuid::new_v4().to_string(),"data": BASE64.encode(body)
        })
    }
    #[test]
    fn shared_checkpoint_and_removed_images_change_only_after_confirmation() {
        let payload = b"\x89PNG\r\n\x1a\nlegacy";
        let a = inline_image(payload);
        let b = inline_image(payload);
        let refused = inline_image(b"\xff\xd8\xfflegacy");
        let chat = Arc::new(json!({
            "messages":[{"images":[a,refused]}],
            "rewind":{"removed":[{"images":[b]}]}
        }));
        let mut row = Row {
            base: Some(chat.clone()),
            local: Some(chat.clone()),
            revision: Some(9),
        };
        let mut images = Pictures::default();
        assert_eq!(images.update_row(&mut row), (false, false));
        assert!(Arc::ptr_eq(row.base.as_ref().unwrap(), &chat));
        images.add(&chat).unwrap();
        images.add(&chat).unwrap();
        assert_eq!(images.0.len(), 2);
        images.0.retain(|_, entry| entry.kind == "image/png");
        assert_eq!(images.update_row(&mut row), (true, true));
        assert!(Arc::ptr_eq(
            row.base.as_ref().unwrap(),
            row.local.as_ref().unwrap()
        ));
        assert_eq!(row.revision, Some(9));
        let edited = row.local.unwrap();
        let visible = &edited["messages"][0]["images"];
        let removed = &edited["rewind"]["removed"][0]["images"][0];
        assert_eq!(visible[0]["id"], a["id"]);
        assert_eq!(removed["id"], b["id"]);
        assert_eq!(visible[0]["bytes"], payload.len());
        assert_eq!(removed["hash"], image_hash(payload));
        assert!(removed.get("data").is_none() && visible[0].get("data").is_none());
        assert_eq!(visible[1], refused);
        assert_eq!(chat["messages"][0]["images"][0], a);
        assert!(present(&edited));
    }
    #[test]
    fn unrelated_rows_avoid_copies_and_previously_edited_images_keep_their_names() {
        let no_images = json!({"messages":[{"blocks":[]}]});
        assert!(matches!(comparable(&no_images), Ok(Cow::Borrowed(_))));
        let item = inline_image(b"RIFF\x00\x00\x00\x00WEBPtest");
        let raw = json!({"messages":[{"images":[item]}]});
        let mut renamed = raw.clone();
        renamed["messages"][0]["images"][0]["name"] = "new".into();
        let mut row = Row {
            base: Some(Arc::new(raw.clone())),
            local: Some(Arc::new(renamed.clone())),
            revision: None,
        };
        let mut images = Pictures::default();
        images.add(&raw).unwrap();
        images.add(&renamed).unwrap();
        assert_eq!(images.update_row(&mut row), (true, true));
        assert_eq!(
            row.local.as_deref().unwrap(),
            comparable(&renamed).unwrap().as_ref()
        );
        assert_ne!(row.base, row.local);
        assert_eq!(images.update_row(&mut row), (false, false));
    }
    #[test]
    fn invalid_image_fields_never_count_as_a_confirmed_image() {
        for (key, value) in [
            ("id", json!("not-a-uuid")),
            ("name", json!("")),
            ("mediaType", json!("image/jpeg")),
            ("bytes", json!(1)),
            ("hash", json!("wrong")),
            ("data", json!("====")),
            ("data", json!("YWJj")),
        ] {
            let mut bad = inline_image(b"\x89PNG\r\n\x1a\nimage");
            bad[key] = value;
            let doc = json!({"messages":[{"images":[bad]}]});
            let mut images = Pictures::default();
            assert!(matches!(images.add(&doc), Err(Error::Integrity)));
            assert!(images.0.is_empty());
        }
    }
}
