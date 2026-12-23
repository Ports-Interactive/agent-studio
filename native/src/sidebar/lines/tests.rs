use super::*;
use crate::sidebar::groups::{Folder, Pinned, Section};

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
    let find = |id: &str| rows.iter().find(|row| row.id == id);
    let whole = Laid {
        board,
        lists,
        find: &find,
        sizes: &sizes(),
        agents: true,
        runs: true,
        now: 0,
    }
    .lay();
    (whole.lines, whole.height)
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

#[test]
fn what_works_for_a_chat_lies_under_its_row() {
    let mut board = board(vec![section("pc", &[("one", &["a", "b"])])]);
    let under = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned().into()).collect();
    board.under.rows.insert("a".into(), under(&["s", "t"]));
    let away = serde_json::json!({ "archived": true });
    let rows = [
        row("a", serde_json::json!({})),
        row("b", serde_json::json!({})),
        row("s", serde_json::json!({})),
        row("t", away.clone()),
    ];
    let mut lists = Lists::default();
    let (lines, _) = laid(&board, &lists, &rows);
    let shown: Vec<&Line> = lines[2..].iter().map(|placed| &placed.line).collect();
    assert_eq!(*shown[1], Line::Started("s".into()));
    assert_eq!(
        *shown[2],
        Line::Earlier {
            host: "a".into(),
            count: 1
        }
    );
    // A step under the row, one apart, and two beneath before the next row's gap.
    assert_eq!(tops(&lines)[2..], [63., 94., 121., 150.]);
    lists.show_silently("chat:a");
    let (lines, _) = laid(&board, &lists, &rows);
    assert_eq!(lines[4].line, Line::Started("t".into()));
    // With all of them in History they are folded away until the reader asks, and then all show.
    let put_away = [
        row("a", serde_json::json!({})),
        row("s", away.clone()),
        row("t", away),
    ];
    let mut lists = Lists::default();
    assert_eq!(laid(&board, &lists, &put_away).0.len(), 4);
    lists.unfold_silently("chat:a");
    assert_eq!(laid(&board, &lists, &put_away).0.len(), 6);
}

#[test]
fn an_item_moves_with_everything_under_it() {
    let mut board = board(vec![
        section("pc", &[("one", &["a", "b"]), ("two", &["c"])]),
        section("lap", &[("three", &[])]),
    ]);
    board.under.rows.insert("a".into(), vec!["s".into()]);
    let rows = [
        row("a", serde_json::json!({})),
        row("s", serde_json::json!({})),
    ];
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
