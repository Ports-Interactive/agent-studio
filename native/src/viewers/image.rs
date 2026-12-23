//! Images in the chat: one a call kept (ToolResultImage.svelte), galleries of them in rows of one
//! height (SentFilesView.svelte), and those of a message of the user's (ImageAttachments.svelte).
//! Each has the place of its shape before it is read, so that nothing moves as it comes.
use super::{
    card::{Act, Figures, frame, note, retry},
    picture::{self, Fit, Source},
    picture_menu::with_menu,
    shelf::Kept,
    shown,
};
use crate::{
    look::HasLook,
    model,
    motion::fading,
    ui::{
        Held, Hinted, TextStyles, Touchable, aloud, icon, measured, name_of, part, ringed,
        shows_focus, spoken,
    },
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, IntoElement, ParentElement, Pixels, RenderOnce, Role,
    SharedString, Stateful, Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// How high an image stands in the chat at most.
pub const TALLEST: f32 = 320.;
/// Images whose sides are both shorter than this are enlarged to it, their pixels as squares.
const SMALL: u32 = 64;
/// The least room a word about an image that is not there yet takes.
const WORDS: [f32; 2] = [120., 48.];

/// An image something shows: where it is kept, and what is known of it before it is read.
#[derive(Clone, Debug, PartialEq)]
pub struct Pictured {
    pub source: Source,
    /// The tool or the file it came from, for its description.
    pub name: SharedString,
    pub size: Option<(u32, u32)>,
    pub bytes: u64,
    /// Its place among the images of its call, from none.
    pub index: u64,
}

impl Pictured {
    /// An image a reply shows.
    pub fn of(kept: &Kept) -> Self {
        let (id, file) = (&kept.id, &kept.file);
        Self {
            source: Source::Kept {
                run: id.run.clone(),
                tool: id.tool.clone(),
                index: id.index,
                connection: kept.connection.clone(),
            },
            name: file.name.clone(),
            size: shown::reported(file),
            bytes: file.bytes,
            index: file.index,
        }
    }

    /// An image of a message, if it says where its bytes are.
    pub fn of_message(image: &model::Image) -> Option<Self> {
        Some(Self {
            source: source_of(image)?,
            name: image.name.clone(),
            size: None,
            bytes: image.bytes.unwrap_or_default(),
            index: 0,
        })
    }

    pub fn label(&self) -> SharedString {
        match self.bytes {
            // One nobody told the size of.
            0 => self
                .size
                .map(|(width, height)| format!("{width} × {height}").into())
                .unwrap_or_default(),
            bytes => shown::image_label(self.size, bytes),
        }
    }

    fn is_small(&self) -> bool {
        self.size
            .is_some_and(|(width, height)| width < SMALL && height < SMALL)
    }
}

/// An image of a call, which a press opens large.
#[derive(IntoElement)]
pub struct Thumbnail {
    id: ElementId,
    image: Pictured,
    /// Fills a tile its gallery shapes, without its label.
    tile: bool,
    open: Act,
}

pub fn thumbnail(
    id: impl Into<ElementId>,
    image: Pictured,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> Thumbnail {
    Thumbnail {
        id: id.into(),
        image,
        tile: false,
        open: Rc::new(open),
    }
}

impl Thumbnail {
    pub fn tile(mut self) -> Self {
        self.tile = true;
        self
    }
}

/// How large an image of `size` stands in the chat, before its room narrows it.
fn standing((width, height): (u32, u32), small: bool) -> (f32, f32) {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (TALLEST / height).min(1.);
    let scale = match small {
        true => scale.max(SMALL as f32 / width),
        false => scale,
    };
    let height = (height * scale).min(TALLEST);
    (width * scale, height)
}

impl RenderOnce for Thumbnail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Self {
            id,
            image,
            tile,
            open,
        } = self;
        let kept = picture::kept(&image.source, cx);
        let state = kept.read(cx);
        let (read, size) = (state.picture().is_some(), state.size().or(image.size));
        let error = state.error().cloned().filter(|_| !read);
        let small = image.is_small();
        let label = image.label();
        let held = Held::new(part(&id, "frame"), None, true, window, cx);

        if let Some(error) = error {
            let again = kept.clone();
            let failed = note(part(&id, "note"), error)
                .icon(icon("image-off", 16.))
                .failed(retry(part(&id, "retry"), move |_, cx| {
                    again.update(cx, |kept, cx| kept.retry(cx));
                }))
                .padding(8.);
            let state = div()
                .relative()
                .flex()
                .min_w(px(WORDS[0]))
                .min_h(px(WORDS[1]))
                .rounded(look.radius_xs)
                .bg(look.hover)
                .child(picture::unread(part(&id, "picture"), &kept))
                .child(failed);
            return match tile {
                true => state.size_full().min_w(px(0.)).into_any_element(),
                false => frame(&held, &look)
                    .max_w_full()
                    .child(state)
                    .child(div().figures(&look).child(aloud(label)))
                    .touches(&held.touch)
                    .into_any_element(),
            };
        }

        let picture = picture::shown(part(&id, "picture"), &kept)
            .fit(if tile { Fit::Contain } else { Fit::Fill })
            .rounded(look.radius_xs)
            .on(look.surface_1)
            .pixelated(small);
        let box_of = |size: (f32, f32)| {
            div()
                .w(px(size.0))
                .max_w_full()
                .aspect_ratio(size.0 / size.1)
        };
        let shape = match (tile, size) {
            (true, _) => div().size_full(),
            (false, Some(size)) => box_of(standing(size, small)),
            (false, None) => div().w(px(WORDS[0])).h(px(WORDS[1])),
        };
        // A place that is hardly larger than an icon shows none of it, as it comes in a moment.
        let has_room = size.is_none_or(|size| {
            let (width, height) = standing(size, small);
            tile || (width >= WORDS[0] && height >= WORDS[1])
        });
        let shape = shape
            .relative()
            .overflow_hidden()
            .rounded(look.radius_xs)
            .when(!read, |this| this.bg(look.hover))
            .child(picture)
            .when(!read && has_room, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .child(note(part(&id, "note"), "Loading image…").padding(8.)),
                )
            });
        let button = Held::new(part(&id, "open"), None, true, window, cx);
        let (name, number) = (image.name.clone(), image.index + 1);
        let opens = open.clone();
        let hint = match tile {
            true => format!("{name} · {label}"),
            false => "Open image".into(),
        };
        let press = base::Button::new(button.id.clone())
            .track_focus(&button.focus)
            .touches(&button.touch)
            .accessibility_label(format!("Open image {number}, {label}"))
            .block()
            .relative()
            .cursor_pointer()
            .hint(hint)
            .on_click(move |_, window, cx| opens(window, cx))
            .when(tile, |press| press.size_full())
            .child(shape);
        let press = with_menu(press, part(&id, "menu"), &kept, &name, window, cx);
        if tile {
            let answers = button.hovered() || shows_focus(&button.focus, window);
            return div()
                .size_full()
                .relative()
                .child(measured(name_of(&button.id), press))
                .when(answers, |this| {
                    this.child(
                        div()
                            .absolute()
                            .inset_0()
                            .border_1()
                            .border_color(look.border_hover)
                            .rounded(look.radius_xs),
                    )
                })
                .into_any_element();
        }
        let framed = frame(&held, &look)
            .max_w_full()
            .child(ringed(press, &button, px(0.)))
            .child(div().figures(&look).child(aloud(label)))
            .touches(&held.touch);
        measured(name_of(&held.id), framed).into_any_element()
    }
}

