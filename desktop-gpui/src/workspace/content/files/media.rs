//! GPUI owns card geometry, routing, expansion and the accessible file action.
//! A clipped child supplies the player, 3D scene or cooperating image panes.
use super::*;
use studio_surfaces::Group;

#[derive(Clone, PartialEq)]
pub(in crate::workspace::content) struct Media {
    source: Rc<Source>,
    slot: usize,
}

impl Media {
    pub(super) fn new(source: Rc<Source>, slot: usize) -> Self {
        Self { source, slot }
    }

    pub(super) fn key(&self) -> Key {
        let s = &self.source;
        Key::new(
            &s.chat,
            format!(
                "media:{}",
                json!([
                    s.message, s.field, s.id, s.revision, s.run, s.tool, self.slot
                ])
            ),
        )
    }

    pub(in crate::workspace::content) fn expand(
        &self,
        s: &mut Studio,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        if self.source.locate(s.ws()).is_some() {
            self.source.open(s, self.slot, w, cx)
        } else {
            s.warn("The file has changed.", cx);
        }
    }

    fn inline(
        self,
        key: Key,
        record: &Value,
        single: Option<File>,
    ) -> Result<Rc<Document>, String> {
        let source = &self.source;
        let group = if let Some(file) = single {
            Group {
                run_id: source.run.clone(),
                tool_id: source.tool.clone(),
                files: vec![file],
                compare: false,
                caption: record["caption"].as_str().map(str::to_owned),
            }
        } else {
            Group::deserialize(record).map_err(|_| "Invalid comparison.")?
        };
        let title = if group.compare {
            format!("Compare {} files", group.files.len())
        } else {
            group.files.first().ok_or("File unavailable.")?.name.clone()
        };
        Ok(Rc::new(Document {
            key,
            title,
            connection: source.connection.clone(),
            data: Content::card(&source.environment, group)?,
            page: None,
            edition: None,
            location: None,
            media: Some(self),
        }))
    }
}

impl Studio {
    pub(super) fn media_preview(
        &self,
        media: Media,
        record: &Value,
        file: Option<File>,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let key = media.key();
        let views = &self.ws().content;
        let (focused, height, duration, cached) = {
            let grid = views.grid.borrow();
            let slot = grid.slots.get(&key);
            (
                grid.focus.as_ref() == Some(&key),
                slot.and_then(|slot| slot.height),
                slot.and_then(|slot| slot.duration),
                slot.and_then(|slot| slot.doc.clone())
                    .filter(|doc| doc.data.inline() && doc.media.as_ref() == Some(&media)),
            )
        };
        let id = media.source.control(media.slot);
        // A delivery's revision is immutable. Reuse the whole parsed group on
        // every subsequent paint, including when a model is animating.
        let doc = match cached
            .map(Ok)
            .unwrap_or_else(|| media.clone().inline(key, record, file))
        {
            Ok(doc) => doc,
            Err(e) => return div().child(label(e, 12., p.muted)),
        };
        let Content::Files { group, .. } = &doc.data else {
            unreachable!()
        };
        let file = &group.files[0];
        let comparison = group.compare;
        let glyph = match file.kind() {
            Kind::Model => "box",
            Kind::Audio => "audio-lines",
            _ => "play",
        };
        let head = doc.title.clone();
        let mut hint = crate::history::file_size(file.bytes);
        if let Some(seconds) = duration {
            let hours = seconds / 3600;
            let minutes = seconds / 60 % 60;
            let rest = seconds % 60;
            hint = if hours > 0 {
                format!("{hours}:{minutes:02}:{rest:02} · {hint}")
            } else {
                format!("{minutes}:{rest:02} · {hint}")
            };
        }
        if let Some((_, format)) = file.name.rsplit_once('.')
            && !format.is_empty()
        {
            hint = format!("{} · {hint}", format.to_uppercase());
        }
        let bar = row()
            .w_full()
            .min_w_0()
            .gap(zoom_px(4.))
            .child(icon(glyph, 13., p.muted))
            .child(label(head.clone(), 10., p.muted).min_w_0().truncate())
            .child(fill_space())
            .child(label(hint, 10., p.muted).flex_none())
            .child(
                self.action(id.clone(), format!("Expand {head}"), cx, move |s, w, cx| {
                    media.expand(s, w, cx)
                })
                .h(control_px(if touch_controls() { 36. } else { 22. }))
                .px(zoom_px(if touch_controls() { 12. } else { 6. }))
                .child(icon("maximize-2", 13., p.muted)),
            );
        let mut stage = col().w_full().min_w_0().flex_none().relative();
        stage = if let Some(height) = height {
            stage.h(px(height))
        } else if file.kind() == Kind::Audio {
            stage.h(control_px(48.))
        } else {
            let ratio = if group.compare {
                let n = group.files.len();
                let columns = if n == 4 || touch_controls() {
                    n.min(2)
                } else {
                    n.min(3)
                };
                columns as f32 / n.div_ceil(columns) as f32
            } else if file.kind() == Kind::Video {
                match (file.width, file.height) {
                    (Some(w), Some(h)) if w > 0 && h > 0 => w as f32 / h as f32,
                    _ => 16. / 9.,
                }
            } else {
                1.6
            };
            stage.aspect_ratio(ratio)
        };
        let view = self.viewport(doc, false, cx);
        div().w_full().min_w_0().child(
            col()
                .id(format!("card-{id}"))
                .w_full()
                .min_w_0()
                .gap(zoom_px(4.))
                .p(zoom_px(4.))
                .rounded(radius(6.))
                .border_1()
                .border_color(rgb(if focused { p.accent } else { p.line }))
                .bg(rgb(p.sheet))
                .when(!focused, |d| {
                    d.hover(|d| d.border_color(rgba(token_rgba("border-hover"))))
                })
                .child(stage.child(col().absolute().inset_0().child(view)))
                .when(!comparison, |d| d.child(bar)),
        )
    }
}
