//! A file of the project whole, in one column that only goes down, with what the chat changed in it, read
//! where the chat runs. It opens where the change stands, and what an editor of this computer is asked
//! for opens there.
use super::{Inside, Of, changes, diff};
use crate::{
    client::Host,
    frame::At,
    kit::{Child, El, el, ib, item, many, menu},
    model::{HasModel, Hunk},
    text::highlight::Paint,
    ui::{Rows, rows},
    work::changes::{Changed, relative_path},
};
use gpui_kit::{App, IntoElement as _, SharedString, Styled as _, Window, px};
use serde_json::json;
use std::{collections::HashMap, ops::Range, path::PathBuf, rc::Rc};

/// About how high a line is until it is laid out.
const LINE: f32 = 18.;

/// A line of it, as it is now or as it was.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    no: u64,
    sign: char,
    text: SharedString,
    paints: Vec<(Range<usize>, Paint)>,
}

struct Whole {
    rows: Rc<Vec<Row>>,
    list: Rows,
    lines: usize,
}

struct Known {
    /// Which changes it was read with.
    of: usize,
    text: Option<Result<SharedString, SharedString>>,
    whole: Option<Whole>,
}

#[derive(Default)]
pub struct Shows {
    known: HashMap<(SharedString, SharedString), Known>,
}

/// The lines of `text` with those `hunks` took from them, unless the file is another by now.
fn merged(text: &str, hunks: &[Hunk], path: &str) -> Vec<Row> {
    let lines: Vec<&str> = text.lines().collect();
    let paints = diff::painted(diff::language_of(path), &lines);
    let mut rows: Vec<Row> = Vec::with_capacity(lines.len());
    let own = lines.iter().zip(paints).enumerate();
    rows.extend(own.map(|(at, (line, paints))| Row {
        no: at as u64 + 1,
        sign: ' ',
        text: (*line).to_owned().into(),
        paints,
    }));
    // From its end, so that what comes in moves nothing that is still to be found.
    for hunk in hunks.iter().rev() {
        let from = (hunk.new_start.max(1) - 1) as usize;
        let stands = || hunk.lines.iter().filter(|line| !line.starts_with('-'));
        let fits = stands().enumerate().all(|(at, line)| {
            let now = lines.get(from + at).map(|line| line.trim_end_matches('\r'));
            now == line.get(1..).map(|line| line.trim_end_matches('\r'))
        });
        if !fits {
            continue;
        }
        // What was there is painted with what stood around it.
        let was = hunk.lines.iter().filter(|line| !line.starts_with('+'));
        let was: Vec<&str> = was.map(|line| line.get(1..).unwrap_or_default()).collect();
        let mut was = diff::painted(diff::language_of(path), &was).into_iter();
        let mut at = from;
        let mut old = hunk.old_start;
        for line in &hunk.lines {
            let paints = if line.starts_with('+') {
                None
            } else {
                was.next()
            };
            match line.chars().next() {
                Some('-') => {
                    let row = Row {
                        no: old,
                        sign: '-',
                        text: line[1..].to_owned().into(),
                        paints: paints.unwrap_or_default(),
                    };
                    rows.insert(at.min(rows.len()), row);
                    old += 1;
                    at += 1;
                }
                Some('+') => {
                    if let Some(row) = rows.get_mut(at) {
                        row.sign = '+';
                    }
                    at += 1;
                }
                _ => {
                    old += 1;
                    at += 1;
                }
            }
        }
    }
    rows
}

/// What the chat changed in the file at `path` of its folder.
fn changed(of: &Of, path: &str, cx: &mut App) -> (usize, Option<Changed>) {
    let folder = changes::folder(of, cx).unwrap_or_default();
    let parted = changes::of_chat(of, cx);
    let mut files = parted.files.standing().chain(parted.memories.standing());
    let own =
        files.find(|file| relative_path(&file.path, Some(&folder)).replace('\\', "/") == path);
    (Rc::as_ptr(&parted).addr(), own.cloned())
}

