use super::*;
use crate::{
    sidebar::groups::{Folder, Pinned, Section},
    workflows::Listed,
};

fn sizes() -> Sizes {
    Sizes {
        title: 28.,
        card: 34.,
        computer: 28.,
        session: 28.,
        folder: 30.,
        row: 30.,
        under: 26.,
        empty: 110.,
    }
}

fn section(id: &str, folders: &[(&str, &[&str])]) -> Section {
    let own = |text: &str| SharedString::from(text.to_owned());
    Section {
        kind: Kind::Computer,
        id: own(id),
        name: own(id),
        detail: own(id),
        computers: 1,
        folders: folders
            .iter()
            .map(|(id, chats)| Folder {
                id: own(id),
                chats: chats.iter().map(|chat| own(chat)).collect(),
                ..Folder::default()
            })
            .collect(),
    }
}

fn row(id: &str, more: serde_json::Value) -> Row {
    let mut chat = serde_json::json!({ "id": id, "title": id, "messages": [] });
    let more = more.as_object().cloned().unwrap();
    chat.as_object_mut().unwrap().extend(more);
    Row::read(serde_json::from_value(chat).unwrap())
}

/// Lays out Active over these groups, whose chats are `rows` where they matter.
fn laid(board: &Board, lists: &Lists, rows: &[Row]) -> (Vec<Placed>, f32) {
    laid_with(board, lists, rows, None, &[])
}

/// The same with the chat `open` on screen, and those `kept` at work though their reply ended.
fn laid_with(
    board: &Board,
    lists: &Lists,
    rows: &[Row],
    open: Option<&str>,
    kept: &[&str],
) -> (Vec<Placed>, f32) {
    let find = |id: &str| rows.iter().find(|row| row.id == id);
    let kept = kept.iter().map(|id| (*id).to_owned().into()).collect();
    let whole = Laid {
        board,
        lists,
        find: &find,
        sizes: &sizes(),
        agents: true,
        runs: true,
        open,
        kept: &kept,
        unread: &|row| row.id.starts_with("unread"),
        now: 0,
    }
    .lay();
    (whole.lines, whole.height)
}

/// A chat whose reply runs, and one whose reply ended.
fn at_work(id: &str) -> Row {
    let reply = serde_json::json!({ "id": "r", "role": "assistant", "status": "running" });
    row(id, serde_json::json!({ "messages": [reply] }))
}

fn at_rest(id: &str) -> Row {
    let reply = serde_json::json!({ "id": "r", "role": "assistant", "status": "complete" });
    row(id, serde_json::json!({ "messages": [reply] }))
}

fn board(sections: Vec<Section>) -> Board {
    let mut board = Board::default();
    board.groups.active.sections = sections;
    board
}

fn tops(lines: &[Placed]) -> Vec<f32> {
    lines.iter().map(|placed| placed.top).collect()
}

#[test]
fn margins_next_to_each_other_take_the_larger_room() {
    let board = board(vec![
        section("pc", &[("one", &["a", "b"]), ("two", &["c"])]),
        section("lap", &[("three", &[])]),
    ]);
    let (lines, height) = laid(&board, &Lists::default(), &[]);
    assert_eq!(
        tops(&lines),
        [
            4.,   // the computer
            32.,  // its first folder
            63.,  // a, after a margin of one
            94.,  // b, after a gap of one
            128., // the next folder, four under the chats of the one before
            159., // c
            203., // the next computer, fourteen under it all
            231., // its folder
        ]
    );
    assert_eq!(height, 261. + 4. + 8.);
    assert!(!lines[0].indented && lines[1].indented && lines[2].indented);
    // A folder folded away leaves the next one two under it.
    let mut lists = Lists::default();
    lists.fold_silently("active/pc/one");
    let (lines, _) = laid(&board, &lists, &[]);
    assert_eq!(tops(&lines)[..3], [4., 32., 64.]);
    lists.fold_silently("active/pc");
    let (lines, _) = laid(&board, &lists, &[]);
    assert_eq!(tops(&lines), [4., 46., 74.]);
}

#[test]
fn cards_and_pinned_chats_come_above_the_computers() {
    let mut board = board(vec![section("pc", &[])]);
    board.due = vec!["x".into(), "y".into()];
    board.reset = vec!["z".into()];
    board.groups.active.pinned = vec![Pinned {
        id: "p".into(),
        location: None,
        folder: "one".into(),
    }];
    let (lines, _) = laid(&board, &Lists::default(), &[]);
    assert_eq!(
        tops(&lines),
        [4., 36., 74., 122., 154., 202., 230., 274.],
        "{lines:?}"
    );
}

fn ids(ids: &[&str]) -> Vec<SharedString> {
    ids.iter().map(|id| (*id).to_owned().into()).collect()
}

/// The keys of the lines under rows.
fn under(lines: &[Placed]) -> Vec<String> {
    let under = lines.iter().filter(|placed| placed.line.is_under());
    let board = Board::default();
    under
        .map(|placed| placed.line.key(&board, Scope::Active).to_string())
        .collect()
}