/// A row of a gallery: each image's tile is as wide as its shape asks for, so that all are one height
/// and none is cut.
pub struct Row {
    pub tiles: Vec<Tile>,
    /// How wide the row is at the height a lone image has at most.
    pub widest: f32,
}

pub struct Tile {
    pub image: Pictured,
    pub aspect: f32,
    /// A line under it, where images of several calls stand side by side. Empty where its own call
    /// gave none.
    pub caption: Option<SharedString>,
    pub open: Act,
}

/// Between tiles, and the gallery's padding around them.
const GAP: f32 = 4.;
/// That padding and its border.
const EDGE: f32 = 5.;

/// How wide a row of these shapes is at the tallest it may be.
pub fn widest(aspects: &[f64]) -> f32 {
    let across: f64 = aspects
        .iter()
        .map(|aspect| aspect * f64::from(TALLEST))
        .sum();
    across as f32 + (aspects.len().max(1) - 1) as f32 * GAP
}

/// How wide a gallery of these rows gets.
pub fn widest_gallery(rows: &[f32]) -> f32 {
    rows.iter().copied().fold(0., f32::max) + 2. * EDGE
}

/// Which part of a gallery's frame a row draws: the chat lays each row out by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
    pub first: bool,
    pub last: bool,
    /// The pointer is on the gallery, whichever of its rows it is over.
    pub hovered: bool,
}

