//! What the chat changed: of one reply or of all of them, file by file with its lines, or as a map of the
//! project (map.rs). One of its files opens whole (file.rs), its edits can be undone, and a pull request
//! asked for.
use super::{Of, Pulls, Side, diff, map, say};
use crate::{
    frame::At,
    history,
    kit::{Child, El, el, ib_of, icon, nums, tabs},
    look::{HasLook, arranged::Tab},
    model::HasModel,
    panels,
    work::{
        self, Parted,
        changes::{ChangeKind, Changed, path_key, relative_path},
    },
};
use gpui_kit::{App, SharedString, Window};
use std::{collections::HashMap, rc::Rc};

#[derive(Default)]
pub struct Shows {
    /// All of the chat's rather than those of one reply.
    whole: bool,
    /// As a map of the project.
    map: bool,
    /// The files that were opened to their lines, or folded, by their paths.
    open: HashMap<SharedString, bool>,
}

/// The last reply of the chat that changed something.
fn last(of: &Of, cx: &App) -> Option<SharedString> {
    let messages = of.chat.read(cx).messages.iter().rev();
    let mut edited = messages.filter(|message| {
        let edits = message.file_changes.as_ref();
        message.is_reply() && edits.is_some_and(|changes| !changes.edits.is_empty())
    });
    edited.next().map(|message| message.id.clone())
}

/// What all replies of the chat changed together.
pub fn of_chat(of: &Of, cx: &mut App) -> Rc<Parted> {
    let first = of
        .chat
        .read(cx)
        .messages
        .first()
        .map(|message| message.id.clone());
    match first {
        Some(id) => work::edited_in(&of.message(&id), cx),
        None => Rc::default(),
    }
}

/// The files of all of the chat with those of its newest replies first, as each reply has its own.
fn newest_first(of: &Of, files: &[Changed], cx: &App) -> Vec<Changed> {
    let mut place: HashMap<String, usize> = HashMap::new();
    for message in of.chat.read(cx).messages.iter().rev() {
        let edits = message
            .file_changes
            .iter()
            .flat_map(|changes| &changes.edits);
        for file in edits.flat_map(|edit| &edit.files) {
            let next = place.len();
            place.entry(path_key(&file.path)).or_insert(next);
        }
    }
    let mut files = files.to_vec();
    files.sort_by_cached_key(|file| {
        place
            .get(&path_key(&file.path))
            .copied()
            .unwrap_or(usize::MAX)
    });
    files
}

/// Whether the memories an agent wrote stand among what it changed: they do for a reader who has no tab
/// of their own for them.
fn has_memories(cx: &App) -> bool {
    !cx.own().tabs.contains(&Tab::Context)
}

/// How many files the chat changed, with its agent's memories where those stand among them.
pub fn count(of: &Of, cx: &mut App) -> usize {
    let own = of_chat(of, cx);
    let memories = own.memories.standing().filter(|_| has_memories(cx));
    own.files.standing().count() + memories.count()
}

/// The folder paths show within.
pub fn folder(of: &Of, cx: &App) -> Option<SharedString> {
    let location = of.chat.read(cx).location.as_ref()?;
    Some(location.path.clone()).filter(|path| !path.is_empty())
}

pub fn sums(files: &[Changed]) -> [usize; 2] {
    let counts = files.iter().filter(|file| !file.undone);
    let counts = counts.filter_map(|file| file.counts);
    counts.fold([0, 0], |[added, removed], (more, less)| {
        [added + more as usize, removed + less as usize]
    })
}

/// The lines of files that were changed, as one bar: a part for each, green for what came and red for
/// what went, and neither where nobody counted them.
pub fn bar(files: &[Changed]) -> El {
    let part = |file: &Changed| {
        let (added, removed) = file.counts.unwrap_or_default();
        if added + removed == 0 {
            return el("i.plain").title(file.path.clone());
        }
        let (added, removed) = (added as f32, removed as f32);
        let share = (added / (added + removed).max(1.) * 100.).round();
        let size = (added + removed).sqrt() + 1.4;
        el("i")
            .title(file.path.clone())
            .style(format!("flex:{size:.2};--in:{share}%"))
    };
    el("span.change-bar").children(files.iter().take(14).map(part))
}

/// The small instrument that sums it up.
pub fn tile(of: &Of, cx: &mut App) -> Vec<Child> {
    let own = of_chat(of, cx);
    let mut files = newest_first(of, &own.files.files, cx);
    files.retain(|file| !file.undone);
    let files = &files;
    let small = |text: String| el("small").child(text);
    let name = el("small").child("Changes");
    if files.is_empty() {
        return vec![
            name.into(),
            el("b").child("0").into(),
            el("span.change-bar").into(),
            small("No file yet".into()).into(),
        ];
    }
    let [added, removed] = sums(files);
    if added + removed == 0 {
        let word = if files.len() == 1 { "file" } else { "files" };
        return vec![
            name.into(),
            el("b").child(files.len().to_string()).into(),
            bar(files).into(),
            small(word.into()).into(),
        ];
    }
    let sum = el("b.tile-nums")
        .child(el("span.add").child(format!("+{added}")))
        .children((removed > 0).then(|| el("span").child(" ")))
        .children((removed > 0).then(|| el("span.del").child(crate::kit::minus(removed))));
    vec![
        name.into(),
        sum.into(),
        bar(files).into(),
        small(crate::kit::many(files.len(), "file", "files")).into(),
    ]
}

