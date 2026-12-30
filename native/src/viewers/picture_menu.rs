//! What a right-click on a picture offers, as a browser does: to copy it and to save it.
use super::{
    picture::Kept,
    saving::{self, format_of},
};
use crate::{
    kit::{El, item, menu_here},
    model::HasModel,
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Entity, Image, ImageFormat, InteractiveElement as _,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Task, Window,
};
use image::{
    ImageDecoder as _,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use std::io::{Cursor, Write as _};

/// Has a right-click on `own` open the menu of the picture `kept`, which is saved as `name` unless the
/// user says otherwise.
pub fn with_menu(own: El, kept: &Entity<Kept>, name: &SharedString) -> El {
    let (kept, name) = (kept.clone(), name.clone());
    own.on_mouse_down(
        MouseButton::Right,
        move |event: &MouseDownEvent, window, cx| {
            if open(&kept, &name, event.position, window, cx) {
                cx.stop_propagation();
            }
        },
    )
}

/// Opens that menu at `at`, unless the picture is not there yet.
pub fn open(
    kept: &Entity<Kept>,
    name: &SharedString,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if kept.read(cx).picture().is_none() {
        return false;
    }
    let (kept, name) = (kept.clone(), name.clone());
    menu_here("picture", at).label("Picture").open(
        move |_, _| {
            let (copied, saved, name) = (kept.clone(), kept.clone(), name.clone());
            let copies = item("Copy image").icon("copy");
            let saves = item("Save image as…").icon("download");
            vec![
                copies.press(move |_, cx| copy(&copied, cx)).into(),
                saves.press(move |_, cx| save(&saved, &name, cx)).into(),
            ]
        },
        window,
        cx,
    );
    true
}

/// A picture's file as the clipboard takes it, which every other program reads: a PNG. GPUI would make
/// one of another format on the window's thread.
fn as_png(file: &[u8]) -> Option<Vec<u8>> {
    if format_of(file) == ImageFormat::Png {
        return Some(file.to_vec());
    }
    let mut reader = image::ImageReader::new(Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    reader.no_limits();
    let mut decoder = reader.into_decoder().ok()?;
    let turn = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turn) = turn {
        picture.apply_orientation(turn);
    }
    let mut png = Vec::new();
    let fast = PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive);
    picture.write_with_encoder(fast).ok()?;
    Some(png)
}

fn copy(kept: &Entity<Kept>, cx: &mut App) {
    let file = kept.read(cx).file(cx);
    let png = cx.background_spawn(async move { as_png(&file.await.ok()?) });
    cx.spawn(async move |cx| {
        let Some(png) = png.await else { return };
        cx.update(|cx| {
            let image = Image::from_bytes(ImageFormat::Png, png);
            cx.write_to_clipboard(ClipboardItem::new_image(&image));
        });
    })
    .detach();
}

fn save(kept: &Entity<Kept>, name: &SharedString, cx: &mut App) {
    let file = kept.read(cx).file(cx);
    let name = name.clone();
    let nav = cx.model().nav.clone();
    cx.spawn(async move |cx| {
        let saved = async {
            let file = file.await?;
            let asked = cx.update(|cx| {
                let name = saving::picture_name(&name, &file);
                cx.prompt_for_new_path(&saving::downloads(cx), Some(&name))
            });
            let Ok(Ok(Some(path))) = asked.await else {
                return Ok(());
            };
            let written =
                cx.background_spawn(
                    async move { saving::replace(&path, |into| into.write_all(&file)) },
                );
            written.await.map_err(|error| error.to_string())
        };
        if let Err(error) = saved.await {
            nav.update(cx, |nav, cx| {
                nav.tell(format!("The image was not saved: {error}"), cx)
            });
        }
    })
    .detach();
}

/// Saves a picture where a browser would, and says so.
pub fn save_to_downloads(kept: &Entity<Kept>, name: &SharedString, cx: &mut App) -> Task<()> {
    let (file, name) = (kept.read(cx).file(cx), name.clone());
    cx.spawn(async move |cx| {
        let read = file.await.map(|file| file.to_vec());
        cx.update(|cx| saving::save_file(name, read, cx)).await;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_goes_to_the_clipboard_as_a_png() {
        let mut jpeg = Vec::new();
        let picture = image::RgbImage::from_pixel(6, 4, image::Rgb([200, 20, 20]));
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&picture)
            .unwrap();
        let png = as_png(&jpeg).unwrap();
        assert_eq!(format_of(&png), ImageFormat::Png);
        assert_eq!(
            image::load_from_memory(&png)
                .unwrap()
                .to_rgb8()
                .dimensions(),
            (6, 4)
        );
        assert_eq!(as_png(&png).unwrap(), png);
        assert_eq!(as_png(b"\xff\xd8\xff\xe0 no photo"), None);
    }
}
