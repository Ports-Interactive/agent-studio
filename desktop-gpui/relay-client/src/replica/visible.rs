//! A page can supply the currently visible chat in full. Split that body
//! before merging or writing to IndexedDB. Only the exact accepted projection
//! can carry its work to the window, and only for this one delivery.
use super::*;
use std::sync::Weak;

/// An opaque in-memory identity for the downloaded base. Two downloads at
/// the same version, different viewers and replacement rows never compare
/// equal. Keeping a stamp cannot retain a conversation or any of its work.
pub struct DisplaySource {
    id: String,
    base: Weak<Value>,
}

impl DisplaySource {
    pub fn matches(&self, id: &str, other: &Self) -> bool {
        self.id == id && other.id == id && self.base.ptr_eq(&other.base)
    }
}

pub(super) struct Work {
    projection: Weak<Value>,
    full: Chat,
}

impl Work {
    pub(super) fn for_row(&self, row: &Chat) -> bool {
        std::ptr::eq(self.projection.as_ptr(), Arc::as_ptr(row))
    }
    pub(super) fn body(self) -> Chat {
        self.full
    }
}

impl Replica {
    /// An in-memory hint, never persisted, published or used to edit a row.
    pub fn viewing(&mut self, id: String) {
        self.visible = (self.light && verify_id(&id).is_ok()).then_some(id);
    }

    pub(super) fn display_source(&self, id: &str) -> Option<DisplaySource> {
        let base = self.rows.get(id)?.base.as_ref()?;
        Some(DisplaySource {
            id: id.to_owned(),
            base: Arc::downgrade(base),
        })
    }

    pub(super) fn page_request(&self, ids: &[String]) -> Value {
        let mut request = json!({"ids":ids,"light":self.light,"pages":self.pages});
        if let Some(id) = &self.visible
            && ids.contains(id)
        {
            request["full"] = json!([id]);
        }
        request
    }

    pub(super) fn project_received(&mut self, id: &str, full: Chat) -> Chat {
        if self.visible.as_deref() != Some(id) {
            return full;
        }
        let short = Arc::new(project(&full, self.pages));
        self.notices.work = Some(Work {
            projection: Arc::downgrade(&short),
            full,
        });
        short
    }
}

/// Avoid cloning discarded diffs, tool bodies and page sources. This is the
/// borrowed counterpart of light::light for an already validated wire chat.
fn project(chat: &Value, pages: bool) -> Value {
    fn messages(rows: &Value, pages: bool) -> Value {
        let Some(list) = rows.as_array() else {
            return rows.clone();
        };
        list.iter()
            .map(|m| {
                let Some(map) = m.as_object() else {
                    return m.clone();
                };
                Value::Object(
                    map.iter()
                        .filter(|(k, _)| light::keep_field(k, pages))
                        .map(|(key, val)| {
                            let field = if key == "blocks"
                                && let Some(list) = val.as_array()
                            {
                                Value::Array(
                                    list.iter()
                                        .filter(|b| b["type"] == "markdown")
                                        .cloned()
                                        .collect(),
                                )
                            } else {
                                val.clone()
                            };
                            (key.clone(), field)
                        })
                        .collect(),
                )
            })
            .collect()
    }
    let Some(fields) = chat.as_object() else {
        return chat.clone();
    };
    Value::Object(
        fields
            .iter()
            .map(|(k, v)| {
                let value = match k.as_str() {
                    "messages" => messages(v, pages),
                    "rewind" if v.is_object() => Value::Object(
                        v.as_object()
                            .unwrap()
                            .iter()
                            .map(|(key, field)| {
                                (
                                    key.clone(),
                                    if key == "removed" {
                                        messages(field, pages)
                                    } else {
                                        field.clone()
                                    },
                                )
                            })
                            .collect(),
                    ),
                    _ => v.clone(),
                };
                (k.clone(), value)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_page_and_a_light_read_have_the_same_checkpoint() {
        let message = json!({"id":"a","role":"assistant","blocks":[
            {"type":"reasoning","text":"step"},{"type":"markdown","text":"result"},
            {"type":"activity","tool":{"input":"files"}}],
            "fileChanges":{"edits":[1]},"artifacts":[{"source":"document"}],
            "laterSentFiles":[{"name":"sample"}]});
        let full =
            json!({"title":"title","messages":[message],"rewind":{"removed":[message],"at":30}});
        for pages in [false, true] {
            let mut expected = full.clone();
            light::light(&mut expected, None, pages);
            let mut visible = project(&full, pages);
            assert_eq!(visible, expected);
            light::restore(&mut visible, &full);
            assert_eq!(visible, full);
        }
        assert!(full["messages"][0]["fileChanges"].is_object());
    }

    #[test]
    fn a_local_replacement_even_with_identical_text_cannot_inherit_a_delivery() {
        let initial = Arc::new(json!({"id":"a"}));
        let work = Work {
            projection: Arc::downgrade(&initial),
            full: initial.clone(),
        };
        assert!(work.for_row(&initial.clone()));
        assert!(!work.for_row(&Arc::new(initial.as_ref().clone())));
    }
}
