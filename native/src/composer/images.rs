//! Images attached to the message being written (src/lib/images.ts): read from files, the clipboard
//! and drops off the window's thread, kept by the app's image store under the hash of their bytes,
//! and drawn small over the text. A message or a draft holds only a reference to each.
use crate::{
    client::Client,
    model::{HasModel, Image, new_id},
    pictures::in_srgb,
};
use agent_studio_core::chat_images::{hash, image_type, valid_hash};
use futures::{FutureExt, future::Shared};
use gpui_kit::{
    App, AppContext as _, ClipboardEntry, ClipboardItem, Context, Entity, ExternalPaths, Global,
    ImageFormat, RenderImage, SharedString, Task,
};
use image::{
    DynamicImage, Frame, RgbaImage,
    imageops::{FilterType, resize},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The largest an image is drawn small, on a display at three pixels to the point.
const SMALL: (u32, u32) = (96 * 3, 70 * 3);

/// An image a message or a draft names: where the image store keeps it (`StoredImage`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attached {
    pub id: SharedString,
    pub name: SharedString,
    pub media_type: SharedString,
    pub hash: SharedString,
    pub bytes: u64,
}

impl Attached {
    /// One as it is saved, or none where it is no image a message can name.
    pub fn read(value: &Value) -> Option<Self> {
        let image = Self::deserialize(value).ok()?;
        let known = ["image/png", "image/jpeg", "image/webp"].contains(&&*image.media_type)
            && valid_hash(&image.hash)
            && uuid::Uuid::parse_str(&image.id).is_ok();
        (known && !image.name.is_empty() && image.bytes > 0).then_some(image)
    }

    /// One of a sent or queued message, attached again.
    pub fn again(image: &Image) -> Option<Self> {
        Some(Self {
            id: new_id(),
            name: image.name.clone(),
            media_type: image.media_type.clone(),
            hash: image.hash.clone()?,
            bytes: image.bytes?,
        })
    }

    /// It as a message shows one.
    pub fn image(&self) -> Image {
        Image {
            id: self.id.clone(),
            name: self.name.clone(),
            media_type: self.media_type.clone(),
            hash: Some(self.hash.clone()),
            bytes: Some(self.bytes),
            ..Image::default()
        }
    }
}

/// An image as it comes to the composer.
pub enum Source {
    File(PathBuf),
    /// From the clipboard, which names none.
    Pasted(ImageFormat, Vec<u8>),
}

impl Source {
    pub fn files(paths: &ExternalPaths) -> Vec<Self> {
        paths.paths().iter().cloned().map(Self::File).collect()
    }

    /// The images of what was copied, or none where it is text.
    pub fn copied(item: ClipboardItem) -> Vec<Self> {
        let entries = item.into_entries();
        let images = entries.flat_map(|entry| match entry {
            ClipboardEntry::Image(image) => vec![Self::Pasted(image.format, image.bytes)],
            ClipboardEntry::ExternalPaths(paths) => Self::files(&paths),
            _ => Vec::new(),
        });
        images.collect()
    }

    /// What it is called, and its bytes in a format an agent takes.
    fn open(self) -> Result<(String, Vec<u8>), String> {
        match self {
            Self::File(path) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let name = name.to_string_lossy().into_owned();
                if !is_image(&path) {
                    return Err("Choose a PNG, JPEG, or WebP image.".into());
                }
                let bytes = std::fs::read(&path).map_err(|_| format!("Could not read {name}."))?;
                Ok((name, bytes))
            }
            Self::Pasted(ImageFormat::Jpeg, bytes) => Ok(("image.jpg".into(), bytes)),
            Self::Pasted(ImageFormat::Webp, bytes) => Ok(("image.webp".into(), bytes)),
            Self::Pasted(ImageFormat::Png, bytes) => Ok(("image.png".into(), bytes)),
            // Any other, as a screenshot's bitmap, becomes a PNG, as a browser pastes one.
            Self::Pasted(_, bytes) => {
                let name = "image.png".to_owned();
                let unread = format!("{name}: this image could not be opened.");
                let pixels = in_srgb(&bytes).ok_or(unread.clone())?;
                let mut file = Vec::new();
                DynamicImage::from(pixels)
                    .write_to(&mut Cursor::new(&mut file), image::ImageFormat::Png)
                    .map_err(|_| unread)?;
                Ok((name, file))
            }
        }
    }
}

