//! What a reply shows: images, tables, documents, 3D models, videos,
//! sounds and visuals in the chat, each opened large, and files compared side by side.
//!
//! What a file holds, the rows of a table, a sound that plays, a model's page, lives on a shelf
//! (shelf.rs) for as long as its chat is on screen. Its card in the chat (group.rs) and the viewer that
//! covers the window (viewer.rs) show the same one.
mod beside;
mod card;
mod coming;
mod compare;
mod compare_card;
mod corners;
mod document;
mod drawings;
mod file;
mod grid;
mod group;
mod image;
mod lighting;
mod media_time;
mod model;
mod model_card;
pub mod picture;
mod picture_menu;
mod player;
mod result;
mod room;
mod saving;
mod shelf;
mod shown;
mod sound;
mod surface;
mod sync;
mod table;
mod table_card;
mod tables;
#[cfg(test)]
pub(crate) mod tests;
mod turntable;
mod video;
mod viewed;
mod viewer;
mod visual;
mod zoom;
mod zoomable;

use crate::{
    chat::{Of, Piece, View},
    frame::At,
    kit::El,
    look::HasLook,
    model::{Chat, FileKind, HasModel, Image},
};
use gpui_kit::{AnyElement, AnyView, App, Entity, IntoElement, Pixels, SharedString, Task, Window};
use std::rc::Rc;

pub use card::{round, waits};
pub use coming::{coming, is_coming, sending};
pub use drawings::answer_devices;
pub use group::Stretch;
pub use result::{ResultImage, read_again, seen_images, small_images, whole_images};
#[cfg(target_os = "macos")]
pub use saving::Coming;
pub use viewer::{is_open_large, is_read_large};

/// The visual that stands at its marker in a reply's answer, by its id.
pub fn visual(of: &Of, id: &str, cx: &mut App) -> Option<Piece> {
    visual::piece(of, id, cx)
}

/// The files of the group `id`, at its marker in a reply's answer or after it. Images sent one call at
/// a time and placed right after one another stand together, all of them with the first: the others
/// have no pieces of their own.
pub fn files(of: &Of, id: &str, cx: &mut App) -> Vec<Piece> {
    group::pieces(of, id, cx)
}

/// What of a message stands below one another, its text no higher than `most`.
pub fn stretches(of: &Of, view: View, most: f64, cx: &mut App) -> Vec<Stretch> {
    group::stretches(of, view, most, cx)
}

/// Has the videos and sounds a message shows play at once when its reader comes to them: `most` of
/// those not on screen, the last ones first of a message `above` what is. Answers how many do.
pub fn get_ready(of: &Of, above: bool, most: usize, window: &mut Window, cx: &mut App) -> usize {
    group::get_ready(of, above, most, window, cx)
}

/// The images of a message of the user's, over its text.
pub fn attached(images: &[Image], cx: &mut App) -> Option<El> {
    if images.is_empty() {
        return None;
    }
    let all: Vec<_> = images.iter().map(|image| (image.clone(), None)).collect();
    let open = move |at, _: &mut Window, cx: &mut App| open_image(all.clone(), at, cx);
    Some(image::attached(images, open, cx))
}

/// A file a reply of a chat showed, as the side panel lists it.
#[derive(Clone)]
pub struct Listed {
    pub message: SharedString,
    pub group: SharedString,
    pub place: usize,
    pub name: SharedString,
    pub size: SharedString,
    pub kind: FileKind,
    of: Of,
    shown: shown::Shown,
}

/// What each reply of the chat showed, the last first.
pub fn listed(chat: &Entity<Chat>, id: &SharedString, cx: &App) -> Vec<Listed> {
    let mut all = Vec::new();
    for message in chat.read(cx).messages.iter().rev() {
        for group in message.files() {
            let group = Rc::new(group.clone());
            for (place, file) in group.files.iter().enumerate() {
                let kind = shown::kind(file);
                if kind == FileKind::Unknown {
                    continue;
                }
                all.push(Listed {
                    message: message.id.clone(),
                    group: group.id.clone(),
                    place,
                    name: shown::pane_label(file).clone(),
                    size: crate::format::bytes(file.bytes).into(),
                    kind,
                    of: Of {
                        chat: chat.clone(),
                        chat_id: id.clone(),
                        message: message.id.clone(),
                        last: false,
                        read_only: false,
                    },
                    shown: shown::Shown {
                        group: group.clone(),
                        at: place,
                    },
                });
            }
        }
    }
    all
}

