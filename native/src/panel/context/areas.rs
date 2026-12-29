//! The context as areas as large as what they take (1A of the ways drawn on 2026-12-28): a kind each, and in it
//! its pieces, those of the lit reply in full color. A press looks into a kind, whose pieces have all of it then.
use super::{
    super::map::{Tile, in_order, on_cell},
    history::{KINDS, NAMES, One, Piece, Shares, pieces, stays},
};
use crate::kit::{El, el, icon, tokens};
use gpui_kit::{App, SharedString};

/// How high it is.
pub const HIGH: f64 = 236.;
/// The kinds in the order in which they are laid out, so that each keeps its place.
const ORDER: [usize; KINDS] = [5, 6, 4, 0, 1, 3, 2];
/// How many pieces of a kind have an area of their own, and of the one that is looked into.
const PIECES: [usize; 2] = [12, 26];
/// How high the name of a kind is, and from which size on one has it.
const HEAD: f64 = 20.;
const NAMED: [f64; 2] = [74., 44.];

/// What the areas are drawn from.
pub struct Areas<'a> {
    pub one: Option<&'a One>,
    pub shares: &'a Shares,
    pub into: Option<usize>,
    pub wide: f64,
    /// How large the letters of a piece's name are.
    pub letters: f64,
    /// A piece the pointer is on elsewhere.
    pub over: &'a dyn Fn(&Piece, usize) -> bool,
    /// It is shown as a compaction would leave it.
    pub before: bool,
}

/// The largest pieces of a kind, and all others as one: those of the lit reply apart.
fn tiles(one: &One, kind: usize, most: usize) -> Vec<(Piece, usize)> {
    let mut all = pieces(one, kind).into_iter();
    let mut own: Vec<(Piece, usize)> = all.by_ref().take(most).map(|own| (own, 1)).collect();
    let (mine, rest): (Vec<Piece>, Vec<Piece>) = all.partition(|own| own.mine);
    for (some, mine) in [(mine, true), (rest, false)] {
        let Some(first) = some.first().cloned() else {
            continue;
        };
        let many = some.len();
        let all = Piece {
            name: format!("{many} more").into(),
            path: None,
            size: some.iter().map(|own| own.size).sum(),
            count: 1,
            at: None,
            mine,
            reply: None,
            first: first.first,
        };
        // One alone is what it is.
        own.push(if many == 1 { (first, 1) } else { (all, many) });
    }
    own.sort_by_key(|(own, _)| std::cmp::Reverse(own.size));
    own
}

fn lies(tile: &Tile, gap: f64) -> String {
    format!(
        "left:{:.1}px;top:{:.1}px;width:{:.1}px;height:{:.1}px",
        on_cell(tile.x) + gap,
        on_cell(tile.y) + gap,
        (on_cell(tile.w) - 2. * gap).max(0.),
        (on_cell(tile.h) - 2. * gap).max(0.),
    )
}

