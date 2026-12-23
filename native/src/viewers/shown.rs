//! What a reply shows, as it stands together in the chat (src/lib/sent-files.ts): images side by
//! side, every other file alone, files compared; what each is called, and which stand together where
//! the answer places them.
use crate::{
    format,
    model::{Block, FileKind, Message, SentFile, SentFiles, file_kind},
};
use gpui_kit::SharedString;
use std::{ops::Range, rc::Rc};

pub fn kind(file: &SentFile) -> FileKind {
    file_kind(&file.media_type)
}

/// A shown file, with the group and so the call it came in.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub group: Rc<SentFiles>,
    pub at: usize,
}

impl Shown {
    pub fn file(&self) -> &SentFile {
        &self.group.files[self.at]
    }
}

/// Files in order: images that follow one another side by side, every other file alone.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Images(Vec<Shown>),
    One(FileKind, Shown),
}

pub fn runs(groups: &[Rc<SentFiles>]) -> Vec<Run> {
    let mut runs = Vec::new();
    for group in groups {
        for at in 0..group.files.len() {
            let shown = Shown {
                group: group.clone(),
                at,
            };
            match (kind(shown.file()), runs.last_mut()) {
                (FileKind::Image, Some(Run::Images(images))) => images.push(shown),
                (FileKind::Image, _) => runs.push(Run::Images(vec![shown])),
                (kind, _) => runs.push(Run::One(kind, shown)),
            }
        }
    }
    runs
}

/// A gallery image's width over its height. One whose size was not reported takes a common shape, and
/// extreme strips are drawn whole inside a less extreme tile.
pub fn aspect(file: &SentFile) -> f64 {
    shape(file).clamp(0.3, 4.)
}

fn shape(file: &SentFile) -> f64 {
    match (file.width, file.height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => {
            f64::from(width) / f64::from(height)
        }
        _ => 4. / 3.,
    }
}

/// How wide a gallery's rows are for their height.
const ROW: f64 = 4.;

/// Splits a gallery into rows that each fill its width at one height, choosing among every split the
/// one whose rows come closest to `ROW`. Widths never enter, so nothing is measured and nothing moves
/// as the images load.
pub fn gallery_rows(aspects: &[f64]) -> Vec<Range<usize>> {
    // The best split of the first `end` images, from the best splits of fewer: its cost, and where
    // its last row starts.
    let mut best = vec![(0., 0)];
    for end in 1..=aspects.len() {
        let (mut cost, mut start) = (f64::INFINITY, 0);
        let mut aspect = 0.;
        for from in (0..end).rev() {
            aspect += aspects[from];
            let strays = (ROW / aspect - 1.).powi(2);
            let next = best[from].0 + strays;
            // Of two equal splits, the one with fewer images in its earlier rows wins.
            if next <= cost + 1e-9 {
                (cost, start) = (next, from);
            }
        }
        best.push((cost, start));
    }
    let mut rows = Vec::new();
    let mut end = aspects.len();
    while end > 0 {
        let start = best[end].1;
        rows.push(start..end);
        end = start;
    }
    rows.reverse();
    rows
}

/// A comparison shows its images and models side by side, which needs two of them.
pub fn is_comparison(group: &SentFiles) -> bool {
    let picture = |file| matches!(kind(file), FileKind::Image | FileKind::Model);
    group.compare == Some(true) && group.files.len() > 1 && group.files.iter().all(picture)
}

/// The name a comparison shows for one of its files.
pub fn pane_label(file: &SentFile) -> &SharedString {
    file.label.as_ref().unwrap_or(&file.name)
}

/// What the file viewer's heading calls a comparison.
pub fn comparison_name(files: &[SentFile]) -> SharedString {
    let names: Vec<&str> = files.iter().map(|file| pane_label(file).as_ref()).collect();
    names.join(" vs ").into()
}

/// The kinds of files a comparison holds, as its heading details them.
pub fn comparison_detail(files: &[SentFile]) -> SharedString {
    let is_model = |file: &&SentFile| kind(file) == FileKind::Model;
    let models = files.iter().filter(is_model).count();
    let counted = [(files.len() - models, "image"), (models, "model")];
    let parts: Vec<String> = counted
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, noun)| counted_as(count, noun))
        .collect();
    parts.join(" · ").into()
}

