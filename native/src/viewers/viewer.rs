//! One viewer for everything a chat shows (FileViewer.svelte, src/lib/file-viewer.svelte.ts): it
//! covers the window with one of its files, and steps from there to the next as the chat has them. A
//! call's own images, and those of a message of the user's, are stepped through on their own.
use super::{
    card::Figures,
    compare,
    file::{File, comparison_key},
    glass::{Round, round_button},
    group::{Set, sets},
    image::Pictured,
    model,
    picture::{self, Need, Showing},
    shelf::Kept,
    shown::{Run, Shown},
    surface::Stands,
    video::Escaped,
    zoom::Inset,
    zoomable::{Place as Zooms, Told, Zoomable},
};
use crate::{
    chat::Of,
    look::HasLook,
    model::{FileKind, HasModel, Place, SentFiles},
    ui::{TextStyles, cover, measured, spoken_state},
    web,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, FontWeight, IntoElement, KeyDownEvent,
    Live, ParentElement, Pixels, Render, SharedString, Size, Styled, Subscription, Window, canvas,
    div, linear_color_stop, linear_gradient, prelude::*, px, size,
};
use std::rc::Rc;

/// What the window's own list of what lies over it calls the viewer.
const NAME: &str = "file-viewer";
/// The room the controls that float on the window keep clear of a whole file: at the sides with
/// arrows and without, below an image, over its controls, and below any other, and under the heading.
const ARROWS: f32 = 76.;
const SIDE: f32 = 28.;
const BAR: f32 = 72.;
const UNDER: f32 = 8.;

/// What a viewer steps through.
#[derive(Clone)]
enum Among {
    /// Every file the replies of a chat show, in the chat's order.
    Chat(Of),
    /// These images alone.
    These(Rc<Vec<Pictured>>),
}

/// A place the viewer steps to.
#[derive(Clone)]
struct Stop {
    /// What names it, wherever the chat shows it.
    key: SharedString,
    at: At,
}

#[derive(Clone)]
enum At {
    File(Of, Shown),
    Compared(Of, Rc<SentFiles>),
    Image(Pictured),
}

impl Stop {
    /// The file there, or none of a kind this version cannot open.
    fn file(&self, cx: &mut App) -> Option<File> {
        match &self.at {
            At::File(of, shown) => File::of(of, shown, Stands::Over, cx),
            At::Compared(of, group) => Some(File::compared(of, group, cx)),
            At::Image(image) => Some(File::Image(image.clone())),
        }
    }

    /// The image there, if it is one.
    fn image(&self, cx: &App) -> Option<Pictured> {
        match &self.at {
            At::File(of, shown) => {
                let kept = Kept::of_shown(of, shown, cx);
                (super::shown::kind(&kept.file) == FileKind::Image).then(|| Pictured::of(&kept))
            }
            At::Compared(..) => None,
            At::Image(image) => Some(image.clone()),
        }
    }

    fn caption(&self) -> Option<SharedString> {
        match &self.at {
            At::File(_, shown) => shown.group.caption.clone(),
            At::Compared(_, group) => group.caption.clone(),
            At::Image(_) => None,
        }
    }
}

/// The files of one message that stand together, as the viewer steps through them.
fn stops_of(of: &Of, set: &Set, cx: &App) -> Vec<Stop> {
    if set.compares {
        let group = set.groups[0].clone();
        return vec![Stop {
            key: comparison_key(&group),
            at: At::Compared(of.clone(), group),
        }];
    }
    let shown = set.runs.iter().flat_map(|run| match run {
        Run::Images(images) => images.clone(),
        // A kind a later release shows opens nothing.
        Run::One(FileKind::Unknown, _) => Vec::new(),
        Run::One(_, shown) => vec![shown.clone()],
    });
    shown
        .map(|shown| Stop {
            key: Kept::of_shown(of, &shown, cx).key(),
            at: At::File(of.clone(), shown),
        })
        .collect()
}

