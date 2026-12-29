//! Where in the project the chat has been: each file as large as it is long, lit where it was read and
//! where it was changed. The project's files are read from its git where the chat runs, once for each
//! chat that shows them and again as a reply of it ends.
use super::{Of, changes};
use crate::{
    client::Host,
    kit::{Child, El, el, in_pixels, many},
    model::HasModel,
    work::changes::{Changed, relative_path},
};
use gpui_kit::{App, SharedString, Window};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
};

/// The files of a project by their paths, with their lines: none for one that is no text.
type Files = Vec<(SharedString, Option<u64>)>;

/// How many folders are drawn whatever is in sight.
const FEW: usize = 40;
/// About how high the name of a folder is, with the room under it, and the room between two.
const NAME: f32 = 22.;
const GAP: f32 = 9.;

struct Known {
    /// How many messages of the chat had ended as they were read.
    of: usize,
    files: Option<Result<Rc<Files>, SharedString>>,
}

#[derive(Default)]
pub struct Shows {
    known: HashMap<SharedString, Known>,
}

/// How many lines a file that was not counted is drawn as.
const UNCOUNTED: u64 = 12;

/// A rectangle of the map, and which file it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub at: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Lays `sizes` out as areas in a room `w` by `h`: each row is as square as it goes.
pub fn squares(sizes: &[u64], w: f64, h: f64) -> Vec<Tile> {
    let mut list: Vec<(usize, u64)> = sizes.iter().copied().enumerate().collect();
    list.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    laid(&list, w, h)
}

/// The same in their own order, in which each keeps its place as they grow.
pub fn in_order(sizes: &[u64], w: f64, h: f64) -> Vec<Tile> {
    let list: Vec<(usize, u64)> = sizes.iter().copied().enumerate().collect();
    laid(&list, w, h)
}

fn laid(sizes: &[(usize, u64)], w: f64, h: f64) -> Vec<Tile> {
    let all = sizes.iter().map(|(_, size)| size).sum::<u64>().max(1) as f64;
    let areas = sizes.iter();
    let areas = areas.map(|(at, size)| (*at, *size as f64 / all * w * h));
    let list: Vec<(usize, f64)> = areas.collect();
    let mut out = Vec::with_capacity(list.len());
    let (mut x, mut y, mut wide, mut high) = (0., 0., w, h);
    let mut row: Vec<(usize, f64)> = Vec::new();
    let worst = |row: &[(usize, f64)], more: Option<f64>, side: f64| {
        let sum = row.iter().map(|own| own.1).sum::<f64>() + more.unwrap_or(0.);
        let own = row.iter().map(|own| own.1).chain(more);
        let of = |area: f64| {
            let area = area.max(f64::MIN_POSITIVE);
            (side * side * area / (sum * sum)).max(sum * sum / (side * side * area))
        };
        own.map(of).fold(0., f64::max)
    };
    let mut lay = |row: &mut Vec<(usize, f64)>, room: [&mut f64; 4]| {
        let [x, y, wide, high] = room;
        let sum: f64 = row.iter().map(|own| own.1).sum();
        let side = wide.min(*high).max(f64::MIN_POSITIVE);
        let thick = sum / side;
        let mut along = 0.;
        for (at, area) in row.drain(..) {
            let long = area / thick.max(f64::MIN_POSITIVE);
            let tile = match *wide >= *high {
                true => Tile {
                    at,
                    x: *x,
                    y: *y + along,
                    w: thick,
                    h: long,
                },
                false => Tile {
                    at,
                    x: *x + along,
                    y: *y,
                    w: long,
                    h: thick,
                },
            };
            out.push(tile);
            along += long;
        }
        match *wide >= *high {
            true => (*x, *wide) = (*x + thick, *wide - thick),
            false => (*y, *high) = (*y + thick, *high - thick),
        }
    };
    for own in list {
        let side = wide.min(high);
        if !row.is_empty() && worst(&row, Some(own.1), side) > worst(&row, None, side) {
            lay(&mut row, [&mut x, &mut y, &mut wide, &mut high]);
        }
        row.push(own);
    }
    if !row.is_empty() {
        lay(&mut row, [&mut x, &mut y, &mut wide, &mut high]);
    }
    out
}