/// A row of a gallery with its part of the frame.
pub fn gallery_row(id: ElementId, row: Row, widest: f32, side: Side, cx: &App) -> Div {
    let look = cx.look();
    let border = match side.hovered {
        true => look.border_hover,
        false => look.border,
    };
    let tiles = row.tiles.into_iter().enumerate().map(|(at, tile)| {
        let open = tile.open;
        let id = part(&id, format!("tile {at}"));
        div()
            .flex()
            .flex_col()
            .flex_grow(tile.aspect)
            .flex_shrink(1.)
            .flex_basis(px(0.))
            .gap(px(2.))
            .min_w(px(0.))
            .child(
                div()
                    .relative()
                    .w_full()
                    .aspect_ratio(tile.aspect)
                    .rounded(look.radius_xs)
                    .bg(look.hover)
                    .overflow_hidden()
                    .child(thumbnail(id, tile.image, move |window, cx| open(window, cx)).tile()),
            )
            .children(tile.caption.map(|caption| {
                spoken(("caption", at), caption.clone())
                    .one_line()
                    .min_h(look.text_2xs * 1.5)
                    .text_color(look.text_muted)
                    .text_size(look.text_2xs)
                    .leading(1.5)
                    .when(!caption.is_empty(), |this| this.hint(caption.clone()))
                    .child(caption)
            }))
    });
    div()
        .w_full()
        .max_w(px(widest))
        .px(px(GAP))
        .pb(px(GAP))
        .border_l_1()
        .border_r_1()
        .border_color(border)
        .bg(look.surface_1)
        .when(side.first, |this| {
            this.pt(px(GAP)).border_t_1().rounded_t(look.radius_sm)
        })
        .when(side.last, |this| {
            this.border_b_1().rounded_b(look.radius_sm)
        })
        .child(
            div()
                .flex()
                .gap(px(GAP))
                .min_w(px(0.))
                .max_w(px(row.widest))
                .children(tiles),
        )
}

/// Where the bytes of an image of a message are, if it says.
pub fn source_of(image: &model::Image) -> Option<Source> {
    if let Some(hash) = &image.hash {
        return Some(Source::Stored(hash.clone()));
    }
    let data = image.data.clone()?;
    Some(Source::Carried {
        id: image.id.clone(),
        data,
    })
}

/// How wide the thumbnail of an attached image is, and how high the image in it.
const ATTACHED: f32 = 104.;
pub const ATTACHED_HIGH: f32 = 70.;

/// An attached image as a thumbnail that a press opens, in a message and in the composer, which can
/// take it off again.
#[derive(IntoElement)]
pub struct Attachment {
    id: ElementId,
    name: SharedString,
    picture: Option<AnyElement>,
    kept: Option<Entity<picture::Kept>>,
    open: Act,
    remove: Option<Act>,
}