impl Among {
    /// Every place it steps to, in order: what folded away with the work of its reply is none, but
    /// where `all` are asked for.
    fn stops(&self, all: bool, cx: &mut App) -> Vec<Stop> {
        let of = match self {
            Self::Chat(of) => of,
            Self::These(images) => {
                let images = images.iter().enumerate();
                return images
                    .map(|(at, image)| Stop {
                        key: format!("these/{at}").into(),
                        at: At::Image(image.clone()),
                    })
                    .collect();
            }
        };
        let messages = of.chat.read(cx).messages.iter();
        let with_files = messages.filter(|message| !message.files().is_empty());
        let ids: Vec<SharedString> = with_files.map(|message| message.id.clone()).collect();
        let mut stops = Vec::new();
        for message in ids {
            let of = Of {
                message,
                ..of.clone()
            };
            for set in sets(&of, cx) {
                if all || set.is_in_sight(&of, cx) {
                    stops.extend(stops_of(&of, &set, cx));
                }
            }
        }
        stops
    }
}

/// The images beside the one on show, read ahead so that stepping to one shows it at once.
#[derive(Default)]
struct Ahead {
    /// What they are beside, among how many, and in how large a room.
    of: Option<(SharedString, usize, Size<Pixels>)>,
    #[allow(dead_code, reason = "each reads its image for as long as it is kept")]
    images: Vec<Entity<Showing>>,
}

pub struct FileViewer {
    among: Among,
    stops: Vec<Stop>,
    shown: Stop,
    file: File,
    /// The image on show, as the reader zoomed it.
    picture: Option<Entity<Zoomable>>,
    ahead: Ahead,
    /// How high the heading is.
    heading: Pixels,
    /// The keyboard starts on Close, as in any dialog of a page.
    closes: FocusHandle,
    began: bool,
    hears: Vec<Subscription>,
}

/// Opens the file `key` of a chat's large: `of` is any of its messages. One that folded away with the
/// work of its reply opens alone.
pub fn open(of: &Of, key: &SharedString, cx: &mut App) {
    let among = Among::Chat(of.clone());
    let own = |stops: Vec<Stop>| {
        let at = stops.iter().position(|stop| stop.key == *key)?;
        Some((stops, at))
    };
    if let Some((stops, at)) = own(among.stops(false, cx)) {
        return show(among, stops, at, cx);
    }
    let folded = own(among.stops(true, cx)).map(|(mut stops, at)| vec![stops.swap_remove(at)]);
    if let Some(alone) = folded {
        show(among, alone, 0, cx);
    }
}

/// Opens the file in the place `place` of the group `group` large, or the comparison it is in.
pub fn open_place(of: &Of, group: &str, place: usize, cx: &mut App) {
    let sets = sets(of, cx);
    let Some((set, group)) = sets.iter().find_map(|set| {
        let group = set.groups.iter().find(|known| known.id == group)?;
        Some((set.clone(), group.clone()))
    }) else {
        return;
    };
    let key = match set.compares {
        true => comparison_key(&group),
        false if place < group.files.len() => {
            let shown = Shown { group, at: place };
            Kept::of_shown(of, &shown, cx).key()
        }
        false => return,
    };
    open(of, &key, cx);
}

/// Opens the image `at` of `images` large, which are stepped through alone.
pub fn open_these(images: Vec<Pictured>, at: usize, cx: &mut App) {
    let among = Among::These(Rc::new(images));
    let stops = among.stops(false, cx);
    show(among, stops, at, cx);
}

fn show(among: Among, stops: Vec<Stop>, at: usize, cx: &mut App) {
    let Some(shown) = stops.get(at).cloned() else {
        return;
    };
    let Some(file) = shown.file(cx) else { return };
    let viewer = cx.new(|cx| FileViewer::new(among, stops, shown, file, cx));
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, viewer, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
}