fn counted_as(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// The shape of every pane of a comparison: square when it shows a model, which turns, and otherwise
/// that of its widest image, within 3:4 and 2:1.
pub fn pane_aspect(files: &[SentFile]) -> f64 {
    if files.is_empty() || files.iter().any(|file| kind(file) == FileKind::Model) {
        return 1.;
    }
    let widest = files.iter().map(shape).fold(0., f64::max);
    widest.clamp(0.75, 2.)
}

/// How panes stand in the chat: how many to a row where there is room and where there is little, and
/// how many rows the first makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Columns {
    pub wide: usize,
    pub narrow: usize,
    pub rows: usize,
}

/// Side by side up to three, two rows of two for four, and rows of three past that.
pub fn chat_columns(count: usize) -> Columns {
    let panes = count.max(1);
    let wide = if panes == 4 { 2 } else { panes.min(3) };
    Columns {
        wide,
        narrow: panes.min(2),
        rows: panes.div_ceil(wide),
    }
}

/// How many columns the panes take in the file viewer: side by side up to three and in a square grid
/// past that, or where it is taller than wide one above another up to three.
pub fn viewer_columns(count: usize, tall: bool) -> usize {
    match (tall, count) {
        (false, 0..=3) => count.max(1),
        (false, _) => (count as f64).sqrt().ceil() as usize,
        (true, 0..=3) => 1,
        (true, _) => (count as f64).sqrt() as usize,
    }
}

/// An image's dimensions and size, as its thumbnail and the viewer name them.
pub fn image_label(size: Option<(u32, u32)>, count: u64) -> SharedString {
    match size {
        Some((width, height)) => format!("{width} × {height} · {}", format::bytes(count)).into(),
        None => format::bytes(count).into(),
    }
}

/// The size the reply reported of an image.
pub fn reported(file: &SentFile) -> Option<(u32, u32)> {
    file.width.zip(file.height)
}

/// The name a card gives a file's format, such as CSV or MP4.
pub fn format_name(media_type: &str) -> &str {
    match media_type {
        "text/csv" => "CSV",
        "text/tab-separated-values" => "TSV",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "XLSX",
        "application/vnd.ms-excel.sheet.macroEnabled.12" => "XLSM",
        "text/markdown" => "Markdown",
        "video/mp4" => "MP4",
        "video/webm" | "audio/webm" => "WebM",
        "video/quicktime" => "MOV",
        "audio/mpeg" => "MP3",
        "audio/mp4" => "M4A",
        "audio/aac" => "AAC",
        "audio/wav" => "WAV",
        "audio/flac" => "FLAC",
        "audio/ogg" => "Ogg",
        other => other,
    }
}

/// The loader a model's page takes for a file, by the type its computer recognized in it.
pub fn model_format(media_type: &str) -> &'static str {
    match media_type {
        "model/gltf+json" => "gltf",
        "model/obj" => "obj",
        "model/stl" => "stl",
        "model/fbx" => "fbx",
        _ => "glb",
    }
}

/// A number of rows and columns, as a table's card says it.
pub fn table_size(rows: usize, columns: usize) -> String {
    let count = |count: usize, noun: &str| {
        let number = format::english(count as f64, 0);
        format!("{number} {noun}{}", if count == 1 { "" } else { "s" })
    };
    format!("{} × {}", count(rows, "row"), count(columns, "column"))
}

/// A standalone marker of a reply's text, `<!-- files:ID -->`, by its kind and id.
fn marker(line: &str) -> Option<(&str, &str)> {
    let indented = line.len() - line.trim_start_matches(' ').len();
    if indented > 3 {
        return None;
    }
    let inner = line.trim().strip_prefix("<!-- ")?.strip_suffix(" -->")?;
    let (kind, id) = inner.split_once(':')?;
    let named = matches!(kind, "visualize" | "artifact" | "files");
    let letters = |letter: u8| letter.is_ascii_alphanumeric() || matches!(letter, b'_' | b'-');
    (named && (1..=80).contains(&id.len()) && id.bytes().all(letters)).then_some((kind, id))
}

/// What a text holds that decides which files stand together.
#[derive(Debug, PartialEq)]
enum Part<'a> {
    Files(&'a str),
    /// Prose, a visual or a page.
    Other,
}