/// The name of a file without its folders.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// What a file's row says of what became of it, beside its lines.
fn words(file: &Changed) -> impl Iterator<Item = &'static str> + use<> {
    let became = match file.kind {
        ChangeKind::Added => Some("New"),
        ChangeKind::Deleted => Some("Deleted"),
        ChangeKind::Renamed => Some("Renamed"),
        ChangeKind::Modified => None,
    };
    let undone = file.undone.then_some("Undone");
    became.into_iter().chain(undone)
}

/// One changed file as a list has it.
pub struct Shown<'a> {
    pub file: &'a Changed,
    /// What tells this version of its lines from another.
    pub version: (usize, usize),
    /// Its lines show unless its reader folded them.
    pub first: bool,
    /// What leads to all of it, and whether the project has it.
    pub whole: Option<At>,
    /// What it is called and what all of it is, for one that is no file of the project.
    pub called: Option<(SharedString, &'static str)>,
}

/// One changed file: folded to its name, or with its lines. The whole file is a press away.
pub fn file(of: &Of, shown: Shown, window: &mut Window, cx: &mut App) -> El {
    let Shown {
        file,
        version,
        first,
        whole,
        called,
    } = shown;
    let undone = file.undone;
    let path = file.path.clone();
    let (name, leads) = called.unwrap_or_else(|| {
        let name = file_name(&path).to_owned();
        (name.into(), "Whole file")
    });
    // It is known by its place in the folder.
    let own = relative_path(&path, folder(of, cx).as_deref());
    let open = of
        .side
        .read(cx)
        .changes
        .open
        .get(&path)
        .copied()
        .unwrap_or(first);
    let (side, toggled) = (of.side.clone(), path.clone());
    let title = match &file.previous {
        Some(was) => format!("{was} → {path}"),
        None => path.to_string(),
    };
    let came = file.counts.map(|(added, removed)| match removed {
        0 => format!("+{added}"),
        _ => format!("+{added} {}", crate::kit::minus(removed as usize)),
    });
    let mut says = vec![name.to_string()];
    says.extend(words(file).map(str::to_owned));
    says.extend(came);
    let says = says.join(", ");
    let small = words(file).map(|word| el("small").child(word));
    let counts = file
        .counts
        .map(|(added, removed)| nums(added as usize, removed as usize));
    let sum = el("button.file-sum")
        .key(SharedString::from(format!("file/{own}")))
        .title(title)
        .says(says)
        .expanded(open)
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .child(el("span").class_if(undone, "undone").child(name))
        .children(small)
        .children(counts)
        .press(move |_, _, cx| {
            Side::change(&side, cx, |side| {
                side.changes.open.insert(toggled.clone(), !open);
            });
        });
    let id = of.id.clone();
    let tab = cx.model().frame.read(cx).panel(&id, cx).tab;
    let whole = whole
        .filter(|_| !undone && file.kind != ChangeKind::Deleted)
        .map(|at| {
            ib_of("file-text", 14., leads)
                .key(SharedString::from(format!("file/{own}/whole")))
                .class("file-whole")
                .press(move |_, _, cx| panels::show(&id, tab, Some(at.clone()), cx))
        });
    let lines = open.then(|| match file.unavailable {
        Some(why) => el("p.none").style("padding:8px 12px").child(why),
        None if file.hunks.is_empty() => el("p.none")
            .style("padding:8px 12px")
            .child("No line of it changed."),
        None => {
            let id = SharedString::from(format!("diff/{}/{path}", of.id));
            diff::diff(id, &path, file.shown(), version, window, cx)
        }
    });
    el("div.file")
        .class_if(open, "open")
        .child(el("header").child(sum).children(whole))
        .children(lines)
}

/// Whether a path as it shows lies in the folder it was told within.
pub fn is_within(path: &str) -> bool {
    !path.starts_with("..") && !path.starts_with('/') && !path.contains(':')
}

/// What stands for a file whole, if it lies in the chat's folder.
pub fn whole(of: &Of, file: &Changed, cx: &App) -> Option<At> {
    let folder = folder(of, cx)?;
    let path = relative_path(&file.path, Some(&folder));
    let path = path.replace('\\', "/");
    is_within(&path).then(|| At::of("file", path))
}

