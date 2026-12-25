//! A file a reply shows, at full size in the panel beside its chat.
use super::{
    file::File,
    group::sets,
    picture,
    shown::Shown,
    surface::Stands,
    viewed::viewed,
    zoom::Inset,
    zoomable::{Place, Zoomable},
};
use crate::{chat::Of, kit::el};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, IntoElement, Pixels, Render, Styled as _,
    Window, canvas,
};

/// The room an image keeps clear in the panel.
const SIDE: f64 = 16.;

pub struct FileBeside {
    file: File,
    /// The image it is, as the reader zoomed it.
    picture: Option<Entity<Zoomable>>,
    room: Bounds<Pixels>,
}

impl FileBeside {
    /// The file in the place `place` of the group `group` of a message, or the comparison it is in:
    /// none where there is no such file, or of a kind this version cannot open.
    pub fn open(of: &Of, group: &str, place: usize, cx: &mut App) -> Option<Entity<Self>> {
        let (compares, group) = sets(of, cx).into_iter().find_map(|set| {
            let group = set.groups.iter().find(|known| known.id == group)?;
            Some((set.compares, group.clone()))
        })?;
        let file = match compares {
            true => File::compared(of, &group, cx),
            false if place < group.files.len() => {
                File::of(of, &Shown { group, at: place }, Stands::Beside, cx)?
            }
            false => return None,
        };
        Some(cx.new(|cx| Self::new(file, cx)))
    }

    /// Whether it is as high as it asks for, rather than as the room it is given.
    pub fn is_small(&self) -> bool {
        self.file.is_small()
    }

    fn new(file: File, cx: &mut Context<Self>) -> Self {
        let picture = match &file {
            File::Image(image) => {
                let kept = picture::kept(&image.source, cx);
                let label = format!("Full size {}", image.name);
                let (name, size) = (image.name.clone(), image.size);
                Some(cx.new(|cx| {
                    let mut picture = Zoomable::new(kept, name, label, size, Place::Alone, cx);
                    picture.keep_clear(Inset {
                        top: SIDE,
                        right: SIDE,
                        bottom: SIDE,
                        left: SIDE,
                    });
                    picture
                }))
            }
            _ => None,
        };
        Self {
            file,
            picture,
            room: Bounds::default(),
        }
    }
}

impl Render for FileBeside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let own = cx.entity();
        let shown = match self.picture.clone() {
            Some(picture) => viewed(&picture, cx),
            None => {
                let file = self.file.clone();
                file.large(Stands::Beside, self.room.size, window, cx)
            }
        };
        let room = canvas(
            move |bounds, _, cx| {
                own.update(cx, |this, cx| {
                    if this.room != bounds {
                        this.room = bounds;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        );
        el("div.beside-in")
            .class_if(!self.file.is_small(), "whole")
            .put(room.absolute().inset_0())
            .child(shown)
    }
}
