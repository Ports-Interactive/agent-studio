//! What an agent wrote to the user, a reply's answer or a message on the way to it, with the visuals,
//! pages and files at their markers in it (`answerParts` in src/lib/markdown.ts). What no marker
//! places and its work does not show (work/timeline/places.rs) follows the answer.
use super::{
    Of, Piece,
    parts::divided,
    structured::{self, is_structured},
};
use crate::{
    model::Message,
    panels,
    text::{self, Artifacts, Marker, MarkerKind, Segment, TextBlock},
    ui::{made_of, measured},
    viewers,
    work::timeline::{Places, Told, comment_name},
};
use gpui_kit::{App, IntoElement, SharedString};
use std::collections::HashSet;

/// What the messages of a reply showed so far, which nothing after them shows again.
#[derive(Default)]
pub struct Shown(HashSet<String>);

/// Everything of a reply that a marker can place, in the order it follows an answer that places none.
fn all(message: &Message) -> Vec<Marker> {
    let of = |kind: MarkerKind| {
        move |id: &SharedString| Marker {
            kind,
            id: id.clone(),
        }
    };
    let visuals = message.visualizations.iter().map(|it| &it.id);
    let artifacts = message.artifacts.iter().map(|it| &it.id);
    let files = message.files();
    let files = files.iter().map(|it| &it.id);
    let visuals = visuals.map(of(MarkerKind::Visual));
    let artifacts = artifacts.map(of(MarkerKind::Artifact));
    visuals
        .chain(artifacts)
        .chain(files.map(of(MarkerKind::Files)))
        .collect()
}

impl Shown {
    /// For a reply whose work shows what `places` has there.
    pub fn beside(places: &Places) -> Self {
        let mut shown = Self::default();
        for marker in places.in_work() {
            shown.takes(marker);
        }
        shown
    }

    /// Whether nothing showed yet what a marker names, which shows now.
    fn takes(&mut self, marker: &Marker) -> bool {
        self.0.insert(format!("{:?}/{}", marker.kind, marker.id))
    }
}

/// How the pages in what a reply says show: while it runs, one it is still writing as the card it
/// becomes too. What a sub-agent says is for the agent of its chat, and pages in it keep their code.
pub fn artifacts(of: &Of, cx: &App) -> Artifacts {
    let runs = of.read(cx).is_some_and(|message| message.is_running());
    match (of.within(cx), runs) {
        (Some(_), _) => Artifacts::Code,
        (None, true) => Artifacts::Writing,
        (None, false) => Artifacts::Cards,
    }
}

/// How much text is read as the pieces of a message are made for whoever goes through all of a chat.
const LITTLE: usize = 4 * 1024;

/// The long texts of a reply, which whoever goes through all of a chat (find) has read off the window's
/// thread first (`text::Passing`): one of 200 KB comes to thousands of pieces.
pub fn long(of: &Of, cx: &mut App) -> Vec<(SharedString, Artifacts)> {
    let said = of.read(cx).filter(|message| message.is_reply());
    if said.is_none_or(is_structured) {
        return Vec::new();
    }
    let artifacts = artifacts(of, cx);
    let Some(divided) = divided(of, cx) else {
        return Vec::new();
    };
    let told = divided.parts.into_iter().filter_map(|part| part.told);
    let texts = told.map(|told| told.text).chain([divided.answer]);
    let long = texts.filter(|text| text.len() > LITTLE);
    long.map(|text| (text, artifacts)).collect()
}

/// The pieces of `text`, whose own names begin with `key`: each of its blocks, and what stands at its
/// markers. Nothing of its reply's part follows one that `ends` it.
fn said(
    of: &Of,
    key: &str,
    text: &SharedString,
    ends: bool,
    shown: &mut Shown,
    cx: &mut App,
) -> Vec<Piece> {
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let (all, artifacts) = (all(message), artifacts(of, cx));
    let takes = |marker: &Marker| all.contains(marker) && shown.takes(marker);
    let segments = text::segments(text, artifacts, takes, cx);
    let mut pieces = Vec::new();
    let last = segments.len().checked_sub(1).filter(|_| ends);
    for (at, segment) in segments.into_iter().enumerate() {
        match segment {
            Segment::Text(block) => pieces.push(prose(of, key, block, last == Some(at))),
            Segment::Passed(blocks) => {
                let name = of.key(format_args!("{key}/{}", blocks.name()));
                pieces.push(Piece::passing(blocks.named(name)));
            }
            Segment::Placed(marker) => pieces.extend(placed(of, &marker, cx)),
        }
    }
    pieces
}

