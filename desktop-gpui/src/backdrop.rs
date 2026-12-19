//! Freeze just the application's own window behind a modal. No screen capture,
//! file or clipboard. Work runs off the GPUI thread and includes child HWNDs.
use super::*;
#[cfg(not(target_family = "wasm"))]
use ::image::{Frame, RgbaImage, imageops};
#[cfg(not(target_family = "wasm"))]
use std::ptr::null_mut;
use std::sync::Arc;
#[cfg(not(target_family = "wasm"))]
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    Storage::Xps::PrintWindow,
    UI::WindowsAndMessaging::{GetClientRect, GetWindowThreadProcessId},
};
#[cfg(not(target_family = "wasm"))]
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

type Region = (i32, i32, i32, i32);
#[cfg(not(target_family = "wasm"))]
struct Frames {
    blur: RgbaImage,
    sharp: Option<RgbaImage>,
}
#[derive(Default)]
pub(super) struct Backdrop {
    #[cfg(not(target_family = "wasm"))]
    version: u64,
    #[cfg(not(target_family = "wasm"))]
    request: Option<(Size<Pixels>, f32, Instant)>,
    pub pending: bool,
    pub primed: bool,
    pub chart: Option<(Region, Arc<RenderImage>)>,
    pub frame: Option<Arc<RenderImage>>,
    pub started: Option<Instant>,
}
impl Popup {
    pub fn modal(self) -> bool {
        matches!(
            self,
            Popup::Settings | Popup::Usage | Popup::About | Popup::Folder | Popup::Resources
        )
    }
}

