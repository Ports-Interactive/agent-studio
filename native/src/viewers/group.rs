//! The files of a reply as pieces of the chat (SentFilesView.svelte), where a marker of its answer
//! places them or after it. Each is a piece of its own, as is each row of a gallery, so that a reply
//! with a hundred images costs what shows of it.
use super::{
    card::named,
    compare_card, document,
    file::{File, comparison_key},
    image::{Pictured, Row, Side, Tile, gallery_row, thumbnail, widest, widest_gallery},
    model_card, picture, player,
    shelf::{Kept, found, held},
    shown::{self, Run, Shown, Together, aspect, gallery_rows, is_comparison, placed},
    surface::Stands,
    table_card, video, viewer,
};
use crate::{
    chat::{Of, Piece},
    format,
    look::HasLook,
    model::{FileKind, SentFiles},
    ui::{TextStyles, icon, measured, part, spoken},
    work,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ElementId, Entity, IntoElement, ParentElement, SharedString,
    Styled, Window, div, prelude::*, px,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

/// Between the files of one group, and after its last.
const GAP: f32 = 8.;
const AFTER: f32 = 14.;

/// Files that stand together: those of one call, or images of several placed side by side.
pub struct Set {
    pub ids: Vec<SharedString>,
    /// Where in the reply's work they stand (`shown::Together`).
    within: Option<usize>,
    pub groups: Vec<Rc<SentFiles>>,
    pub runs: Vec<Run>,
    /// They stand side by side, one beside the other in what they show.
    pub compares: bool,
}

impl Set {
    /// Whether its reader has it in the chat: what stands in the work of a reply folds away with that.
    pub fn is_in_sight(&self, of: &Of, cx: &mut App) -> bool {
        self.within.is_none_or(|at| work::in_sight(of, at, cx))
    }
}

/// The files of one message, worked out once for each change of it.
#[derive(Default)]
struct Sets {
    changes: Option<u64>,
    sets: Vec<Rc<Set>>,
}

/// What of the files of a message stands together, in the order the reply shows them.
pub fn sets(of: &Of, cx: &mut App) -> Vec<Rc<Set>> {
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    if message.files().is_empty() {
        return Vec::new();
    }
    let changes = message.changes;
    let known = held::<Sets>(
        &of.chat_id,
        &of.key("files"),
        |cx| cx.new(|_| Sets::default()),
        cx,
    );
    if known.read(cx).changes == Some(changes) {
        return known.read(cx).sets.clone();
    }
    let places = work::timeline_of(of, cx, |timeline| timeline.places.clone());
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let files = message.files();
    let placed = placed(message, &places.unwrap_or_default()).into_iter();
    let sets = placed.map(|Together { ids, within }| {
        let group = |id: &SharedString| files.iter().find(|group| group.id == *id);
        let groups: Vec<_> = ids
            .iter()
            .filter_map(|id| group(id).map(|group| Rc::new((*group).clone())))
            .collect();
        Rc::new(Set {
            compares: groups.len() == 1 && is_comparison(&groups[0]),
            runs: shown::runs(&groups),
            ids,
            within,
            groups,
        })
    });
    let sets: Vec<Rc<Set>> = sets.collect();
    known.update(cx, |known, _| {
        known.changes = Some(changes);
        known.sets.clone_from(&sets);
    });
    sets
}

/// Has the videos and sounds of a message play at once when its reader comes to them, `most` of those
/// not on screen: the nearest to one that is, or else from the end of a message `above` the view and
/// from the beginning of another. Answers how many do. It costs a view of the browser each.
pub fn get_ready(of: &Of, above: bool, most: usize, window: &mut Window, cx: &mut App) -> usize {
    let mut sets = sets(of, cx);
    sets.retain(|set| set.is_in_sight(of, cx));
    let runs = sets.iter().flat_map(|set| &set.runs);
    let played = runs.filter_map(|run| match run {
        Run::One(FileKind::Video | FileKind::Audio, shown) => File::of(of, shown, Stands::Over, cx),
        _ => None,
    });
    let played: Vec<_> = played.collect();
    let on_screen = played.iter().enumerate().filter(|(_, file)| match file {
        File::Video(video) => video.read(cx).is_on_screen(cx),
        File::Sound(sound) => sound.read(cx).is_on_screen(cx),
        _ => false,
    });
    let on_screen: Vec<_> = on_screen.map(|(at, _)| at).collect();
    let mut order: Vec<_> = (0..played.len()).collect();
    if above {
        order.reverse();
    }
    order.sort_by_key(|at| on_screen.iter().map(|shown| shown.abs_diff(*at)).min());
    let mut ready = 0;
    for at in order {
        if ready == most {
            break;
        }
        ready += usize::from(match &played[at] {
            File::Video(video) => video.update(cx, |video, cx| video.get_ready(window, cx)),
            File::Sound(sound) => sound.update(cx, |sound, cx| sound.get_ready(window, cx)),
            _ => false,
        });
    }
    ready
}

/// The pieces of the files that stand together from the group `id` on: none for a group that stands
/// with one before it.
pub fn pieces(of: &Of, id: &str, cx: &mut App) -> Vec<Piece> {
    let sets = sets(of, cx);
    let Some(set) = sets
        .iter()
        .find(|set| set.ids.first().is_some_and(|first| first == id))
    else {
        return Vec::new();
    };
    let mut parts = Parts {
        of,
        set: set.clone(),
        pieces: Vec::new(),
    };
    if set.compares {
        parts.comparison();
    } else {
        for run in &set.runs {
            parts.run(run, cx);
        }
    }
    // Images of several calls keep each call's caption under its own tile.
    if let [group] = &set.groups[..]
        && let Some(caption) = group.caption.clone()
    {
        parts.caption(caption);
    }
    parts.ended()
}

struct Parts<'a> {
    of: &'a Of,
    set: Rc<Set>,
    /// Each with the room it leaves above itself where another stands there.
    pieces: Vec<(Piece, f32)>,
}

