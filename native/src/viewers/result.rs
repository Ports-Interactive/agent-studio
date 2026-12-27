//! The images calls returned, which the computer that ran them keeps (ToolResultImage.svelte): small and
//! side by side under the line of what looked at them, and whole in what that opens to. One opened large is
//! stepped through among those it stands with.
use super::{
    card::Act,
    image::{Pictured, glimpse, picture_alone, whole},
    picture::{self, Source},
    viewer,
};
use crate::kit::{El, el};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

/// An image that a call returned.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultImage {
    /// What its element is known by.
    pub id: SharedString,
    pub run: SharedString,
    pub tool: SharedString,
    pub connection: Option<SharedString>,
    /// The file it is, or the tool that returned it.
    pub name: SharedString,
    /// Its place among the images of its call.
    pub index: u64,
    /// How large its file and its picture are, or nothing where nobody told of that yet.
    pub bytes: u64,
    pub size: Option<(u32, u32)>,
}

impl ResultImage {
    pub(super) fn pictured(&self) -> Pictured {
        Pictured {
            source: Source::Kept {
                run: self.run.clone(),
                tool: self.tool.clone(),
                index: self.index,
                connection: self.connection.clone(),
            },
            name: self.name.clone(),
            size: self.size,
            bytes: self.bytes,
        }
    }
}

/// Reads those of `images` again that could not be read.
pub fn read_again(images: &[ResultImage], cx: &mut App) {
    for image in images {
        let kept = picture::known(&image.pictured().source, cx);
        if let Some(kept) = kept.filter(|kept| kept.read(cx).error().is_some()) {
            kept.update(cx, |kept, cx| kept.retry(cx));
        }
    }
}

/// `images` as they show, and what a press on each of them does: it opens that one large among them all.
fn opening(images: &[ResultImage]) -> impl Iterator<Item = (Pictured, Act)> + use<> {
    let all: Rc<[Pictured]> = images.iter().map(ResultImage::pictured).collect();
    (0..all.len()).map(move |at| {
        let (image, all) = (all[at].clone(), all.clone());
        let open = move |_: &mut Window, cx: &mut App| viewer::open_these(all.to_vec(), at, cx);
        (image, Rc::new(open) as Act)
    })
}

/// Images small and side by side, each called by its name below it where they are `named`.
pub fn small_images(images: Vec<ResultImage>, named: bool, cx: &mut App) -> El {
    let shown = opening(&images);
    let row = images.into_iter().zip(shown).map(|(own, (image, open))| {
        let name = named.then(|| own.name.clone());
        glimpse(own.id.into(), &image, name, open, cx)
    });
    let row: Vec<El> = row.collect();
    el("div.pics-row.saw").children(row)
}

/// Images whole, one after another.
pub fn whole_images(images: Vec<ResultImage>, cx: &mut App) -> El {
    let shown = opening(&images);
    let row = images.into_iter().zip(shown);
    let row = row.map(|(own, (image, open))| whole(own.id.into(), &image, open, cx));
    let row: Vec<El> = row.collect();
    el("div.pics-whole").children(row)
}

/// Images in the look inside a step, as high as that is and none to be pressed.
pub fn seen_images(images: Vec<ResultImage>, cx: &mut App) -> El {
    let row = images
        .into_iter()
        .map(|own| picture_alone(own.id.clone().into(), &own.pictured(), cx));
    let row: Vec<El> = row.collect();
    el("div.look-saw").children(row)
}
