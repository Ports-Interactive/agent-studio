//! Images in the chat (docs/REVAMP.md, Chat): those a reply shows and a call returned, in rows of one
//! shape with what each is called below it, and the user's own in their message. Each has its place
//! before it is read, so that nothing moves as it comes.
use super::{
    card::{Act, fails, waits},
    picture::{self, Fit, Source},
    picture_menu::with_menu,
    shelf::Kept,
    shown,
};
use crate::{
    kit::{self, El, el, icon},
    look::HasLook,
    model,
    ui::part,
};
use gpui_kit::{App, ElementId, Entity, IntoElement, RenderOnce, SharedString, Window, px};
use std::rc::Rc;

/// Images whose sides are both shorter than this show whole, their pixels as squares.
const SMALL: u32 = 64;

/// An image something shows: where it is kept, and what is known of it before it is read.
#[derive(Clone, Debug, PartialEq)]
pub struct Pictured {
    pub source: Source,
    /// The tool or the file it came from, for its description.
    pub name: SharedString,
    pub size: Option<(u32, u32)>,
    pub bytes: u64,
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
        }
    }

    /// An image of a message, if it says where its bytes are.
    pub fn of_message(image: &model::Image) -> Option<Self> {
        Some(Self {
            source: source_of(image)?,
            name: image.name.clone(),
            size: None,
            bytes: image.bytes.unwrap_or_default(),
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

    /// Its size as its reader has it, where nobody told of that before.
    fn known(&self, kept: &picture::Kept) -> Self {
        Self {
            size: self.size.or(kept.size()),
            ..self.clone()
        }
    }

    fn is_small(&self) -> bool {
        self.size
            .is_some_and(|(width, height)| width < SMALL && height < SMALL)
    }
}

/// A picture over all of the element it is put in, whose corners it takes: as much of its middle as
/// fills that, and a small one whole.
#[derive(IntoElement)]
struct Filling {
    id: ElementId,
    kept: Entity<picture::Kept>,
    small: bool,
}

impl RenderOnce for Filling {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let around = kit::around();
        let round = around.as_ref().map(|own| own.round(px(100.)));
        let ground = around.as_ref().and_then(|own| own.ground());
        picture::shown(self.id, &self.kept)
            .fit(match self.small {
                true => Fit::Contain,
                false => Fit::Cover,
            })
            .pixelated(self.small)
            .rounded(round.unwrap_or_default())
            .on(ground.unwrap_or(cx.look().bg))
    }
}

/// The picture of `image` for an element to hold.
fn filling(id: &ElementId, image: &Pictured, kept: &Entity<picture::Kept>) -> impl IntoElement {
    Filling {
        id: part(id, "picture"),
        kept: kept.clone(),
        small: image.is_small(),
    }
}

/// An image as one of a row (`.pics-row`), called `name` below it where that says anything, which a
/// press opens large.
pub fn thumb(
    id: ElementId,
    image: &Pictured,
    name: Option<SharedString>,
    open: Act,
    cx: &mut App,
) -> El {
    let kept = picture::kept(&image.source, cx);
    let state = kept.read(cx);
    let image = image.known(state);
    let read = state.picture().is_some();
    let error = state.error().cloned().filter(|_| !read);
    let called = name.clone().unwrap_or(image.name.clone());
    let drawn = el("span.drawn").put(filling(&id, &image, &kept));
    let label = name.map(|name| el("small").child(name));
    if let Some(error) = error {
        let again = kept.clone();
        let failed = fails(error, part(&id, "retry"), move |_, cx| {
            again.update(cx, |kept, cx| kept.retry(cx));
        });
        let gone = el("div.gone").key(part(&id, "gone"));
        return gone.child(drawn.child(failed)).children(label);
    }
    let detail = image.label();
    let button = el("button")
        .key(part(&id, "open"))
        .title(format!("{called}, {detail}"))
        .says(format!("Open {called}, {detail}"))
        .child(drawn.children((!read).then(|| waits("Loading"))))
        .children(label)
        .press(move |_, window, cx| open(window, cx));
    with_menu(button, &kept, &image.name)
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

/// The images of a message of the user's, over its text.
pub fn attached(
    images: &[model::Image],
    open: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &mut App,
) -> El {
    let open = Rc::new(open);
    let images = images.iter().enumerate().map(|(at, image)| {
        let id = ElementId::from(("attached", at));
        let pictured = Pictured::of_message(image);
        let kept = pictured.as_ref().map(|own| picture::kept(&own.source, cx));
        let gone = kept.as_ref().is_none_or(|kept| {
            let kept = kept.read(cx);
            kept.error().is_some() && kept.picture().is_none()
        });
        let open = open.clone();
        let own = el("button")
            .key(part(&id, "open"))
            .press(move |_, window, cx| open(at, window, cx));
        // One that is not there is still asked for, for as long as its place shows.
        let own = match (&pictured, &kept) {
            (Some(image), Some(kept)) => {
                with_menu(own.put(filling(&id, image, kept)), kept, &image.name)
            }
            _ => own,
        };
        let name = image.name.clone();
        match gone {
            true => {
                let says = format!("{name} is not available on this device");
                own.class("none").title(says).child(icon("image-off", 18.))
            }
            false => own.title(name.clone()).says(format!("Open {name}")),
        }
    });
    let images: Vec<El> = images.collect();
    el("span.mine-pics")
        .role("group")
        .says("Message images")
        .children(images)
}
