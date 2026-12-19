//! Native navigation owns the order across groups. Each sandbox receives
//! metadata for one group with its offset, never the other hosts' records.
use super::*;

struct Stop {
    source: Source,
    first: usize,
    width: usize,
    separate: bool,
}

#[derive(Clone)]
pub(in crate::workspace::content) struct Cursor {
    stops: Rc<[Stop]>,
    total: usize,
    at: usize,
    single: Option<usize>,
}

impl Cursor {
    fn step(mut self, forward: bool) -> Option<(Self, usize)> {
        if let Some(slot) = self.single {
            let next = if forward {
                slot.checked_add(1)
            } else {
                slot.checked_sub(1)
            };
            if let Some(index) = next.filter(|index| *index < self.stops[self.at].width) {
                return Some((self, index));
            }
        }
        self.at = if forward {
            self.at.checked_add(1)?
        } else {
            self.at.checked_sub(1)?
        };
        let next = self.stops.get(self.at)?;
        let index = if forward { 0 } else { next.width - 1 };
        Some((self, index))
    }

    fn show(mut self, studio: &mut Studio, slot: usize, w: &mut Window, cx: &mut Context<Studio>) {
        let entry = &self.stops[self.at];
        let source = &entry.source;
        let Some(group) = source.locate(studio.ws()) else {
            studio.warn("The file has changed.", cx);
            return;
        };
        // A player has its own instance even in a mixed delivery. The server
        // identifies its bytes by file.index, independently of this array slot.
        // Ordinary galleries still navigate in one viewer without remounts.
        if slot >= entry.width {
            studio.warn("The file has changed.", cx);
            return;
        }
        self.single = entry.separate.then_some(slot);
        let data = if group["compare"] == true {
            Content::compare(&source.environment, group.clone())
        } else if entry.separate {
            Content::files(
                &source.environment,
                json!({
                    "runId":source.run, "toolId":source.tool, "files":[&group["files"][slot]],
                    "caption":group.get("caption"),
                }),
                0,
            )
        } else {
            Content::files(&source.environment, group.clone(), slot)
        }
        .and_then(|data| data.in_sequence(entry.first + self.single.unwrap_or(0), self.total));
        let data = match data {
            Ok(data) => data,
            Err(e) => {
                studio.warn(e, cx);
                return;
            }
        };
        let media = data
            .can_embed()
            .then(|| Media::new(Rc::new(source.clone()), slot));
        let key = media.as_ref().map(Media::key).unwrap_or_else(|| {
            Key::new(
                &source.chat,
                format!("{}:files:{}", source.message, source.id),
            )
        });
        let title = group["files"][slot]["name"]
            .as_str()
            .unwrap_or("File")
            .to_owned();
        studio.show_document(
            Rc::new(Document {
                key: key.clone(),
                title,
                connection: source.connection.clone(),
                data,
                page: None,
                edition: None,
                location: None,
                media,
            }),
            true,
            w,
            cx,
        );
        if let Some(pane) = studio
            .ws_mut()
            .content
            .modal
            .as_mut()
            .filter(|pane| pane.doc.key == key)
        {
            pane.files = Some(self);
        }
    }
}

struct Placement {
    at: usize,
    message: String,
    field: &'static str,
    offset: usize,
    group: String,
    revision: u64,
    width: usize,
    separate: bool,
}

fn ordered(rows: Vec<(usize, Arc<Message>)>) -> Vec<Placement> {
    let mut items = Vec::new();
    for (at, message) in rows {
        for (field, offset) in crate::history::file_placements(&message) {
            let group = &message.list(field)[offset];
            let Some(files) = group["files"].as_array().filter(|v| !v.is_empty()) else {
                continue;
            };
            let width = if group["compare"] == true {
                1
            } else {
                files.len()
            };
            let separate = group["compare"] != true
                && files.iter().any(|raw| {
                    File::deserialize(raw).is_ok_and(|item| {
                        matches!(item.kind(), Kind::Model | Kind::Video | Kind::Audio)
                    })
                });
            items.push(Placement {
                separate,
                at,
                message: message.id.clone(),
                field,
                offset,
                group: group["id"].as_str().unwrap_or_default().to_owned(),
                revision: group["revision"].as_u64().unwrap_or_default(),
                width,
            });
        }
    }
    items
}

impl Source {
    fn sequence(&self, ws: &Workspace, ordered: Vec<Placement>) -> Option<Cursor> {
        let chat = ws.store.get(&self.chat)?;
        let mut stops = Vec::with_capacity(ordered.len());
        let mut current = None;
        let mut total = 0;
        for item in ordered {
            let Some(source) = Source::read(ws, chat, item.at, item.field, item.offset) else {
                continue;
            };
            if source.message != item.message
                || source.id != item.group
                || source.revision != item.revision
            {
                continue;
            }
            if &source == self {
                current = Some(stops.len());
            }
            stops.push(Stop {
                source,
                first: total,
                width: item.width,
                separate: item.separate,
            });
            total += item.width;
        }
        Some(Cursor {
            stops: stops.into(),
            total,
            at: current?,
            single: None,
        })
    }

    pub(super) fn open(
        &self,
        studio: &mut Studio,
        slot: usize,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        let Some(chat) = studio.ws().store.get(&self.chat) else {
            return;
        };
        let rows: Vec<_> = chat
            .messages
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                m.role == domain::Role::Assistant
                    && ["sentFiles", "extraSentFiles", "laterSentFiles"]
                        .into_iter()
                        .any(|f| !m.list(f).is_empty())
            })
            .map(|(i, m)| (i, m.clone()))
            .collect();
        let ticket = new_id();
        studio
            .ws_mut()
            .content
            .pending
            .insert(self.chat.clone(), ticket.clone());
        let original = self.clone();
        cx.spawn_in(w, async move |weak, app| {
            let records = app
                .background_executor()
                .spawn(async move { ordered(rows) })
                .await;
            let _ = weak.update_in(app, |s, w, cx| {
                if s.ws().content.pending.get(&original.chat) != Some(&ticket) {
                    return;
                }
                s.ws_mut().content.pending.remove(&original.chat);
                if s.ws().page != Page::Chats {
                    return;
                }
                if let Some(cursor) = original.sequence(s.ws(), records) {
                    cursor.show(s, slot, w, cx);
                } else {
                    s.warn("The file has changed.", cx);
                }
            });
        })
        .detach();
    }
}

impl Studio {
    pub(in crate::workspace::content) fn adjacent_group(
        &mut self,
        key: &Key,
        forward: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cursor) = self
            .ws()
            .content
            .modal
            .as_ref()
            .filter(|pane| &pane.doc.key == key && self.ws().active == key.chat)
            .and_then(|pane| pane.files.clone())
        else {
            return;
        };
        if let Some((next, slot)) = cursor.step(forward) {
            next.show(self, slot, w, cx);
        }
    }
}