impl FileViewer {
    fn new(
        among: Among,
        stops: Vec<Stop>,
        shown: Stop,
        file: File,
        cx: &mut Context<Self>,
    ) -> Self {
        // Another chat, or a page, coming on screen closes it.
        let nav = cx.model().nav.clone();
        let place: Place = nav.read(cx).place().clone();
        cx.observe(&nav, move |_, nav, cx| {
            if *nav.read(cx).place() != place {
                cx.defer(close);
            }
        })
        .detach();
        if let Among::Chat(of) = &among {
            cx.observe(&of.chat, |this, _, cx| this.follow(cx)).detach();
        }
        cx.on_release(|this, cx| this.file.show_large(false, cx))
            .detach();
        let mut viewer = Self {
            among,
            stops,
            shown,
            file,
            picture: None,
            ahead: Ahead::default(),
            heading: px(66.),
            closes: cx.focus_handle(),
            began: false,
            hears: Vec::new(),
        };
        viewer.shows(cx);
        viewer
    }

    /// Where what it shows stands among what it steps through: nowhere for a picture whose place in
    /// the chat went.
    fn at(&self) -> Option<usize> {
        let mut keys = self.stops.iter().map(|stop| &stop.key);
        keys.position(|key| *key == self.shown.key)
    }

    /// The chat changed, as when a reply shows another file: a picture stays on show until the reader
    /// closes it, and any other file for as long as the chat has it, though it folds away with the work
    /// of its reply.
    fn follow(&mut self, cx: &mut Context<Self>) {
        self.stops = self.among.stops(false, cx);
        match self.at() {
            Some(at) => self.shown = self.stops[at].clone(),
            None if self.picture.is_none() => {
                let mut all = self.among.stops(true, cx).into_iter();
                match all.find(|stop| stop.key == self.shown.key) {
                    Some(folded) => self.shown = folded,
                    None => cx.defer(close),
                }
            }
            None => {}
        }
        cx.notify();
    }

    /// Readies what it shows now.
    fn shows(&mut self, cx: &mut Context<Self>) {
        self.file.show_large(true, cx);
        self.picture = None;
        self.hears.clear();
        let hears = match &self.file {
            File::Image(image) => {
                let kept = picture::kept(&image.source, cx);
                let label = format!("Full size {}", image.name);
                let (name, size) = (image.name.clone(), image.size);
                let picture = cx.new(|cx| Zoomable::new(kept, name, label, size, Zooms::Alone, cx));
                let hears = cx.subscribe(&picture, |this, _, told, cx| match told {
                    Told::Swiped { next } => this.step(if *next { 1 } else { -1 }, cx),
                    Told::Beside => cx.defer(close),
                    Told::Moved(_) | Told::Drawn | Told::Opened => {}
                });
                self.picture = Some(picture);
                Some(hears)
            }
            File::Model(model) => Some(cx.subscribe(model, |_, _, told, cx| {
                if *told == model::Told::Escaped {
                    cx.defer(close);
                }
            })),
            File::Comparison(comparison) => {
                let hears = |_: &mut Self, _, _: &compare::Escaped, cx: &mut Context<Self>| {
                    cx.defer(close);
                };
                Some(cx.subscribe(comparison, hears))
            }
            File::Video(video) => {
                Some(cx.subscribe(video, |_, _, _: &Escaped, cx| cx.defer(close)))
            }
            File::Table(_) | File::Document(_) | File::Sound(_) => None,
        };
        self.hears.extend(hears);
        cx.notify();
    }

