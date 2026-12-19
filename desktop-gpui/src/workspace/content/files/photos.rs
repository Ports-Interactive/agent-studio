//! Retained image bytes belong to visible tiles. A layout pass may construct
//! many more tiles than the user sees, particularly in one very long answer.
use super::*;
use crate::history::{DecodedPicture, decode_picture};

#[derive(Clone, Hash, Eq, PartialEq)]
struct Picture {
    source: Rc<Source>,
    slot: usize,
    index: usize,
    kind: String,
    bytes: u64,
}

impl Picture {
    fn new(tile: &Tile) -> Self {
        Self {
            source: tile.source.clone(),
            slot: tile.slot,
            index: tile.file.index,
            kind: tile.file.media_type.clone(),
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

enum State {
    Reading(String),
    Failed(String),
    Ready(DecodedPicture),
}

#[derive(Default)]
pub(in crate::workspace::content) struct Photos {
    painted: HashSet<Picture>,
    slots: HashMap<Picture, State>,
    reads: u64,
}

impl Photos {
    fn waiting(&self, key: &Picture, ticket: &str) -> bool {
        matches!(self.slots.get(key), Some(State::Reading(id)) if id == ticket)
    }

    fn finish(&mut self, cx: &mut App, probe: Option<&mut Value>) -> Vec<(Picture, String)> {
        let mut reads = Vec::new();
        for (_, state) in self.slots.extract_if(|key, _| !self.painted.contains(key)) {
            if let State::Ready((image, _)) = state {
                image.release_asset(cx);
            }
        }
        for key in self.painted.drain() {
            if let std::collections::hash_map::Entry::Vacant(slot) = self.slots.entry(key) {
                let ticket = new_id();
                reads.push((slot.key().clone(), ticket.clone()));
                slot.insert(State::Reading(ticket));
                self.reads += 1;
            }
        }
        if let Some(report) = probe {
            let entries = &self.slots;
            report["viewer"]["pictures"] = json!({
                "visible":entries.len(), "requests":self.reads,
                "loaded":entries.values().filter(|s| matches!(s,State::Ready(_))).count(),
                "errors":entries.values().filter(|s| matches!(s,State::Failed(_))).count(),
                "tiles":entries.keys().map(|k| k.source.control(k.slot)).collect::<Vec<_>>(),
            });
        }
        reads
    }
}

#[cfg(target_family = "wasm")]
impl Viewers {
    pub(in crate::workspace) fn clear_photos(&mut self, cx: &mut App) {
        let mut photos = self.photos.borrow_mut();
        photos.painted.clear();
        photos.finish(cx, None);
    }
}

impl Studio {
    pub(in crate::workspace) fn photo_frame(
        &self,
        cx: &Context<Self>,
    ) -> impl FnOnce(&mut Window, &mut App, Option<&mut Value>) + use<> {
        let entity = cx.weak_entity();
        let photos = self.ws().content.photos.clone();
        move |window, cx, probe| {
            let reads = photos.borrow_mut().finish(cx, probe);
            if !reads.is_empty() {
                window.defer(cx, move |w, cx| {
                    let _ = entity.update(cx, |s, cx| {
                        for (key, ticket) in reads {
                            s.load_photo(key, ticket, w, cx);
                        }
                    });
                });
            }
        }
    }

    fn photo_waiting(&self, key: &Picture, ticket: &str) -> bool {
        self.ws().content.photos.borrow().waiting(key, ticket) && key.current(self.ws())
    }

    fn load_photo(&mut self, key: Picture, ticket: String, w: &mut Window, cx: &mut Context<Self>) {
        if !self.photo_waiting(&key, &ticket) {
            return;
        }
        let src = &key.source;
        let mut args = json!({"runId":src.run,"toolId":src.tool,"index":key.index});
        if !self.ws().local(&src.connection) {
            args["connectionId"] = json!(src.connection);
        }
        self.request(
            "read_tool_output_image",
            args,
            w,
            cx,
            move |s, reply, _, cx| {
                if !s.photo_waiting(&key, &ticket) {
                    return;
                }
                let bytes = key.bytes;
                let kind = key.kind.clone();
                cx.spawn(async move |weak, app| {
                    let result = app
                        .background_executor()
                        .spawn(async move {
                            let record = reply?;
                            if record["bytes"] != bytes {
                                return Err("The file has changed.".to_string());
                            }
                            decode_picture(&record, &kind)
                        })
                        .await;
                    let _ = weak.update(app, |s, cx| {
                        if !s.photo_waiting(&key, &ticket) {
                            return;
                        }
                        // A retained read can finish during the send glide or
                        // a touch gesture. Reader::settle already preserves an
                        // existing anchor through late changes in geometry.
                        let state = match result {
                            Ok((image, dimensions)) => {
                                image.claim_asset(cx);
                                State::Ready((image, dimensions))
                            }
                            Err(e) => State::Failed(e),
                        };
                        s.ws().content.photos.borrow_mut().slots.insert(key, state);
                        cx.notify();
                    });
                })
                .detach();
            },
        );
    }

    pub(super) fn single_picture(&self, tile: &Tile, cx: &Context<Self>) -> Div {
        let dimensions = tile
            .file
            .width
            .zip(tile.file.height)
            .filter(|(w, h)| *w > 0 && *h > 0)
            .or_else(|| {
                match self
                    .ws()
                    .content
                    .photos
                    .borrow()
                    .slots
                    .get(&Picture::new(tile))
                {
                    Some(State::Ready((_, size))) => Some(*size),
                    _ => None,
                }
            });
        let (w, h) = dimensions.unwrap_or((160, 120));
        let aspect = w as f32 / h as f32;
        let width = if w < 64 && h < 64 { 64. } else { w as f32 };
        col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .items_start()
            .child(
                div()
                    .w_full()
                    .max_w(zoom_px(width.min(320. * aspect)))
                    .child(self.inline_picture(tile, aspect, cx)),
            )
            .child(label(tile.label(), 11., palette().muted))
    }

    pub(super) fn inline_picture(&self, tile: &Tile, aspect: f32, cx: &Context<Self>) -> Div {
        let p = palette();
        let photos = self.ws().content.photos.clone();
        let key = Picture::new(tile);
        let source = tile.source.clone();
        let slot = tile.slot;
        let name = format!("{} · {}", tile.file.name, tile.label());
        let contents = match photos.borrow().slots.get(&key) {
            Some(State::Ready((pic, _))) => img(pic.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .with_fallback(|| icon("circle-alert", 18., palette().orange).into_any_element())
                .into_any_element(),
            Some(State::Failed(error)) => {
                let problem = error.clone();
                let retry = key.clone();
                self.action(
                    format!("retry-{}", source.control(slot)),
                    "Retry",
                    cx,
                    move |s, _, _| {
                        s.ws().content.photos.borrow_mut().slots.remove(&retry);
                    },
                )
                .min_w_0()
                .gap(zoom_px(4.))
                .p(zoom_px(4.))
                .child(icon("rotate-cw", 14., p.sub))
                .child(label("Retry", 11., p.sub).min_w_0().truncate())
                .tooltip(move |w, cx| Tooltip::new(problem.clone()).build(w, cx))
                .into_any_element()
            }
            _ => spinning(self.motion, p.muted).into_any_element(),
        };
        let button = self
            .action_base(
                source.control(slot),
                format!("Open image {name}"),
                cx,
                move |s, w, cx| source.open(s, slot, w, cx),
            )
            .absolute()
            .inset_0()
            .overflow_hidden()
            .items_center()
            .justify_center()
            .bg(rgb(p.layer))
            .rounded(radius(6.))
            .border_1()
            .border_color(rgb(p.line))
            .hover(|d| d.border_color(rgba(token_rgba("border-hover"))))
            .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
            .child(contents);
        div()
            .w_full()
            .min_w_0()
            .flex_none()
            .aspect_ratio(aspect)
            .relative()
            .child(button)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let mask = w.content_mask().bounds.intersect(&w.fully_visible_bounds());
                        let size = bounds.intersect(&mask).size;
                        if size.width > px(0.) && size.height > px(0.) {
                            photos.borrow_mut().painted.insert(key);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}
