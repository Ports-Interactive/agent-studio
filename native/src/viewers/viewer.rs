//! One viewer for everything a chat shows (FileViewer.svelte, src/lib/file-viewer.svelte.ts): it
//! covers the window with one of its files, and steps from there to the next as the chat has them. A
//! call's own images, and those of a message of the user's, are stepped through on their own. And a page
//! an agent made as large as the window.
use super::{
    compare,
    file::{File, comparison_key},
    group::{Set, sets},
    image::Pictured,
    model,
    picture::{self, Need, Showing},
    picture_menu,
    saving::save_file,
    shelf::Kept,
    shown::{Run, Shown},
    surface::Stands,
    video::Escaped,
    zoom::{self, Inset},
    zoomable::{Place as Zooms, Told, Zoomable},
};
use crate::{
    chat::Of,
    frame::At as Shows,
    kit::{self, Child, El, el, ib, ib_of},
    model::{FileKind, HasModel, Place, SentFiles},
    panel::{PageWhere, page_view},
    panels::SidePanels,
    ui::{self, Standing},
    web::{self, PageEvent},
};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, EntityId, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Render, SharedString, Size,
    StatefulInteractiveElement as _, Styled, Subscription, Task, Window, div, px, size,
};
use std::rc::Rc;

/// What the window's own list of what lies over it calls the viewer.
const NAME: &str = "file-viewer";
/// The room a file keeps clear beside it, where the arrows stand, and below it, and how high the heading
/// is at least.
const SIDE: f32 = 60.;
const UNDER: f32 = 30.;
const HEAD: f32 = 46.;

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

    /// What its reply calls it.
    fn label(&self) -> Option<SharedString> {
        match &self.at {
            At::File(_, shown) => shown.file().label.clone(),
            At::Compared(..) | At::Image(_) => None,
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

/// Saves the file `shown` as `name` where a browser would.
fn save(of: &Of, shown: &Shown, name: SharedString, cx: &mut App) -> Task<()> {
    let kept = Kept::of_shown(of, shown, cx);
    let call = match super::shown::kind(&kept.file) {
        FileKind::Model => "read_tool_output_model",
        FileKind::Image => "read_tool_output_image",
        _ => "read_tool_output_file",
    };
    let read = kept.bytes(call, cx);
    cx.spawn(async move |cx| {
        let read = read.await.map(|(bytes, _)| bytes);
        cx.update(|cx| save_file(name, read, cx)).await;
    })
}

/// The same for the file at `place` of the group `group` of a message.
pub fn save_place(of: &Of, group: &str, place: usize, cx: &mut App) -> Task<()> {
    let held = of.read(cx).and_then(|message| {
        let groups = message.files().into_iter();
        groups
            .filter(|own| place < own.files.len())
            .find(|own| own.id == group)
            .cloned()
    });
    let Some(group) = held else {
        return Task::ready(());
    };
    let shown = Shown {
        group: Rc::new(group),
        at: place,
    };
    let name = shown.file().name.clone();
    save(of, &shown, name, cx)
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
                    Told::Moved(_) | Told::Drawn | Told::Laid | Told::Opened => {}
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

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        // The arrows pan an image zoomed in, before the viewer steps to another file with them.
        let used = self
            .picture
            .clone()
            .is_some_and(|picture| picture.update(cx, |picture, cx| picture.key(event, cx)));
        if used {
            return true;
        }
        let stroke = &event.keystroke;
        if stroke.modifiers.modified() {
            return false;
        }
        let by = match stroke.key.as_str() {
            "left" => -1,
            "right" => 1,
            _ => return false,
        };
        self.step(by, cx);
        true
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

    /// Saves what it shows where a browser would.
    fn save(&self, cx: &mut App) -> Task<()> {
        let name = self.file.name(cx);
        if let Some(picture) = &self.picture {
            let kept = picture.read(cx).kept().clone();
            return picture_menu::save_to_downloads(&kept, &name, cx);
        }
        match &self.shown.at {
            At::File(of, shown) => save(of, shown, name, cx),
            _ => Task::ready(()),
        }
    }

    /// What can be done with a picture: to see more or less of it, and all of it again.
    fn zooms(&self, cx: &App) -> Vec<Child> {
        let Some(picture) = &self.picture else {
            return Vec::new();
        };
        let (share, fitted, smallest) = {
            let picture = picture.read(cx);
            let scale = picture.scale();
            // How large it shows is not known before it does.
            let label = if picture.is_ready() {
                zoom::label(scale)
            } else {
                "…".to_owned()
            };
            (label, picture.is_fitted(), picture.is_smallest())
        };
        // Whole already, it shows in its own size.
        let title = if fitted { "Actual size" } else { "Fit" };
        let by = |factor: f64| {
            let picture = picture.clone();
            move |_: &crate::kit::Press, _: &mut Window, cx: &mut App| {
                picture.update(cx, |picture, cx| picture.zoom_by(factor, cx));
            }
        };
        let fits = picture.clone();
        vec![
            ib("minus", "Smaller")
                .key("viewer/smaller")
                .disabled(smallest)
                .press(by(0.8))
                .into(),
            el("button.v-zoom")
                .key("viewer/fit")
                .title(title)
                .says(format!("{title}, now {share}"))
                .child(
                    el("span")
                        .may_come_later("How large a picture shows is known once it is read")
                        .child(share.clone()),
                )
                .press(move |_, _, cx| {
                    fits.update(cx, |picture, cx| match fitted {
                        true => picture.own_size(cx),
                        false => picture.fit(cx),
                    });
                })
                .into(),
            ib("plus", "Larger")
                .key("viewer/larger")
                .press(by(1.25))
                .into(),
        ]
    }
}

/// What stands around whatever fills the window: its name, what can be done with it, and the arrows to
/// those beside it.
struct Around {
    name: SharedString,
    small: String,
    caption: Option<SharedString>,
    acts: Vec<Child>,
    /// The classes of its stage beside its own, none for a picture.
    stage: &'static [&'static str],
    body: Child,
    arrows: Vec<El>,
}

/// What takes a key before the viewer does, and whether it took it.
type Keys = Box<dyn Fn(&KeyDownEvent, &mut App) -> bool>;

impl Around {
    /// It over the window, under `id`.
    fn draw(self, id: &'static str, keys: Keys, window: &mut Window, cx: &mut App) -> El {
        let element = ElementId::from(id);
        let Standing { focus, .. } = ui::stands_with(&element, None, window, cx);
        web::look_behind(window, cx);
        let shut = move |cx: &mut App| crate::kit::shut_dialog(id, cx);
        let says = match &self.caption {
            Some(caption) => format!("{}, {}, {caption}", self.name, self.small),
            None => format!("{}, {}", self.name, self.small),
        };
        // A long one gives way to what can be done with it.
        let cut = "min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
        let header = el("header").key("viewer/heading");
        // Its controls are 30 pixels high.
        let header = match crate::frame::mac_buttons::beside_large(30., window, cx) {
            Some((left, top)) => header.style(format!("padding-left:{left}px;padding-top:{top}px")),
            None => header,
        };
        let header = header
            .role("status")
            .says(says)
            .child(
                el("b")
                    .key("viewer/name")
                    .style(cut)
                    .child(self.name.clone()),
            )
            .children(
                self.caption
                    .map(|caption| el("small").style(cut).child(caption)),
            )
            .child(el("small").style("flex:none").child(self.small))
            .child(el("span.gap"))
            .children(self.acts)
            .child(
                ib("x", "Close")
                    .key("viewer/close")
                    .press(move |_, _, cx| shut(cx)),
            );
        let mut stage = el("div.v-stage").key("viewer/stage");
        for class in self.stage {
            stage = stage.class(class);
        }
        // A press that begins and ends beside what it shows closes it.
        let scrim = div()
            .id("viewer/scrim")
            .absolute()
            .inset_0()
            .on_click(move |_, _, cx| shut(cx));
        // A picture is moved over all of its stage, and keeps clear of the arrows by itself.
        let stage = match self.stage.is_empty() {
            true => stage.style("position:relative;padding:0"),
            false => stage.style("position:relative"),
        };
        let stage = stage.put(scrim);
        let own = el("div.viewer")
            .key(id)
            .role("dialog")
            .says(self.name)
            .track_focus(&focus)
            .occlude()
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                if keys(event, cx) {
                    return cx.stop_propagation();
                }
                if event.keystroke.key == "escape" {
                    shut(cx);
                    cx.stop_propagation();
                }
            })
            .child(header)
            .child(stage.child(self.body))
            .children(self.arrows);
        crate::kit::holds_tab(own, &focus, cx)
    }
}