/// Reads it where the chat runs, once for each version of what the chat changed.
fn read(of: &Of, path: &SharedString, version: usize, cx: &mut App) {
    let key = (of.id.clone(), path.clone());
    let known = of.side.read(cx).files.known.get(&key);
    if known.is_some_and(|known| known.of == version) {
        return;
    }
    let Some(location) = of.chat.read(cx).location.clone() else {
        return;
    };
    let model = cx.model().clone();
    let host = model
        .workspace
        .read(cx)
        .host_of_environment(&location.environment_id);
    let asked = model.client.at::<SharedString>(
        &host,
        "read_project",
        json!({
            "environmentId": location.environment_id,
            "request": { "op": "read", "path": location.path, "file": path },
        }),
    );
    of.side.update(cx, |side, cx| {
        let before = side.files.known.remove(&key);
        let kept = Known {
            of: version,
            text: before.as_ref().and_then(|own| own.text.clone()),
            whole: before.and_then(|own| own.whole),
        };
        side.files.known.insert(key.clone(), kept);
        cx.spawn(async move |side, cx| {
            let answer = asked.await.map_err(SharedString::from);
            let _ = side.update(cx, |side, cx| {
                if let Some(known) = side.files.known.get_mut(&key) {
                    if known.text.as_ref() != Some(&answer) {
                        known.whole = None;
                    }
                    known.text = Some(answer);
                }
                cx.notify();
            });
        })
        .detach();
    });
}

/// `text` in the colors of its language.
fn tinted(row: &Row) -> Vec<Child> {
    use crate::text::highlight::Syntax::*;
    let mut parts: Vec<Child> = Vec::new();
    let mut from = 0;
    for (range, paint) in &row.paints {
        if range.start > from {
            parts.push(row.text[from..range.start].to_owned().into());
        }
        let class = match paint.color {
            Keyword => "tk-k",
            String => "tk-s",
            Number => "tk-n",
            Comment => "tk-c",
            Type => "tk-t",
            Title => "tk-f",
            Plain | Deletion => "",
        };
        let own = el("span").class_if(!class.is_empty(), class);
        parts.push(own.child(row.text[range.clone()].to_owned()).into());
        from = range.end;
    }
    let rest = &row.text[from..];
    if !rest.is_empty() || parts.is_empty() {
        parts.push(if rest.is_empty() {
            " ".into()
        } else {
            rest.to_owned().into()
        });
    }
    parts
}

/// Where the file is on this computer, if it is there.
fn local(of: &Of, path: &str, cx: &App) -> Option<PathBuf> {
    let workspace = cx.model().workspace.read(cx);
    let location = of.chat.read(cx).location.as_ref()?;
    if workspace.host_of_environment(&location.environment_id) != Host::Here {
        return None;
    }
    let fleet = &workspace.settings().fleet;
    let place = fleet
        .environments
        .iter()
        .find(|own| own.id == location.environment_id)?;
    let folder = match place.distribution.as_ref() {
        // Windows reaches the files of its distributions by a share.
        Some(distribution) => {
            let inside = location.path.replace('/', "\\");
            format!(r"\\wsl.localhost\{distribution}{inside}")
        }
        None => location.path.to_string(),
    };
    let own = path
        .split('/')
        .fold(PathBuf::from(folder), |folder, part| folder.join(part));
    // The share follows no link, which the folder of a chat with a reused worktree is there.
    Some(agent_studio_core::folders::reached(&own))
}