/// The thumbnail of the image `name`, which `picture` draws: without one it says that this device
/// does not have it.
pub fn attachment(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    picture: Option<AnyElement>,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> Attachment {
    Attachment {
        id: id.into(),
        name: name.into(),
        picture,
        kept: None,
        open: Rc::new(open),
        remove: None,
    }
}

impl Attachment {
    /// Has a button at its corner that takes it off.
    pub fn on_remove(mut self, remove: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.remove = Some(Rc::new(remove));
        self
    }

    /// Is of what `kept` holds: its menu copies and saves that, and it is read again where it could
    /// not be.
    fn of(mut self, kept: Option<Entity<picture::Kept>>) -> Self {
        self.kept = kept;
        self
    }
}

impl RenderOnce for Attachment {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let (name, open, kept) = (self.name, self.open, self.kept);
        let held = Held::new(part(&self.id, "open"), None, true, window, cx);
        let border = match held.hovered() {
            true => look.border_hover,
            false => look.border_strong,
        };
        let border = fading(&held.id, "border", border, window, cx);
        let missing = SharedString::from(format!("{name} is not available on this device"));
        let hint = match self.picture {
            Some(_) => name.clone(),
            None => missing.clone(),
        };
        let picture = div()
            .w_full()
            .h(px(ATTACHED_HIGH))
            .overflow_hidden()
            .rounded(look.radius_sm);
        let picture = match self.picture {
            Some(drawn) => picture.child(drawn),
            None => picture
                .relative()
                .text_center()
                .sized(look.text_xs, &look)
                .children(
                    kept.as_ref()
                        .map(|kept| picture::unread(part(&self.id, "picture"), kept)),
                )
                .child(missing),
        };
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .accessibility_label(format!("Preview {name}"))
            .flex()
            .flex_col()
            .w_full()
            .p(px(3.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_lg)
            .bg(look.surface_sunken)
            .cursor_pointer()
            .hint(hint)
            .on_click(move |_, window, cx| open(window, cx))
            .child(picture);
        let button = match &kept {
            Some(kept) => with_menu(button, part(&self.id, "menu"), kept, &name, window, cx),
            None => button,
        };
        let remove = self
            .remove
            .map(|remove| removes(part(&self.id, "remove"), &name, remove, window, cx));
        div()
            .relative()
            .w(px(ATTACHED))
            .min_w(px(0.))
            .child(ringed(button, &held, look.radius_lg))
            .children(remove)
    }
}

/// `.image-remove`: what takes an attached image off, at its corner.
fn removes(
    id: ElementId,
    name: &SharedString,
    remove: Act,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, None, true, window, cx);
    let (background, border, color) = match held.hovered() {
        true => (look.danger_solid, look.danger_solid, look.on_solid),
        false => (look.surface_3, look.border_hover, look.text),
    };
    let background = fading(&held.id, "background", background, window, cx);
    let border = fading(&held.id, "border", border, window, cx);
    let color = fading(&held.id, "color", color, window, cx);
    let side: Pixels = look.control_px(22.);
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(format!("Remove {name}"))
        .flex()
        .items_center()
        .justify_center()
        .size(side)
        .border_1()
        .border_color(border)
        .rounded_full()
        .bg(background)
        .shadow(look.shadow_sm.clone())
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            remove(window, cx);
        })
        .child(icon("x", 12.).color(color));
    div()
        .absolute()
        .right(px(-6.))
        .top(px(-6.))
        .child(ringed(button, &held, side / 2.))
        .into_any_element()
}

/// The images of a message of the user's, over its text and to its side of the chat.
pub fn attached(
    images: &[model::Image],
    open: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> Stateful<Div> {
    let look = cx.look();
    let open = Rc::new(open);
    let images = images.iter().enumerate().map(|(at, image)| {
        let id = ElementId::from(("attached", at));
        let open = open.clone();
        let kept = source_of(image).map(|source| picture::kept(&source, cx));
        let held = kept.as_ref();
        let held = held.filter(|kept| kept.read(cx).error().is_none());
        let picture = held.map(|kept| {
            picture::shown(part(&id, "picture"), kept)
                .fit(Fit::Contain)
                .unchecked()
                .rounded(look.radius_sm)
                .on(look.surface_sunken)
                .into_any_element()
        });
        attachment(id, image.name.clone(), picture, move |window, cx| {
            open(at, window, cx)
        })
        .of(kept)
    });
    let images: Vec<_> = images.collect();
    div()
        .id("attached")
        .role(Role::Group)
        .aria_label("Message images")
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(px(8.))
        .children(images)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_stands_at_its_own_size_no_higher_than_it_may() {
        assert_eq!(standing((1440, 900), false), (512., 320.));
        assert_eq!(standing((200, 100), false), (200., 100.));
        assert_eq!(standing((900, 3200), false), (90., 320.));
        // An icon grows to where its pixels can be told apart.
        assert_eq!(standing((16, 16), true), (64., 64.));
        assert_eq!(standing((8, 48), true), (64., 320.));
    }

    #[test]
    fn a_gallery_is_no_wider_than_its_widest_row_at_the_tallest() {
        assert_eq!(widest(&[1.6, 1.6]), 1028.);
        assert_eq!(widest_gallery(&[1028., 512.]), 1038.);
    }
}
