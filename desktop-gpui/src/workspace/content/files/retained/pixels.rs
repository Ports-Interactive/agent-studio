//! Tiny stills use the same pixelated treatment as ToolResultImage. Each
//! horizontal run shares an edge with its neighbour at the device pixel grid.
//! In particular the GPU must not sample the transparent atlas beyond a 1px tile.
use super::*;
use image::{ImageFormat, RgbaImage};
use std::sync::Arc;

struct Strip {
    x: u32,
    end: u32,
    y: u32,
    rgba: u32,
}

#[derive(Clone)]
pub(super) struct Stamps {
    pub(super) size: (u32, u32),
    strips: Arc<[Strip]>,
}

impl Stamps {
    pub(super) fn read((file, (width, height)): &DecodedPicture) -> Option<Self> {
        if *width >= 64 || *height >= 64 {
            return None;
        }
        // Keep animated formats on the normal animation path.
        let format = match file.format {
            gpui_kit::ImageFormat::Png => ImageFormat::Png,
            gpui_kit::ImageFormat::Jpeg => ImageFormat::Jpeg,
            _ => return None,
        };
        let data = image::load_from_memory_with_format(&file.bytes, format)
            .ok()?
            .to_rgba8();
        Some(Self::new(data))
    }

    fn new(data: RgbaImage) -> Self {
        let size = data.dimensions();
        let mut strips = Vec::new();
        for (y, row) in data.rows().enumerate() {
            let mut group = row.enumerate().peekable();
            while let Some((x, color)) = group.next() {
                if color[3] == 0 {
                    continue;
                }
                let mut end = x + 1;
                while group.next_if(|(_, next)| *next == color).is_some() {
                    end += 1;
                }
                strips.push(Strip {
                    x: x as u32,
                    end: end as u32,
                    y: y as u32,
                    rgba: u32::from_be_bytes(color.0),
                });
            }
        }
        Self {
            size,
            strips: strips.into(),
        }
    }

    pub(super) fn draw(self) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let scale = w.scale_factor();
                let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
                let x =
                    |i| snap(bounds.left() + bounds.size.width * (i as f32 / self.size.0 as f32));
                let y =
                    |i| snap(bounds.top() + bounds.size.height * (i as f32 / self.size.1 as f32));
                for band in self.strips.iter() {
                    let p = point(x(band.x), y(band.y));
                    let extent = size(x(band.end) - p.x, y(band.y + 1) - p.y);
                    if extent.width > px(0.) && extent.height > px(0.) {
                        w.paint_quad(fill(Bounds::new(p, extent), rgba(band.rgba)));
                    }
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::{RgbaImage, Stamps};
    #[test]
    fn keeps_alpha_and_pixel_boundaries_skipping_empty_space() {
        let row = vec![
            255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 2, 4, 6, 127,
        ];
        let stamps = Stamps::new(RgbaImage::from_raw(4, 1, row).unwrap());
        assert_eq!(stamps.size, (4, 1));
        let bands = stamps
            .strips
            .iter()
            .map(|s| (s.x, s.end, s.y, s.rgba))
            .collect::<Vec<_>>();
        assert_eq!(bands, vec![(0, 2, 0, 0xffffffff), (3, 4, 0, 0x0204067f)]);
    }
}
