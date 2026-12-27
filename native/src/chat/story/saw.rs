//! The pictures an agent looked at, and those a tool brought it: small beneath the line that says so, for
//! its reader to see them as well, and whole in what that opens to. The record of a call tells how many
//! there are, so that each has its room from the first frame and is read alone.
use super::{code, step::flips};
use crate::{
    kit::{El, el, many},
    model::Tool,
    viewers::{self, ResultImage},
    work::{lane::Lane, outputs::Output},
};
use gpui_kit::{App, SharedString};
use std::rc::Rc;

/// How many show beneath a line until all of them are asked for.
const MOST: usize = 8;

/// How many pictures the call returned.
pub fn count(tool: &Tool) -> usize {
    let images = tool.output.as_ref().and_then(|output| output.images);
    images.unwrap_or(0) as usize
}

/// What a picture of the call is called: a file by its name, and what a tool made by that tool's.
fn name(tool: &Tool) -> SharedString {
    let path = tool.path.as_deref().filter(|path| !path.is_empty());
    path.map_or(tool.name.clone(), code::name_of)
}

/// What the pictures of each of `calls` are called side by side: two files of one name, as a picture from
/// before a change and after it, by the nearest folder as well that tells them apart.
fn names(calls: &[&Tool]) -> Vec<SharedString> {
    // The parts of each path, from its end.
    let parts = |tool: &&Tool| -> Vec<String> {
        let path = tool.path.as_deref().unwrap_or_default();
        path.rsplit(['/', '\\']).map(str::to_owned).collect()
    };
    let paths: Vec<Vec<String>> = calls.iter().map(parts).collect();
    let names = calls.iter().zip(&paths).map(|(tool, path)| {
        let alike = || paths.iter().filter(|other| other[0] == path[0]);
        let apart = |at: &usize| alike().any(|other| other.get(*at) != path.get(*at));
        match (1..path.len()).find(apart) {
            Some(at) if !path[at].is_empty() => format!("{}/{}", path[at], name(tool)).into(),
            _ => name(tool),
        }
    });
    names.collect()
}

/// The pictures of the call `tool`, for the `place` of its entry where they show: as its computer told of
/// them in `kept`, or by their number until it did.
pub fn pictures(
    lane: &Lane,
    tool: &Tool,
    kept: Option<&Output>,
    place: &str,
    cx: &App,
) -> Vec<ResultImage> {
    let run = lane.message(cx).and_then(|message| message.run_id.clone());
    let Some(run) = run else {
        return Vec::new();
    };
    let (name, connection) = (name(tool), lane.connection(cx));
    let picture = |index: u64| ResultImage {
        id: lane.key(format_args!("{place}/{}/image-{index}", tool.id)),
        run: run.clone(),
        tool: tool.id.clone(),
        connection: connection.clone(),
        name: name.clone(),
        index,
        ..ResultImage::default()
    };
    match kept {
        Some(kept) => {
            let told = kept.images.iter().map(|image| ResultImage {
                bytes: image.bytes,
                size: image.width.zip(image.height),
                ..picture(image.index)
            });
            told.collect()
        }
        None => (0..count(tool) as u64).map(picture).collect(),
    }
}

/// The pictures of `calls`, small and side by side, each called by its file where that is one of several.
/// Of many the first show, unless `all` do, and the others as `opens` is opened.
pub fn beneath(
    lane: &Rc<Lane>,
    calls: &[&Tool],
    all: bool,
    opens: &SharedString,
    cx: &mut App,
) -> Vec<El> {
    let whole: usize = calls.iter().map(|tool| count(tool)).sum();
    let most = match all || whole == MOST + 1 {
        true => whole,
        false => whole.min(MOST),
    };
    if whole == 0 {
        return Vec::new();
    }
    let images = calls.iter().zip(names(calls)).flat_map(|(tool, name)| {
        let own = pictures(lane, tool, None, "came", cx).into_iter();
        own.map(move |image| ResultImage {
            name: name.clone(),
            ..image
        })
    });
    let images: Vec<ResultImage> = images.take(most).collect();
    if images.is_empty() {
        return Vec::new();
    }
    let more = (most < whole).then(|| {
        el("button.saw-more")
            .key(lane.key(format_args!("more/{opens}")))
            .child(many(whole - most, "more image", "more images"))
            .press(flips(lane, opens))
    });
    let mut parts = vec![viewers::small_images(images, calls.len() > 1, cx)];
    parts.extend(more);
    parts
}
