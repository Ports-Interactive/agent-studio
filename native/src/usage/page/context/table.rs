//! Every file in one table, sorted by any of its columns, of all kinds or of one, with a field that finds.
use super::{
    data::{Item, Kind, Loads, Look, Off},
    rows::{more, shown},
    state::{Beside, Column, Files},
    words::{self, Use, icon_of, loaded_short, size, used},
};
use crate::{
    format,
    kit::{El, el, field, icon, tabs_within},
    model::HasModel,
};
use gpui_kit::{App, AppContext as _, Entity, SharedString, Window, base::input::InputState};
use std::{cmp::Reverse, rc::Rc};

const FEW: usize = 60;

/// The kinds, each by what holds it: the lists of memories go with the instructions.
const KINDS: [(&str, &str); 4] = [
    ("instructions", "Instructions"),
    ("rules", "Rules"),
    ("memories", "Memories"),
    ("skills", "Skills"),
];

const COLUMNS: [(Column, &str, &str); 7] = [
    (Column::Name, "Name", ""),
    (Column::Project, "Project", "mid"),
    (Column::Size, "Size", "r"),
    (Column::Loads, "Loaded", "wide"),
    (Column::Used, "Used", "r"),
    (Column::Last, "Last", "mid"),
    (Column::Writer, "Written by", "wide"),
];

/// What the order of the table goes by: which kind, the column and which way, and the words sought.
type By = (Option<&'static str>, (Column, bool), String);

/// The files of a look as the table has them, by their places in it: there are thousands, and the page is drawn
/// again for much that moves none of them.
pub struct Order {
    look: Rc<Look>,
    by: By,
    rows: Rc<Vec<usize>>,
}

/// What a file is told from others by in a column, before its name.
#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Worth {
    Text(String),
    Number(u64),
    When(Option<i64>),
}

fn worth(item: &Item, column: Column, look: &Look) -> Worth {
    let writer = || item.writer.as_ref().map(|own| own.title.to_lowercase());
    match column {
        Column::Name => Worth::Number(0),
        Column::Project => Worth::Text(words::of(item, look).to_lowercase()),
        Column::Size => Worth::Number(item.size()),
        Column::Loads => Worth::Text(words::loaded(item.loads).into()),
        Column::Used => Worth::Number(item.used.chats as u64),
        Column::Last => Worth::When(item.used.last),
        Column::Writer => Worth::Text(writer().unwrap_or_default()),
    }
}

fn order(look: &Look, (kind, (column, down), sought): &By) -> Vec<usize> {
    let is_sought = |item: &Item| {
        let own = || {
            let about = item.about.as_deref().unwrap_or_default();
            let writer = item.writer.as_ref().map_or("", |own| own.title.as_ref());
            format!("{} {about} {} {writer}", item.name, words::of(item, look)).to_lowercase()
        };
        kind.is_none_or(|kind| kind_of(item.kind) == kind)
            && (sought.is_empty() || own().contains(sought))
    };
    let own = look.items.iter().enumerate();
    let own = own.filter(|(_, item)| is_sought(item)).map(|(at, _)| at);
    let mut own: Vec<usize> = own.collect();
    let key = |at: &usize| {
        let item = &look.items[*at];
        (worth(item, *column, look), item.name.to_lowercase())
    };
    match down {
        true => own.sort_by_cached_key(|at| Reverse(key(at))),
        false => own.sort_by_cached_key(key),
    }
    own
}

fn ordered(
    files: &Files,
    look: &Rc<Look>,
    (kind, sought): (Option<&'static str>, String),
) -> Rc<Vec<usize>> {
    let by = (kind, files.sort, sought);
    let mut kept = files.table.borrow_mut();
    let same = |own: &&Order| Rc::ptr_eq(&own.look, look) && own.by == by;
    if let Some(own) = kept.as_ref().filter(same) {
        return own.rows.clone();
    }
    let rows = Rc::new(order(look, &by));
    *kept = Some(Order {
        look: look.clone(),
        by,
        rows: rows.clone(),
    });
    rows
}

fn kind_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Instructions | Kind::List => "instructions",
        Kind::Rule => "rules",
        Kind::Memory => "memories",
        Kind::Skill => "skills",
    }
}

/// The field that finds among them, made as it is first drawn.
fn find(files: &Entity<Files>, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    if let Some(find) = files.read(cx).find.clone() {
        return find;
    }
    let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
    files.update(cx, |files, cx| {
        cx.observe(&find, |files, _, cx| {
            files.shown.remove("table");
            cx.notify();
        })
        .detach();
        files.find = Some(find.clone());
    });
    find
}