/// What stands at one of a reply's markers.
pub fn placed(of: &Of, Marker { kind, id }: &Marker, cx: &mut App) -> Vec<Piece> {
    match kind {
        MarkerKind::Visual => viewers::visual(of, id, cx).into_iter().collect(),
        MarkerKind::Artifact => panels::card(of, id, cx).into_iter().collect(),
        MarkerKind::Files => viewers::files(of, id, cx),
    }
}

/// A block of words in the chat's own text (`.prose`).
fn prose(of: &Of, key: &str, block: TextBlock, ends: bool) -> Piece {
    let key = of.key(format_args!("{key}/{}", block.key()));
    let said = block.clone();
    let version = made_of((block.version(), ends));
    Piece::new(key.clone(), version, move |_, _| {
        let words = block.draw(key.clone()).apart(false, ends);
        measured("prose", words).into_any_element()
    })
    .told_whole()
    .words()
    .slides()
    .says(move |_| vec![said.said()])
}

/// What the agent said on the way, with what `places` stand for at its markers.
pub fn commented(
    of: &Of,
    key: &str,
    text: &SharedString,
    places: &[Marker],
    cx: &mut App,
) -> Vec<Piece> {
    let artifacts = artifacts(of, cx);
    let segments = text::segments(text, artifacts, |marker| places.contains(marker), cx);
    let mut pieces = Vec::new();
    for segment in segments {
        match segment {
            Segment::Text(block) => pieces.push(prose(of, key, block, false)),
            Segment::Placed(marker) => pieces.extend(placed(of, &marker, cx)),
            // Only an answer is ever long enough to be gone through apart.
            Segment::Passed(_) => {}
        }
    }
    named(pieces, key.to_owned().into())
}

/// The `pieces` of the text `name`, which begins with the first of them (`Piece::begins`).
fn named(mut pieces: Vec<Piece>, name: SharedString) -> Vec<Piece> {
    for (at, piece) in pieces.iter_mut().enumerate() {
        (piece.text, piece.begins) = (Some(name.clone()), at == 0);
    }
    pieces
}

/// The answer of a reply, the `text` called `name`, then what of its visuals, pages and files nothing placed.
pub fn pieces(
    of: &Of,
    text: &SharedString,
    name: SharedString,
    shown: &mut Shown,
    cx: &mut App,
) -> Vec<Piece> {
    let pieces = match of.read(cx).is_some_and(is_structured) {
        true if text.is_empty() => Vec::new(),
        true => vec![structured::answer(of, text.clone())],
        false => said(of, "answer", text, false, shown, cx),
    };
    let mut pieces = named(pieces, name);
    let rest = of.read(cx).map(all).unwrap_or_default();
    for marker in rest.iter().filter(|marker| shown.takes(marker)) {
        pieces.extend(placed(of, marker, cx));
    }
    pieces
}

/// A message the agent sent the user on the way, with what its own markers place, then what was sent
/// right before it (`sentContent`). It ends its part of the reply unless that is the `last`.
pub fn told(
    of: &Of,
    key: &str,
    told: &Told,
    last: bool,
    shown: &mut Shown,
    cx: &mut App,
) -> Vec<Piece> {
    let ends = !last && told.rest.is_empty();
    let pieces = said(of, key, &told.text, ends, shown, cx);
    let mut pieces = named(pieces, comment_name(&told.id).into());
    for marker in told.rest.iter().filter(|marker| shown.takes(marker)) {
        pieces.extend(placed(of, marker, cx));
    }
    pieces
}
