//! Where a file goes that its user saves, as a browser has it: into Downloads, and never over another.
use crate::model::HasModel;
use gpui_kit::{App, AppContext as _, ImageFormat, SharedString, Task};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Write as _},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempPath};

/// What a file is called that is not whole yet.
const HIDDEN: &str = ".agent-studio-";

pub fn format_of(file: &[u8]) -> ImageFormat {
    match image::guess_format(file) {
        Ok(image::ImageFormat::Jpeg) => ImageFormat::Jpeg,
        Ok(image::ImageFormat::Gif) => ImageFormat::Gif,
        Ok(image::ImageFormat::WebP) => ImageFormat::Webp,
        _ => ImageFormat::Png,
    }
}

/// A file's own name, whatever folders lead to it.
fn own_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// The own name of a picture, with the ending its format asks for.
pub fn picture_name(name: &str, file: &[u8]) -> String {
    let name = own_name(name);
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

/// Where a browser saves to.
pub fn downloads(cx: &App) -> PathBuf {
    let core = cx.model().client.core();
    let downloads = core.and_then(|core| core.path().download_dir().ok());
    downloads.unwrap_or_else(std::env::temp_dir)
}

/// Writes `read`, a file called `name`, where a browser saves to, beside any of that name, and says so.
pub fn save_file(name: SharedString, read: Result<Vec<u8>, String>, cx: &mut App) -> Task<()> {
    let folder = downloads(cx);
    let saved = cx.background_spawn(async move {
        let file = read?;
        let name = match image::guess_format(&file).is_ok() {
            true => picture_name(&name, &file),
            false => own_name(&name).to_owned(),
        };
        let made = whole(&folder, |into| into.write_all(&file));
        let saved = made.and_then(|made| beside(made.into_temp_path(), &folder, &name));
        saved.map_err(|error| error.to_string())
    });
    tell(saved, cx)
}

/// Says where a file is once it is there, or why it never came.
fn tell(saved: Task<Result<PathBuf, String>>, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        let says = match saved.await {
            Ok(path) => {
                let folder = path.parent().and_then(Path::file_name);
                format!("Saved to {} as {}.", words(folder), words(path.file_name()))
            }
            Err(error) => format!("It was not saved: {error}"),
        };
        cx.update(|cx| crate::kit::tell(says, cx));
    })
}

fn words(name: Option<&OsStr>) -> String {
    name.unwrap_or_default().to_string_lossy().into_owned()
}

/// A file of a page's that the browser writes, which gets its name once it is whole.
#[cfg(target_os = "macos")]
pub struct Coming {
    at: TempPath,
    folder: PathBuf,
    name: String,
}

#[cfg(target_os = "macos")]
impl Coming {
    /// One that goes to Downloads as `name`.
    pub fn new(name: &str, cx: &App) -> io::Result<Self> {
        let at = format!("{HIDDEN}{}", uuid::Uuid::new_v4());
        Ok(Self {
            at: TempPath::try_from_path(std::env::temp_dir().join(at))?,
            folder: downloads(cx),
            name: own_name(name).to_owned(),
        })
    }

    /// Where it is written, which is nothing yet.
    pub fn at(&self) -> &Path {
        &self.at
    }

    /// It is whole, or never will be: what there is of it goes then.
    pub fn ends(self, how: Result<(), String>, cx: &mut App) {
        let saved = cx.background_spawn(async move {
            let Self { at, folder, name } = self;
            how?;
            beside(at, &folder, &name).map_err(|error| error.to_string())
        });
        tell(saved, cx).detach();
    }
}