/// Reads the files of the chat's project, unless they are known as its last reply left them.
fn files(of: &Of, cx: &mut App) -> Option<Result<Rc<Files>, SharedString>> {
    let ended = {
        let messages = &of.chat.read(cx).messages;
        messages
            .iter()
            .filter(|message| !message.is_running())
            .count()
    };
    let known = of.side.read(cx).map.known.get(&of.id);
    if let Some(known) = known.filter(|known| known.of == ended) {
        return known.files.clone();
    }
    let before = known.and_then(|known| known.files.clone());
    let location = of.chat.read(cx).location.clone()?;
    let model = cx.model().clone();
    let host: Host = model
        .workspace
        .read(cx)
        .host_of_environment(&location.environment_id);
    let asked = model.client.at::<Files>(
        &host,
        "read_project",
        json!({
            "environmentId": location.environment_id,
            "request": { "op": "list", "path": location.path },
        }),
    );
    let kept = Known {
        of: ended,
        files: before.clone(),
    };
    of.side.update(cx, |side, cx| {
        side.map.known.insert(of.id.clone(), kept);
        let id = of.id.clone();
        cx.spawn(async move |side, cx| {
            let answer = asked.await.map(Rc::new).map_err(SharedString::from);
            let _ = side.update(cx, |side, cx| {
                if let Some(known) = side.map.known.get_mut(&id) {
                    known.files = Some(answer);
                }
                cx.notify();
            });
        })
        .detach();
    });
    before
}

/// The files the chat read, by their places in the folder.
pub fn read(of: &Of, folder: &str, cx: &App) -> HashSet<String> {
    let messages = &of.chat.read(cx).messages;
    let tools = messages
        .iter()
        .filter(|own| own.is_reply())
        .flat_map(|own| own.tools());
    let read = tools.filter(|tool| tool.operation.as_deref() == Some("read"));
    let paths = read.filter_map(|tool| tool.path.as_deref());
    paths
        .map(|path| relative_path(path, Some(folder)).replace('\\', "/"))
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Changed,
    Read,
    None,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Read => "read",
            Self::None => "none",
        }
    }

    fn color(self) -> &'static str {
        match self {
            Self::Changed => "var(--success)",
            Self::Read => "var(--info)",
            Self::None => "var(--text-faint)",
        }
    }
}

/// One file of the map.
struct Entry {
    path: SharedString,
    lines: Option<u64>,
    state: State,
    counts: Option<(u64, u64)>,
}

/// Drawn in pixels, what is laid out by areas lies on whole ones.
pub fn on_cell(at: f64) -> f64 {
    const CELL: f64 = 4. / 3.;
    match in_pixels() {
        true => (at / CELL).round() * CELL,
        false => at,
    }
}

/// A folder of it: as high as it is long, within reason.
fn folder(of: &Of, name: &str, project: &str, files: &[Entry], high: f64) -> El {
    let wide = f64::from(of.wide.as_f32()) - 28.;
    let sizes: Vec<u64> = files
        .iter()
        .map(|own| own.lines.unwrap_or(UNCOUNTED).max(1))
        .collect();
    let tiles = squares(&sizes, wide, high).into_iter().map(|tile| {
        let own = &files[tile.at];
        let file = changes::file_name(&own.path).to_owned();
        let title = match own.lines {
            Some(lines) => format!("{file}, {}", many(lines as usize, "line", "lines")),
            None => file.clone(),
        };
        let says = match (own.state, own.counts) {
            (State::Changed, Some((added, removed))) => {
                let less = (removed > 0).then(|| el("span.del").child(crate::kit::minus(removed)));
                let small = el("small").child(el("span.add").child(format!("+{added}")));
                Some(match less {
                    Some(less) => small.child(" ").child(less),
                    None => small,
                })
            }
            (State::Changed, None) => Some(el("small").child("Changed")),
            (State::Read, _) => Some(el("small").child("Read")),
            (State::None, _) => None,
        };
        let big = tile.w > 62. && tile.h > 30.;
        let style = format!(
            "left:{}px;top:{}px;width:{}px;height:{}px;--in:{}",
            on_cell(tile.x) + 1.,
            on_cell(tile.y) + 1.,
            (on_cell(tile.w) - 2.).max(2.),
            (on_cell(tile.h) - 2.).max(2.),
            own.state.color(),
        );
        let (id, path) = (of.id.clone(), own.path.clone());
        let text = big.then(|| el("b").child(file));
        el("button")
            .key(SharedString::from(format!("map/{path}")))
            .title(title.clone())
            .says(title)
            .attr("data-in", own.state.word())
            .style(style)
            .children(text)
            .children(says.filter(|_| big && tile.h > 52.))
            .press(move |_, _, cx| changes::open_file(&id, &path, cx))
    });
    let tiles: Vec<El> = tiles.collect();
    let shown = if name.is_empty() { project } else { name };
    el("div.file-map")
        .child(el("small").child(shown.to_owned()))
        .child(
            el("div.k-tree")
                .style(format!("height:{high}px"))
                .children(tiles),
        )
}

