//! Storage-only envelopes for the opaque workflow body. The relay and
//! desktop both use ordinary 1.x JSON, including conflict responses.
use super::{ReadDoc, ReadResult, WorkflowDoc, WorkflowEvent, WriteResponse, Written};
use crate::tree;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

// A corrupt header may be rejected *after* the payload was read. Hold
// the tree in a guard until the complete envelope is known to be valid.
struct Payload(Value);
impl<'de> Deserialize<'de> for Payload {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        tree::raw(de).map(Self)
    }
}
impl Drop for Payload {
    fn drop(&mut self) {
        tree::discard(self.0.take());
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    id: String,
    kind: String,
    revision: u64,
    updated_at: String,
    body: Payload,
    #[cfg(not(target_family = "wasm"))]
    pub(super) changed_at: Option<u64>,
    pub(super) seq: Option<u64>,
}
impl Record {
    pub(super) fn document(mut self) -> WorkflowDoc {
        WorkflowDoc {
            id: self.id,
            kind: self.kind,
            revision: self.revision,
            updated_at: self.updated_at,
            body: self.body.0.take(),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Read {
    revision: u64,
    now: u64,
    docs: Vec<Record>,
    events: BTreeMap<String, Vec<WorkflowEvent>>,
}
impl Read {
    pub(super) fn decode(self) -> Result<ReadResult, String> {
        let docs = self
            .docs
            .into_iter()
            .map(|record| {
                let seq = record.seq.ok_or("Missing workflow sequence.")?;
                Ok(ReadDoc {
                    doc: record.document(),
                    seq,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(ReadResult {
            revision: self.revision,
            now: self.now,
            docs,
            events: self.events,
        })
    }
}

#[derive(Deserialize)]
pub(super) struct Write {
    ok: bool,
    revision: Option<u64>,
    doc: Option<Written>,
    seq: Option<u64>,
    current: Option<Record>,
}
impl TryFrom<Write> for WriteResponse {
    type Error = &'static str;
    fn try_from(response: Write) -> Result<Self, Self::Error> {
        if !response.ok {
            return Ok(Self::Conflict {
                ok: false,
                current: response.current.map(Record::document),
            });
        }
        match (response.revision, response.doc, response.seq) {
            (Some(revision), Some(doc), Some(seq)) => Ok(Self::Written {
                ok: true,
                revision,
                doc,
                seq,
            }),
            _ => Err("Invalid workflow write response."),
        }
    }
}

#[cfg(not(target_family = "wasm"))]
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Snapshot<'a> {
    id: &'a str,
    kind: &'a str,
    revision: u64,
    updated_at: &'a str,
    body: tree::Body<'a>,
    changed_at: u64,
    seq: u64,
}
#[cfg(not(target_family = "wasm"))]
impl<'a> Snapshot<'a> {
    pub(super) fn new(doc: &'a WorkflowDoc, changed_at: u64, seq: u64) -> Self {
        Self {
            id: &doc.id,
            kind: &doc.kind,
            revision: doc.revision,
            updated_at: &doc.updated_at,
            body: tree::Body(&doc.body),
            changed_at,
            seq,
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::{Read, Record, Snapshot, WriteResponse};
    use crate::store::{PutResult, wire_equal};

    #[test]
    fn projections_and_conflicts_keep_opaque_descendants_across_saved_files() {
        let id = "51251ffb-69f9-4503-95bb-bdeae8e94e8f";
        let branch = format!("{}true{}", "[".repeat(12_000), "]".repeat(12_000));
        let record = format!(
            r#"{{"id":"{id}","kind":"run","revision":7,"updatedAt":"2000-01-01T00:00:00Z","seq":9,"body":{{"output":{branch}}}}}"#
        );
        let json = format!(r#"{{"revision":8,"now":100,"docs":[{record}],"events":{{}}}}"#);
        let read = serde_json::from_str::<Read>(&json)
            .unwrap()
            .decode()
            .unwrap();
        let current = read.docs[0].doc.clone();
        assert!(current.valid());
        assert_eq!(crate::WorkflowDoc::from_json(&record).unwrap(), current);
        for invalid in [
            record.replace("true]", "true,]"),
            record.replace(id, "incorrect"),
            record.replace("\"kind\":", "\"kind\":\"run\",\"kind\":"),
            record.replace("\"revision\":7,", ""),
            format!("{record}[]"),
            record[..record.len() - 1].to_string(),
        ] {
            assert!(crate::WorkflowDoc::from_json(&invalid).is_err());
        }
        assert!(
            serde_json::from_str::<Record>(&record.replace("\"kind\":", "\"missingField\":"))
                .is_err()
        );
        assert_eq!(read.docs[0].seq, 9);
        let file = serde_json::to_string(&Snapshot::new(&current, 8, 9)).unwrap();
        let loaded: Record = serde_json::from_str(&file).unwrap();
        assert_eq!(loaded.changed_at, Some(8));
        assert!(wire_equal(&loaded.document().body, &current.body));
        let conflict = format!(r#"{{"ok":false,"current":{record}}}"#);
        let response: WriteResponse = serde_json::from_str(&conflict).unwrap();
        let PutResult::Conflict(Some(winner)) = response.checked(id).unwrap() else {
            panic!("expected current run")
        };
        assert!(wire_equal(&winner.body, &current.body));
        let mut changed = winner.clone();
        crate::tree::discard(changed.body["output"][0][0][0].take());
        assert!(!wire_equal(&winner.body, &changed.body));
    }
}