/// Whether a file's name is that of an image an agent takes, as a browser tells its type.
fn is_image(path: &Path) -> bool {
    let extension = path.extension().map(|it| it.to_ascii_lowercase());
    let known = ["png", "jpg", "jpeg", "jfif", "pjpeg", "pjp", "webp"];
    extension.is_some_and(|it| known.iter().any(|known| it == *known))
}

/// An image just attached: its reference, its bytes, and how it is drawn small.
pub struct Opened {
    pub image: Attached,
    bytes: Vec<u8>,
    small: Arc<RenderImage>,
    size: (u32, u32),
}

/// Reads an image, off the window's thread, or says why it cannot be attached.
pub fn open(source: Source) -> Result<Opened, String> {
    let (name, bytes) = source.open()?;
    if bytes.is_empty() {
        return Err(format!("{name}: this image is empty."));
    }
    let media_type =
        image_type(&bytes).ok_or_else(|| format!("{name}: this file is not a valid image."))?;
    let (small, size) =
        small(&bytes).ok_or_else(|| format!("{name}: this image could not be opened."))?;
    let image = Attached {
        id: new_id(),
        name: name.into(),
        media_type: media_type.into(),
        hash: hash(&bytes).into(),
        bytes: bytes.len() as u64,
    };
    Ok(Opened {
        image,
        bytes,
        small,
        size,
    })
}

/// An image at the size it is drawn over the text, whole and in its own shape, and how large it is. A smaller one is
/// made as large: GPUI draws one larger than it is with a rim of what lies beside it in memory.
fn small(file: &[u8]) -> Option<(Arc<RenderImage>, (u32, u32))> {
    let pixels = in_srgb(file)?;
    let (wide, high) = pixels.dimensions();
    let share = (SMALL.0 as f32 / wide as f32).min(SMALL.1 as f32 / high as f32);
    let to = |side: u32| ((side as f32 * share).round() as u32).max(1);
    let filter = match share < 1. {
        true => FilterType::Lanczos3,
        false => FilterType::Triangle,
    };
    let mut pixels: RgbaImage = resize(&pixels, to(wide), to(high), filter);
    // GPUI's images are blue first.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let frame = Frame::new(pixels);
    let small = RenderImage::new(smallvec::smallvec![frame]);
    Some((Arc::new(small), (wide, high)))
}

/// An image as it is drawn over the text.
#[derive(Clone, Default)]
pub enum Small {
    #[default]
    Reading,
    Ready(Arc<RenderImage>),
    /// Neither this device nor the relay has it.
    Missing,
}

type Keeping = Shared<Task<Result<(), SharedString>>>;

#[derive(Default)]
struct Held {
    /// Its bytes, until the app keeps them.
    bytes: Option<Arc<Vec<u8>>>,
    keeping: Option<Keeping>,
    small: Small,
    /// How large it is, once that was read.
    size: Option<(u32, u32)>,
    reading: Option<Task<()>>,
}

/// The images of the drafts this window has, by the hash of their bytes: each is read once and kept
/// once, however many drafts name it and however often they are saved.
pub struct Images {
    client: Client,
    held: HashMap<SharedString, Held>,
}

struct Shown(Entity<Images>);

impl Global for Shown {}