/// The files `text` places and whether anything stands between them. Markers in a fenced block are
/// code.
fn parts(text: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let start = line.trim_start();
        let run = |letter: char| {
            let rest = start.trim_start_matches(letter);
            &start[..start.len() - rest.len()]
        };
        let opens = [run('`'), run('~')].into_iter().find(|run| run.len() >= 3);
        match fence {
            Some(open) => {
                let closes = opens.is_some_and(|run| {
                    run.starts_with(open) && start[run.len()..].trim().is_empty()
                });
                if closes {
                    fence = None;
                }
            }
            None => match marker(line) {
                Some(("files", id)) => {
                    parts.push(Part::Files(id));
                    continue;
                }
                _ if line.trim().is_empty() => continue,
                _ => fence = opens,
            },
        }
        if parts.last() != Some(&Part::Other) {
            parts.push(Part::Other);
        }
    }
    parts
}

/// Whether a group shows one image alone, which joins those placed right beside it.
fn is_lone_image(group: &SentFiles) -> bool {
    group.files.len() == 1 && kind(&group.files[0]) == FileKind::Image
}

/// Groups of files placed one right after another, by their ids, as the chat shows them: single
/// images sent one call at a time join one gallery, and every other group stands alone.
pub fn joined(message: &Message, ids: &[SharedString]) -> Vec<Vec<SharedString>> {
    let files = message.files();
    let mut joined: Vec<Vec<SharedString>> = Vec::new();
    let mut last_is_lone = false;
    for id in ids {
        let Some(group) = files.iter().find(|group| group.id == *id) else {
            continue;
        };
        let lone = is_lone_image(group);
        match joined.last_mut() {
            Some(last) if lone && last_is_lone => last.push(id.clone()),
            _ => joined.push(vec![id.clone()]),
        }
        last_is_lone = lone;
    }
    joined
}

