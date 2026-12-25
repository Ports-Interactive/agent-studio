//! What a reply shows (docs/MIGRATION-2.0.md, ticket 12): images, tables, documents, 3D models, videos,
//! sounds and visuals in the chat, each opened large, and files compared side by side.
//!
//! What a file holds, the rows of a table, a sound that plays, a model's page, lives on a shelf
//! (shelf.rs) for as long as its chat is on screen. Its card in the chat (group.rs) and the viewer that
//! covers the window (viewer.rs) show the same one.
mod beside;
mod card;
mod compare;
mod compare_card;
mod corners;
mod document;
mod drawings;
mod file;
mod glass;
mod grid;
mod ground;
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
    chat::{Of, Piece},
    model::{HasModel, Image},
};
use gpui_kit::{AnyElement, AnyView, App, IntoElement, SharedString, Window};

pub use drawings::answer_devices;
pub use image::{ATTACHED_HIGH, Attachment, attachment};
pub use result::{ResultImage, result_image};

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

/// Has the videos and sounds a message shows play at once when its reader comes to them: `most` of
/// those not on screen, the last ones first of a message `above` what is. Answers how many do.
pub fn get_ready(of: &Of, above: bool, most: usize, window: &mut Window, cx: &mut App) -> usize {
    group::get_ready(of, above, most, window, cx)
}

/// The images of a message of the user's, over its text.
pub fn attached(_: &Of, images: &[Image], cx: &mut App) -> Option<AnyElement> {
    if images.is_empty() {
        return None;
    }
    let all = images.to_vec();
    let open = move |at, _: &mut Window, cx: &mut App| open_image(all.clone(), at, cx);
    let shown = image::attached(images, open, cx);
    Some(shown.into_any_element())
}

/// Opens an image of the user's large, among those beside it.
pub fn open_image(images: Vec<Image>, place: usize, cx: &mut App) {
    let opened = images.get(place).map(|image| image.id.clone());
    let shown: Vec<_> = images
        .iter()
        .filter_map(|image| Some((image.id.clone(), image::Pictured::of_message(image)?)))
        .collect();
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

/// The same file at full size, for the panel beside its chat to hold: the whole of whatever room it is
/// given. None where there is no such file.
pub fn beside(
    chat: &SharedString,
    message: &SharedString,
    group: &SharedString,
    place: usize,
    cx: &mut App,
) -> Option<AnyView> {
    let of = of(chat, message, cx)?;
    let view = beside::FileBeside::open(&of, group, place, cx)?;
    Some(view.into())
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
