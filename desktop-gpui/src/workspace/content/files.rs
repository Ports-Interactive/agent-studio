//! Inline deliveries keep a locator into the current message. Never clone a
//! group on every frame or route a retained read through today's account.
use super::*;
use domain::gallery::{Aspect, rows};
use serde::Deserialize as _;
use studio_surfaces::{File, Kind};

mod photos;

pub(super) use photos::Photos;

#[derive(Hash, PartialEq, Eq)]
struct Source {
    instance: String,
    chat: String,
    at: usize,
    message: String,
    field: &'static str,
    offset: usize,
    id: String,
    revision: u64,
    connection: String,
    environment: String,
    run: String,
    tool: String,
}

impl Source {
    fn locate<'a>(&self, ws: &'a Workspace) -> Option<&'a Value> {
        if ws.instance != self.instance
            || !ws.ready
            || ws
                .store
                .meta
                .fleet
                .connection(&self.connection)?
                .environment_id
                != self.environment
        {
            return None;
        }
        let chat = ws.store.get(&self.chat)?;
        let message = chat.messages.get(self.at)?;
        if message.id != self.message || cards::owner(chat, message) != self.connection {
            return None;
        }
        let record = message.list(self.field).get(self.offset)?;
        (record["id"] == self.id
            && record["revision"] == self.revision
            && record["runId"] == self.run
            && record["toolId"] == self.tool)
            .then_some(record)
    }

    fn read(
        ws: &Workspace,
        chat: &Conversation,
        at: usize,
        field: &'static str,
        offset: usize,
    ) -> Option<Self> {
        let message = chat.messages.get(at)?;
        let record = message.list(field).get(offset)?;
        let connection = cards::owner(chat, message);
        let environment = ws
            .store
            .meta
            .fleet
            .connection(connection)?
            .environment_id
            .clone();
        let run = record["runId"].as_str()?;
        let tool = record["toolId"].as_str()?;
        if !studio_surfaces::Group::valid_source(run, tool) || environment.is_empty() {
            return None;
        }
        Some(Self {
            instance: ws.instance.clone(),
            chat: chat.id.clone(),
            at,
            message: message.id.clone(),
            field,
            offset,
            id: record["id"].as_str()?.to_owned(),
            revision: record["revision"].as_u64()?,
            connection: connection.to_owned(),
            environment,
            run: run.to_owned(),
            tool: tool.to_owned(),
        })
    }

    fn control(&self, slot: usize) -> String {
        format!("open-files-{}-{}-{slot}", self.message, self.id)
    }

    fn open(&self, studio: &mut Studio, slot: usize, w: &mut Window, cx: &mut Context<Studio>) {
        let Some(group) = self.locate(studio.ws()) else {
            studio.warn("The file has changed.", cx);
            return;
        };
        let data = if group["compare"] == true {
            Content::compare(&self.environment, group.clone())
        } else {
            Content::files(&self.environment, group.clone(), slot)
        };
        match data {
            Ok(data) => {
                let key = Key::new(&self.chat, format!("{}:files:{}", self.message, self.id));
                let title = group["files"][slot]["name"]
                    .as_str()
                    .unwrap_or("File")
                    .to_owned();
                studio.show_document(
                    Rc::new(Document {
                        key,
                        title,
                        connection: self.connection.clone(),
                        data,
                        page: None,
                        location: None,
                    }),
                    true,
                    w,
                    cx,
                );
            }
            Err(e) => studio.warn(e, cx),
        }
    }
}

struct Tile {
    file: File,
    slot: usize,
    source: Rc<Source>,
    caption: Option<String>,
}

impl Tile {
    fn aspect(&self) -> Aspect {
        Aspect::new(self.file.width, self.file.height)
    }
    fn label(&self) -> String {
        let bytes = crate::history::file_size(self.file.bytes);
        match (self.file.width, self.file.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => format!("{w} × {h} · {bytes}"),
            _ => bytes,
        }
    }
}

pub(super) fn lone(message: &Message, field: &str, offset: usize) -> bool {
    if !matches!(field, "sentFiles" | "extraSentFiles" | "laterSentFiles") {
        return false;
    }
    let record = &message.list(field)[offset];
    record["compare"] != true
        && record["files"].as_array().is_some_and(|list| {
            list.len() == 1 && File::deserialize(&list[0]).is_ok_and(|f| f.kind() == Kind::Image)
        })
}

