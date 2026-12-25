//! What a right-click on a picture offers, as a browser does: to copy it and to save it.
use super::picture::Kept;
use crate::{
    model::HasModel,
    ui::{Item, Menu, menu},
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, ElementId, Entity, Image, ImageFormat, InteractiveElement,
    MouseButton, MouseDownEvent, ParentElement, SharedString, Window,
};
use image::{
    ImageDecoder as _,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use std::{
    fs::File,
    io::{self, Cursor, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};

/// The menu of a picture, while it is open.
#[derive(Default)]
struct Opened(Option<Entity<Menu>>);

/// Has a right-click on `element` open the menu of the picture `kept`, which is saved as `name` unless
/// the user says otherwise.
pub fn with_menu<E: InteractiveElement + ParentElement>(
    element: E,
    id: ElementId,
    kept: &Entity<Kept>,
    name: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> E {
    let opened = window.use_keyed_state(id.clone(), cx, |_, _| Opened::default());
    let open = opened.read(cx).0.clone();
    let view = open.map(|open| {
        let closes = opened.clone();
        menu(id, "Picture", &open, items(kept, name), move |_, cx| {
            closes.update(cx, |opened, cx| {
                opened.0 = None;
                cx.notify();
            });
        })
    });
    let read = kept.clone();
    element
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                if read.read(cx).picture().is_none() {
                    return;
                }
                let open = Menu::open(event.position, window, cx);
                let open = cx.new(|_| open);
                opened.update(cx, |opened, cx| {
                    opened.0 = Some(open);
                    cx.notify();
                });
                cx.stop_propagation();
            },
        )
        .children(view)
}

pub fn items(kept: &Entity<Kept>, name: &SharedString) -> Vec<Item> {
    let (copied, saved, name) = (kept.clone(), kept.clone(), name.clone());
    vec![
        Item::new("copy", "Copy image", "copy", move |_, cx| {
            copy(&copied, cx);
        }),
        Item::new("save", "Save image as…", "download", move |_, cx| {
            save(&saved, &name, cx);
        }),
    ]
}

fn format_of(file: &[u8]) -> ImageFormat {
    match image::guess_format(file) {
        Ok(image::ImageFormat::Jpeg) => ImageFormat::Jpeg,
        Ok(image::ImageFormat::Gif) => ImageFormat::Gif,
        Ok(image::ImageFormat::WebP) => ImageFormat::Webp,
        _ => ImageFormat::Png,
    }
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

/// A file's own name, whatever folders lead to it, with the ending its format asks for.
fn file_name(name: &str, file: &[u8]) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let ending = match format_of(file) {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Gif => "gif",
        ImageFormat::Webp => "webp",
        _ => "png",
    };
    let has_ending = name.rsplit_once('.').is_some_and(|(stem, last)| {
        let known = ["png", "jpg", "jpeg", "gif", "webp"];
        !stem.is_empty() && known.contains(&last.to_ascii_lowercase().as_str())
    });
    match has_ending {
        true => name.to_owned(),
        false => format!("{name}.{ending}"),
    }
}

fn save(kept: &Entity<Kept>, name: &SharedString, cx: &mut App) {
    let file = kept.read(cx).file(cx);
    let name = name.clone();
    let nav = cx.model().nav.clone();
    cx.spawn(async move |cx| {
        let saved = async {
            let file = file.await?;
            let asked = cx.update(|cx| {
                cx.prompt_for_new_path(&downloads(cx), Some(&file_name(&name, &file)))
            });
            let Ok(Ok(Some(path))) = asked.await else {
                return Ok(());
            };
            write(path, file, cx).await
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
pub fn save_to_downloads(kept: &Entity<Kept>, name: &SharedString, cx: &mut App) {
    let (file, name) = (kept.read(cx).file(cx), name.clone());
    cx.spawn(async move |cx| {
        let read = file.await.map(|file| file.to_vec());
        cx.update(|cx| save_file(name, read, cx));
    })
    .detach();
}

/// Writes `read`, a file called `name`, where a browser saves to, beside any of that name.
pub fn save_file(name: SharedString, read: Result<Vec<u8>, String>, cx: &mut App) {
    let folder = downloads(cx);
    cx.spawn(async move |cx| {
        let saved = async {
            let file: Arc<[u8]> = read?.into();
            let picture = image::guess_format(&file).is_ok();
            let own = name.rsplit(['/', '\\']).next().unwrap_or(&name).to_owned();
            let own = if picture { file_name(&own, &file) } else { own };
            let path = cx.background_spawn({
                let folder = folder.clone();
                async move { free(&folder, &own) }
            });
            let path = path.await;
            write(path.clone(), file, cx).await?;
            let name = path
                .file_name()
                .map(|own| own.to_string_lossy().into_owned());
            Ok::<_, String>(name.unwrap_or_default())
        };
        let says = match saved.await {
            Ok(name) => format!("Saved to Downloads as {name}."),
            Err(error) => format!("It was not saved: {error}"),
        };
        cx.update(|cx| crate::kit::tell(says, cx));
    })
    .detach();
}

/// A path in `folder` for a file called `name` that no other has: `tides (2).csv` beside `tides.csv`.
fn free(folder: &Path, name: &str) -> PathBuf {
    let whole = folder.join(name);
    if !whole.exists() {
        return whole;
    }
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() => (stem, format!(".{end}")),
        _ => (name, String::new()),
    };
    let mut others = (2..).map(|at| folder.join(format!("{stem} ({at}){end}")));
    others.find(|path| !path.exists()).unwrap_or(whole)
}

/// Where a browser saves to.
fn downloads(cx: &App) -> PathBuf {
    let core = cx.model().client.core();
    let downloads = core.and_then(|core| core.path().download_dir().ok());
    downloads.unwrap_or_else(std::env::temp_dir)
}

async fn write(path: PathBuf, file: Arc<[u8]>, cx: &gpui_kit::AsyncApp) -> Result<(), String> {
    let written = cx.background_spawn(async move { replace(&path, |into| into.write_all(&file)) });
    written.await.map_err(|error| error.to_string())
}

/// Has `write` make the file at `path`, which takes the place of the one there once it is whole.
fn replace(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut made = tempfile::Builder::new();
    // As a file its user makes, which others may read.
    #[cfg(unix)]
    made.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut made = made.prefix(".agent-studio-").tempfile_in(folder)?;
    write(made.as_file_mut())?;
    made.persist(path)?;
    Ok(())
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

    #[test]
    fn a_picture_that_cannot_be_written_leaves_the_file_it_was_to_replace() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("holiday.png");
        std::fs::write(&path, b"the picture that was there").unwrap();
        // The disk fills up in the middle of it.
        let full = replace(&path, |into| {
            into.write_all(b"half")?;
            Err(io::ErrorKind::StorageFull.into())
        });
        assert_eq!(full.unwrap_err().kind(), io::ErrorKind::StorageFull);
        assert_eq!(std::fs::read(&path).unwrap(), b"the picture that was there");
        replace(&path, |into| into.write_all(b"another")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"another");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn a_picture_is_saved_under_its_own_name() {
        let jpeg = [0xff, 0xd8, 0xff, 0xe0];
        assert_eq!(file_name("C:\\shots\\screen.PNG", &[]), "screen.PNG");
        assert_eq!(file_name("/home/me/photo", &jpeg), "photo.jpg");
        assert_eq!(file_name("View image", &[]), "View image.png");
        assert_eq!(file_name("report.v2", &jpeg), "report.v2.jpg");
    }
}
