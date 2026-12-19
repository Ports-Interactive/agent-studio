//! Unsent image bytes stay in this window. Only the stable reference belongs to
//! a message. Read a stored image when its virtual row first comes into view.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::cell::RefCell;
use studio_bridge::Command;

#[cfg(not(target_family = "wasm"))]
mod desktop;
#[cfg(target_family = "wasm")]
mod web;

const BAD_IMAGE: &str = "Choose a PNG, JPEG or WebP image.";
pub(super) fn key(item: &Value) -> String {
    item["hash"]
        .as_str()
        .or_else(|| item["id"].as_str())
        .unwrap_or_default()
        .to_owned()
}
pub(super) fn picture(bytes: Vec<u8>) -> Result<Arc<Image>, String> {
    let format = match studio_relay::image_type(&bytes) {
        Some("image/png") => ImageFormat::Png,
        Some("image/jpeg") => ImageFormat::Jpeg,
        Some("image/webp") => ImageFormat::Webp,
        _ => return Err(BAD_IMAGE.into()),
    };
    Ok(Arc::new(Image::from_bytes(format, bytes)))
}

#[derive(Default)]
pub(super) struct Media {
    pub(super) preview: Option<Value>,
    #[cfg(target_family = "wasm")]
    pub(super) dragging: bool,
    originals: HashMap<String, Arc<Image>>,
    kept: HashSet<String>,
    frame: RefCell<HashSet<String>>,
    loading: HashMap<String, String>,
    failed: HashMap<String, String>,
}
impl Media {
    pub(super) fn count(&self) -> usize {
        self.originals.len()
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn clear(&mut self, cx: &mut App) {
        for (_, image) in self.originals.drain() {
            image.release_asset(cx);
        }
    }
    pub(super) fn available(&self, hash: &str) -> Option<bool> {
        if self.originals.contains_key(hash) {
            Some(true)
        } else if hash.is_empty() || self.failed.contains_key(hash) {
            Some(false)
        } else {
            None
        }
    }
    pub(super) fn remember(&mut self, hash: String, source: Arc<Image>, cx: &mut App) {
        self.failed.remove(&hash);
        self.frame.get_mut().insert(hash.clone());
        source.claim_asset(cx);
        if let Some(old) = self.originals.insert(hash, source) {
            old.release_asset(cx);
        }
    }
}
impl Studio {
    pub(super) fn open_output_image(
        &mut self,
        image: Arc<Image>,
        label: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = new_id();
        let item = json!({"id":id,"name":label});
        let media = &mut self.ws_mut().media;
        media.remember(id, image, cx);
        media.preview = Some(item);
        self.ws_mut().image_focus.enter(w, cx);
        cx.notify()
    }
    fn finish_image_operation(&mut self, owner: &str) -> bool {
        let ws = self.ws_mut();
        let Some(count) = ws.uploads.get_mut(owner) else {
            return false;
        };
        *count = count.saturating_sub(1);
        if *count == 0 {
            ws.uploads.remove(owner);
        }
        true
    }
    fn accept_media(&self) -> bool {
        let ws = self.ws();
        ws.ready
            && ws.page == Page::Chats
            && ws.panel.is_none()
            && !self.drawer
            && ws.media.preview.is_none()
            && !ws.repos.locked(&ws.active)
            && !ws.revisions.locked(&ws.active)
            && !ws.sync.closing
    }
    pub(super) fn maintain_images(&mut self, w: &Window, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        self.file_focus(w, cx);
        #[cfg(not(target_family = "wasm"))]
        let _ = w;
        let ws = self.ws_mut();
        let mut visible = std::mem::take(ws.media.frame.get_mut());
        for images in ws.attachments.values() {
            for image in images {
                visible.insert(key(image));
            }
        }
        if let Some(item) = &ws.media.preview {
            visible.insert(key(item));
        }
        for (_, picture) in ws.media.originals.extract_if(|id, _| !visible.contains(id)) {
            picture.release_asset(cx);
        }
        ws.media.failed.retain(|id, _| visible.contains(id));
        ws.media.kept.retain(|id| visible.contains(id));
        let fresh = ws.attachments.get(&ws.key()).cloned().unwrap_or_default();
        self.load_thumbnails(&fresh, cx);
    }
    fn staged(
        &mut self,
        owner: String,
        result: Result<(String, Arc<Image>, Value), String>,
        cx: &mut Context<Self>,
    ) {
        if !self.finish_image_operation(&owner) {
            return;
        }
        let ws = self.ws_mut();
        match result {
            Err(e) => {
                ws.sync_image_scratch(&owner);
                self.warn(e, cx)
            }
            Ok((hash, source, image)) => {
                ws.media.remember(hash, source, cx);
                if ws.key() == owner {
                    ws.pending_submit = None;
                    ws.resting = false;
                }
                ws.attachments.entry(owner.clone()).or_default().push(image);
                ws.sync_image_scratch(&owner);
            }
        }
        cx.notify();
    }
    fn prepare_file(name: String, bytes: Vec<u8>) -> Result<(String, Arc<Image>, Value), String> {
        let reference =
            studio_relay::image_reference(&name, &bytes).map_err(|_| BAD_IMAGE.to_owned())?;
        let hash = key(&reference);
        Ok((hash, picture(bytes)?, reference))
    }
    pub(super) fn ensure_message_images(
        &mut self,
        owner: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self
            .ws()
            .store
            .get(owner)
            .and_then(|c| c.messages.get(index))
            .cloned()
        else {
            return;
        };
        self.load_thumbnails(message.list("images"), cx);
        for item in message.list("steering") {
            if let Some(images) = item["images"].as_array() {
                self.load_thumbnails(images, cx)
            }
        }
    }
    pub(super) fn load_thumbnails(&mut self, images: &[Value], cx: &mut Context<Self>) {
        for reference in images {
            let hash = key(reference);
            let ws = self.ws_mut();
            let media = &mut ws.media;
            media.frame.get_mut().insert(hash.clone());
            if media.available(&hash).is_some() || media.loading.values().any(|v| *v == hash) {
                continue;
            }
            let ticket = new_id();
            media.loading.insert(ticket.clone(), hash.clone());
            if let Some(encoded) = reference["data"].as_str() {
                let data = encoded.to_owned();
                cx.spawn(async move |weak, app| {
                    let bytes = app
                        .background_executor()
                        .spawn(
                            async move { STANDARD.decode(data).map_err(|_| BAD_IMAGE.to_owned()) },
                        )
                        .await;
                    let _ = weak.update(app, |s, cx| s.loaded_image(ticket, bytes, cx));
                })
                .detach();
                continue;
            }
            #[cfg(not(target_family = "wasm"))]
            if let Some(host) = &ws.native {
                let client = host.client.clone();
                cx.spawn(async move |weak, app| {
                    let read = hash.clone();
                    let bytes = app
                        .background_executor()
                        .spawn(async move {
                            let value = super::native::call(
                                &client,
                                "read_chat_image",
                                json!({"hash":read}),
                            )?;
                            STANDARD
                                .decode(value.as_str().ok_or(BAD_IMAGE)?)
                                .map_err(|_| BAD_IMAGE.to_string())
                        })
                        .await;
                    let _ = weak.update(app, |s, cx| {
                        if bytes.is_err()
                            && s.ws().media.loading.contains_key(&ticket)
                            && s.ws().link.connected()
                            && s.ws()
                                .link
                                .send(Command::ReadImage {
                                    id: ticket.clone(),
                                    hash,
                                })
                                .is_ok()
                        {
                            return;
                        }
                        s.loaded_image(ticket, bytes, cx)
                    });
                })
                .detach();
                continue;
            }
            if let Err(e) = ws.link.send(Command::ReadImage {
                id: ticket.clone(),
                hash,
            }) {
                self.loaded_image(ticket, Err(e), cx);
            }
        }
    }
    pub(super) fn loaded_image(
        &mut self,
        ticket: String,
        bytes: Result<Vec<u8>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(hash) = self.ws().media.loading.get(&ticket).cloned() else {
            return;
        };
        cx.spawn(async move |weak, app| {
            let loaded = app
                .background_executor()
                .spawn(async move {
                    let bytes = bytes?;
                    if hash.len() == 64 && studio_relay::image_hash(&bytes) != hash {
                        return Err("Image checksum mismatch.".into());
                    }
                    picture(bytes)
                })
                .await;
            let _ = weak.update(app, |s, cx| s.cache_image(ticket, loaded, cx));
        })
        .detach();
    }
    fn cache_image(
        &mut self,
        ticket: String,
        loaded: Result<Arc<Image>, String>,
        cx: &mut Context<Self>,
    ) {
        let media = &mut self.ws_mut().media;
        let Some(hash) = media.loading.remove(&ticket) else {
            return;
        };
        match loaded {
            Ok(source) => {
                media.kept.insert(hash.clone());
                media.remember(hash, source, cx)
            }
            Err(e) => {
                media.failed.insert(hash, e);
            }
        }
        cx.notify();
    }
    // Store one original at a time. Re-enter the normal send checks after the
    // acknowledgment, never sending a different draft or to another run.
    pub(super) fn store_attachments(
        &mut self,
        owner: &str,
        submission: &Submission,
        steer: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ws = self.ws();
        let Some(item) = submission.images.iter().find(|item| {
            let hash = key(item);
            ws.media.originals.contains_key(&hash)
                && !ws.media.kept.contains(&hash)
                && item["hash"].is_string()
        }) else {
            return false;
        };
        let hash = key(item);
        let source = ws.media.originals[&hash].clone();
        let session = self.session;
        let run = ws.active_run().map(str::to_owned);
        let settings = ws.settings().clone();
        let text = submission.text.clone();
        let images = submission.images.clone();
        let owner = owner.to_owned();
        *self.ws_mut().uploads.entry(owner.clone()).or_default() += 1;
        let done: Callback = Box::new(move |s, result, w, cx| {
            if !s.finish_image_operation(&owner) {
                return;
            }
            let same_view = session == s.session;
            let ws = s.ws_mut();
            match result {
                Ok(data) if data["hash"].as_str() == Some(&hash) => {
                    ws.media.kept.insert(hash);
                    if same_view
                        && ws.key() == owner
                        && ws.active_run() == run.as_deref()
                        && *ws.settings() == settings
                        && ws.attachments.get(&owner) == Some(&images)
                        && s.compose.read(cx).value().as_ref() == text
                    {
                        s.send_message(steer, w, cx);
                    } else {
                        s.warn(
                            "The conversation changed. Review the draft before sending.",
                            cx,
                        );
                    }
                }
                Ok(_) => s.warn("Image checksum mismatch.", cx),
                Err(e) => s.warn(e, cx),
            }
            cx.notify();
        });
        #[cfg(target_family = "wasm")]
        {
            let id = new_id();
            let name = item["name"].as_str().unwrap_or("Image").to_owned();
            let cmd = Command::AttachImage {
                id: id.clone(),
                name,
                bytes: source.bytes.clone(),
            };
            match self.ws().link.send(cmd) {
                Ok(()) => {
                    self.ws_mut().calls.insert(id, done);
                }
                Err(e) => done(self, Err(e), w, cx),
            }
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let Some(host) = &self.ws().native else {
                done(self, Err("Host unavailable.".into()), w, cx);
                return true;
            };
            let client = host.client.clone();
            cx.spawn_in(w, async move |weak, app| {
                let result = app
                    .background_executor()
                    .spawn(async move {
                        super::native::call(
                            &client,
                            "store_chat_image",
                            Value::String(STANDARD.encode(&source.bytes)),
                        )
                    })
                    .await;
                let _ = weak.update_in(app, |s, w, cx| done(s, result, w, cx));
            })
            .detach();
        }
        true
    }
    pub(super) fn image_strip(
        &self,
        images: &[Value],
        owner: Option<&str>,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let mut strip = row()
            .w_full()
            .flex_wrap()
            .gap(zoom_px(7.))
            .when(owner.is_none(), |d| d.justify_end());
        for (index, item) in images.iter().enumerate() {
            let hash = key(item);
            self.ws().media.frame.borrow_mut().insert(hash.clone());
            let name = item["name"].as_str().unwrap_or("Image").to_owned();
            let picture = item.clone();
            let id = item["id"].as_str().unwrap_or(&hash);
            let button = if owner.is_some() {
                format!("preview-{index}")
            } else {
                format!("image-{id}")
            };
            let mut thumb = self
                .action(button, format!("Preview {name}"), cx, move |s, w, cx| {
                    s.ws_mut().media.preview = Some(picture.clone());
                    s.ws_mut().image_focus.enter(w, cx);
                })
                .size(control_px(if owner.is_some() { 62. } else { 92. }))
                .justify_center()
                .bg(rgb(p.layer))
                .border_1()
                .border_color(rgb(p.strong))
                .rounded(radius(9.))
                .overflow_hidden()
                .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx));
            thumb = if let Some(image) = self.ws().media.originals.get(&hash) {
                thumb.child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(|| {
                            icon("circle-alert", 18., palette().orange).into_any_element()
                        }),
                )
            } else if self.ws().media.failed.contains_key(&hash) {
                thumb.child(icon("circle-alert", 18., p.orange))
            } else {
                thumb.child(spinning(self.motion, p.muted))
            };
            let mut card = div().relative().flex_none().child(thumb);
            if let Some(owner) = owner
                && !self.ws().repos.locked(&self.ws().active)
                && !self.ws().revisions.locked(&self.ws().active)
            {
                let id = id.to_owned();
                let owner = owner.to_owned();
                card = card.child(
                    self.symbol(
                        format!("remove-{index}"),
                        "Remove attachment",
                        "x",
                        cx,
                        move |s, _, cx| {
                            if s.ws().key() == owner {
                                s.ws_mut().pending_submit = None;
                            }
                            if let Some(images) = s.ws_mut().attachments.get_mut(&owner) {
                                images.retain(|image| image["id"] != id);
                            }
                            s.ws_mut().sync_image_scratch(&owner);
                            cx.notify();
                        },
                    )
                    .absolute()
                    .top(zoom_px(2.))
                    .right(zoom_px(2.))
                    .size(control_px(22.))
                    .rounded_full()
                    .bg(rgb(p.overlay))
                    .border_1()
                    .border_color(rgb(p.strong)),
                );
            }
            strip = strip.child(card);
        }
        strip
    }
    pub(super) fn dismiss_image(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.ws_mut().media.preview = None;
        if !self.ws_mut().image_focus.restore(w, cx) {
            self.overlay_focus.focus(w, cx);
        }
        cx.notify();
    }
    pub(super) fn image_dialog(
        &self,
        item: &Value,
        width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> Div {
        let p = palette();
        let hash = key(item);
        let title = item["name"].as_str().unwrap_or("Image").to_owned();
        let mut card = col()
            .id("image-dialog")
            .role(Role::Dialog)
            .aria_label(title.clone())
            .relative()
            .rounded(radius(13.))
            .border_1()
            .border_color(rgb(p.strong))
            .bg(rgb(p.overlay))
            .shadow_lg()
            .w(px((width - 32.).max(1.)))
            .h(px((height - 45.).max(1.)))
            .p(zoom_px(12.))
            .gap(zoom_px(10.))
            .child(
                row()
                    .w_full()
                    .child(label(title, 14., p.txt).flex_1().min_w_0().truncate())
                    .child(
                        self.symbol(
                            "close-picture",
                            "Close image preview",
                            "x",
                            cx,
                            Self::dismiss_image,
                        )
                        .track_focus(&self.ws().image_focus.close),
                    ),
            );
        if let Some(image) = self.ws().media.originals.get(&hash) {
            card = card.child(
                img(image.clone())
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .object_fit(ObjectFit::Contain)
                    .with_fallback(|| {
                        label("Could not decode the image.", 13., palette().orange)
                            .into_any_element()
                    }),
            );
        } else if let Some(error) = self.ws().media.failed.get(&hash) {
            let picture = item.clone();
            let retry = self.pill("retry-image", "Try again", false, cx, move |s, _, cx| {
                s.ws_mut().media.failed.remove(&hash);
                s.load_thumbnails(std::slice::from_ref(&picture), cx);
            });
            // Allow the retry action to take its own line as soon as a
            // narrow window or a larger interface font needs the space.
            card = card.child(
                center().flex_1().min_w_0().child(
                    center()
                        .w_full()
                        .flex_wrap()
                        .gap(zoom_px(9.))
                        .child(
                            label(error.clone(), 13., p.orange)
                                .min_w_0()
                                .max_w_full()
                                .text_center(),
                        )
                        .child(retry.flex_none()),
                ),
            );
        } else {
            card = card.child(center().flex_1().child(spinning(self.motion, p.accent)));
        }
        center()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                div()
                    .id("image-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x000000b5))
                    .on_click(cx.listener(|s, _, w, cx| s.dismiss_image(w, cx))),
            )
            .child(self.ws().image_focus.enclose("image-dialog", card))
    }
}
