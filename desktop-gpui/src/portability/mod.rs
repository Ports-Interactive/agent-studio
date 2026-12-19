//! Untrusted transcript viewer, intentionally detached from the workspace.
//! The read-only entity owns its own navigation, pictures and reading offsets.
//! It cannot send events to a provider, a document surface or a chat store.
mod messages;
#[cfg(test)]
mod tests;
mod transfer;
pub use transfer::{Export, Session};

use crate::{
    appearance::*,
    controls::{ButtonKind, Choice, Picked, Picker, command, glyph_button},
    prose,
};
use gpui_kit::{
    base::{Scrollbar, SelectableText},
    prelude::FluentBuilder as _,
    *,
};
use serde_json::{Value, json};
use std::{collections::HashMap, rc::Rc, sync::Arc};
use studio_portability::{Conversation, Message, Role as Author, Status};

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Location {
    index: usize,
    removed: bool,
}
type ImageKey = (Location, usize, usize);

pub struct Prepared {
    docs: Vec<Conversation>,
    pictures: HashMap<ImageKey, Arc<Image>>,
}

pub fn read(reader: impl std::io::Read) -> Result<Prepared, String> {
    let mut docs = studio_portability::parse(reader)?;
    let mut pictures = HashMap::new();
    for (index, doc) in docs.iter_mut().enumerate() {
        for (removed, rows) in [(false, &mut doc.messages), (true, &mut doc.removed)] {
            let place = Location { index, removed };
            for (i, msg) in rows.iter_mut().enumerate() {
                for (j, img) in msg.pictures.iter_mut().enumerate() {
                    if let Some(bytes) = img.bytes.take() {
                        let kind = match studio_relay::image_type(&bytes) {
                            Some("image/png") => ImageFormat::Png,
                            Some("image/jpeg") => ImageFormat::Jpeg,
                            Some("image/webp") => ImageFormat::Webp,
                            _ => continue,
                        };
                        pictures.insert((place, i, j), Arc::new(Image::from_bytes(kind, bytes)));
                    }
                }
            }
        }
    }
    Ok(Prepared { docs, pictures })
}

pub struct Closed;

pub struct Transcript {
    data: Prepared,
    place: Location,
    preview: Option<ImageKey>,
    lists: HashMap<Location, ListState>,
    picker: Entity<Picker>,
    focus: FocusHandle,
    restore: Option<FocusHandle>,
    identity: String,
    timestamp: Rc<dyn Fn(u64) -> String>,
    probe: Option<Rc<dyn Fn(String) -> AnyElement>>,
}
impl EventEmitter<Closed> for Transcript {}

impl Transcript {
    pub fn new(
        data: Prepared,
        timestamp: impl Fn(u64) -> String + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let choices = data
            .docs
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let detail = match d.messages.len() {
                    1 => "1 message".into(),
                    n => format!("{n} messages"),
                };
                Choice::new(i.to_string(), d.title.clone()).detail(detail)
            })
            .collect();
        let picker = cx.new(|cx| {
            let mut picker = Picker::new("Conversation", w, cx)
                .field(true)
                .searchable(true)
                .heading("Find a conversation")
                .width(480.);
            picker.set_options(choices, "0", cx);
            picker
        });
        cx.subscribe(&picker, |s, _, picked: &Picked, cx| {
            if let Ok(index) = picked.id.parse::<usize>() {
                s.select(index, cx);
            }
        })
        .detach();
        cx.on_release(|s, cx| {
            for (_, picture) in s.data.pictures.drain() {
                picture.release_asset(cx);
            }
        })
        .detach();
        let restore = w.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(w, cx);
        let place = Location {
            index: 0,
            removed: data.docs[0].messages.is_empty(),
        };
        Self {
            data,
            place,
            preview: None,
            lists: HashMap::new(),
            picker,
            focus,
            restore,
            identity: studio_domain::new_id(),
            timestamp: Rc::new(timestamp),
            probe: None,
        }
    }

    pub fn with_probe(mut self, mark: impl Fn(String) -> AnyElement + 'static) -> Self {
        self.probe = Some(Rc::new(mark));
        self
    }
    fn mark(&self, name: &str) -> Option<AnyElement> {
        self.probe
            .as_ref()
            .map(|mark| mark(format!("transcript-{name}")))
    }

    pub fn report(&self, cx: &App) -> Value {
        if self.probe.is_none() {
            return Value::Null;
        }
        let range = self
            .lists
            .get(&self.place)
            .map(|list| list.logical_scroll_top().item_ix);
        json!({"count":self.data.docs.len(),"selected":self.place.index,"removed":self.place.removed,
            "messages":self.rows().len(),"pictures":self.data.pictures.len(),"preview":self.preview.is_some(),
            "picker":self.picker.read(cx).is_open(),"top":range})
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(doc) = self.data.docs.get(index) {
            self.place = Location {
                index,
                removed: doc.messages.is_empty(),
            };
            self.preview = None;
            self.picker
                .update(cx, |p, cx| p.set_selected(&index.to_string(), cx));
            cx.notify();
        }
    }

    pub fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.preview.take().is_some() {
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        if let Some(handle) = self.restore.take() {
            handle.focus(w, cx);
        }
        cx.emit(Closed);
    }

    fn rows(&self) -> &[Message] {
        let doc = &self.data.docs[self.place.index];
        if self.place.removed {
            &doc.removed
        } else {
            &doc.messages
        }
    }
    fn header(&self, compact: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let doc = &self.data.docs[self.place.index];
        let count = self.data.docs.len();
        let mut chooser = row().min_w_0().w_full().flex_none().gap(zoom_px(6.));
        if count > 1 {
            let picker = div()
                .min_w_0()
                .flex_1()
                .relative()
                .child(self.picker.clone())
                .children(self.mark("picker"));
            chooser = chooser
                .child(picker)
                .child(label(
                    format!("{}/{}", self.place.index + 1, count),
                    12.,
                    p.muted,
                ))
                .child(
                    glyph_button("previous-doc", "Previous conversation", "chevron-left")
                        .relative()
                        .children(self.mark("prev"))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.select((s.place.index + count - 1) % count, cx)
                        })),
                )
                .child(
                    glyph_button("next-doc", "Next conversation", "chevron-right")
                        .relative()
                        .children(self.mark("next"))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.select((s.place.index + 1) % count, cx)
                        })),
                );
        } else {
            chooser = chooser.child(
                title(doc.title.clone(), 15., p.txt)
                    .truncate()
                    .flex_1()
                    .min_w_0(),
            );
        }
        let (inline, second_row) = if compact {
            (None, Some(chooser))
        } else {
            (
                Some(div().flex_1().max_w(ui_px(510.)).min_w_0().child(chooser)),
                None,
            )
        };
        let ribbon = row()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(zoom_px(8.))
            .child(icon("file-text", 16., p.muted))
            .child(title("Transcript", 15., p.txt))
            .child(label("Read only", 12., p.muted))
            .child(fill_space())
            .children(inline)
            .child(
                glyph_button("close-transcript", "Close transcript", "x")
                    .relative()
                    .children(self.mark("close"))
                    .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
            );
        let mut top = col()
            .w_full()
            .gap(zoom_px(8.))
            .flex_none()
            .pb(zoom_px(12.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(ribbon)
            .children(second_row);
        if !doc.removed.is_empty() {
            let count = doc.removed.len();
            let text = if self.place.removed {
                "Removed messages"
            } else {
                "Conversation"
            };
            let action = if self.place.removed {
                "Show conversation".to_string()
            } else {
                format!("Removed ({count})")
            };
            top = top.child(
                row()
                    .w_full()
                    .gap(zoom_px(6.))
                    .child(label(text, 12., p.sub).min_w_0().truncate())
                    .child(fill_space())
                    .child(
                        command("rewind-history", action.clone(), ButtonKind::Quiet)
                            .relative()
                            .children(self.mark("history"))
                            .px(zoom_px(10.))
                            .h(crate::controls::button_height())
                            .gap(zoom_px(6.))
                            .child(icon("undo-2", 14., p.muted))
                            .child(action)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.place.removed = !s.place.removed;
                                cx.notify();
                            })),
                    ),
            );
        }
        top
    }
}