/// A page an agent made, as large as the window.
struct PageLarge {
    chat: SharedString,
    at: Shows,
    /// Hears Escape from the page, which has the keyboard.
    hears: Option<(EntityId, Subscription)>,
}

const PAGE: &str = "page-viewer";

pub fn open_page(chat: &SharedString, at: &Shows, cx: &mut App) {
    let own = PageLarge {
        chat: chat.clone(),
        at: at.clone(),
        hears: None,
    };
    let place: Place = cx.model().nav.read(cx).place().clone();
    let view = cx.new(|cx: &mut Context<PageLarge>| {
        let nav = cx.model().nav.clone();
        cx.observe(&nav, move |_, nav, cx| {
            if *nav.read(cx).place() != place {
                cx.defer(|cx| crate::kit::shut_dialog(PAGE, cx));
            }
        })
        .detach();
        let sides = SidePanels::of(cx);
        cx.observe(&sides, |_, _, cx| cx.notify()).detach();
        own
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(PAGE, view, cx));
}

/// Whether `at` of `chat` is open as large as the window now.
pub fn is_open_large(chat: &str, at: &Shows, cx: &App) -> bool {
    cx.model().nav.read(cx).over().any(|(_, view)| {
        let page = view.clone().downcast::<PageLarge>().ok();
        page.is_some_and(|page| page.read(cx).chat == *chat && page.read(cx).at.id == at.id)
    })
}

/// Whether `at` of `chat` is read as large as the window, or in a tab of its own.
pub fn is_read_large(chat: &str, at: &Shows, cx: &App) -> bool {
    let is_it = |of: &SharedString, id: &SharedString| of == chat && *id == at.id;
    let has_tab = |place: &Place| matches!(place, Place::Result { chat, id } if is_it(chat, id));
    let tabs = cx.model().nav.read(cx).tabs().iter();
    is_open_large(chat, at, cx) || tabs.map(|tab| &tab.place).any(has_tab)
}

impl Render for PageLarge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sides = SidePanels::of(cx);
        let viewer = sides.update(cx, |sides, cx| sides.viewer(&self.chat, &self.at, cx));
        let page = viewer.as_ref().and_then(|viewer| viewer.page(cx));
        if self.hears.as_ref().map(|(id, _)| *id) != page.as_ref().map(Entity::entity_id) {
            self.hears = page.map(|page| {
                let hears = cx.subscribe(&page, |_, _, event: &PageEvent, cx| {
                    if event.is_escape() {
                        crate::kit::shut_dialog(PAGE, cx);
                    }
                });
                (page.entity_id(), hears)
            });
        }
        let name = viewer.map_or("Page".into(), |viewer| viewer.title(cx));
        let page = page_view(&self.chat, &self.at, PageWhere::Large, window, cx);
        let page = page.unwrap_or_else(|| el("p.none").child("It is gone."));
        // A press on the page is none beside it.
        let page = page.occlude();
        let around = Around {
            name,
            small: String::new(),
            caption: None,
            acts: Vec::new(),
            stage: &["v-doc", "v-page"],
            body: page.into(),
            arrows: Vec::new(),
        };
        around.draw(PAGE, Box::new(|_, _| false), window, cx)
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
        let view = window.viewport_size();
        let place = self.at().filter(|_| self.stops.len() > 1);
        let several = place.is_some();
        let side = if view.width < px(640.) { 10. } else { SIDE };
        let room = size(
            (view.width - px(2. * side)).max(px(0.)),
            (view.height - px(HEAD + UNDER)).max(px(0.)),
        );
        self.read_ahead(room, window, cx);
        let (body, stage): (Child, &'static [&'static str]) = match &self.picture {
            Some(picture) => {
                let picture = picture.clone();
                picture.update(cx, |picture, _| {
                    picture.keep_clear(Inset {
                        top: 0.,
                        right: f64::from(side),
                        bottom: f64::from(UNDER),
                        left: f64::from(side),
                    });
                    picture.steps = several;
                });
                // It is its own stage, and tells by itself of a press beside it.
                let shown = div()
                    .id("stage")
                    .occlude()
                    .size_full()
                    .child(super::viewed::viewed(&picture, cx));
                let own = el("div.v-whole").put(shown);
                (own.into(), &[])
            }
            None => {
                let file = self.file.clone();
                let own = el("div.v-whole").child(file.large(Stands::Over, room, window, cx));
                (own.into(), &["v-doc"])
            }
        };
        let at = place.unwrap_or_default();
        let count = self.stops.len();
        let arrow = |next: bool| {
            let (icon, name, class, by, idle) = match next {
                true => ("chevron-right", "Next", "v-next", 1, at + 1 >= count),
                false => ("chevron-left", "Before", "v-prev", -1, at == 0),
            };
            let own = cx.entity();
            ib_of(icon, 22., name)
                .key(class)
                .class(class)
                .class_if(idle, "dim")
                .disabled(idle)
                // Where there is none to go to, a press is none beside the file either.
                .occlude()
                .press(move |_, _, cx| own.update(cx, |this, cx| this.step(by, cx)))
        };
        let arrows = if several {
            vec![arrow(false), arrow(true)]
        } else {
            Vec::new()
        };
        let detail = self.file.detail(cx).to_string();
        let small = [
            Some(detail),
            place.map(|at| format!("{} of {count}", at + 1)),
        ];
        let small: Vec<String> = small
            .into_iter()
            .flatten()
            .filter(|own| !own.is_empty())
            .collect();
        let mut acts = self.zooms(cx);
        if !matches!(self.shown.at, At::Compared(..)) {
            let own = cx.entity();
            let button = ib("download", "Save").key("viewer/save");
            let id = format!("save/{}", self.shown.key);
            let saves = kit::asks(button, id, cx, move |_, cx| {
                own.update(cx, |this, cx| this.save(cx))
            });
            acts.push(saves.into());
        }
        let own = cx.entity();
        let keys: Keys = Box::new(move |event, cx| own.update(cx, |this, cx| this.key(event, cx)));
        let around = Around {
            name: self.shown.label().unwrap_or_else(|| self.file.name(cx)),
            small: small.join(", "),
            caption: self.shown.caption(),
            acts,
            stage,
            body,
            arrows,
        };
        around.draw(NAME, keys, window, cx)
    }
}