pub fn inside(of: &Of, at: &At, _: &mut Window, cx: &mut App) -> Option<Inside> {
    let path = at.id.clone();
    let (version, file) = changed(of, &path, cx);
    read(of, &path, version, cx);
    let key = (of.id.clone(), path.clone());
    let hunks = file
        .as_ref()
        .map(|file| file.hunks.clone())
        .unwrap_or_default();
    // Its lines are taken apart once they came.
    of.side.update(cx, |side, _| {
        let Some(known) = side.files.known.get_mut(&key) else {
            return;
        };
        if let (None, Some(Ok(text))) = (&known.whole, &known.text) {
            let rows = merged(text, &hunks, &path);
            let list = Rows::new(LINE);
            list.list((0..rows.len()).map(|at| SharedString::from(at.to_string())));
            if let Some(first) = rows.iter().position(|row| row.sign != ' ') {
                list.show(first);
            }
            known.whole = Some(Whole {
                lines: rows.iter().filter(|row| row.sign != '-').count(),
                rows: Rc::new(rows),
                list,
            });
        }
    });
    let side = of.side.read(cx);
    let known = side.files.known.get(&key)?;
    let lines = known
        .whole
        .as_ref()
        .map(|whole| many(whole.lines, "line", "lines"));
    let small = el("small").children(lines);
    let small = match file.as_ref().and_then(|file| file.counts) {
        Some((added, removed)) => {
            let less = (removed > 0).then(|| el("span.del").child(crate::kit::minus(removed)));
            let small = small
                .child(", ")
                .child(el("span.add").child(format!("+{added}")));
            match less {
                Some(less) => small.child(" ").child(less),
                None => small,
            }
        }
        None => {
            let folder = changes::folder(of, cx).unwrap_or_default();
            let read = super::map::read(of, &folder, cx).contains(path.as_ref());
            small.children(read.then_some(", read"))
        }
    };
    let opens = local(of, &path, cx).map(|own| {
        ib("ellipsis", "More")
            .key("file/more")
            .press(move |press, window, cx| {
                let own = own.clone();
                menu("file", press).ends().label("This file").open(
                    move |_, _| {
                        let (opens, shows, copies) = (own.clone(), own.clone(), own.clone());
                        vec![
                            item("Open in the editor")
                                .icon("external-link")
                                .press(move |_, cx| cx.open_with_system(&opens))
                                .into(),
                            item("Show in its folder")
                                .icon("folder")
                                .press(move |_, cx| cx.reveal_path(&shows))
                                .into(),
                            item("Copy the path")
                                .icon("copy")
                                .press(move |_, cx| {
                                    let text = copies.to_string_lossy().into_owned();
                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                        text,
                                    ));
                                    crate::kit::tell("Copied.", cx);
                                })
                                .into(),
                        ]
                    },
                    window,
                    cx,
                );
            })
    });
    let says = el("p.file-says")
        .child(el("code").title(path.clone()).child(path.clone()))
        .child(small)
        .children(opens);
    let body: El = match (&known.whole, &known.text) {
        (Some(whole), _) => {
            let (own, list) = (whole.rows.clone(), whole.list.clone());
            let id = SharedString::from(format!("file/whole/{}/{path}", of.id));
            let lines = rows(id, &list, move |at, _, _| {
                let row = &own[at];
                let sign = match row.sign {
                    '+' => "+",
                    '-' => "\u{2212}",
                    _ => "",
                };
                el("div")
                    .class_if(row.sign == '+', "add")
                    .class_if(row.sign == '-', "del")
                    .child(el("i").child(row.no.to_string()))
                    .child(el("b").child(sign))
                    .child(el("code").children(tinted(row)))
                    .into_any_element()
            });
            el("div.dl.whole")
                .key("file/lines")
                .role("region")
                .says(changes::file_name(&path).to_owned())
                .style("display:flex;flex-direction:column;flex:0 1 auto;min-height:0")
                .put(lines.flex_initial().min_h(px(0.)))
        }
        (None, Some(Err(error))) => el("p.none").child(error.clone()),
        _ => el("p.none").child("Reading…"),
    };
    let whole = el("div.panel-in")
        .key("panel/in")
        .style("display:flex;flex-direction:column;flex:1;min-height:0")
        .child(says)
        .child(body);
    Some(Inside {
        name: changes::file_name(&path).to_owned().into(),
        bare: true,
        children: vec![whole.into()],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old: u64, new: u64, lines: &[&str]) -> Hunk {
        Hunk {
            old_start: old,
            new_start: new,
            lines: lines.iter().map(|line| (*line).to_owned().into()).collect(),
            ..Hunk::default()
        }
    }

    fn told(rows: &[Row]) -> Vec<(u64, char, &str)> {
        rows.iter()
            .map(|row| (row.no, row.sign, row.text.as_ref()))
            .collect()
    }

    #[test]
    fn a_whole_file_has_what_went_from_it_where_it_stood() {
        let text = "one\nnew\nmore\nfive\nsix\n";
        let hunks = [hunk(1, 1, &[" one", "-two", "+new", "+more", " five"])];
        assert_eq!(
            told(&merged(text, &hunks, "a.txt")),
            [
                (1, ' ', "one"),
                (2, '-', "two"),
                (2, '+', "new"),
                (3, '+', "more"),
                (4, ' ', "five"),
                (5, ' ', "six"),
            ]
        );
    }

    #[test]
    fn a_file_that_is_another_by_now_shows_as_it_is() {
        let hunks = [hunk(1, 1, &["-two", "+new"])];
        assert_eq!(told(&merged("else\n", &hunks, "a.txt")), [(1, ' ', "else")]);
    }
}
