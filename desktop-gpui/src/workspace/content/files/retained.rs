//! Retained file bytes belong to visible cards. A layout pass may construct
//! many more tiles than the user sees, particularly in one very long answer.
use super::*;
use crate::history::{DecodedPicture, decode_picture};
mod documents;
mod photos;
mod pixels;
use pixels::Stamps;
mod table;
use table::Table;

#[derive(Clone, Hash, Eq, PartialEq)]
struct Item {
    source: Rc<Source>,
    slot: usize,
    index: usize,
    kind: String,
    preview: Kind,
    bytes: u64,
}

impl Item {
    fn new(tile: &Tile) -> Self {
        Self {
            source: tile.source.clone(),
            slot: tile.slot,
            index: tile.file.index,
            kind: tile.file.media_type.clone(),
            preview: tile.file.kind(),
            bytes: tile.file.bytes,
        }
    }
    fn current(&self, ws: &Workspace) -> bool {
        self.source.locate(ws).is_some_and(|group| {
            let file = &group["files"][self.slot];
            file["index"] == self.index
                && file["mediaType"] == self.kind
                && file["bytes"] == self.bytes
        })
    }
}

impl Item {
    fn method(&self, args: &mut Value) -> &'static str {
        match self.preview {
            Kind::Document => {
                // Only the card reads a head. Opening it asks for the whole document.
                args["head"] = json!(16 * 1024);
                "read_tool_output_document"
            }
            Kind::Table => {
                // The same page size as KeptTable. A sheet in the viewer
                // reads every subsequent page as it comes into view.
                args["sheet"] = json!(0);
                args["start"] = json!(0);
                args["count"] = json!(200);
                "read_tool_output_table"
            }
            _ => "read_tool_output_image",
        }
    }
}

enum Arrival {
    Picture(DecodedPicture),
    Pixelated(Stamps),
    Document(String),
    Table(Box<Table>),
}

impl Arrival {
    fn decode(kind: Kind, media_type: &str, bytes: u64, mut record: Value) -> Result<Self, String> {
        if kind == Kind::Table {
            return Table::read(record).map(Box::new).map(Self::Table);
        }
        if record["bytes"] != bytes {
            return Err("The file has changed.".into());
        }
        if kind == Kind::Document {
            if record["complete"].is_boolean()
                && let Value::String(text) = record["text"].take()
            {
                return Ok(Self::Document(text));
            }
            return Err("This document could not be read.".into());
        }
        let picture = decode_picture(&record, media_type)?;
        Ok(match Stamps::read(&picture) {
            Some(pixels) => Self::Pixelated(pixels),
            None => Self::Picture(picture),
        })
    }
}

enum State {
    Reading(String),
    Failed(String),
    Ready(DecodedPicture),
    Pixelated(Stamps),
    Document(String),
    Table(Box<Table>, ScrollHandle),
}

#[derive(Default)]
pub(in crate::workspace::content) struct Previews {
    painted: HashSet<Item>,
    slots: HashMap<Item, State>,
    reads: u64,
    card_reads: u64,
    heights: HashMap<Item, Pixels>,
}

impl Previews {
    pub(in crate::workspace::content) fn forget(&mut self, chat: &str) {
        self.heights.retain(|key, _| key.source.chat != chat);
    }

    fn waiting(&self, key: &Item, ticket: &str) -> bool {
        matches!(self.slots.get(key), Some(State::Reading(id)) if id == ticket)
    }

    fn finish(&mut self, cx: &mut App, probe: Option<&mut Value>) -> Vec<(Item, String)> {
        let mut reads = Vec::new();
        for (_, state) in self.slots.extract_if(|key, _| !self.painted.contains(key)) {
            if let State::Ready((image, _)) = state {
                image.release_asset(cx);
            }
        }
        for key in self.painted.drain() {
            if let std::collections::hash_map::Entry::Vacant(slot) = self.slots.entry(key) {
                if slot.key().preview == Kind::Image {
                    self.reads += 1;
                } else {
                    self.card_reads += 1;
                }
                let ticket = new_id();
                reads.push((slot.key().clone(), ticket.clone()));
                slot.insert(State::Reading(ticket));
            }
        }
        if let Some(report) = probe {
            for (name, images, count) in [
                ("pictures", true, self.reads),
                ("previews", false, self.card_reads),
            ] {
                let entries: Vec<_> = self
                    .slots
                    .iter()
                    .filter(|(k, _)| (k.preview == Kind::Image) == images)
                    .collect();
                report["viewer"][name] = json!({
                    "visible":entries.len(),"requests":count,
                    "loaded":entries.iter().filter(|(_,s)| matches!(s,State::Ready(_)|State::Pixelated(_)|State::Document(_)|State::Table(..))).count(),
                    "errors":entries.iter().filter(|(_,s)| matches!(s,State::Failed(_))).count(),
                    "tiles":entries.iter().map(|(k,_)| k.source.control(k.slot)).collect::<Vec<_>>()
                });
            }
        }
        reads
    }
}