fn heads(files: &Entity<Files>, (sort, down): (Column, bool)) -> El {
    let heads = COLUMNS.map(|(column, name, class)| {
        let own = files.clone();
        let on = sort == column;
        let arrow = on.then(|| icon(if down { "arrow-down" } else { "arrow-up" }, 12.));
        let order = match (on, down) {
            (false, _) => "",
            (true, true) => ", the most first",
            (true, false) => ", the least first",
        };
        let head = el("button")
            .key(SharedString::from(format!("context/by {name}")))
            .class_if(on, "on")
            .pressed(on)
            .says(format!("{name}{order}"))
            .child(name)
            .children(arrow)
            .press(move |_, _, cx| {
                own.update(cx, |files, cx| {
                    // Numbers begin with the most, and names with the first.
                    let most = matches!(column, Column::Size | Column::Used | Column::Last);
                    files.sort = (column, if on { !down } else { most });
                    files.shown.remove("table");
                    cx.notify();
                });
            });
        el("span").class(class).child(head)
    });
    el("div.cx-cells.cx-heads").children(heads)
}

fn line(files: &Entity<Files>, look: &Look, item: &Item, now: i64, cx: &App) -> El {
    let on = files.read(cx).beside == Some(Beside::File(item.path.clone()));
    let project = words::of(item, look);
    let warned = |says: &'static str| el("span.r.cx-warned").child(says);
    let times = match used(item, look.counted) {
        Use::Chats(chats, _) => el("span.r").child(format::count(chats as i64)),
        Use::Every => el("span.r").child("Every chat"),
        Use::Says(says) => el("span.r").child(says),
        Use::Warns(_) => warned("Never"),
    };
    let last = item
        .used
        .last
        .map(|last| words::ago(last, now))
        .unwrap_or_default();
    let writer = item
        .writer
        .as_ref()
        .map(|own| own.title.clone())
        .unwrap_or_default();
    let mut says = vec![
        item.name.to_string(),
        project.to_string(),
        words::tokens(item.size()),
        loaded_short(item.loads).to_owned(),
        words::used_says(item, look.counted, now),
    ];
    // One every chat has says so, and here when the last of them was.
    if item.loads == Loads::Start && !last.is_empty() {
        says.push(format!("last {last}"));
    }
    if !writer.is_empty() {
        says.push(format!("written by {writer}"));
    }
    let (own, path) = (files.clone(), item.path.clone());
    el("button.cx-cells")
        .key(SharedString::from(format!("context/row/{}", item.path)))
        .class_if(on, "on")
        .class_if(item.off == Some(Off::Off), "off")
        .says(says.join(", "))
        .child(
            el("span.cx-named")
                .child(icon(icon_of(item.kind), 14.))
                .child(el("span").child(item.name.clone())),
        )
        .child(el("span.mid").child(project))
        .child(el("span.r").child(size(item.size())))
        .child(el("span.wide").child(loaded_short(item.loads)))
        .child(times)
        .child(el("span.mid").child(last))
        .child(el("span.wide").child(writer))
        .press(move |_, _, cx| own.update(cx, |files, cx| files.opens(&path, None, cx)))
}

pub fn draw(files: &Entity<Files>, look: &Rc<Look>, window: &mut Window, cx: &mut App) -> Vec<El> {
    let find = find(files, window, cx);
    let sought = find.read(cx).value().trim().to_lowercase();
    let now = cx.now() / 1000;
    let of = |name: &str| {
        look.items
            .iter()
            .filter(|item| kind_of(item.kind) == name)
            .count()
    };
    let own = files.read(cx);
    // The last of a kind may have gone, with the tab that says it is chosen.
    let kind = own.kind.filter(|own| of(own) > 0);
    let (sort, count) = (own.sort, shown(own, "table", FEW));
    let items = ordered(own, look, (kind, sought));
    let mut list = vec![(
        None,
        "All".into(),
        Some(look.items.len().to_string().into()),
    )];
    let kinds = KINDS.into_iter().filter(|(own, _)| of(own) > 0);
    list.extend(
        kinds.map(|(own, name)| (Some(own), name.into(), Some(of(own).to_string().into()))),
    );
    let chooses = files.clone();
    let choose = move |kind, _: &mut Window, cx: &mut App| {
        chooses.update(cx, |files, cx| {
            files.kind = kind;
            files.shown.remove("table");
            cx.notify();
        });
    };
    let list = list.into_iter().map(Into::into).collect();
    let kinds = tabs_within("context/kinds", "Kind", &kind, list, choose, window, cx);
    let tools = el("div.cx-tools")
        .child(kinds.class("small"))
        .child(el("span.gap"))
        .child(field(&find, "Find among all files").key("context/find"));
    let rows = items.iter().take(count).map(|at| &look.items[*at]);
    let rows = rows.map(|item| line(files, look, item, now, cx));
    let table = el("div.cx-table")
        .child(heads(files, sort))
        .children(rows.collect::<Vec<_>>());
    let mut drawn = vec![tools, table];
    if items.is_empty() {
        drawn.push(el("p.none").child("Nothing found."));
    }
    drawn.extend(more(
        files,
        "table",
        (count.min(items.len()), items.len()),
        FEW,
        "",
    ));
    drawn
}
