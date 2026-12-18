use super::*;
use std::path::PathBuf;

enum Local {
    File(PathBuf),
    Bytes(Image),
}
impl Local {
    fn read(self) -> Result<(String, Arc<Image>, Value), String> {
        let (name, bytes) = match self {
            Local::File(path) => {
                let name = path
                    .file_name()
                    .ok_or("Missing image name.")?
                    .to_string_lossy()
                    .to_string();
                (
                    name,
                    std::fs::read(path).map_err(|_| "Could not open image.")?,
                )
            }
            Local::Bytes(image) => {
                let ext = match image.format {
                    ImageFormat::Png => "png",
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    _ => return Err(BAD_IMAGE.into()),
                };
                (format!("Pasted image.{ext}"), image.bytes)
            }
        };
        if studio_relay::image_type(&bytes).is_none() {
            return Err(BAD_IMAGE.into());
        }
        // Verify decoding before making the item sendable. The original encoded
        // file is retained byte-for-byte. This check runs on the worker pool.
        let mut decoder = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|_| BAD_IMAGE)?;
        decoder.no_limits();
        decoder
            .decode()
            .map_err(|_| "Could not decode the image.")?;
        Studio::prepare_file(name, bytes)
    }
}
impl Studio {
    pub(in crate::workspace) fn attach_path(
        &mut self,
        owner: String,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.accept_local(owner, vec![Local::File(path)], cx);
    }
    fn accept_local(&mut self, owner: String, inputs: Vec<Local>, cx: &mut Context<Self>) {
        *self.ws_mut().uploads.entry(owner.clone()).or_default() += inputs.len();
        cx.spawn(async move |weak, app| {
            for input in inputs {
                let result = app
                    .background_executor()
                    .spawn(async move { input.read() })
                    .await;
                if weak
                    .update(app, |s, cx| s.staged(owner.clone(), result, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }
    pub(in crate::workspace) fn paste_images(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.accept_media() || !self.compose.focus_handle(cx).is_focused(w) {
            return false;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let mut inputs = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => inputs.push(Local::Bytes(image.clone())),
                ClipboardEntry::ExternalPaths(paths) => {
                    inputs.extend(paths.paths().iter().cloned().map(Local::File))
                }
                _ => {}
            }
        }
        if inputs.is_empty() {
            return false;
        }
        self.accept_local(self.ws().key(), inputs, cx);
        true
    }
    pub(in crate::workspace) fn file_target(&self, frame: Div, cx: &Context<Self>) -> Div {
        let p = palette();
        frame
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style
                    .border_2()
                    .border_color(rgb(p.accent))
                    .bg(rgb(p.layer))
            })
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if !s.accept_media() {
                    return;
                }
                s.accept_local(
                    s.ws().key(),
                    paths.paths().iter().cloned().map(Local::File).collect(),
                    cx,
                );
                s.ws_mut().resting = false;
                s.compose.update(cx, |e, cx| e.focus(w, cx));
                cx.stop_propagation();
            }))
    }
}