/// How a page looked, over all of the box that holds it: a picture the window keeps in `path`, whose
/// `stamp` changes as it does.
pub fn page_picture(path: &std::path::Path, stamp: u64, round: Pixels, cx: &mut App) -> AnyElement {
    let path = SharedString::from(path.to_string_lossy().into_owned());
    let id = SharedString::from(format!("page/{path}"));
    let held = picture::kept(&picture::Source::File { path, stamp }, cx);
    let around = cx.look().bg;
    let shown = picture::shown(id, &held).fit(picture::Fit::Cover);
    shown
        .unchecked()
        .rounded(round)
        .on(around)
        .into_any_element()
}

impl Listed {
    /// The picture it is, over all of the box that holds it.
    pub fn picture(&self, round: Pixels, cx: &mut App) -> AnyElement {
        let kept = shelf::Kept::of_shown(&self.of, &self.shown, cx);
        let image = image::Pictured::of(&kept);
        let held = picture::kept(&image.source, cx);
        let around = cx.look().bg;
        let shown = picture::shown(kept.element("panel/thumb"), &held);
        let shown = shown
            .fit(picture::Fit::Cover)
            .unchecked()
            .rounded(round)
            .on(around);
        shown.into_any_element()
    }
}

/// Opens a page an agent made as large as the window, by what the side panel knows it by.
pub fn open_page(chat: &SharedString, at: &At, cx: &mut App) {
    viewer::open_page(chat, at, cx);
}

/// Opens an image of the user's large, among those beside it.
pub fn open_image(images: Vec<(Image, Option<(u32, u32)>)>, place: usize, cx: &mut App) {
    let opened = images.get(place).map(|(image, _)| image.id.clone());
    let pictured = |(image, size): &(Image, Option<(u32, u32)>)| {
        let pictured = image::Pictured::of_message(image)?;
        let size = pictured.size.or(*size);
        Some((image.id.clone(), image::Pictured { size, ..pictured }))
    };
    let shown: Vec<_> = images.iter().filter_map(pictured).collect();
    let at = shown.iter().position(|(id, _)| Some(id) == opened.as_ref());
    if let Some(at) = at {
        let shown = shown.into_iter().map(|(_, image)| image).collect();
        viewer::open_these(shown, at, cx);
    }
}

/// Opens a file a reply showed large, by the group it came in and its place there, among everything
/// its chat shows.
pub fn open_file(
    chat: &SharedString,
    message: &SharedString,
    group: &SharedString,
    place: usize,
    cx: &mut App,
) {
    if let Some(of) = of(chat, message, cx) {
        viewer::open_place(&of, group, place, cx);
    }
}

/// Saves the same file where a browser would.
pub fn save_file(
    chat: &SharedString,
    message: &SharedString,
    group: &SharedString,
    place: usize,
    cx: &mut App,
) -> Task<()> {
    match of(chat, message, cx) {
        Some(of) => viewer::save_place(&of, group, place, cx),
        None => Task::ready(()),
    }
}

/// The same file at full size, for the panel beside its chat to hold, and whether it is as high as it
/// asks for rather than as the room it is given. None where there is no such file.
pub fn beside(
    chat: &SharedString,
    message: &SharedString,
    group: &SharedString,
    place: usize,
    cx: &mut App,
) -> Option<(AnyView, bool)> {
    let of = of(chat, message, cx)?;
    let view = beside::FileBeside::open(&of, group, place, cx)?;
    let small = view.read(cx).is_small();
    Some((view.into(), small))
}

/// A message of a chat that is on screen, and so held whole.
fn of(chat: &SharedString, message: &SharedString, cx: &mut App) -> Option<Of> {
    let workspace = cx.model().workspace.clone();
    let held = workspace.update(cx, |workspace, cx| workspace.hold(chat, cx))?;
    Some(Of {
        chat: held,
        chat_id: chat.clone(),
        message: message.clone(),
        last: false,
        read_only: false,
    })
}