#[test]
fn what_works_for_a_chat_lies_under_its_row() {
    let mut board = board(vec![section("pc", &[("one", &["a", "b"])])]);
    board.under.rows.insert("a".into(), ids(&["s", "t"]));
    let rows = [at_rest("a"), at_rest("b"), at_work("s"), at_work("t")];
    let mut lists = Lists::default();
    let (lines, _) = laid(&board, &lists, &rows);
    assert_eq!(under(&lines), ["started:s", "started:t"]);
    // A step under the row, one apart, and two beneath before the next row's gap.
    assert_eq!(tops(&lines)[2..], [63., 94., 121., 150.]);
    lists.fold_under_silently("chat:a");
    let (lines, _) = laid(&board, &lists, &rows);
    assert_eq!(tops(&lines)[2..], [63., 94.]);
}

#[test]
fn only_what_works_now_lies_under_a_row() {
    let mut board = board(vec![section("pc", &[("one", &["a"])])]);
    let started = ids(&["works", "done", "unread", "watches", "open"]);
    board.under.rows.insert("a".into(), started);
    let all = |works: Row| {
        let done = ["a", "done", "unread", "watches", "open"].map(at_rest);
        [vec![works], done.to_vec()].concat()
    };
    let shown = |rows: &[Row], lists: &Lists, open: Option<&str>, kept: &[&str]| {
        under(&laid_with(&board, lists, rows, open, kept).0)
    };
    let mut lists = Lists::default();
    let rows = all(at_work("works"));
    assert_eq!(
        shown(&rows, &lists, None, &[]),
        ["started:works", "started:unread"]
    );
    // One whose Monitor goes on works still, and the one on screen is where its reader is.
    let more = shown(&rows, &lists, Some("open"), &["watches"]);
    assert_eq!(
        more,
        [
            "started:works",
            "started:unread",
            "started:watches",
            "started:open"
        ]
    );
    // While searching, those it finds show too.
    lists.search_silently("do");
    board.matched.insert("done".into());
    let found = under(&laid(&board, &lists, &rows).0);
    assert_eq!(found, ["started:works", "started:done", "started:unread"]);
    // With nothing at work, nothing lies there.
    let rows = [at_rest("a"), at_rest("works")];
    let whole = laid(&board, &Lists::default(), &rows).0;
    assert_eq!((under(&whole).len(), whole.len()), (0, 3));
}

#[test]
fn a_run_shows_its_chats_at_work_or_itself() {
    let mut board = board(vec![section("pc", &[("one", &["a"])])]);
    let run = |id: &str, chats: &[&str]| Working {
        run: id.to_owned().into(),
        chats: ids(chats),
    };
    for id in ["art", "review", "again"] {
        let listed = Listed {
            id: id.to_owned().into(),
            ..Listed::default()
        };
        board.listed.insert(id.to_owned().into(), listed);
    }
    let runs = vec![
        run("art", &["sword", "shield"]),
        run("review", &["reader"]),
        // It keeps a chat of the first for itself too.
        run("again", &["shield"]),
    ];
    board.places.by_chat.insert("a".into(), runs);
    board.runs = ids(&["own"]);
    let own = ids(&["shield", "reader"]);
    board.places.by_run.insert("own".into(), own);
    let rows = [
        at_rest("a"),
        at_rest("sword"),
        at_work("shield"),
        at_rest("reader"),
    ];
    let (lines, _) = laid(&board, &Lists::default(), &rows);
    // Atop, a run has a row of its own, so its chats at work alone lie under it.
    assert_eq!(
        under(&lines),
        ["worker:shield", "worker:shield", "waiting:review"]
    );
}

#[test]
fn an_item_moves_with_everything_under_it() {
    let mut board = board(vec![
        section("pc", &[("one", &["a", "b"]), ("two", &["c"])]),
        section("lap", &[("three", &[])]),
    ]);
    board.under.rows.insert("a".into(), vec!["s".into()]);
    let rows = [at_rest("a"), at_work("s")];
    let (lines, _) = laid(&board, &Lists::default(), &rows);
    let group = &board.groups.active;
    let names =
        |items: &[Item]| -> Vec<String> { items.iter().map(|item| item.id.to_string()).collect() };
    let (space, items, at) = items_of(&lines, 2, group).unwrap();
    assert_eq!((space, at), (Space::Chats, 0));
    assert_eq!(names(&items), ["a", "b"]);
    assert_eq!((items[0].top, items[0].bottom), (63., 122.));
    assert_eq!(items[1].top, 123.);
    let (space, items, at) = items_of(&lines, 5, group).unwrap();
    assert_eq!((space, at), (Space::Folders, 1));
    assert_eq!(names(&items), ["one", "two"]);
    assert_eq!(items[0].lines, 1..5);
    let (space, items, at) = items_of(&lines, 7, group).unwrap();
    assert_eq!((space, at), (Space::Computers, 1));
    assert_eq!(names(&items), ["pc", "lap"]);
    assert!(items_of(&lines, 3, group).is_none(), "a row under another");
}

#[test]
fn an_empty_list_says_so() {
    let (lines, _) = laid(&Board::default(), &Lists::default(), &[]);
    assert_eq!(lines[0].line, Line::Empty(Empty::Active));
}