impl Studio {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn sync_backdrop(&mut self, modal: bool, w: &mut Window, cx: &mut Context<Self>) {
        let bg = &mut self.backdrop;
        if !(modal
            || self.workspace.is_none() && self.menu.as_ref().is_some_and(|m| m.which.modal()))
        {
            if bg.pending || bg.started.is_some() {
                bg.version += 1;
                bg.pending = false;
                bg.started = None;
                bg.request = None;
                bg.primed = false;
                if let Some((_, image)) = bg.chart.take() {
                    let _ = w.drop_image(image);
                }
                if let Some(old) = bg.frame.take() {
                    let _ = w.drop_image(old);
                }
            }
            return;
        }
        if let Some((size, scale, requested)) = bg.request {
            // Never take another snapshot of a dialog. A resize discards the
            // old background. If Windows is busy, open without the blur.
            if w.viewport_size() != size
                || w.scale_factor() != scale
                || bg.pending && requested.elapsed() >= Duration::from_millis(80)
            {
                bg.version += 1;
                bg.pending = false;
                bg.request = None;
                bg.started.get_or_insert_with(Instant::now);
                if let Some(old) = bg.frame.take() {
                    let _ = w.drop_image(old);
                }
            } else if bg.pending {
                w.request_animation_frame();
            }
        }
        if bg.pending || bg.started.is_some() {
            return;
        }
        let hwnd = HasWindowHandle::window_handle(&*w)
            .ok()
            .and_then(|raw| match raw.as_raw() {
                RawWindowHandle::Win32(v) => Some(v.hwnd.get() as usize),
                _ => None,
            });
        let Some(hwnd) = hwnd else {
            bg.started = Some(Instant::now());
            return;
        };
        bg.pending = true;
        bg.version += 1;
        let version = bg.version;
        let scale = w.scale_factor();
        let panel = if modal {
            bg.request = Some((w.viewport_size(), scale, Instant::now()));
            w.request_animation_frame();
            None
        } else {
            self.pane.visible_rect().filter(|_| self.motion)
        };
        cx.spawn(async move |weak, app| {
            let pixels = app
                .background_executor()
                .spawn(async move { capture(hwnd, scale, panel) })
                .await;
            let _ = weak.update(app, |s, cx| {
                if version != s.backdrop.version {
                    return;
                }
                if let Some(frames) = pixels {
                    let make_image = |pic| Arc::new(RenderImage::new([Frame::new(pic)]));
                    s.backdrop.frame = Some(make_image(frames.blur));
                    s.backdrop.chart = panel.zip(frames.sharp.map(make_image));
                }
                s.backdrop.pending = false;
                s.backdrop.started = Some(Instant::now());
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn sync_backdrop(&mut self, modal: bool, _: &mut Window, _: &mut Context<Self>) {
        if modal || self.workspace.is_none() && self.menu.as_ref().is_some_and(|m| m.which.modal())
        {
            self.backdrop.started.get_or_insert_with(Instant::now);
        } else {
            self.backdrop.started = None;
        }
    }

    pub(super) fn modal_fade(&self, w: &Window) -> f32 {
        if !self.motion {
            return 1.;
        }
        let t = self
            .backdrop
            .started
            .map_or(0., |i| (i.elapsed().as_secs_f32() / 0.18).min(1.));
        if t < 1. {
            w.request_animation_frame();
        }
        t * t * (3. - 2. * t)
    }
}
#[cfg(not(target_family = "wasm"))]
fn capture(handle: usize, scale: f32, panel: Option<Region>) -> Option<Frames> {
    let hwnd = handle as HWND;
    let mut rect = RECT::default();
    let mut pid = 0;
    // SAFETY: only ask Windows to render the live client of this process.
    // The negative height creates a top-down BGRA surface. Restore the previous
    // GDI object before releasing the bitmap. No borrowed pointer escapes.
    unsafe {
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid != std::process::id()
            || GetClientRect(hwnd, &mut rect) == 0
        {
            return None;
        }
        let (width, height) = (rect.right, rect.bottom);
        if width <= 0 || height <= 0 {
            return None;
        }
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if len > isize::MAX as usize {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut ptr = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let saved = SelectObject(dc, bitmap);
        let ok = !saved.is_null() && !ptr.is_null() && PrintWindow(hwnd, dc, 3) != 0;
        GdiFlush();
        let frame = if ok {
            let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), len);
            // WebView2 owns a child window. Keep just its pixels underneath
            // the blurred frame while the native child yields to the modal.
            let sharp = panel.and_then(|region| {
                copy_region(bytes, width as usize, height as usize, region, scale)
            });
            Some((
                sharp,
                reduce(
                    bytes,
                    width as usize,
                    height as usize,
                    (scale * 2.).round().max(1.) as usize,
                ),
            ))
        } else {
            None
        };
        SelectObject(dc, saved);
        DeleteObject(bitmap);
        DeleteDC(dc);
        // At half the logical resolution, sigma 2 gives a four-pixel blur.
        frame.map(|(sharp, small)| Frames {
            sharp,
            blur: imageops::blur(&small, 2.0),
        })
    }
}
#[cfg(not(target_family = "wasm"))]
fn copy_region(
    bytes: &[u8],
    width: usize,
    height: usize,
    (x, y, w, h): Region,
    scale: f32,
) -> Option<RgbaImage> {
    let scaled = |n: i32| (n as f32 * scale).round() as usize;
    let (x, y, w, h) = (scaled(x), scaled(y), scaled(w), scaled(h));
    if w == 0 || h == 0 || x + w > width || y + h > height {
        return None;
    }
    Some(RgbaImage::from_fn(w as u32, h as u32, |u, v| {
        let i = 4 * ((y + v as usize) * width + x + u as usize);
        ::image::Rgba([bytes[i], bytes[i + 1], bytes[i + 2], 255])
    }))
}
#[cfg(not(target_family = "wasm"))]
fn reduce(source: &[u8], w: usize, h: usize, step: usize) -> RgbaImage {
    let mut result = RgbaImage::new(w.div_ceil(step) as u32, h.div_ceil(step) as u32);
    for (x, y, color) in result.enumerate_pixels_mut() {
        let x = x as usize * step;
        let y = y as usize * step;
        let (mut b, mut g, mut r, mut n) = (0u32, 0u32, 0u32, 0u32);
        for row in y..(y + step).min(h) {
            let row_start = row * w * 4;
            let pixels = &source[row_start + 4 * x..row_start + 4 * (x + step).min(w)];
            for px in pixels.as_chunks::<4>().0 {
                b += px[0] as u32;
                g += px[1] as u32;
                r += px[2] as u32;
                n += 1;
            }
        }
        color.0 = [(b / n) as u8, (g / n) as u8, (r / n) as u8, 255];
    }
    result
}
#[cfg(test)]
mod tests {
    #[test]
    fn chart_handoff_honors_display_scale_and_window_edges() {
        let frame = [21u8; 4 * 8 * 6];
        let image = super::copy_region(&frame, 8, 6, (1, 1, 3, 2), 1.5).unwrap();
        assert_eq!(image.dimensions(), (5, 3));
        assert!(super::copy_region(&frame, 8, 6, (5, 4, 3, 2), 1.5).is_none());
    }
    #[test]
    fn downsampling_preserves_partial_edge_blocks_and_bgra() {
        let pic = super::reduce(&[1, 5, 20, 0, 3, 7, 40, 0, 4, 8, 9, 0], 3, 1, 2);
        assert_eq!(pic.dimensions(), (2, 1));
        assert_eq!(pic.get_pixel(0, 0).0, [2, 6, 30, 255]);
        assert_eq!(pic.get_pixel(1, 0).0, [4, 8, 9, 255]);
    }
}