fn listed(
    of: &Of,
    files: &[Changed],
    parted: &Rc<Parted>,
    opens: bool,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let mut all = Vec::new();
    for (at, own) in files.iter().enumerate() {
        let shown = Shown {
            file: own,
            version: (Rc::as_ptr(parted).addr(), at),
            first: opens && at == 0,
            whole: whole(of, own, cx),
            called: None,
        };
        all.push(file(of, shown, window, cx).into());
    }
    all
}

/// What the chat changed: all of it, or what one reply did, the last one that changed something where
/// `at` names none.
pub fn draw(of: &Of, at: Option<&At>, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let has_folder = folder(of, cx).is_some();
    if at.is_none() && of.side.read(cx).changes.map && has_folder {
        let side = of.side.clone();
        let list = vec![(false, "List".into(), None), (true, "Map".into(), None)];
        let own = tabs("Changes as", &true, list, move |map, _, cx| {
            Side::change(&side, cx, |side| side.changes.map = map);
        });
        let mut all: Vec<Child> = vec![el("div.between").child(own).into()];
        all.extend(map::draw(of, window, cx));
        return all;
    }
    let chosen = at.map(|at| at.id.clone());
    let chosen = chosen.filter(|id| of.chat.read(cx).message(id).is_some());
    let reply = chosen.or_else(|| last(of, cx));
    let whole = at.is_none() && of.side.read(cx).changes.whole;
    let run = reply
        .as_ref()
        .and_then(|id| of.chat.read(cx).message(id)?.run_id.clone());
    let parted = match (&reply, whole) {
        (_, true) => of_chat(of, cx),
        (Some(reply), false) => work::edited_by(&of.message(reply), cx),
        (None, false) => Rc::default(),
    };
    let (files, memories) = (&parted.files, &parted.memories);
    let [added, removed] = sums(&files.files);
    let scopes = {
        let (side, id) = (of.side.clone(), of.id.clone());
        let list = vec![
            (false, "This reply".into(), None),
            (true, "Whole chat".into(), None),
        ];
        tabs("Which changes", &whole, list, move |whole, _, cx| {
            Side::change(&side, cx, |side| side.changes.whole = whole);
            panels::show(&id, Tab::Changes, None, cx);
        })
    };
    let (side, id) = (of.side.clone(), of.id.clone());
    let as_map = has_folder.then(|| {
        ib_of("map", 15., "As a map")
            .key("changes/map")
            .press(move |_, _, cx| {
                Side::change(&side, cx, |side| side.changes.map = true);
                panels::show(&id, Tab::Changes, None, cx);
            })
    });
    let top = el("div.between")
        .child(scopes)
        .child(el("span.gap"))
        .child(nums(added, removed))
        .children(as_map);
    let mut all: Vec<Child> = vec![top.into()];
    let shown = if whole {
        newest_first(of, &files.files, cx)
    } else {
        files.files.clone()
    };
    all.extend(listed(of, &shown, &parted, true, window, cx));
    let remembers = has_memories(cx) && !memories.files.is_empty();
    if files.files.is_empty() && !remembers {
        let says = match files.recorded || reply.is_none() {
            true => "No file has changed.",
            false => "What it changed was not recorded.",
        };
        all.push(el("p.none").child(says).into());
    }
    if remembers {
        let count = el("small").child(memories.files.len().to_string());
        all.push(el("h4").child("Memories").child(count).into());
        all.extend(listed(of, &memories.files, &parted, false, window, cx));
    }
    if files.limited {
        all.push(el("p.none").child("Some changes were not recorded.").into());
    }
    let stands = files.standing().chain(memories.standing()).next();
    if stands.is_some() && of.is_users(cx) {
        let runs = of.runs(cx);
        let id = of.id.clone();
        let undo = el("button.soft")
            .key("changes/undo")
            .disabled(runs)
            .child(icon("undo-2", 14.))
            .child("Undo edits")
            .press(move |_, _, cx| match whole {
                true => history::undo_all(&id, cx),
                false => history::undo_files(&id, run.as_ref(), cx),
            });
        let undo = if runs {
            undo.title("Once this reply has ended")
        } else {
            undo
        };
        let pulls = Pulls::of(cx);
        let open = pulls
            .read(cx)
            .of_chat(&of.id)
            .iter()
            .any(|pull| pull.is_open());
        let id = of.id.clone();
        let asks = (has_folder && !open).then(|| {
            el("button.soft")
                .key("changes/pull")
                .disabled(runs)
                .child(icon("git-pull-request", 14.))
                .child("Pull request")
                .press(move |_, _, cx| say(&id, "Open a pull request with these changes.", cx))
        });
        all.push(el("div.acts").child(undo).children(asks).into());
    }
    all
}

/// Shows a file whole, by its place in the chat's folder.
pub fn open_file(chat: &SharedString, path: &str, cx: &mut App) {
    panels::show(
        chat,
        Tab::Changes,
        Some(At::of("file", path.to_owned())),
        cx,
    );
}
