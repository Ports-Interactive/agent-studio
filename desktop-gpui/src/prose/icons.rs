//! Link marks never request an arbitrary resource through the GPUI image
//! loader. A verified controller receives only the site's canonical origin.
use super::Request;
use async_channel::Sender;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui_kit::{App, Global, RenderImage};
use image::{Frame, ImageFormat, ImageReader, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::{
    collections::{HashMap, VecDeque},
    io::Cursor,
    sync::Arc,
};

// Match the v1 per-session decoration cache and network concurrency.
// Uncached links keep their text, activation and generic mark.
const CACHE_SIZE: usize = 500;
const PARALLEL: usize = 4;
const SIDE: u32 = 64;
const DATA_URL_BYTES: usize = 400_000;

#[derive(Default)]
struct Cache {
    generation: Arc<()>,
    slots: HashMap<String, Option<Arc<RenderImage>>>,
    queue: VecDeque<String>,
    active: usize,
}
impl Cache {
    fn schedule(&mut self, origin: &str) -> bool {
        if self.slots.contains_key(origin) || self.slots.len() >= CACHE_SIZE {
            return false;
        }
        self.slots.insert(origin.to_string(), None);
        self.queue.push_back(origin.to_string());
        true
    }
    fn next(&mut self) -> Option<String> {
        if self.active == PARALLEL {
            return None;
        }
        let value = self.queue.pop_front()?;
        self.active += 1;
        Some(value)
    }
    fn finish(
        &mut self,
        generation: &Arc<()>,
        origin: String,
        image: Option<Arc<RenderImage>>,
    ) -> bool {
        if !Arc::ptr_eq(&self.generation, generation) {
            return false;
        }
        self.active -= 1;
        self.slots.insert(origin, image);
        true
    }
    fn release(self, cx: &mut App) {
        for image in self.slots.into_values().flatten() {
            cx.drop_image(image, None);
        }
    }
}

struct Session {
    requests: Sender<Request>,
    cache: Option<Cache>,
    control: Option<Box<dyn Fn(&'static str) -> gpui_kit::AnyElement>>,
}
impl Global for Session {}

/// Install a private per-session request channel. Icon loading is opt-in.
/// Use site_icons again after each new install.
pub fn install(cx: &mut App, requests: Sender<Request>) {
    clear(cx);
    cx.set_global(Session {
        requests,
        cache: None,
        control: None,
    });
    cx.refresh_windows();
}
/// The isolated application probe records control bounds only.
pub fn inspect(cx: &mut App, control: impl Fn(&'static str) -> gpui_kit::AnyElement + 'static) {
    cx.global_mut::<Session>().control = Some(Box::new(control));
}
pub(super) fn control(cx: &App, key: &'static str) -> Option<gpui_kit::AnyElement> {
    cx.try_global::<Session>()?.control.as_ref().map(|f| f(key))
}
pub fn site_icons(enabled: bool, cx: &mut App) {
    let Some(session) = cx.try_global::<Session>() else {
        return;
    };
    if session.cache.is_some() == enabled {
        return;
    }
    let slot = &mut cx.global_mut::<Session>().cache;
    if enabled {
        *slot = Some(Cache::default());
    } else if let Some(cache) = slot.take() {
        cache.release(cx);
    }
    cx.refresh_windows();
}
pub fn clear(cx: &mut App) {
    if cx.has_global::<Session>() {
        let old = cx.remove_global::<Session>();
        old.requests.close();
        if let Some(cache) = old.cache {
            cache.release(cx);
        }
        cx.refresh_windows();
    }
}
pub(super) fn requests(cx: &App) -> Option<Sender<Request>> {
    cx.try_global::<Session>()
        .map(|s| &s.requests)
        .filter(|s| !s.is_closed())
        .cloned()
}
pub(super) fn mark(origin: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    let current = cx.try_global::<Session>()?.cache.as_ref()?;
    if let Some(image) = current.slots.get(origin) {
        return image.clone();
    }
    if current.slots.len() < CACHE_SIZE
        && cx.global_mut::<Session>().cache.as_mut()?.schedule(origin)
    {
        cx.defer(pump);
    }
    None
}

fn pump(cx: &mut App) {
    let Some(requests) = requests(cx) else {
        return;
    };
    let Some(cache) = cx.global_mut::<Session>().cache.as_mut() else {
        return;
    };
    let generation = cache.generation.clone();
    let mut pending = vec![];
    while let Some(origin) = cache.next() {
        pending.push(origin);
    }
    for origin in pending {
        let generation = generation.clone();
        let (reply, response) = async_channel::bounded(1);
        let request = Request::SiteIcon {
            origin: origin.clone(),
            reply,
        };
        let messages = requests.clone();
        let worker = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let data = if messages.send(request).await.is_ok() {
                response.recv().await.ok().flatten()
            } else {
                None
            };
            let image = if let Some(data) = data {
                worker.spawn(async move { decode(&data) }).await
            } else {
                None
            };
            let ready = image.is_some();
            cx.update(|cx| {
                if cx.has_global::<Session>()
                    && let Some(cache) = cx.global_mut::<Session>().cache.as_mut()
                    && cache.finish(&generation, origin, image)
                {
                    if ready {
                        cx.refresh_windows();
                    }
                    pump(cx);
                }
            });
        })
        .detach();
    }
}

fn decode(value: &str) -> Option<Arc<RenderImage>> {
    if value.len() > DATA_URL_BYTES {
        return None;
    }
    let (mime, data) = value.strip_prefix("data:image/")?.split_once(";base64,")?;
    let bytes = STANDARD.decode(data).ok()?;
    let mut image = match mime {
        "svg+xml" => svg(std::str::from_utf8(&bytes).ok()?)?,
        _ => {
            let format = match mime {
                "png" => ImageFormat::Png,
                "jpeg" | "jpg" => ImageFormat::Jpeg,
                "gif" => ImageFormat::Gif,
                "webp" => ImageFormat::WebP,
                "x-icon" | "ico" | "vnd.microsoft.icon" => ImageFormat::Ico,
                _ => return None,
            };
            let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
            // The host caps the compressed icon. Also bound the *decoded*
            // third-party decoration in case it claims an enormous canvas.
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(4096);
            limits.max_image_height = Some(4096);
            limits.max_alloc = Some(64 * 1024 * 1024);
            reader.limits(limits);
            reader.decode().ok()?.thumbnail(SIDE, SIDE).into_rgba8()
        }
    };
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

fn svg(text: &str) -> Option<RgbaImage> {
    // Never use a file or external reference from an untrusted site's SVG.
    // The default resolver would otherwise allow local filesystem reads.
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(text, &options).ok()?;
    let size = tree.size();
    let side = SIDE as f32;
    let ratio = side / size.width().max(size.height());
    if !ratio.is_finite() || ratio <= 0. {
        return None;
    }
    let transform = tiny_skia::Transform::from_row(
        ratio,
        0.,
        0.,
        ratio,
        (side - size.width() * ratio) / 2.,
        (side - size.height() * ratio) / 2.,
    );
    let mut pixmap = tiny_skia::Pixmap::new(SIDE, SIDE)?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    if pixmap.pixels().iter().all(|pixel| pixel.alpha() == 0) {
        return None;
    }
    RgbaImage::from_raw(SIDE, SIDE, pixmap.take_demultiplied())
}

#[cfg(test)]
mod tests {
    use super::{Cache, PARALLEL, SIDE, STANDARD, decode};
    use base64::Engine as _;

    #[test]
    fn duplicate_marks_share_reading_slots_and_stale_session_replies_are_ignored() {
        let mut cache = Cache::default();
        let first = cache.generation.clone();
        for i in 0..PARALLEL + 1 {
            assert!(cache.schedule(&i.to_string()));
            assert!(!cache.schedule(&i.to_string()));
        }
        for i in 0..PARALLEL {
            assert_eq!(cache.next(), Some(i.to_string()));
        }
        assert_eq!(cache.next(), None);
        assert!(cache.finish(&first, "0".into(), None));
        assert_eq!(cache.next(), Some(PARALLEL.to_string()));
        assert!(!cache.schedule("0"));
        let mut replacement = Cache::default();
        assert!(replacement.schedule("0"));
        assert!(!replacement.finish(&first, "0".to_string(), None));
        assert_eq!(replacement.active, 0);
        assert_eq!(replacement.next().as_deref(), Some("0"));
    }
    #[test]
    fn svg_marks_are_local_static_pixels_and_do_not_resolve_other_resources() {
        let data = |source: &str| format!("data:image/svg+xml;base64,{}", STANDARD.encode(source));
        let icon=decode(&data(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" fill="red"/></svg>"#)).unwrap();
        assert_eq!(icon.frame_count(), 1);
        assert_eq!(icon.as_bytes(0).unwrap().len(), (SIDE * SIDE * 4) as usize);
        assert_eq!(&icon.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255]);
        assert!(decode(&data(r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="https://fixture.invalid/example.png" width="24" height="24"/></svg>"#)).is_none());
        for bad in [
            "not an image",
            "data:text/html;base64,AAAA",
            "data:image/png;base64,AAAA",
            "data:image/gif;base64,!!!!",
            "data:image/svg+xml;base64,PHN2Zy8+;",
        ] {
            assert!(decode(bad).is_none());
        }
    }
}