/// Every group of files a reply shows, in the order it shows them: where the messages its agent sent
/// the user and then its answer place them, and those no marker places after that (`replyContent` in
/// src/lib/markdown.ts).
pub fn placed(message: &Message) -> Vec<Vec<SharedString>> {
    let files = message.files();
    if files.is_empty() {
        return Vec::new();
    }
    let told = message.interim.iter().filter_map(|sent| {
        message.blocks.iter().find_map(|block| match block {
            Block::Activity(activity) => {
                let named = activity
                    .progress
                    .as_ref()
                    .is_some_and(|it| it.id == sent.id);
                named.then(|| activity.text.to_string())
            }
            _ => None,
        })
    });
    let structured = message
        .settings
        .as_ref()
        .is_some_and(|settings| settings.output_schema.is_some());
    let answer = if structured {
        String::new()
    } else {
        message.text()
    };
    let mut placed: Vec<Vec<SharedString>> = Vec::new();
    let mut seen: Vec<SharedString> = Vec::new();
    let place = |together: Vec<SharedString>, placed: &mut Vec<Vec<SharedString>>| {
        placed.extend(joined(message, &together));
    };
    let texts: Vec<String> = told.chain([answer]).collect();
    for (at, text) in texts.iter().enumerate() {
        let mut together: Vec<SharedString> = Vec::new();
        for part in parts(text) {
            match part {
                Part::Files(id) => {
                    let known = files.iter().find(|group| group.id == *id);
                    if let Some(group) = known
                        && !seen.contains(&group.id)
                    {
                        seen.push(group.id.clone());
                        together.push(group.id.clone());
                    }
                }
                Part::Other => place(std::mem::take(&mut together), &mut placed),
            }
        }
        if at + 1 == texts.len() {
            // Visuals and pages no marker places come before the files none does.
            let marked = |kind: &str, id: &str| {
                let marker = format!("<!-- {kind}:{id} -->");
                texts.iter().any(|text| text.contains(&marker))
            };
            let mut visuals = message.visualizations.iter();
            let mut pages = message.artifacts.iter();
            if visuals.any(|visual| !marked("visualize", &visual.id))
                || pages.any(|page| !marked("artifact", &page.id))
            {
                place(std::mem::take(&mut together), &mut placed);
            }
            let rest = files.iter().filter(|group| !seen.contains(&group.id));
            together.extend(rest.map(|group| group.id.clone()));
        }
        place(together, &mut placed);
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn image(index: u64, size: Option<(u32, u32)>, label: Option<&str>) -> SentFile {
        SentFile {
            index,
            name: format!("shot-{index}.png").into(),
            media_type: "image/png".into(),
            bytes: 10,
            width: size.map(|size| size.0),
            height: size.map(|size| size.1),
            label: label.map(|label| label.to_owned().into()),
        }
    }

    fn model() -> SentFile {
        SentFile {
            name: "tree.glb".into(),
            media_type: "model/gltf-binary".into(),
            ..image(0, None, None)
        }
    }

    fn group(id: &str, files: Vec<SentFile>) -> SentFiles {
        SentFiles {
            id: id.to_owned().into(),
            revision: 1,
            files,
            ..SentFiles::default()
        }
    }

    fn sized(width: u32, height: u32) -> SentFile {
        image(0, Some((width, height)), None)
    }

    #[test]
    fn images_that_follow_one_another_stand_side_by_side_and_a_model_alone() {
        let plain = |index| image(index, None, None);
        let groups = [
            group("renders", vec![plain(0), plain(1), model(), plain(2)]),
            group("more", vec![plain(0)]),
        ];
        let runs = runs(&groups.map(Rc::new));
        let counts: Vec<usize> = runs
            .iter()
            .map(|run| match run {
                Run::Images(images) => images.len(),
                Run::One(FileKind::Model, _) => 0,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(counts, [2, 0, 2]);
        // Each file keeps the call it came in.
        let Run::Images(last) = &runs[2] else {
            panic!("the last are images");
        };
        let named = last
            .iter()
            .map(|shown| format!("{}:{}", shown.group.id, shown.file().index));
        assert_eq!(named.collect::<Vec<_>>(), ["renders:2", "more:0"]);
        // A size that was not reported takes a common shape, and extreme strips are bounded.
        assert_eq!(aspect(&plain(0)), 4. / 3.);
        assert_eq!(aspect(&sized(1440, 900)), 1.6);
        assert_eq!(aspect(&sized(10_000, 10)), 4.);
        assert_eq!(aspect(&sized(10, 10_000)), 0.3);
    }

    #[test]
    fn a_gallery_splits_into_balanced_rows_that_need_no_measuring() {
        // How many images each row has.
        let rows = |aspects: &[f64]| -> Vec<usize> {
            let rows = gallery_rows(aspects);
            let mut next = 0;
            for row in &rows {
                assert_eq!(std::mem::replace(&mut next, row.end), row.start);
            }
            rows.iter().map(ExactSizeIterator::len).collect()
        };
        let screens = |count: usize| rows(&vec![1.6; count]);
        assert!(gallery_rows(&[]).is_empty());
        assert_eq!(screens(1), [1]);
        // Two or three screenshots share a row.
        assert_eq!(screens(2), [2]);
        assert_eq!(screens(3), [3]);
        // More form rows of two or three, never a lone image at the end.
        assert_eq!(screens(4), [2, 2]);
        assert_eq!(screens(5), [2, 3]);
        assert_eq!(screens(8), [2, 3, 3]);
        // Portraits and panoramas of one render share a row by their shapes.
        assert_eq!(rows(&[0.97, 2., 0.8, 1.]), [4]);
        assert_eq!(rows(&[2.37, 1.5, 3.56, 3.56]), [2, 1, 1]);
    }

    #[test]
    fn a_comparison_is_named_shaped_and_laid_out_by_its_files() {
        let (before, after) = (
            image(0, Some((1, 1)), Some("Before")),
            image(1, Some((1, 1)), Some("After")),
        );
        let mut both = group("both", vec![before.clone(), after.clone()]);
        assert!(!is_comparison(&both), "it was sent as a group");
        both.compare = Some(true);
        assert!(is_comparison(&both));
        both.files.truncate(1);
        assert!(!is_comparison(&both));
        assert_eq!(comparison_name(&[before, after]), "Before vs After");
        let plain = image(0, None, None);
        assert_eq!(
            comparison_name(&[plain.clone(), model()]),
            "shot-0.png vs tree.glb"
        );
        assert_eq!(
            comparison_detail(&[plain.clone(), plain.clone()]),
            "2 images"
        );
        assert_eq!(comparison_detail(&[plain, model()]), "1 image · 1 model");

        // The panes take the shape of the widest image, bounded, and square with a model.
        let shaped = |files: &[SentFile]| pane_aspect(files);
        assert_eq!(shaped(&[sized(1920, 1080), sized(1080, 1920)]), 16. / 9.);
        assert_eq!(shaped(&[sized(4000, 100), sized(10, 10)]), 2.);
        assert_eq!(shaped(&[sized(100, 4000), sized(100, 4000)]), 0.75);
        assert_eq!(shaped(&[sized(1920, 1080), model()]), 1.);

        let columns = |count| {
            let Columns { wide, narrow, rows } = chat_columns(count);
            [wide, narrow, rows]
        };
        assert_eq!(columns(2), [2, 2, 1]);
        assert_eq!(columns(3), [3, 2, 1]);
        assert_eq!(columns(4), [2, 2, 2]);
        assert_eq!(columns(7), [3, 2, 3]);
        let viewer = |count| [viewer_columns(count, false), viewer_columns(count, true)];
        assert_eq!(viewer(2), [2, 1]);
        assert_eq!(viewer(4), [2, 2]);
        assert_eq!(viewer(6), [3, 2]);
        assert_eq!(viewer(12), [4, 3]);
    }

    #[test]
    fn sizes_and_formats_read_as_1_x_writes_them() {
        assert_eq!(image_label(Some((1440, 900)), 220), "1440 × 900 · 220 B");
        assert_eq!(image_label(None, 2048), "2.0 KB");
        assert_eq!(format_name("text/tab-separated-values"), "TSV");
        assert_eq!(format_name("audio/later"), "audio/later");
        assert_eq!(table_size(2501, 5), "2,501 rows × 5 columns");
        assert_eq!(table_size(1, 1), "1 row × 1 column");
    }

    fn reply(answer: &str, groups: Vec<SentFiles>) -> Message {
        let mut message: Message = serde_json::from_value(json!({
            "id": "a", "role": "assistant",
            "blocks": [{ "type": "markdown", "text": answer }],
        }))
        .unwrap();
        message.sent_files = groups;
        message
    }

    fn lone(id: &str) -> SentFiles {
        group(id, vec![image(0, None, None)])
    }

    #[test]
    fn files_stand_where_their_markers_do_and_single_images_join() {
        let three = || vec![lone("a"), lone("b"), lone("c")];
        let place = |answer: &str| {
            let placed = placed(&reply(answer, three()));
            let names = |ids: Vec<SharedString>| ids.iter().map(ToString::to_string).collect();
            placed.into_iter().map(names).collect::<Vec<Vec<String>>>()
        };
        // Sent one call at a time, their markers one after another; the rest after the prose.
        assert_eq!(
            place("Two:\n\n<!-- files:b -->\n\n<!-- files:a -->\n\nDone."),
            [vec!["b", "a"], vec!["c"]]
        );
        assert_eq!(place("Nothing placed"), [vec!["a", "b", "c"]]);
        // Prose between them keeps them apart, a marker counts once, and code shows none.
        assert_eq!(
            place("<!-- files:a -->\nAnd\n<!-- files:b -->\n<!-- files:a -->"),
            [vec!["a"], vec!["b", "c"]]
        );
        assert_eq!(
            place("```\n<!-- files:c -->\n```\n    <!-- files:b -->\n<!-- files:none -->"),
            [vec!["a", "b", "c"]]
        );
        // A call that sent several keeps its own gallery, and a model its place.
        let several = group("several", vec![image(0, None, None), image(1, None, None)]);
        let figure = group("figure", vec![model()]);
        let mixed = vec![lone("a"), several, lone("b"), figure, lone("c")];
        assert_eq!(placed(&reply("", mixed)).len(), 5);
    }

    #[test]
    fn what_the_agent_told_the_user_meanwhile_comes_before_its_answer() {
        let mut message = reply("<!-- files:a -->", vec![lone("a"), lone("b")]);
        let told = json!({ "type": "activity", "text": "Look:\n\n<!-- files:b -->",
            "progress": { "id": "p", "revision": 1 } });
        message
            .blocks
            .insert(0, serde_json::from_value(told).unwrap());
        message.interim = vec![serde_json::from_value(json!({ "id": "p" })).unwrap()];
        assert_eq!(placed(&message), [[SharedString::from("b")], ["a".into()]]);
    }
}