/// The areas: `looks` is told which kind is to be looked into, and `goes` which piece was pressed there.
pub fn draw(
    own: Areas,
    looks: impl Fn(Option<usize>, &mut App) + Clone + 'static,
    goes: impl Fn(Piece, &mut App) + Clone + 'static,
) -> El {
    let there: Vec<usize> = ORDER
        .into_iter()
        .filter(|kind| own.shares[*kind].all() > 0)
        .collect();
    let sizes: Vec<u64> = there.iter().map(|kind| own.shares[*kind].all()).collect();
    let places = in_order(&sizes, own.wide, HIGH);
    let areas = places.into_iter().map(|place| {
        let kind = there[place.at];
        let (class, name, _) = NAMES[kind];
        let is_open = own.into == Some(kind);
        let place = match is_open {
            true => Tile {
                at: place.at,
                x: 0.,
                y: 0.,
                w: own.wide,
                h: HIGH,
            },
            false => place,
        };
        let all = own.shares[kind].all();
        let named = place.w > NAMED[0] && place.h > NAMED[1];
        let head = named.then(|| {
            let looks = looks.clone();
            el("button.ct-area-head")
                .key(SharedString::from(format!("context/area/{class}")))
                .says(if is_open {
                    "Back".into()
                } else {
                    format!("{name}, {}", tokens(all as f64))
                })
                .children(is_open.then(|| icon("arrow-left", 13.)))
                .child(el("span").child(name))
                .child(el("b").child(tokens(all as f64)))
                .press(move |_, _, cx| looks((!is_open).then_some(kind), cx))
        });
        let most = PIECES[usize::from(is_open)];
        let tiles = own
            .one
            .map(|one| tiles(one, kind, most))
            .unwrap_or_default();
        let from = if named { HEAD } else { 0. };
        let sizes: Vec<u64> = tiles.iter().map(|(own, _)| own.size).collect();
        let laid = in_order(
            &sizes,
            (place.w - 2.).max(0.),
            (place.h - 2. - from).max(0.),
        );
        let laid = laid.into_iter().filter(|tile| tile.w > 1.5 && tile.h > 1.5);
        let tiles = laid.map(|tile| {
            let (piece, many) = tiles[tile.at].clone();
            let tile = Tile {
                y: tile.y + from,
                ..tile
            };
            let size = tokens(piece.size as f64);
            let says = match is_open {
                true => format!("{}, {size}", piece.name),
                false => format!("{}, {size}. {name}", piece.name),
            };
            let words = is_open && tile.w > 58. && tile.h > 30.;
            let is_sized = words && tile.h > 44.;
            // As many lines of its name as have room above its size.
            let line = own.letters * 1.25;
            let room = tile.h - 8. - if is_sized { line + 3. } else { 0. };
            let lines = ((room / line) as usize).clamp(1, 3);
            let is_over = (own.over)(&piece, kind);
            let button = el("button.ct-tile")
                .key(SharedString::from(format!(
                    "context/piece/{class}/{}",
                    tile.at
                )))
                .class_if(piece.mine, "ct-lit")
                .class_if(own.before && !(piece.first && stays(kind)), "goes")
                .class_if(is_over, "is-over")
                .style(lies(&tile, 0.75))
                .title(says.clone())
                .says(says)
                .tab(is_open)
                .children(words.then(|| {
                    el("span")
                        .style(format!("-webkit-line-clamp:{lines}"))
                        .child(piece.name.clone())
                }))
                .children(is_sized.then(|| el("small").child(size)));
            let (looks, goes) = (looks.clone(), goes.clone());
            button.press(move |_, _, cx| match is_open && many == 1 {
                true => goes(piece.clone(), cx),
                false if is_open => {}
                false => looks(Some(kind), cx),
            })
        });
        let tiles: Vec<El> = tiles.collect();
        el("div.ct-area")
            .class(&format!("c-{class}"))
            .key(SharedString::from(format!("context/area/{class}/box")))
            .class_if(is_open, "on")
            .class_if(own.into.is_some() && !is_open, "off")
            .style(lies(&place, 1.))
            .children(head)
            .children(tiles)
    });
    let areas: Vec<El> = areas.collect();
    el("div.ct-map")
        .style(format!("height:{HIGH}px"))
        .role("group")
        .says("What the context is made of")
        .children(areas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_small_pieces_of_a_kind_are_one_and_those_of_the_reply_another() {
        let part =
            |name: &str, size: u64| json!({ "kind": 5, "name": name, "size": size, "count": 1 });
        let one: One = serde_json::from_value(json!({
            "begins": [part("start", 9)],
            "before": [[0, [0, 0, 0, 0, 0, 4, 0]], [1, [0, 0, 0, 0, 0, 3, 0]]],
            "parts": [part("a", 20), part("b", 2), part("c", 1)],
        }))
        .unwrap();
        let told = |most: usize| {
            let own = tiles(&one, 5, most).into_iter();
            own.map(|(own, many)| (own.name.to_string(), own.size, own.mine, many))
                .collect::<Vec<_>>()
        };
        let of =
            |name: &str, size: u64, mine: bool, many: usize| (name.to_owned(), size, mine, many);
        assert_eq!(told(9).len(), 6);
        assert_eq!(
            told(2),
            [
                of("a", 20, true, 1),
                of("start", 9, false, 1),
                of("2 more", 7, false, 2),
                of("2 more", 3, true, 2),
            ]
        );
        // One that is left alone has its own name.
        assert_eq!(told(5)[5], of("c", 1, true, 1));
    }
}
