//! The files of a reply as pieces of the chat, where a marker of its answer places
//! them or after it: pictures in rows, and every other file by itself. Each is a piece of its own, as
//! are so many rows of pictures, so that a reply with a hundred of them costs what shows of it.
use super::{
    compare_card, document,
    file::{File, comparison_key},
    image::{Pictured, thumb},
    model_card, player,
    shelf::{Kept, found, held},
    shown::{self, Run, Shown, Together, is_comparison, kind, pane_label, placed},
    surface::Stands,
    table_card, video, viewer,
};
use crate::{
    chat::{Of, Piece},
    kit::{El, el, icon},
    model::{Chat, FileKind, SentFiles},
    ui::made_of,
    work,
};
use gpui_kit::{App, AppContext as _, ElementId, Entity, IntoElement as _, SharedString, Window};
use std::rc::Rc;

/// How many pictures a piece has: whole rows of them, whichever up to six stand beside one another.
const PICTURES: usize = 60;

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

/// Whether a table among the last messages of `chat`, which is about to show, is yet to be read for the first time: how
/// high its card is is known only then, and what stands below it would move. Asks for it.
pub fn awaits(chat: &Entity<Chat>, cx: &mut App) -> bool {
    /// More of them than a view of the chat holds.
    const LAST: usize = 4;
    let last: Vec<Of> = {
        let own = chat.read(cx);
        let last = own.messages.iter().rev().take(LAST);
        let with = last.filter(|message| !message.files().is_empty());
        let of = with.map(|message| Of {
            chat: chat.clone(),
            chat_id: own.owner().clone(),
            message: message.id.clone(),
            last: false,
            read_only: false,
        });
        of.collect()
    };
    let mut waits = false;
    for of in &last {
        for set in sets(of, cx) {
            for run in &set.runs {
                if let Run::One(FileKind::Table, shown) = run
                    && let Some(File::Table(table)) = File::of(of, shown, Stands::Over, cx)
                {
                    table_card::near(&table, cx);
                    waits |= table.read(cx).is_awaited(cx);
                }
            }
        }
    }
    waits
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
    // Images of several calls are each called by what its own call says of it.
    let caption = match &set.groups[..] {
        [group] => group.caption.clone(),
        _ => None,
    };
    parts.ended(caption)
}

type Draw = Box<dyn Fn(&mut Window, &mut App) -> El>;

struct Part {
    key: SharedString,
    version: u64,
    /// It holds a page, which goes by where it lies: a model, a video or a sound.
    has_page: bool,
    draw: Draw,
}

struct Parts<'a> {
    of: &'a Of,
    set: Rc<Set>,
    pieces: Vec<Part>,
}