/// What a piece was made of, as a number.
fn version(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

impl Parts<'_> {
    fn push(
        &mut self,
        name: impl std::fmt::Display,
        version: u64,
        above: f32,
        draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) {
        let key = self.of.key(format!("files/{name}"));
        let piece = Piece::new(key, version, move |window, cx| {
            let drawn = draw(window, cx);
            div().w_full().min_w(px(0.)).child(drawn).into_any_element()
        });
        self.pieces.push((piece, above));
    }

    fn ended(self) -> Vec<Piece> {
        let count = self.pieces.len();
        let pieces = self.pieces.into_iter().enumerate();
        pieces
            .map(|(at, (mut piece, above))| {
                let above = if at == 0 { 0. } else { above };
                let below = if at + 1 == count { AFTER } else { 0. };
                piece.version = version((piece.version, at == 0, at + 1 == count));
                piece.margins(above, below)
            })
            .collect()
    }

    fn comparison(&mut self) {
        let group = self.set.groups[0].clone();
        let key = comparison_key(&group);
        let of = self.of.clone();
        self.push(key.clone(), version(&key), GAP, move |window, cx| {
            let File::Comparison(comparison) = File::compared(&of, &group, cx) else {
                return div().into_any_element();
            };
            let expand = opens(&of, key.clone());
            compare_card::card(&comparison, expand, window, cx)
        });
    }

    fn run(&mut self, run: &Run, cx: &App) {
        match run {
            Run::Images(images) if images.len() == 1 => self.image(&images[0], cx),
            Run::Images(images) => self.gallery(images, cx),
            Run::One(FileKind::Unknown, shown) => self.unknown(shown),
            Run::One(_, shown) => self.file(shown, cx),
        }
    }

    fn image(&mut self, shown: &Shown, cx: &App) {
        let kept = Kept::of_shown(self.of, shown, cx);
        let (image, key) = (Pictured::of(&kept), kept.key());
        let (of, name) = (self.of.clone(), key.clone());
        let version = version((&key, standing_image(&image, cx)));
        self.push(&key, version, GAP, move |_, _| {
            let id = ElementId::from(of.key(&name));
            let open = opens(&of, name.clone());
            div()
                .flex()
                .min_w(px(0.))
                .child(thumbnail(id, image.clone(), open))
                .into_any_element()
        });
    }

    fn gallery(&mut self, images: &[Shown], cx: &App) {
        let aspects: Vec<f64> = images.iter().map(|shown| aspect(shown.file())).collect();
        let rows = gallery_rows(&aspects);
        let widths: Vec<f32> = rows
            .iter()
            .map(|row| widest(&aspects[row.clone()]))
            .collect();
        let whole = widest_gallery(&widths);
        // Images of several calls say each call's own line under its tile.
        let several = self.set.groups.len() > 1;
        let captioned = several && self.set.groups.iter().any(|group| group.caption.is_some());
        let first = Kept::of_shown(self.of, &images[0], cx).key();
        let count = rows.len();
        for (at, row) in rows.into_iter().enumerate() {
            let tiles: Vec<_> = row
                .clone()
                .map(|image| {
                    let shown = &images[image];
                    let kept = Kept::of_shown(self.of, shown, cx);
                    let caption =
                        captioned.then(|| shown.group.caption.clone().unwrap_or_default());
                    (Pictured::of(&kept), kept.key(), aspects[image], caption)
                })
                .collect();
            let (of, name) = (self.of.clone(), format!("{first}/row {at}"));
            let widest = widths[at];
            let shape: Vec<_> = tiles.iter().map(|tile| (tile.1.clone(), &tile.3)).collect();
            let version = version((shape, count));
            let (key, gallery) = (name.clone(), first.clone());
            let total = images.len();
            let above = if at == 0 { GAP } else { 0. };
            self.push(name, version, above, move |_, cx| {
                let tiles = tiles.iter().cloned();
                let row = Row {
                    tiles: tiles
                        .map(|(image, key, aspect, caption)| Tile {
                            image,
                            aspect: aspect as f32,
                            caption,
                            open: Rc::new(opens(&of, key)),
                        })
                        .collect(),
                    widest,
                };
                let lit = held::<Lit>(
                    &of.chat_id,
                    &of.key(format!("{gallery}/lit")),
                    |cx| cx.new(|_| Lit::default()),
                    cx,
                );
                let side = Side {
                    first: at == 0,
                    last: at + 1 == count,
                    hovered: lit.read(cx).0.is_some(),
                };
                let id = ElementId::from(of.key(&key));
                let label = format!("{total} images");
                gallery_row(id.clone(), row, whole, side, cx)
                    .id(id)
                    .role(gpui_kit::Role::Group)
                    .aria_label(label)
                    .on_hover(move |over, _, cx| {
                        let over = *over;
                        lit.update(cx, |lit, cx| lit.moved(at, over, cx));
                    })
                    .into_any_element()
            });
        }
    }

    /// Any other file, in its card.
    fn file(&mut self, shown: &Shown, cx: &App) {
        let kept = Kept::of_shown(self.of, shown, cx);
        let key = kept.key();
        let version = version((&key, standing(&self.of.chat_id, &key, cx)));
        let (of, shown, name) = (self.of.clone(), shown.clone(), key.clone());
        self.push(&key, version, GAP, move |window, cx| {
            let Some(file) = File::of(&of, &shown, Stands::Over, cx) else {
                return div().into_any_element();
            };
            let open = opens(&of, name.clone());
            match &file {
                File::Model(model) => model_card::card(model, open, window, cx),
                File::Table(table) => table_card::card(table, open, cx),
                File::Document(document) => document::card(document, open, cx),
                File::Video(video) => video::card(video, open, window, cx),
                File::Sound(sound) => player::card(sound, open, window, cx),
                File::Image(_) | File::Comparison(_) => div().into_any_element(),
            }
        });
    }

    /// A kind of file that a later release shows, which this one cannot open (UnknownFile.svelte).
    fn unknown(&mut self, shown: &Shown) {
        let file = shown.file().clone();
        let name = format!("unknown/{}/{}", shown.group.id, file.index);
        let id = ElementId::from(self.of.key(&name));
        self.push(name, version(&file.name), GAP, move |_, cx| {
            let (look, needs) = (cx.look(), "Needs a newer Agent Studio");
            let size = format::bytes(file.bytes);
            let named = named(
                part(&id, "name"),
                icon("file", 13.),
                file.name.clone(),
                320.,
                &look,
            );
            let row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(10.))
                .gap_y(px(4.))
                .min_w(px(0.))
                .px(px(10.))
                .py(px(8.))
                .border_1()
                .border_color(look.border)
                .rounded(look.radius_sm)
                .bg(look.surface_1)
                .text_color(look.text_muted)
                .sized(look.text_2xs, &look)
                .child(named)
                .child(
                    div()
                        .text_color(look.text_faint)
                        .child(spoken(part(&id, "needs"), needs).child(needs)),
                )
                .child(div().flex_1())
                .child(spoken(part(&id, "size"), size.clone()).child(size));
            measured("unknown", row).into_any_element()
        });
    }

    fn caption(&mut self, caption: SharedString) {
        let name = format!("{}/caption", self.set.ids[0]);
        let id = ElementId::from(self.of.key(&name));
        self.push(name, version(&caption), GAP, move |_, cx| {
            let look = cx.look();
            let words = spoken(id.clone(), caption.clone())
                .text_color(look.text_muted)
                .text_size(look.text_xs)
                .leading(1.5)
                .child(caption.clone());
            measured("caption", words).into_any_element()
        });
    }
}