/// A new file in `folder` that `write` makes, whole and without a name.
fn whole(
    folder: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<NamedTempFile> {
    let mut made = tempfile::Builder::new();
    // As a file its user makes, which others may read.
    #[cfg(unix)]
    made.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut made = made.prefix(HIDDEN).tempfile_in(folder)?;
    write(made.as_file_mut())?;
    Ok(made)
}

/// Has `write` make the file at `path`, which takes the place of the one there once it is whole.
pub fn replace(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    whole(folder, write)?.persist(path)?;
    Ok(())
}

/// Gives `made` the name `name` in `folder`, or the next that is free: `tides (2).csv` beside `tides.csv`. The disk
/// says which is as it gives it, since several may come at once, and since most take `Tides.csv` for the same.
fn beside(mut made: TempPath, folder: &Path, name: &str) -> io::Result<PathBuf> {
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() => (stem, format!(".{end}")),
        _ => (name, String::new()),
    };
    let mut path = folder.join(name);
    let mut others = 2u64..;
    loop {
        let failed = match made.persist_noclobber(&path) {
            Ok(()) => return Ok(path),
            Err(failed) => failed,
        };
        made = match failed.error.kind() {
            io::ErrorKind::AlreadyExists => {
                let at = others.next().ok_or(failed.error)?;
                path = folder.join(format!("{stem} ({at}){end}"));
                failed.path
            }
            // It was written on another disk than the folder's.
            io::ErrorKind::CrossesDevices => {
                let near = whole(folder, |_| Ok(()))?.into_temp_path();
                std::fs::copy(&failed.path, &near)?;
                near
            }
            _ => return Err(failed.error),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn names(folder: &Path) -> BTreeSet<String> {
        let files = std::fs::read_dir(folder).unwrap();
        files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// Saves a file with those bytes, and answers what it is called.
    fn save(folder: &Path, name: &str, bytes: &[u8]) -> String {
        let made = whole(folder, |into| into.write_all(bytes)).unwrap();
        let path = beside(made.into_temp_path(), folder, name).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        words(path.file_name())
    }

    #[test]
    fn a_file_that_cannot_be_written_leaves_the_one_it_was_to_replace() {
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
        assert_eq!(names(folder.path()).len(), 1);
    }

    #[test]
    fn files_of_one_name_go_beside_each_other() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        assert_eq!(save(folder, "tides.csv", b"one"), "tides.csv");
        assert_eq!(save(folder, "tides.csv", b"two"), "tides (2).csv");
        std::fs::create_dir(folder.join("tides (3).csv")).unwrap();
        assert_eq!(save(folder, "tides.csv", b"four"), "tides (4).csv");
        std::fs::remove_file(folder.join("tides.csv")).unwrap();
        assert_eq!(save(folder, "tides.csv", b"five"), "tides.csv");
        assert_eq!(save(folder, ".env", b""), ".env");
        assert_eq!(save(folder, ".env", b""), ".env (2)");
        // On a disk that tells them apart, as most of Linux's do, both keep their names.
        let same = folder.join("TIDES.CSV").exists();
        let next = save(folder, "Tides.CSV", b"six");
        assert_eq!(next, if same { "Tides (5).CSV" } else { "Tides.CSV" });
    }

    #[test]
    fn files_that_come_at_once_are_all_there() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let start = std::sync::Barrier::new(16);
        std::thread::scope(|threads| {
            for own in 0..16u8 {
                let start = &start;
                threads.spawn(move || {
                    start.wait();
                    let name = ["Final data.csv", "FINAL DATA.csv"][usize::from(own % 2)];
                    save(folder, name, &[own]);
                });
            }
        });
        let bytes = names(folder)
            .iter()
            .map(|name| std::fs::read(folder.join(name)).unwrap())
            .collect::<BTreeSet<_>>();
        assert_eq!(bytes, (0..16).map(|own| vec![own]).collect());
    }

    #[test]
    fn a_picture_is_saved_under_its_own_name() {
        let jpeg = [0xff, 0xd8, 0xff, 0xe0];
        assert_eq!(picture_name("C:\\shots\\screen.PNG", &[]), "screen.PNG");
        assert_eq!(picture_name("/home/me/photo", &jpeg), "photo.jpg");
        assert_eq!(picture_name("View image", &[]), "View image.png");
        assert_eq!(picture_name("report.v2", &jpeg), "report.v2.jpg");
    }
}