impl Parts<'_> {
    fn push(
        &mut self,
        name: impl std::fmt::Display,
        version: u64,
        has_page: bool,
        draw: impl Fn(&mut Window, &mut App) -> El + 'static,
    ) {
        self.pieces.push(Part {
            key: self.of.key(format!("files/{name}")),
            version,
            has_page,
            draw: Box::new(draw),
        });
    }

    /// The pieces, the last with what the agent said of them all.
    fn ended(self, mut caption: Option<SharedString>) -> Vec<Piece> {
        let count = self.pieces.len();
        let pieces = self.pieces.into_iter().enumerate();
        let piece = pieces.map(|(at, part)| {
            let said = match at + 1 == count {
                true => caption.take(),
                false => None,
            };
            let version = made_of((part.version, &said));
            let (own, draw) = (part.key.clone(), part.draw);
            let piece = Piece::new(part.key, version, move |window, cx| {
                let shown = draw(window, cx);
                let said = said.clone().map(|said| {
                    let key = SharedString::from(format!("{own}/caption"));
                    el("p.said").key(key).child(said)
                });
                el("div.shows")
                    .child(shown)
                    .children(said)
                    .into_any_element()
            });
            match part.has_page {
                true => piece,
                false => piece.slides(),
            }
        });
        piece.collect()
    }

    fn comparison(&mut self) {
        let group = self.set.groups[0].clone();
        let key = comparison_key(&group);
        let has_page = group.files.iter().any(|file| kind(file) == FileKind::Model);
        let of = self.of.clone();
        self.push(key.clone(), made_of(&key), has_page, move |window, cx| {
            let File::Comparison(comparison) = File::compared(&of, &group, cx) else {
                return el("div");
            };
            let expand = opens(&of, key.clone());
            compare_card::card(&comparison, Rc::new(expand), window, cx)
        });
    }

    fn run(&mut self, run: &Run, cx: &App) {
        match run {
            Run::Images(images) => self.pictures(images, cx),
            Run::One(FileKind::Unknown, shown) => self.unknown(shown),
            Run::One(_, shown) => self.file(shown, cx),
        }
    }

    /// Pictures side by side, each with what it is called.
    fn pictures(&mut self, images: &[Shown], cx: &App) {
        let several = self.set.groups.len() > 1;
        for images in images.chunks(PICTURES) {
            let tiles = images.iter().map(|shown| {
                let kept = Kept::of_shown(self.of, shown, cx);
                let said = shown.group.caption.clone().filter(|_| several);
                let name = said.unwrap_or_else(|| pane_label(shown.file()).clone());
                (Pictured::of(&kept), kept.key(), name)
            });
            let tiles: Vec<_> = tiles.collect();
            let names: Vec<_> = tiles.iter().map(|(_, key, name)| (key, name)).collect();
            let (key, version) = (tiles[0].1.clone(), made_of(names));
            let of = self.of.clone();
            self.push(key, version, false, move |_, cx| {
                let shown = tiles.iter().map(|(image, key, name)| {
                    let id = ElementId::from(of.key(key));
                    let open = Rc::new(opens(&of, key.clone()));
                    thumb(id, image, Some(name.clone()), open, cx)
                });
                let shown: Vec<El> = shown.collect();
                el("div.pics-row").children(shown)
            });
        }
    }

    /// Any other file, in its card.
    fn file(&mut self, shown: &Shown, cx: &App) {
        let kept = Kept::of_shown(self.of, shown, cx);
        let key = kept.key();
        let version = made_of((&key, standing(&self.of.chat_id, &key, cx)));
        let has_page = !matches!(kind(shown.file()), FileKind::Table | FileKind::Document);
        let (of, shown, name) = (self.of.clone(), shown.clone(), key.clone());
        self.push(&key, version, has_page, move |window, cx| {
            let Some(file) = File::of(&of, &shown, Stands::Over, cx) else {
                return el("div");
            };
            let open = Rc::new(opens(&of, name.clone()));
            match &file {
                File::Model(model) => model_card::card(model, open, window, cx),
                File::Table(table) => table_card::card(table, open, window, cx),
                File::Document(document) => document::card(document, open, cx),
                File::Video(video) => video::card(video, open, window, cx),
                File::Sound(sound) => player::card(sound, open, window, cx),
                File::Image(_) | File::Comparison(_) => el("div"),
            }
        });
    }

    /// A kind of file that a later release shows, which this one cannot open (UnknownFile.svelte).
    fn unknown(&mut self, shown: &Shown) {
        let file = shown.file().clone();
        let name = format!("unknown/{}/{}", shown.group.id, file.index);
        let key = self.of.key(&name);
        self.push(name, made_of(&file.name), false, move |_, _| {
            el("div.card")
                .key(key.clone())
                .title(crate::format::bytes(file.bytes))
                .child(icon("file", 16.))
                .child(el("b").child(file.name.clone()))
                .child(el("small").child("Needs a newer Agent Studio"))
        });
    }
}

/// Opens the file `key` of `of` large.
fn opens(of: &Of, key: SharedString) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
    let of = of.clone();
    move |_, cx| viewer::open(&of, &key, cx)
}

/// What of a file changes how high its card is, once there is one.
fn standing(chat: &SharedString, key: &SharedString, cx: &App) -> u64 {
    use super::{model::Model, sound::Sound, table::Table, video::Video};
    fn of<T: 'static>(held: Option<Entity<T>>, cx: &App, of: impl Fn(&T) -> u64) -> Option<u64> {
        held.map(|held| 1 + of(held.read(cx)))
    }
    of(found(chat, key, cx), cx, Table::standing)
        .or_else(|| of(found(chat, key, cx), cx, Model::standing))
        .or_else(|| of(found(chat, key, cx), cx, Video::standing))
        .or_else(|| of(found(chat, key, cx), cx, Sound::standing))
        .unwrap_or_default()
}