    /// Steps `by` files on, as far as there are any.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let next = self.at().and_then(|at| at.checked_add_signed(by));
        let Some(stop) = next.and_then(|at| self.stops.get(at)).cloned() else {
            return;
        };
        let Some(file) = stop.file(cx) else { return };
        self.file.show_large(false, cx);
        self.shown = stop;
        self.file = file;
        self.shows(cx);
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        // The arrows pan an image zoomed in, before the viewer steps to another file with them.
        let used = self
            .picture
            .clone()
            .is_some_and(|picture| picture.update(cx, |picture, cx| picture.key(event, cx)));
        if used {
            return cx.stop_propagation();
        }
        let stroke = &event.keystroke;
        if stroke.modifiers.modified() {
            return;
        }
        let by = match stroke.key.as_str() {
            "left" => -1,
            "right" => 1,
            _ => return,
        };
        cx.stop_propagation();
        self.step(by, cx);
    }

    /// Reads the images beside the one on show, as large as they would show whole in `room`.
    fn read_ahead(&mut self, room: Size<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let here = Some((self.shown.key.clone(), self.stops.len(), room));
        if self.ahead.of == here {
            return;
        }
        let at = self.at();
        let beside = [at.and_then(|at| at.checked_sub(1)), at.map(|at| at + 1)];
        let near = beside
            .into_iter()
            .flatten()
            .filter_map(|at| self.stops.get(at)?.image(cx));
        let near: Vec<Pictured> = near.collect();
        let scale = f64::from(window.scale_factor());
        let whole = |image: &Pictured| {
            let (width, height) = image.size.map_or((1., 1.), |(width, height)| {
                (f64::from(width.max(1)), f64::from(height.max(1)))
            });
            let room = room.map(|length| f64::from(length.as_f32()) * scale);
            let by = (room.width / width).min(room.height / height).min(scale);
            Need {
                width: width * by,
                height: height * by,
            }
        };
        let images = near
            .iter()
            .map(|image| {
                let kept = picture::kept(&image.source, cx);
                let need = whole(image);
                cx.new(|cx| {
                    let showing = Showing::new(kept, cx);
                    showing.needs(need, cx);
                    showing
                })
            })
            .collect();
        self.ahead = Ahead { of: here, images };
    }

    /// The heading: the file's name and what it is, where it stands among the others, and its
    /// caption. A press on its shade goes on to what lies beneath.
    fn heading(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let muted = |text: SharedString| {
            div()
                .flex_none()
                .text_color(look.viewer_text_muted)
                .sized(look.text_xs, &look)
                .figures(&look)
                .whitespace_nowrap()
                .child(text)
        };
        let place = self.at().filter(|_| self.stops.len() > 1);
        let place = place.map(|at| format!("{} of {}", at + 1, self.stops.len()));
        let (name, detail) = (self.file.name(cx), self.file.detail(cx));
        let caption = self.shown.caption();
        // Read out as a step goes on to another file.
        let says = [Some(name.clone()), Some(detail.clone())].into_iter();
        let says = says.chain([place.clone().map(Into::into), caption.clone()]);
        let says: Vec<SharedString> = says.flatten().filter(|says| !says.is_empty()).collect();
        let line = div()
            .flex()
            .items_baseline()
            .gap(px(10.))
            .min_w(px(0.))
            .child(
                div()
                    .one_line()
                    .text_color(look.viewer_text)
                    .weight(500.)
                    .child(name),
            )
            .child(muted(detail))
            .children(place.map(|place| muted(place.into())));
        let caption = caption.map(|caption| {
            let font = look.interface.font(FontWeight(400.));
            let texts = window.text_system();
            let figure = texts.ch_advance(texts.resolve_font(&font), look.text_xs);
            div()
                .max_w(figure.unwrap_or(look.text_xs / 2.) * 72.)
                .text_color(look.viewer_text_muted)
                .text_size(look.text_xs)
                .leading(1.5)
                .child(caption)
        });
        let title = spoken_state("title", says.join(", "), false)
            .aria_live(Live::Polite)
            .occlude()
            .flex()
            .flex_col()
            .gap(px(3.))
            .min_w(px(0.))
            .pt(px(16.) - look.text_px(9.))
            .child(line)
            .children(caption);
        let kind = self.file.kind();
        let round = Round {
            name: format!("Close {kind} preview").into(),
            glyph: "x",
            side: 36.,
            size: 20.,
            hinted: false,
            idle: false,
        };
        let focus = Some(self.closes.clone());
        let closes = round_button("close", round, focus, |_, cx| close(cx), window, cx);
        let shade = linear_gradient(
            180.,
            linear_color_stop(look.viewer_shade, 0.),
            linear_color_stop(look.viewer_shade.opacity(0.), 1.),
        );
        let own = cx.entity();
        let heading = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .items_start()
            .gap(px(12.))
            .pt(px(12.))
            .pr(px(12.))
            .pb(px(18.))
            .pl(px(20.))
            .bg(shade)
            .sized(look.text_sm, &look)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        // In whole pixels, as a page tells it.
                        let height = bounds.size.height.round();
                        own.update(cx, |this, cx| {
                            if this.heading != height {
                                this.heading = height;
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(title)
            .child(div().flex_1())
            .child(closes);
        measured("viewer/heading", heading)
    }

    fn arrow(
        &self,
        next: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let at = self.at().unwrap_or_default();
        let (id, name, glyph, by, idle) = match next {
            true => (
                "next",
                "Next file",
                "chevron-right",
                1,
                at + 1 >= self.stops.len(),
            ),
            false => ("previous", "Previous file", "chevron-left", -1, at == 0),
        };
        let own = cx.entity();
        let round = Round {
            name: name.into(),
            glyph,
            side: 48.,
            size: 24.,
            hinted: true,
            idle,
        };
        let step = move |_: &mut Window, cx: &mut App| own.update(cx, |this, cx| this.step(by, cx));
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .map(|this| match next {
                true => this.right(px(16.)),
                false => this.left(px(16.)),
            })
            .child(round_button(id, round, None, step, window, cx))
    }
}

#[cfg(test)]
impl FileViewer {
    /// The name of what it shows, where that stands, and how many it steps through.
    pub fn state(&self, cx: &App) -> (String, Option<usize>, usize) {
        (self.file.name(cx).to_string(), self.at(), self.stops.len())
    }
}

impl Render for FileViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !std::mem::replace(&mut self.began, true) {
            let closes = self.closes.clone();
            window.defer(cx, move |window, cx| closes.focus(window, cx));
        }
        let view = window.viewport_size();
        let several = self.stops.len() > 1 && self.at().is_some();
        let side = if several { ARROWS } else { SIDE };
        let below = if self.picture.is_some() { BAR } else { SIDE };
        let above = self.heading + px(UNDER);
        let room = size(
            (view.width - px(2. * side)).max(px(0.)),
            (view.height - above - px(below)).max(px(0.)),
        );
        self.read_ahead(room, window, cx);
        let body = match &self.picture {
            Some(picture) => {
                let picture = picture.clone();
                picture.update(cx, |picture, _| {
                    let side = f64::from(side);
                    picture.keep_clear(Inset {
                        top: f64::from(above.as_f32()),
                        right: side,
                        bottom: f64::from(below),
                        left: side,
                    });
                    picture.steps = several;
                });
                let shown = super::viewed::viewed(&picture, window, cx);
                // The window is its stage, and tells by itself of a press beside it.
                div()
                    .id("stage")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .child(shown)
                    .into_any_element()
            }
            None => {
                let file = self.file.clone();
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .pt(above)
                    .px(px(side))
                    .pb(px(below))
                    .child(file.large(Stands::Over, room, window, cx))
                    .into_any_element()
            }
        };
        let arrows = several
            .then(|| [false, true].map(|next| self.arrow(next, window, cx).into_any_element()));
        let kind = self.file.kind();
        let name = format!("{}{} preview", kind[..1].to_uppercase(), &kind[1..]);
        let keys = cx.listener(|this, event: &KeyDownEvent, _, cx| this.key(event, cx));
        cover(NAME, name, |_, cx| close(cx))
            .on_key(keys)
            // The room around the file: a press that begins and ends there closes the viewer.
            .child(
                div()
                    .id("scrim")
                    .absolute()
                    .inset_0()
                    .on_click(|_, _, cx| close(cx)),
            )
            .child(body)
            .child(self.heading(window, cx))
            .children(arrows.into_iter().flatten())
            // Live pages beneath what blurs show as pictures of themselves meanwhile.
            .child(
                canvas(
                    |_, _, _| {},
                    |_, _, window, cx| web::look_behind(window, cx),
                )
                .absolute()
                .size(px(0.)),
            )
    }
}