impl Images {
    /// The window's own.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(shown) = cx.try_global::<Shown>() {
            return shown.0.clone();
        }
        let client = cx.model().client.clone();
        let images = cx.new(|_| Self {
            client,
            held: HashMap::new(),
        });
        cx.set_global(Shown(images.clone()));
        images
    }

    /// Takes an image just attached.
    pub fn take(&mut self, opened: Opened, cx: &mut Context<Self>) -> Attached {
        let held = self.held.entry(opened.image.hash.clone()).or_default();
        if held.keeping.is_none() {
            held.bytes = Some(Arc::new(opened.bytes));
        }
        (held.small, held.size) = (Small::Ready(opened.small), Some(opened.size));
        cx.notify();
        opened.image
    }

    /// Has the app keep these images, each once. All of them are tried, and the first that fails
    /// is told.
    pub fn keep(
        &mut self,
        images: &[Attached],
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let kept: Vec<(SharedString, Keeping)> = images
            .iter()
            .filter_map(|image| Some((image.hash.clone(), self.keep_one(image, cx)?)))
            .collect();
        if kept.is_empty() {
            return Task::ready(Ok(()));
        }
        cx.spawn(async move |images, cx| {
            let mut failed = None;
            for (hash, keeping) in kept {
                let Err(error) = keeping.await else { continue };
                // It is tried again with the next save.
                let _ = images.update(cx, |images, _| {
                    if let Some(held) = images.held.get_mut(&hash) {
                        held.keeping = None;
                    }
                });
                failed.get_or_insert(error);
            }
            failed.map_or(Ok(()), |error| Err(error.into()))
        })
    }

    /// Has this computer hold these images before a message names them, and for a reply that runs
    /// `elsewhere` the relay too: those attached here are kept, and those of an earlier start or
    /// another device are read from wherever they are.
    pub fn hold(
        &mut self,
        images: &[Attached],
        elsewhere: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let keeping = self.keep(images, cx);
        let others = images.iter().filter(|image| {
            let held = self.held.get(&image.hash);
            held.is_none_or(|held| held.keeping.is_none())
        });
        let others: Vec<Attached> = others.cloned().collect();
        let reading = self.readable(others.clone(), cx);
        let client = self.client.clone();
        let hashes: Vec<SharedString> = images.iter().map(|image| image.hash.clone()).collect();
        cx.spawn(async move |_, _| {
            keeping.await?;
            let (found, _) = reading.await;
            if let Some(lost) = others.iter().find(|image| !found.contains(image)) {
                return Err(format!("{} is not available on this device.", lost.name));
            }
            if elsewhere {
                let asked = json!({ "hashes": hashes });
                let lacking = client.call::<Vec<SharedString>>("upload_chat_images", asked);
                if !lacking.await?.is_empty() {
                    return Err("The relay did not take the images.".into());
                }
            }
            Ok(())
        })
    }

    /// Those of `images` this computer or the relay has, which are here from then on, and how many
    /// neither has.
    pub fn readable(
        &mut self,
        images: Vec<Attached>,
        cx: &mut Context<Self>,
    ) -> Task<(Vec<Attached>, usize)> {
        if images.is_empty() {
            return Task::ready((images, 0));
        }
        let read = images.into_iter().map(|image| {
            let hash = json!({ "hash": image.hash });
            (image, self.client.read("read_chat_image", hash))
        });
        let read: Vec<_> = read.collect();
        cx.background_spawn(async move {
            let (mut found, mut lost) = (Vec::new(), 0);
            for (image, read) in read {
                match read.await {
                    Ok(bytes) if !bytes.is_empty() => found.push(image),
                    _ => lost += 1,
                }
            }
            (found, lost)
        })
    }

    /// None of one the app keeps already.
    fn keep_one(&mut self, image: &Attached, cx: &mut Context<Self>) -> Option<Keeping> {
        let held = self.held.get_mut(&image.hash)?;
        if let Some(keeping) = &held.keeping {
            return Some(keeping.clone());
        }
        let bytes = held.bytes.clone()?;
        let (name, own) = (image.name.clone(), image.hash.clone());
        let client = self.client.clone();
        let keeping = cx.spawn(async move |images, cx| {
            #[derive(Deserialize)]
            struct Kept {
                hash: SharedString,
            }
            // Copied off the window's thread: it can be many megabytes.
            let stored = cx.background_spawn(async move {
                let stored = client.send::<Kept>("store_chat_image", (*bytes).clone());
                stored.await
            });
            match stored.await {
                Ok(kept) if kept.hash == own => {
                    let _ = images.update(cx, |images, _| {
                        if let Some(held) = images.held.get_mut(&own) {
                            held.bytes = None;
                        }
                    });
                    Ok(())
                }
                Ok(_) => Err(format!("{name} changed while it was kept.").into()),
                Err(error) => Err(format!("{name}: {error}").into()),
            }
        });
        let keeping = keeping.shared();
        held.keeping = Some(keeping.clone());
        Some(keeping)
    }

    /// How an image is drawn small: one of an earlier start of the app, or of another device, is
    /// read first.
    pub fn small(&mut self, image: &Attached, cx: &mut Context<Self>) -> Small {
        let held = self.held.entry(image.hash.clone()).or_default();
        if held.reading.is_none() && matches!(held.small, Small::Reading) {
            let hash = image.hash.clone();
            let read = self
                .client
                .read("read_chat_image", json!({ "hash": hash.clone() }));
            held.reading = Some(cx.spawn(async move |images, cx| {
                let drawn = cx.background_spawn(async move { small(&read.await.ok()?) });
                let drawn = drawn.await;
                let _ = images.update(cx, |images, cx| {
                    if let Some(held) = images.held.get_mut(&hash) {
                        held.size = drawn.as_ref().map(|(_, size)| *size);
                        held.small = drawn.map_or(Small::Missing, |(small, _)| Small::Ready(small));
                        held.reading = None;
                        cx.notify();
                    }
                });
            }));
        }
        held.small.clone()
    }

    /// How large an image is, where that was read.
    pub fn size(&self, image: &Attached) -> Option<(u32, u32)> {
        self.held.get(&image.hash)?.size
    }

    /// Reads again those nobody had, as once the relay is reached.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        let missing = |held: &&mut Held| matches!(held.small, Small::Missing);
        for held in self.held.values_mut().filter(missing) {
            held.small = Small::Reading;
            cx.notify();
        }
    }

    /// Lets go of every image but those `named` in a draft: one is read again if it comes back.
    pub fn hold_only(&mut self, named: &HashSet<SharedString>, cx: &mut Context<Self>) {
        self.held.retain(|hash, held| {
            let stays = named.contains(hash);
            if let (false, Small::Ready(small)) = (stays, &held.small) {
                cx.drop_image(small.clone(), None);
            }
            stays
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

    /// A PNG file of one colour.
    pub fn png(wide: u32, high: u32, shade: u8) -> Vec<u8> {
        let mut file = Vec::new();
        let pixels = vec![shade; (wide * high * 4) as usize];
        PngEncoder::new(&mut file)
            .write_image(&pixels, wide, high, ExtendedColorType::Rgba8)
            .unwrap();
        file
    }

    fn opened(name: &str, bytes: &[u8]) -> Result<Opened, String> {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        open(Source::File(path))
    }

    #[test]
    fn an_image_is_known_by_its_bytes() {
        let file = png(800, 200, 90);
        let whole = opened("One.PNG", &file).ok().unwrap();
        assert_eq!(
            (&*whole.image.name, whole.image.bytes),
            ("One.PNG", file.len() as u64)
        );
        assert_eq!(whole.image.media_type, "image/png");
        assert_eq!(whole.image.hash, hash(&file));
        let size = whole.small.size(0);
        assert_eq!((size.width.0, size.height.0), (288, 72));
        assert_eq!(whole.size, (800, 200));
        assert_eq!(Attached::read(&json!(whole.image)), Some(whole.image));
        // One smaller than its place fills it as well.
        let size = opened("dot.png", &png(2, 1, 90))
            .ok()
            .unwrap()
            .small
            .size(0);
        assert_eq!((size.width.0, size.height.0), (288, 144));
    }

    #[test]
    fn what_no_agent_takes_is_refused_in_words() {
        let refused = |name: &str, bytes: &[u8]| opened(name, bytes).err().unwrap();
        assert_eq!(
            refused("a.gif", b"GIF89a"),
            "Choose a PNG, JPEG, or WebP image."
        );
        assert_eq!(refused("a.png", b""), "a.png: this image is empty.");
        assert_eq!(
            refused("a.png", b"text"),
            "a.png: this file is not a valid image."
        );
        let damaged = &png(4, 4, 9)[..30];
        assert_eq!(
            refused("a.png", damaged),
            "a.png: this image could not be opened."
        );
        let gone = open(Source::File("Z:/nowhere/b.png".into())).err().unwrap();
        assert_eq!(gone, "Could not read b.png.");
    }

    #[test]
    fn what_is_pasted_is_a_png_unless_an_agent_takes_it_as_it_is() {
        let file = png(3, 2, 7);
        let mut bitmap = Vec::new();
        image::load_from_memory(&file)
            .unwrap()
            .write_to(&mut Cursor::new(&mut bitmap), image::ImageFormat::Bmp)
            .unwrap();
        let pasted = open(Source::Pasted(ImageFormat::Bmp, bitmap)).ok().unwrap();
        assert_eq!(
            (&*pasted.image.name, &*pasted.image.media_type),
            ("image.png", "image/png")
        );
        let own = open(Source::Pasted(ImageFormat::Png, file.clone()))
            .ok()
            .unwrap();
        assert_eq!(own.image.hash, hash(&file));
    }
}