fn legend() -> El {
    let own = [
        ("Changed", "var(--success)"),
        ("Read", "var(--info)"),
        ("Not touched", "var(--surface-3)"),
    ];
    let own = own.map(|(name, color)| {
        el("span")
            .child(el("i.as-box").style(format!("--in:{color}")))
            .child(name)
    });
    el("div.k-legend").children(own)
}

pub fn draw(of: &Of, _: &mut Window, cx: &mut App) -> Vec<Child> {
    let Some(path) = changes::folder(of, cx) else {
        return Vec::new();
    };
    let parted = changes::of_chat(of, cx);
    let place = |file: &Changed| relative_path(&file.path, Some(&path)).replace('\\', "/");
    let changed: HashMap<String, Option<(u64, u64)>> = parted
        .files
        .standing()
        .chain(parted.memories.standing())
        .map(|file| (place(file), file.counts))
        .collect();
    let read = read(of, &path, cx);
    let known = files(of, cx);
    let mut all: Vec<Child> = vec![legend().into()];
    let listed = match &known {
        None => {
            all.push(el("p.none").child("Reading…").into());
            return all;
        }
        Some(Ok(files)) => files.clone(),
        // One that lies in no repository still shows where the chat was.
        Some(Err(_)) => Rc::default(),
    };
    let mut folders: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut put = |path: SharedString, lines: Option<u64>| {
        let state = match () {
            () if changed.contains_key(path.as_ref()) => State::Changed,
            () if read.contains(path.as_ref()) => State::Read,
            () => State::None,
        };
        let folder = path
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder)
            .to_owned();
        let counts = changed.get(path.as_ref()).copied().flatten();
        folders.entry(folder).or_default().push(Entry {
            path,
            lines,
            state,
            counts,
        });
    };
    for (path, lines) in listed.iter() {
        seen.insert(path);
        put(path.clone(), *lines);
    }
    let own = changed.keys().chain(&read);
    let mut missing: Vec<&String> = own.filter(|own| !seen.contains(own.as_str())).collect();
    missing.sort();
    missing.dedup();
    for path in missing.into_iter().filter(|path| changes::is_within(path)) {
        put(path.clone().into(), Some(40));
    }
    if folders.is_empty() {
        let says = match known {
            Some(Err(error)) => error,
            _ => "No file yet.".into(),
        };
        all.push(el("p.none").child(says).into());
        return all;
    }
    let project = changes::file_name(&path).to_owned();
    let high = |files: &[Entry]| {
        let sum: u64 = files.iter().map(|own| own.lines.unwrap_or(UNCOUNTED)).sum();
        (sum as f64 * 0.16).round().clamp(44., 190.)
    };
    // Of a project of thousands of folders those in sight are made, and the others keep their room.
    let sight = (folders.len() > FEW).then(|| of.sight(cx)).flatten();
    let mut top = 64.;
    for (name, files) in &folders {
        let tall = high(files);
        let whole = NAME + tall as f32;
        let seen = sight.is_none_or(|[from, to]| top + whole > from && top < to);
        all.push(match seen {
            true => folder(of, name, &project, files, tall).into(),
            false => el("div").style(format!("height:{whole}px")).into(),
        });
        top += whole + GAP;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_gives_each_file_the_room_its_lines_take() {
        let sizes = [214, 36, 112, 96, 188, 142, 121, 44];
        let tiles = squares(&sizes, 370., 152.);
        assert_eq!(tiles.len(), sizes.len());
        let all: u64 = sizes.iter().sum();
        for tile in &tiles {
            let share = sizes[tile.at] as f64 / all as f64;
            assert!((tile.w * tile.h / (370. * 152.) - share).abs() < 1e-9);
            assert!(tile.x >= -1e-9 && tile.x + tile.w <= 370. + 1e-6);
            assert!(tile.y >= -1e-9 && tile.y + tile.h <= 152. + 1e-6);
        }
        // No two lie over one another.
        for (at, a) in tiles.iter().enumerate() {
            for b in &tiles[at + 1..] {
                let across = a.x + a.w <= b.x + 1e-6 || b.x + b.w <= a.x + 1e-6;
                let down = a.y + a.h <= b.y + 1e-6 || b.y + b.h <= a.y + 1e-6;
                assert!(across || down, "{a:?} {b:?}");
            }
        }
        // The largest first, or each in its own place.
        let first = |tiles: Vec<Tile>| (tiles[0].at, tiles.len());
        assert_eq!(first(squares(&sizes, 370., 152.)), (0, 8));
        assert_eq!(first(squares(&[1, 9, 4], 10., 10.)), (1, 3));
        assert_eq!(first(in_order(&[1, 9, 4], 10., 10.)), (0, 3));
        assert!(squares(&[], 370., 100.).is_empty());
        assert_eq!(squares(&[0], 10., 10.).len(), 1);
    }
}