/// Which row of a gallery the pointer is over: the whole gallery answers it.
#[derive(Default)]
struct Lit(Option<usize>);

impl Lit {
    fn moved(&mut self, row: usize, over: bool, cx: &mut gpui_kit::Context<Self>) {
        // It leaves one row as it comes to the next, in either order.
        let next = match (over, self.0) {
            (true, _) => Some(row),
            (false, now) if now == Some(row) => None,
            (false, now) => now,
        };
        if next != self.0 {
            self.0 = next;
            cx.notify();
        }
    }
}

/// Opens the file `key` of `of` large.
fn opens(of: &Of, key: SharedString) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
    let of = of.clone();
    move |_, cx| viewer::open(&of, &key, cx)
}

/// What of an image changes how high it stands: whether it came, and as large as was said.
fn standing_image(image: &Pictured, cx: &App) -> (bool, Option<(u32, u32)>) {
    let kept = picture::known(&image.source, cx);
    kept.map_or((false, None), |kept| {
        let kept = kept.read(cx);
        let failed = kept.error().is_some() && kept.picture().is_none();
        (failed, kept.size())
    })
}

/// What of a file changes how high its card is, once there is one.
fn standing(chat: &SharedString, key: &SharedString, cx: &App) -> u64 {
    use super::{document::Document, model::Model, sound::Sound, table::Table, video::Video};
    fn of<T: 'static>(held: Option<Entity<T>>, cx: &App, of: impl Fn(&T) -> u64) -> Option<u64> {
        held.map(|held| 1 + of(held.read(cx)))
    }
    of(found(chat, key, cx), cx, Table::standing)
        .or_else(|| of(found(chat, key, cx), cx, Document::standing))
        .or_else(|| of(found(chat, key, cx), cx, Model::standing))
        .or_else(|| of(found(chat, key, cx), cx, Video::standing))
        .or_else(|| of(found(chat, key, cx), cx, Sound::standing))
        .unwrap_or_default()
}
