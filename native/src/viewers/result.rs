//! An image a call returned, as its result shows it in the chat (ToolResultImage.svelte). The viewer
//! steps through the images of one call alone, which it learns from those on screen.
use super::{
    image::{Pictured, thumb},
    picture::Source,
    viewer,
};
use gpui_kit::{
    AnyElement, App, Context, ElementId, Global, IntoElement, RenderOnce, SharedString, Window,
};
use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

/// An image that a call returned, and the computer that ran it keeps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultImage {
    pub run: SharedString,
    pub tool: SharedString,
    pub connection: Option<SharedString>,
    /// The tool that returned it, for its description.
    pub name: SharedString,
    /// Its place among the images of its call.
    pub index: u64,
    pub bytes: u64,
    pub size: Option<(u32, u32)>,
}

impl ResultImage {
    fn call(&self) -> Call {
        (self.run.clone(), self.tool.clone())
    }

    fn pictured(&self) -> Pictured {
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

type Call = (SharedString, SharedString);

/// The images of each call that are drawn now, by their place among its images.
#[derive(Default)]
struct Drawn(HashMap<Call, BTreeMap<u64, ResultImage>>);

impl Global for Drawn {}

/// One of them, for as long as it is drawn.
struct Here(ResultImage);

impl Here {
    fn new(image: ResultImage, cx: &mut Context<Self>) -> Self {
        let drawn = cx.default_global::<Drawn>();
        let of_call = drawn.0.entry(image.call()).or_default();
        of_call.insert(image.index, image.clone());
        cx.on_release(|this, cx| {
            let drawn = cx.default_global::<Drawn>();
            let call = this.0.call();
            if let Some(of_call) = drawn.0.get_mut(&call) {
                of_call.remove(&this.0.index);
                if of_call.is_empty() {
                    drawn.0.remove(&call);
                }
            }
        })
        .detach();
        Self(image)
    }
}

/// An image of a call's result: read once it comes near the screen, in a place of its own shape until
/// then, and opened large by a press.
pub fn result_image(id: impl Into<ElementId>, image: ResultImage) -> AnyElement {
    Returned {
        id: id.into(),
        image,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Returned {
    id: ElementId,
    image: ResultImage,
}

impl RenderOnce for Returned {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let image = self.image;
        let known = image.clone();
        window.use_keyed_state((self.id.clone(), "drawn"), cx, |_, cx| Here::new(known, cx));
        let opened = image.clone();
        let open = Rc::new(move |_: &mut Window, cx: &mut App| open(&opened, cx));
        thumb(self.id, &image.pictured(), None, open, cx)
    }
}

/// Opens `image` large, among those of its call that show beside it.
pub fn open(image: &ResultImage, cx: &mut App) {
    let drawn = cx.default_global::<Drawn>();
    let mut of_call = drawn.0.get(&image.call()).cloned().unwrap_or_default();
    of_call.entry(image.index).or_insert_with(|| image.clone());
    let at = of_call.keys().position(|index| *index == image.index);
    let images = of_call.values().map(ResultImage::pictured).collect();
    viewer::open_these(images, at.unwrap_or_default(), cx);
}
