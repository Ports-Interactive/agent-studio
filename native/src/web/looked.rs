//! How the pages of the chats looked as they were seen last, for what lists them: a small picture of
//! each, kept in the app's data by the page and its version. It is a cache, which nobody waits for: a
//! page that has none shows its icon.
use crate::pictures::in_srgb;
use agent_studio_core::tool_output;
use gpui_kit::{App, AppContext as _};
use image::{DynamicImage, codecs::jpeg::JpegEncoder, imageops};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, SystemTime},
};

const FOLDER: &str = "page-pictures";
/// As wide as it shows anywhere, on a display that shows two pixels for one.
const WIDE: u32 = 640;
/// Its shape is that of what lists the pages, 16 by 10, from their top on.
const SHAPE: [u32; 2] = [16, 10];
const QUALITY: u8 = 82;
/// How long the picture of a page nobody opens any more stays.
const LASTS: Duration = Duration::from_hours(90 * 24);

/// What names the picture of a page: which page it is, and which version of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looks {
    page: String,
    version: String,
}

impl Looks {
    pub fn of(page: impl std::fmt::Display, version: impl std::fmt::Display) -> Self {
        Self {
            page: tool_output::key(&page.to_string()),
            version: tool_output::key(&version.to_string()),
        }
    }

    fn file(&self) -> String {
        format!("{}.{}.jpg", self.page, self.version)
    }
}

/// The pictures in the folder by their files, each with a number that changes as it does.
struct Kept {
    folder: PathBuf,
    files: Mutex<HashMap<String, u64>>,
}

static KEPT: OnceLock<Arc<Kept>> = OnceLock::new();

impl Kept {
    fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            files: Mutex::default(),
        }
    }

    fn files(&self) -> std::sync::MutexGuard<'_, HashMap<String, u64>> {
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Finds those that are there, without the ones that lay there for too long.
    fn find(&self) {
        let now = SystemTime::now();
        for file in std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
        {
            let made = file.metadata().and_then(|own| own.modified());
            let is_old =
                made.is_ok_and(|made| now.duration_since(made).is_ok_and(|own| own > LASTS));
            if is_old {
                let _ = std::fs::remove_file(file.path());
            } else if let Ok(name) = file.file_name().into_string() {
                self.files().entry(name).or_insert(0);
            }
        }
    }

    /// Keeps `picture`, a file of all the page showed, in place of those of its other versions. Answers
    /// whether it looks otherwise now.
    fn keep(&self, looks: &Looks, picture: &[u8]) -> Option<()> {
        let small = small(picture)?;
        let (name, begins) = (looks.file(), format!("{}.", looks.page));
        let path = self.folder.join(&name);
        if std::fs::read(&path).is_ok_and(|known| known == small) {
            return None;
        }
        std::fs::create_dir_all(&self.folder).ok()?;
        // Nobody reads a file that is written yet.
        let written = path.with_extension("new");
        std::fs::write(&written, small).ok()?;
        std::fs::rename(&written, &path).ok()?;
        let mut files = self.files();
        files.retain(|other, _| {
            let stays = !other.starts_with(&begins) || *other == name;
            if !stays {
                let _ = std::fs::remove_file(self.folder.join(other));
            }
            stays
        });
        *files.entry(name).or_insert(0) += 1;
        Some(())
    }

    fn get(&self, looks: &Looks) -> Option<(PathBuf, u64)> {
        let name = looks.file();
        let stamp = *self.files().get(&name)?;
        Some((self.folder.join(name), stamp))
    }
}

/// The top of a page's picture, small.
fn small(picture: &[u8]) -> Option<Vec<u8>> {
    let mut pixels = in_srgb(picture)?;
    let (width, height) = pixels.dimensions();
    let high = height.min(width * SHAPE[1] / SHAPE[0]).max(1);
    let mut top = imageops::crop(&mut pixels, 0, 0, width, high).to_image();
    if width > WIDE {
        let high = (high * WIDE / width).max(1);
        top = imageops::resize(&top, WIDE, high, imageops::FilterType::Triangle);
    }
    let mut file = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut file, QUALITY);
    let written = DynamicImage::ImageRgba8(top)
        .into_rgb8()
        .write_with_encoder(encoder);
    written.is_ok().then_some(file)
}

/// Has them kept in `data` from now on. Until then none are, as in a test.
pub fn open(data: PathBuf) {
    let kept = Arc::new(Kept::new(data.join(FOLDER)));
    if KEPT.set(kept.clone()).is_ok() {
        let _ = std::thread::Builder::new()
            .name("page-pictures".into())
            .spawn(move || kept.find());
    }
}

/// Keeps the picture of the page `looks` names, which a view took of all it shows.
pub fn keep(looks: Looks, picture: Arc<Vec<u8>>, cx: &App) {
    let Some(kept) = KEPT.get().cloned() else {
        return;
    };
    cx.spawn(async move |cx| {
        let keeps = cx.background_spawn(async move { kept.keep(&looks, &picture) });
        if keeps.await.is_some() {
            cx.update(App::refresh_windows);
        }
    })
    .detach();
}

/// The file of how a page looked, with a number that changes as that does.
pub fn picture_of(looks: &Looks) -> Option<(PathBuf, u64)> {
    KEPT.get()?.get(looks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    /// A page of `size`, red above and blue from the row `at` on.
    fn page([width, height]: [u32; 2], at: u32) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        let color = |y| Rgb(if y < at { [200, 30, 30] } else { [30, 30, 200] });
        RgbImage::from_fn(width, height, |_, y| color(y))
            .write_to(&mut file, ImageFormat::Png)
            .unwrap();
        file.into_inner()
    }

    #[test]
    fn a_page_is_kept_small_from_its_top_in_its_last_version_alone() {
        let folder = std::env::temp_dir().join(format!("page-pictures-{}", std::process::id()));
        let kept = Kept::new(folder.clone());
        let [first, second] = ["1", "2"].map(|version| Looks::of("chat/notes", version));
        let other = Looks::of("chat/tides", "1");
        assert!(kept.get(&first).is_none());
        // A page twice as high as wide: what shows of it is its top.
        kept.keep(&first, &page([1280, 2560], 800)).unwrap();
        kept.keep(&other, &page([320, 100], 100)).unwrap();
        let (path, stamp) = kept.get(&first).unwrap();
        let shown = image::load_from_memory(&std::fs::read(&path).unwrap())
            .unwrap()
            .into_rgb8();
        assert_eq!(shown.dimensions(), (640, 400));
        assert!(
            shown.get_pixel(320, 390).0[0] > 150,
            "none of what is below"
        );
        // Pictured again it is the same, or another one.
        assert!(kept.keep(&first, &page([1280, 2560], 800)).is_none());
        kept.keep(&first, &page([1280, 2560], 0)).unwrap();
        assert_ne!(kept.get(&first).unwrap().1, stamp);
        // Another version takes its place, and leaves other pages alone.
        kept.keep(&second, &page([1280, 800], 0)).unwrap();
        assert!(kept.get(&first).is_none() && !path.exists());
        assert!(kept.get(&second).is_some() && kept.get(&other).is_some());
        // The next start finds them.
        let next = Kept::new(folder.clone());
        next.find();
        assert!(next.get(&second).is_some() && next.get(&other).is_some());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