impl Studio {
    pub(super) fn file_cards(
        &self,
        chat: &Conversation,
        at: usize,
        groups: &[(&'static str, usize)],
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let mut body = col().w_full().min_w_0().gap(zoom_px(8.));
        let mut images = vec![];
        let mut caption = None;
        let joined = groups.len() > 1;
        for &(field, offset) in groups {
            let record = &chat.messages[at].list(field)[offset];
            let Some(source) = Source::read(self.ws(), chat, at, field, offset).map(Rc::new) else {
                body = body.child(label(
                    "The original connection is unavailable.",
                    12.,
                    p.muted,
                ));
                continue;
            };
            let Some(files) = record["files"].as_array() else {
                continue;
            };
            caption = record["caption"].as_str().filter(|s| !s.is_empty());
            if record["compare"] == true {
                body = body.child(self.record_line(
                    source.control(0),
                    format!("Compare {} files", files.len()),
                    "git-compare",
                    String::new(),
                    cx,
                    move |s, w, cx| source.open(s, 0, w, cx),
                ));
                continue;
            }
            for (slot, raw) in files.iter().enumerate() {
                let file = match File::deserialize(raw) {
                    Ok(file) if file.kind() == Kind::Image => {
                        images.push(Tile {
                            file,
                            slot,
                            source: source.clone(),
                            caption: if joined {
                                caption.map(str::to_owned)
                            } else {
                                None
                            },
                        });
                        continue;
                    }
                    other => other,
                };
                if !images.is_empty() {
                    body = body.child(self.gallery(&images, cx));
                    images.clear();
                }
                let Ok(file) = file else {
                    body = body.child(label("File unavailable.", 12., p.muted));
                    continue;
                };
                let glyph = match file.kind() {
                    Kind::Model => "box",
                    Kind::Audio | Kind::Video => "play",
                    _ => "file-text",
                };
                let source = source.clone();
                body = body.child(self.record_line(
                    source.control(slot),
                    file.name,
                    glyph,
                    crate::history::file_size(file.bytes),
                    cx,
                    move |s, w, cx| source.open(s, slot, w, cx),
                ));
            }
        }
        if !images.is_empty() {
            body = body.child(self.gallery(&images, cx));
        }
        if !joined && let Some(caption) = caption {
            body = body.child(label(caption.to_owned(), 12., p.muted).w_full());
        }
        body
    }

    fn gallery(&self, images: &[Tile], cx: &Context<Self>) -> Div {
        let p = palette();
        let captions = images.iter().any(|tile| tile.caption.is_some());
        if let [item] = images {
            return self.single_picture(item, cx);
        }
        let aspects: Vec<_> = images.iter().map(Tile::aspect).collect();
        let mut widest = 0f32;
        let mut gallery = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .p(zoom_px(4.))
            .rounded(radius(9.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.sheet));
        for range in rows(&aspects) {
            let width = aspects[range.clone()]
                .iter()
                .map(|a| a.ratio() * 320.)
                .sum::<f32>()
                + range.len().saturating_sub(1) as f32 * 4.;
            widest = widest.max(width);
            let mut line = row()
                .w_full()
                .min_w_0()
                .max_w(zoom_px(width))
                .items_start()
                .gap(zoom_px(4.));
            for i in range {
                let aspect = aspects[i].ratio();
                let tile = &images[i];
                let mut cell = col()
                    .min_w_0()
                    .flex_basis(px(0.))
                    .flex_grow(aspect)
                    .gap(zoom_px(2.))
                    .child(self.inline_picture(tile, aspect, cx));
                if captions {
                    cell = cell.child(
                        label(tile.caption.clone().unwrap_or_default(), 11., p.muted)
                            .w_full()
                            .min_h(ui_px(16.5))
                            .truncate(),
                    );
                }
                line = line.child(cell);
            }
            gallery = gallery.child(line);
        }
        let name = format!("{} images", images.len());
        div().w_full().min_w_0().child(
            gallery
                .max_w(zoom_px(widest + 10.))
                .id(format!(
                    "gallery-{}-{}",
                    images[0].source.control(images[0].slot),
                    images.len()
                ))
                .role(Role::Group)
                .aria_label(name)
                .hover(|d| d.border_color(rgba(token_rgba("border-hover")))),
        )
    }
}
