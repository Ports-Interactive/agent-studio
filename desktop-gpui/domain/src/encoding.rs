//! Byte encoding for a profile writer. Jobs own their immutable snapshot and run
//! outside the UI thread. Keep serialized messages only during a streaming reply.
//! Comparing the weak references is safe across edits, allocator reuse and undo:
//! Arc::make_mut disassociates old weak pointers before allowing a mutation.
use crate::{Chat, Fields, Location, Message, Patch, Settings, new_id};
use serde::Serialize;
use serde_json::{
    to_writer,
    value::{RawValue, to_raw_value},
};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

struct Frozen {
    message: Weak<Message>,
    bytes: Box<RawValue>,
}
#[derive(Default)]
pub struct PatchWriter {
    live: HashMap<String, Vec<Frozen>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireChat<'a> {
    id: &'a str,
    settings: &'a Settings,
    title: &'a str,
    created_at: &'a str,
    updated_at: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: &'a Option<Location>,
    messages: Vec<&'a RawValue>,
    #[serde(flatten)]
    extra: &'a Fields,
}

fn write(buffer: &mut Vec<u8>, value: impl Serialize) -> Result<(), String> {
    to_writer(buffer, &value).map_err(|e| e.to_string())
}

impl PatchWriter {
    fn append(&mut self, buffer: &mut Vec<u8>, chat: &Chat) -> Result<(), String> {
        let running = chat.running().is_some();
        let Some(mut cache) = self
            .live
            .remove(&chat.id)
            .or_else(|| running.then(Vec::new))
        else {
            return write(buffer, chat);
        };
        let Chat {
            id,
            settings,
            title,
            created_at,
            updated_at,
            location,
            messages,
            extra,
        } = chat;
        cache.truncate(messages.len());
        for (index, message) in messages.iter().enumerate() {
            let current = Arc::downgrade(message);
            if cache
                .get(index)
                .is_some_and(|saved| saved.message.ptr_eq(&current))
            {
                continue;
            }
            let bytes = to_raw_value(message).map_err(|e| e.to_string())?;
            let item = Frozen {
                message: current,
                bytes,
            };
            if let Some(old) = cache.get_mut(index) {
                *old = item;
            } else {
                cache.push(item);
            }
        }
        let wire = WireChat {
            id,
            settings,
            title,
            created_at,
            updated_at,
            location,
            messages: cache.iter().map(|item| item.bytes.as_ref()).collect(),
            extra,
        };
        write(buffer, wire)?;
        if running {
            self.live.insert(id.clone(), cache);
        }
        Ok(())
    }
    /// A target size divides independent chats between requests. A single
    /// conversation is always written in full, whatever its serialized size.
    pub fn encode(
        &mut self,
        patch: &Patch,
        target: usize,
        mut send: impl FnMut(&'static str, Vec<u8>) -> Result<(), String>,
    ) -> Result<(), String> {
        const START: &[u8] = br#"{"upsert":["#;
        let mut body = START.to_vec();
        let mut staged = None;
        self.live.retain(|id, _| patch.order.contains(id));
        for chat in &patch.upsert {
            if body.len() > START.len() {
                if body.len() >= target {
                    let id = staged.get_or_insert_with(new_id);
                    body.extend_from_slice(br#"],"save":"#);
                    write(&mut body, id)?;
                    body.push(b'}');
                    send("stage_workspace_chats", body)?;
                    body = START.to_vec();
                } else {
                    body.push(b',');
                }
            }
            self.append(&mut body, chat)?;
        }
        body.extend_from_slice(br#"],"index":"#);
        write(&mut body, &patch.index)?;
        body.extend_from_slice(br#","order":"#);
        write(&mut body, &patch.order)?;
        if !patch.restore.is_empty() {
            body.extend_from_slice(br#","restore":"#);
            write(&mut body, &patch.restore)?;
        }
        if let Some(id) = staged {
            body.extend_from_slice(br#","staged":"#);
            write(&mut body, id)?;
        }
        body.push(b'}');
        send("save_workspace_patch", body)
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Chat, Patch, PatchWriter};
    use crate::{Location, Message, Role, Settings, Status};
    use serde_json::{Value, json};

    fn chat(text: &str) -> Arc<Chat> {
        let mut c = Chat::new(Settings::default(), Some(Location::default()), 5);
        c.title = "name \"}]}\\n".into();
        c.extra
            .insert("extension".into(), json!({"custom":[1,2,"🦦"]}));
        let mut message = Message::user(text.into(), 8);
        message
            .extra
            .insert("fileChanges".into(), json!([{"name":"keep\\nme"}]));
        c.messages.push(Arc::new(message));
        let mut answer = Message::user("answer".into(), 9);
        answer.role = Role::Assistant;
        answer.status = Status::Running;
        c.messages.push(Arc::new(answer));
        Arc::new(c)
    }
    fn rows(chats: &[Arc<Chat>]) -> Patch {
        Patch {
            revision: 9,
            index: Default::default(),
            observed: None,
            order: chats.iter().map(|c| c.id.clone()).collect(),
            removed: Vec::new(),
            upsert: chats.to_vec(),
            restore: Default::default(),
        }
    }
    fn check(writer: &mut PatchWriter, patch: &Patch) {
        let mut body = vec![];
        writer
            .encode(patch, usize::MAX, |command, bytes| {
                assert_eq!(command, "save_workspace_patch");
                body = bytes;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            patch.args()
        );
    }
    #[test]
    fn bridge_removals_are_not_part_of_the_disk_patch() {
        let mut writer = PatchWriter::default();
        let mut patch = rows(&[chat("first")]);
        let initial = patch.args();
        patch.removed.push(crate::new_id());
        assert_eq!(patch.args(), initial);
        check(&mut writer, &patch);
    }
    #[test]
    fn stream_cache_tracks_identity_and_finalization() {
        let mut writer = PatchWriter::default();
        let mut patch = rows(&[chat("quotes: \"\\\\\", emoji 🪵 and nul \u{0}")]);
        let id = patch.order[0].clone();
        check(&mut writer, &patch);
        let before = writer.live[&id][0].bytes.get().as_ptr();
        // Last strong owner may reuse an allocation unless the cache holds a weak pointer.
        let edit = |p: &mut Patch, i: usize, status: Status| {
            let c = Arc::make_mut(&mut p.upsert[0]);
            let m = Arc::make_mut(&mut c.messages[i]);
            m.extra.insert("new".into(), json!({"v":"value"}));
            m.status = status;
        };
        edit(&mut patch, 1, Status::Running);
        check(&mut writer, &patch);
        assert_eq!(before, writer.live[&id][0].bytes.get().as_ptr());
        edit(&mut patch, 0, Status::Complete);
        check(&mut writer, &patch);
        edit(&mut patch, 1, Status::Complete);
        check(&mut writer, &patch);
        assert!(writer.live.is_empty());
        check(&mut writer, &rows(&[]));
    }
    #[test]
    fn stage_whole_chats_in_order_and_leave_the_index_for_last() {
        let mut writer = PatchWriter::default();
        let mut patch = rows(&[chat(&"a".repeat(1048576)), chat("second"), chat("third")]);
        patch
            .restore
            .insert(patch.order[1].clone(), Arc::new(vec!["held".into()]));
        let mut responses = vec![];
        writer
            .encode(&patch, 1, |name, body| {
                responses.push((name, serde_json::from_slice::<Value>(&body).unwrap()));
                Ok(())
            })
            .unwrap();
        assert_eq!(responses.len(), 3);
        let final_id = responses[2].1["staged"].as_str().unwrap();
        for (i, (name, body)) in responses.iter().enumerate() {
            assert_eq!(body["upsert"], json!([patch.upsert[i]]));
            if i == 2 {
                assert_eq!(*name, "save_workspace_patch");
                assert_eq!(body["order"], json!(patch.order));
                assert_eq!(body["restore"], json!(patch.restore));
            } else {
                assert_eq!(*name, "stage_workspace_chats");
                assert_eq!(body["save"], final_id);
                assert!(body.get("index").is_none());
            }
        }
        let mut count = 0;
        assert!(
            writer
                .encode(&patch, 1, |_, _| {
                    count += 1;
                    Err("no space".into())
                })
                .is_err()
        );
        assert_eq!(count, 1);
        check(&mut writer, &patch);
        check(&mut writer, &rows(&[]));
        assert!(writer.live.is_empty());
    }
}