#[cfg(target_family = "wasm")]
impl Viewers {
    pub(in crate::workspace) fn clear_previews(&mut self, cx: &mut App) {
        let mut previews = self.previews.borrow_mut();
        previews.painted.clear();
        previews.finish(cx, None);
    }
}

impl Studio {
    pub(in crate::workspace) fn preview_frame(
        &self,
        cx: &Context<Self>,
    ) -> impl FnOnce(&mut Window, &mut App, Option<&mut Value>) + use<> {
        let entity = cx.weak_entity();
        let previews = self.ws().content.previews.clone();
        move |window, cx, probe| {
            let reads = previews.borrow_mut().finish(cx, probe);
            if !reads.is_empty() {
                window.defer(cx, move |w, cx| {
                    let _ = entity.update(cx, |s, cx| {
                        for (key, ticket) in reads {
                            s.load_preview(key, ticket, w, cx);
                        }
                    });
                });
            }
        }
    }

    fn preview_waiting(&self, key: &Item, ticket: &str) -> bool {
        self.ws().content.previews.borrow().waiting(key, ticket) && key.current(self.ws())
    }

    fn load_preview(&mut self, key: Item, ticket: String, w: &mut Window, cx: &mut Context<Self>) {
        if !self.preview_waiting(&key, &ticket) {
            return;
        }
        let src = &key.source;
        let mut args = json!({"runId":src.run,"toolId":src.tool,"index":key.index});
        if !self.ws().local(&src.connection) {
            args["connectionId"] = json!(src.connection);
        }
        let method = key.method(&mut args);
        self.request(method, args, w, cx, move |s, reply, _, cx| {
            if !s.preview_waiting(&key, &ticket) {
                return;
            }
            let bytes = key.bytes;
            let kind = key.kind.clone();
            let preview = key.preview;
            cx.spawn(async move |weak, app| {
                let result = app
                    .background_executor()
                    .spawn(async move { Arrival::decode(preview, &kind, bytes, reply?) })
                    .await;
                let _ = weak.update(app, |s, cx| {
                    if !s.preview_waiting(&key, &ticket) {
                        return;
                    }
                    // A retained read can finish during the send glide or
                    // a touch gesture. Reader::settle already preserves an
                    // existing anchor through late changes in geometry.
                    let state = match result {
                        Ok(Arrival::Pixelated(pixels)) => State::Pixelated(pixels),
                        Ok(Arrival::Picture((image, dimensions))) => {
                            image.claim_asset(cx);
                            State::Ready((image, dimensions))
                        }
                        Ok(Arrival::Table(table)) => State::Table(table, ScrollHandle::new()),
                        Ok(Arrival::Document(text)) => State::Document(text),
                        Err(e) => State::Failed(e),
                    };
                    s.ws()
                        .content
                        .previews
                        .borrow_mut()
                        .slots
                        .insert(key, state);
                    cx.notify();
                });
            })
            .detach();
        });
    }
}

fn watch(key: Item, previews: Rc<RefCell<Previews>>, measured: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            if measured && bounds.size.height > px(0.) {
                previews
                    .borrow_mut()
                    .heights
                    .insert(key.clone(), bounds.size.height);
            }
            let mask = w.content_mask().bounds.intersect(&w.fully_visible_bounds());
            let size = bounds.intersect(&mask).size;
            if size.width > px(0.) && size.height > px(0.) {
                previews.borrow_mut().painted.insert(key);
            }
        },
    )
    .absolute()
    .inset_0()
}