impl Render for Transcript {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        let visible = w.fully_visible_bounds();
        let compact = visible.size.width < ui_px(650.);
        let edge = zoom_px(if compact { 0. } else { 20. });
        let width = (visible.size.width - edge * 2.)
            .min(ui_px(1100.))
            .max(px(1.));
        let height = (visible.size.height - edge * 2.).max(px(1.));
        let padding = zoom_px(if compact { 12. } else { 22. });
        let count = self.rows().len();
        let state = self
            .lists
            .entry(self.place)
            .or_insert_with(|| ListState::new(count, ListAlignment::Top, zoom_px(320.)))
            .clone();
        let panel = col()
            .id("transcript-overlay")
            .relative()
            .occlude()
            .tab_group()
            .track_focus(&self.focus)
            .tab_stop(false)
            .role(Role::Dialog)
            .aria_label("Transcript, read only")
            .w(width)
            .h(height)
            .bg(rgb(p.overlay))
            .px(padding)
            .py(zoom_px(12.))
            .when(!compact, |view| {
                view.rounded(radius(16.))
                    .border_1()
                    .border_color(rgb(p.strong))
                    .shadow_lg()
            })
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if s.picker.read(cx).is_open() {
                    return;
                }
                let Some(list) = s.lists.get(&s.place) else {
                    return;
                };
                match e.keystroke.key.as_str() {
                    "escape" => s.back(w, cx),
                    "home" => list.scroll_to(ListOffset::default()),
                    "end" => list.scroll_to_end(),
                    "pageup" => list.scroll_by(-height * 0.65),
                    "pagedown" => list.scroll_by(height * 0.65),
                    "up" => list.scroll_by(-chat_px(22.)),
                    "down" => list.scroll_by(chat_px(22.)),
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }));
        let panel = if let Some(key) = self.preview {
            panel.child(self.preview_image(key, cx))
        } else {
            let span = chat_width(f32::from((width - padding * 2. - zoom_px(22.)).max(px(1.))));
            let body = div()
                .min_h_0()
                .min_w_0()
                .w_full()
                .flex_1()
                .relative()
                .overflow_hidden()
                .children(self.mark("body"));
            let body = if count == 0 {
                body.child(
                    center()
                        .size_full()
                        .child(label("No messages", 13., p.muted)),
                )
            } else {
                body.child(
                    list(
                        state.clone(),
                        cx.processor(move |s, i, w, cx| s.message(i, span, compact, w, cx)),
                    )
                    .size_full(),
                )
                .child(Scrollbar::vertical(&state))
            };
            panel.child(self.header(compact, cx)).child(body)
        };
        let backdrop = div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(token_rgba("backdrop")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.back(w, cx);
                    cx.stop_propagation();
                }),
            );
        let surface = center()
            .w(visible.size.width)
            .h(visible.size.height)
            .child(backdrop)
            .child(panel);
        div().absolute().w_0().h_0().child(
            deferred(anchored().position(visible.origin).child(appear(
                surface,
                "transcript-open",
                !cx.reduce_motion(),
            )))
            .with_priority(1),
        )
    }
}
