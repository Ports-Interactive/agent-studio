//! A file a reply shows, whatever its kind: what names it, and its view at full size. What it holds is
//! the same one for its card in the chat and for the viewer, so that a table read in one is there in
//! the other, and a sound goes on.
use super::{
    compare::Comparison,
    compare_card,
    document::{self, Document},
    image::Pictured,
    model::Model,
    model_card, picture, player,
    shelf::{Kept, held},
    shown::{self, Shown},
    sound::Sound,
    surface::Stands,
    table::Table,
    table_card,
    video::{self, Video},
};
use crate::{
    chat::Of,
    model::{FileKind, SentFiles},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, Pixels, SharedString, Size, Window, div, prelude::*,
    px,
};
use std::rc::Rc;

#[derive(Clone)]
pub enum File {
    Image(Pictured),
    Model(Entity<Model>),
    Comparison(Entity<Comparison>),
    Table(Entity<Table>),
    Document(Entity<Document>),
    Video(Entity<Video>),
    Sound(Entity<Sound>),
}

impl File {
    /// The file `shown` is, or none of a kind that a later release shows. The panel beside the chat
    /// holds files of its own, which stand there while their cards show in the chat.
    pub fn of(of: &Of, shown: &Shown, stands: Stands, cx: &mut App) -> Option<Self> {
        let kept = Kept::of_shown(of, shown, cx);
        let chat = kept.chat.clone();
        let key = match stands {
            Stands::Over => kept.key(),
            Stands::Beside => format!("beside/{}", kept.key()).into(),
        };
        let key = &key;
        Some(match shown::kind(shown.file()) {
            FileKind::Image => Self::Image(Pictured::of(&kept)),
            FileKind::Model => {
                Self::Model(held(&chat, key, |cx| cx.new(|cx| Model::new(kept, cx)), cx))
            }
            FileKind::Table => Self::Table(held(&chat, key, |cx| cx.new(|_| Table::new(kept)), cx)),
            FileKind::Document => Self::Document(held(
                &chat,
                key,
                |cx| cx.new(|cx| Document::new(kept, cx)),
                cx,
            )),
            FileKind::Video => Self::Video(held(&chat, key, |cx| cx.new(|_| Video::new(kept)), cx)),
            FileKind::Audio => {
                Self::Sound(held(&chat, key, |cx| cx.new(|cx| Sound::new(kept, cx)), cx))
            }
            FileKind::Unknown => return None,
        })
    }

    /// The files of `group` side by side.
    pub fn compared(of: &Of, group: &Rc<SentFiles>, cx: &mut App) -> Self {
        let key = comparison_key(group);
        let make = |cx: &mut App| cx.new(|cx| Comparison::new(of, group.clone(), cx));
        Self::Comparison(held(&of.chat_id, &key, make, cx))
    }

    /// What it is, in the viewer's own words.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Image(_) => "image",
            Self::Model(_) => "model",
            Self::Comparison(_) => "comparison",
            Self::Table(_) => "table",
            Self::Document(_) => "document",
            Self::Video(_) => "video",
            Self::Sound(_) => "audio",
        }
    }

    pub fn name(&self, cx: &App) -> SharedString {
        match self {
            Self::Image(image) => image.name.clone(),
            Self::Model(model) => model.read(cx).name().clone(),
            Self::Comparison(comparison) => comparison.read(cx).name(),
            Self::Table(table) => table.read(cx).name().clone(),
            Self::Document(document) => document.read(cx).name().clone(),
            Self::Video(video) => video.read(cx).name().clone(),
            Self::Sound(sound) => sound.read(cx).name().clone(),
        }
    }

    /// Its dimensions or its format, and its size.
    pub fn detail(&self, cx: &App) -> SharedString {
        match self {
            Self::Image(image) => {
                let kept = picture::known(&image.source, cx);
                let size = kept.and_then(|kept| kept.read(cx).size());
                let size = image.size.or(size);
                Pictured {
                    size,
                    ..image.clone()
                }
                .label()
            }
            Self::Model(model) => model.read(cx).detail(),
            Self::Comparison(comparison) => comparison.read(cx).detail(),
            Self::Table(table) => table.read(cx).detail(),
            Self::Document(document) => document.read(cx).detail(),
            Self::Video(video) => video.read(cx).detail(),
            Self::Sound(sound) => sound.read(cx).detail(),
        }
    }

    /// The viewer shows it, or no longer does. What only one place can show gives up the one in the
    /// chat meanwhile, and a video stops as the viewer leaves it.
    pub fn show_large(&self, large: bool, cx: &mut App) {
        match self {
            Self::Model(model) => model.update(cx, |model, cx| {
                model.large = large;
                cx.notify();
            }),
            Self::Comparison(comparison) => {
                comparison.update(cx, |comparison, cx| comparison.show_large(large, cx));
            }
            Self::Video(video) => video.update(cx, |video, cx| {
                video.large = large;
                if !large {
                    video.pause(cx);
                }
                cx.notify();
            }),
            Self::Image(_) | Self::Table(_) | Self::Document(_) | Self::Sound(_) => {}
        }
    }

    /// Its view at full size, in a room `room` large: for an image none, which the viewer shows by
    /// itself.
    pub fn large(
        &self,
        stands: Stands,
        room: Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let middle = |shown: AnyElement| {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .min_h(px(0.))
                .child(shown)
                .into_any_element()
        };
        match self {
            Self::Image(_) => div().into_any_element(),
            Self::Model(model) => model_card::large(model, stands, window, cx),
            Self::Comparison(comparison) => compare_card::large(comparison, stands, window, cx),
            Self::Table(table) => table_card::large(table, stands, window, cx),
            Self::Document(document) => document::large(document, stands, cx),
            Self::Video(video) => middle(video::large(video, room, window, cx)),
            Self::Sound(sound) => middle(player::large(sound, window, cx)),
        }
    }
}

/// What names a comparison: only the files it holds, so that one sent again is another where they
/// changed.
pub fn comparison_key(group: &SentFiles) -> SharedString {
    let files = group.files.iter().map(|file| {
        let model = shown::kind(file) == FileKind::Model;
        format!("{}{}", if model { "m" } else { "i" }, file.index)
    });
    let files: Vec<String> = files.collect();
    format!(
        "comparison/{}/{}/{}",
        group.run_id,
        group.tool_id,
        files.join(",")
    )
    .into()
}
