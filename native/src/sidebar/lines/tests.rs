use super::*;
use crate::{
    sidebar::{
        groups::{Folder, Pinned, Section},
        order::Order,
    },
    workflows::Listed,
};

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
    let kept = kept.iter().map(|id| (*id).to_owned().into()).collect();
    lay(
        board,
        lists,
        rows,
        open,
        &kept,
        &Arranged::default(),
        &|_| None,
    )
}

/// The same as the window is arranged by `own`, whose chats do what `state` says.
fn arranged(
    board: &Board,
    lists: &Lists,
    own: &Arranged,
    state: &dyn Fn(&SharedString) -> Option<State>,
) -> (Vec<Placed>, f32) {
    lay(board, lists, &[], None, &HashSet::new(), own, state)
}

fn lay(
    board: &Board,
    lists: &Lists,
    rows: &[Row],
    open: Option<&str>,
    kept: &HashSet<SharedString>,
    own: &Arranged,
    state: &dyn Fn(&SharedString) -> Option<State>,
) -> (Vec<Placed>, f32) {
    let find = |id: &str| rows.iter().find(|row| row.id == id);
    let whole = Laid {
        board,
        lists,
        find: &find,
        sizes: &Sizes::of(own),
        own,
        state,
        agents: true,
        runs: true,
        open,
        kept,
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

/// Active with these computers' folders, which stand in one list.
fn board(sections: Vec<Section>) -> Board {
    let mut board = Board::default();
    let places = sections.iter().enumerate().flat_map(|(at, section)| {
        let folders = section.folders.iter().enumerate();
        folders.map(move |(place, _)| (at, place))
    });
    board.folders = places.collect();
    board.groups.active.sections = sections;
    board
}

/// History with these days.
fn past(sections: Vec<Section>) -> (Board, Lists) {
    let mut board = Board::default();
    board.groups.history.sections = sections;
    board.past = whole(&board.groups.history, &Order::default());
    let mut lists = Lists::default();
    lists.show_silently(Scope::History);
    (board, lists)
}

fn tops(lines: &[Placed]) -> Vec<f32> {
    lines.iter().map(|placed| placed.top).collect()
}

/// What each line is, as short as it can be said.
fn said(lines: &[Placed], board: &Board, scope: Scope) -> Vec<String> {
    let said = lines.iter().map(|placed| placed.line.key(board, scope));
    said.map(|key| key.to_string()).collect()
}

#[test]
fn folders_stand_under_one_another_whichever_computer_they_are_on() {
    let board = board(vec![
        section("pc", &[("one", &["a", "b"]), ("two", &["c"])]),
        section("lap", &[("three", &[])]),
    ]);
    let (lines, height) = laid(&board, &Lists::default(), &[]);
    assert_eq!(
        tops(&lines),
        [
            0.,   // the first folder
            30.,  // a, right under its name
            61.,  // b
            102., // the next folder, ten under the chats of the one before
            132., // c
            173., // the folder of the other computer, as any other
        ]
    );
    assert_eq!(height, 203. + 12.);
    // A folder folded away leaves the next one as far under it.
    let mut lists = Lists::default();
    lists.fold_silently("active/pc/one");
    let (lines, _) = laid(&board, &lists, &[]);
    assert_eq!(tops(&lines)[..3], [0., 40., 70.]);
}

#[test]
fn the_room_follows_how_the_window_is_arranged() {
    let board = board(vec![section("pc", &[("one", &["a"]), ("two", &["b"])])]);
    let with = |density, second| {
        let mut own = Arranged {
            density,
            ..Arranged::default()
        };
        own.row.lines = if second { 2 } else { 1 };
        tops(&arranged(&board, &Lists::default(), &own, &|_| None).0)
    };
    assert_eq!(with(Density::Normal, false), [0., 30., 71., 101.]);
    assert_eq!(with(Density::Normal, true), [0., 30., 86., 116.]);
    assert_eq!(with(Density::Compact, false), [0., 25., 58.5, 83.5]);
    assert_eq!(with(Density::Roomy, false), [0., 36., 85.5, 121.5]);
}

#[test]
fn chats_stand_by_what_they_do_or_in_one_list() {
    let mut board = board(vec![
        section("pc", &[("one", &["asks", "quiet", "done"])]),
        section("lap", &[("two", &["works"])]),
    ]);
    let folders = &mut board.groups.active.sections[0].folders;
    folders[0].drafts = ids(&["idea"]);
    let does = |id: &SharedString| match id.as_ref() {
        "asks" => Some(State::Asks),
        "works" => Some(State::Works),
        "done" => Some(State::Done),
        _ => None,
    };
    let mut own = Arranged::default();
    own.side.group = By::State;
    let (lines, _) = arranged(&board, &Lists::default(), &own, &does);
    assert_eq!(
        said(&lines, &board, Scope::Active),
        [
            "doing:Some(Needs)",
            "chat:asks",
            "doing:Some(Works)",
            "chat:works",
            "doing:Some(Done)",
            "chat:done",
            // What was written and never sent is as quiet as can be.
            "doing:None",
            "draft:idea",
            "chat:quiet",
        ]
    );
    own.side.group = By::None;
    let (lines, _) = arranged(&board, &Lists::default(), &own, &does);
    assert_eq!(
        said(&lines, &board, Scope::Active),
        [
            "all",
            "draft:idea",
            "chat:asks",
            "chat:quiet",
            "chat:done",
            "chat:works"
        ]
    );
    // Neither is an order the reader gives.
    assert!(items_of(&lines, 2, &board, Scope::Active).is_none());
}

#[test]
fn a_list_that_names_no_folder_goes_by_the_chat_used_last() {
    let used = |id: &str, hour: usize| {
        let at = format!("2026-12-22T{hour:02}:00:00.000Z");
        row(id, serde_json::json!({ "updatedAt": at }))
    };
    let rows = [
        used("a", 9),
        used("b", 12),
        used("c", 11),
        used("d", 10),
        used("e", 13),
    ];
    let folders = || {
        vec![
            section("pc", &[("one", &["b", "a"]), ("two", &["d"])]),
            section("lap", &[("three", &["e", "c"])]),
        ]
    };
    let shown = |board: &Board, lists: &Lists, own: &Arranged| {
        let does = |id: &SharedString| (id == "a" || id == "e").then_some(State::Done);
        let (lines, _) = lay(board, lists, &rows, None, &HashSet::new(), own, &does);
        let said = said(&lines, board, lists.scope()).into_iter();
        said.filter_map(|line| Some(line.strip_prefix("chat:")?.to_owned()))
            .collect::<Vec<_>>()
    };
    let active = board(folders());
    let mut own = Arranged::default();
    assert_eq!(
        shown(&active, &Lists::default(), &own),
        ["b", "a", "d", "e", "c"]
    );
    own.side.group = By::None;
    assert_eq!(
        shown(&active, &Lists::default(), &own),
        ["e", "b", "c", "d", "a"]
    );
    // Those that are done come before the quiet ones.
    own.side.group = By::State;
    assert_eq!(
        shown(&active, &Lists::default(), &own),
        ["e", "a", "b", "c", "d"]
    );
    let days = vec![section(
        "today",
        &[("one", &["b", "a"]), ("two", &["e", "c", "d"])],
    )];
    let (past, lists) = past(days);
    assert_eq!(shown(&past, &lists, &own), ["b", "a", "e", "c", "d"]);
    own.side.past = Past::Sessions;
    assert_eq!(shown(&past, &lists, &own), ["e", "b", "c", "d", "a"]);
}

#[test]
fn history_stands_by_day_and_folder() {
    let days = || {
        vec![
            section("today", &[("one", &["a"]), ("two", &["b"])]),
            section("yesterday", &[("one", &["c"])]),
            section("before", &[("one", &["d"])]),
        ]
    };
    let (board, mut lists) = past(days());
    let mut own = Arranged::default();
    let shown = |lists: &Lists, own: &Arranged| {
        let (lines, _) = arranged(&board, lists, own, &|_| None);
        (said(&lines, &board, Scope::History), tops(&lines))
    };
    assert_eq!(own.side.past, Past::Both);
    let (lines, tops) = shown(&lists, &own);
    assert_eq!(
        lines,
        [
            "seek",
            "section:history/today",
            "folder:history/today/one",
            "chat:a",
            "folder:history/today/two",
            "chat:b",
            "section:history/yesterday",
            "folder:history/yesterday/one",
            "chat:c",
            // Those before the last two are away until their reader opens them.
            "section:history/before",
        ]
    );
    assert_eq!(
        tops,
        [0., 40., 77., 107., 140., 170., 208., 245., 275., 313.]
    );
    // What a search finds shows wherever it is.
    lists.search_silently("d");
    assert_eq!(shown(&lists, &own).0.last().unwrap(), "chat:d");
    lists.search_silently("");
    // By day alone, and by folder alone, each with its chats of every day.
    own.side.past = Past::Sessions;
    let (lines, _) = shown(&lists, &own);
    assert_eq!(lines[1..4], ["section:history/today", "chat:a", "chat:b"]);
    own.side.past = Past::Folders;
    let (lines, _) = shown(&lists, &own);
    assert_eq!(
        lines[1..],
        [
            "folder:one",
            "chat:a",
            "chat:c",
            "chat:d",
            "folder:two",
            "chat:b"
        ]
    );
}

#[test]
fn snoozed_chats_stand_atop_history_however_that_is_arranged() {
    let (mut board, mut lists) = past(vec![
        section("today", &[("one", &["a"])]),
        section("yesterday", &[("one", &["b"])]),
    ]);
    board.groups.history.snoozed = vec![ids(&["x", "y"])];
    board.groups.history.pinned = vec![Pinned {
        id: "p".into(),
        location: None,
        folder: "one".into(),
    }];
    let mut own = Arranged::default();
    let shown = |lists: &Lists, own: &Arranged| {
        let (lines, _) = arranged(&board, lists, own, &|_| None);
        (said(&lines, &board, Scope::History), tops(&lines))
    };
    let (lines, at) = shown(&lists, &own);
    let atop = ["seek", "snoozed", "chat:x", "chat:y", "pins", "chat:p"];
    assert_eq!(lines[..6], atop);
    assert_eq!(lines[6], "section:history/today");
    // Right beneath the field, in a box six higher and ten above what follows it, and seven between two days.
    let beneath = [219., 256., 286., 324.];
    let expected = [&[0., 40., 70., 101., 148., 178.][..], &beneath].concat();
    assert_eq!(at[..10], expected);
    for past in [Past::Sessions, Past::Folders] {
        own.side.past = past;
        assert_eq!(shown(&lists, &own).0[..6], atop, "{past:?}");
    }
    // When each was snoozed is their order, which nobody gives them by hand.
    let (lines, _) = arranged(&board, &lists, &own, &|_| None);
    assert!(items_of(&lines, 2, &board, Scope::History).is_none());
    let (space, items, at) = items_of(&lines, 5, &board, Scope::History).unwrap();
    assert_eq!((space, items.len(), at), (Space::Pinned, 1, 0));
    // Folded away, they leave their heading.
    lists.fold_silently("snoozed");
    let (lines, at) = shown(&lists, &own);
    assert_eq!(lines[..3], ["seek", "snoozed", "pins"]);
    assert_eq!(at[..3], [0., 40., 80.]);
}

#[test]
fn what_each_line_is_folded_by_hides_what_is_beneath_it() {
    let pinned = vec![Pinned {
        id: "p".into(),
        location: None,
        folder: "one".into(),
    }];
    let mut active = board(vec![section("pc", &[("one", &["a"]), ("two", &["b"])])]);
    active.groups.active.pinned = pinned.clone();
    active.under.rows.insert("a".into(), ids(&["s"]));
    let (mut history, _) = past(vec![section("today", &[("one", &["c"])])]);
    history.groups.history.snoozed = vec![ids(&["x"])];
    history.groups.history.pinned = pinned;
    let rows = [at_rest("a"), at_work("s")];
    // The lines and their keys, with what `folded` hides folded away.
    let shown = |board: &Board, scope: Scope, own: &Arranged, folded: Option<&str>| {
        let mut lists = Lists::default();
        lists.show_silently(scope);
        if let Some(key) = folded {
            lists.fold_silently(key);
        }
        let (lines, _) = lay(board, &lists, &rows, None, &HashSet::new(), own, &|_| None);
        let keys = said(&lines, board, scope);
        lines.into_iter().zip(keys).collect::<Vec<_>>()
    };
    let mut folds = 0;
    for (group, past) in [
        (By::Project, Past::Both),
        (By::State, Past::Folders),
        (By::None, Past::Sessions),
    ] {
        let mut own = Arranged::default();
        (own.side.group, own.side.past) = (group, past);
        for (board, scope) in [(&active, Scope::Active), (&history, Scope::History)] {
            let all = shown(board, scope, &own, None);
            for (placed, key) in &all {
                // Beside the headings, a chat with one it started under its row.
                if !placed.line.is_heading() && key != "chat:a" {
                    continue;
                }
                let left = shown(board, scope, &own, Some(&placed.line.folded_by(key)));
                assert!(left.len() < all.len(), "{key} hides nothing");
                assert!(left.iter().any(|own| own.1 == *key), "{key} is gone");
                folds += 1;
            }
        }
    }
    assert_eq!(folds, 4 + 4 + 3 + 3 + 3 + 3);
}

#[test]
fn chats_that_are_back_and_pinned_ones_come_above_the_folders() {
    let mut board = board(vec![section("pc", &[("one", &["a"])])]);
    let back = |id: &str, reset: bool| (SharedString::from(id.to_owned()), reset);
    board.backs = Rc::new([vec![back("x", false), back("y", false), back("z", true)]]);
    board.groups.active.pinned = vec![Pinned {
        id: "p".into(),
        location: None,
        folder: "one".into(),
    }];
    let (lines, _) = laid(&board, &Lists::default(), &[]);
    // The box of those that are back: its heading, three rows, the last with why, and six beneath.
    assert_eq!(lines[0].height, 30. + 2. * 31. + 46. + 6.);
    let after = lines[0].height + 10.;
    let at = [0., after, after + 30., after + 71., after + 101.];
    assert_eq!(tops(&lines), at, "{lines:?}");
    // Those of another project stand eleven apart from them, in the same box.
    let before = lines[0].height;
    board.backs = Rc::new([
        vec![back("x", false), back("y", false)],
        vec![back("z", true)],
        vec![back("w", false)],
    ]);
    let (lines, _) = laid(&board, &Lists::default(), &[]);
    assert_eq!(lines[0].height, before + 31. + 2. * 11.);
}

#[test]
fn snoozed_chats_of_two_projects_stand_apart() {
    let (mut board, mut lists) = past(vec![section("today", &[("one", &["a"])])]);
    board.groups.history.snoozed = vec![ids(&["x", "y"]), ids(&["z"])];
    let shown = |lists: &Lists| {
        let (lines, _) = arranged(&board, lists, &Arranged::default(), &|_| None);
        (said(&lines, &board, Scope::History), tops(&lines))
    };
    let (lines, at) = shown(&lists);
    let atop = ["seek", "snoozed", "chat:x", "chat:y", "chat:z"];
    assert_eq!(lines[..5], atop);
    // Eleven between the two, no more than before beneath the heading, and six more after the last, the
    // box they stand in.
    assert_eq!(at[..6], [0., 40., 70., 101., 143., 190.]);
    lists.fold_silently("snoozed");
    let (lines, at) = shown(&lists);
    assert_eq!(lines[..3], ["seek", "snoozed", "section:history/today"]);
    assert_eq!(at[2], 80.);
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
    let (lines, _) = laid(&board, &Lists::default(), &rows);
    assert_eq!(under(&lines), ["started:s", "started:t"]);
    assert_eq!(tops(&lines)[1..], [30., 61., 89., 117.]);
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
    assert_eq!((under(&whole).len(), whole.len()), (0, 2));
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
    let rows = [
        at_rest("a"),
        at_rest("sword"),
        at_work("shield"),
        at_rest("reader"),
    ];
    let (lines, _) = laid(&board, &Lists::default(), &rows);
    assert_eq!(under(&lines), ["worker:shield", "waiting:review"]);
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
    let names =
        |items: &[Item]| -> Vec<String> { items.iter().map(|item| item.id.to_string()).collect() };
    let (space, items, at) = items_of(&lines, 1, &board, Scope::Active).unwrap();
    assert_eq!((space, at), (Space::Chats, 0));
    assert_eq!(names(&items), ["a", "b"]);
    assert_eq!((items[0].top, items[0].bottom), (30., 89.));
    assert_eq!(items[1].top, 89.);
    // The folders are one list, whichever computer each is on.
    let (space, items, at) = items_of(&lines, 4, &board, Scope::Active).unwrap();
    assert_eq!((space, at), (Space::Folders, 1));
    assert_eq!(names(&items), ["one", "two", "three"]);
    assert_eq!(items[0].lines, 0..4);
    let under = items_of(&lines, 2, &board, Scope::Active);
    assert!(under.is_none(), "a row under another");
    // What its reader folds away under a chat leaves the list.
    let mut lists = Lists::default();
    lists.fold_silently("under/a");
    let (lines, _) = laid(&board, &lists, &rows);
    let said = said(&lines, &board, Scope::Active);
    assert_eq!(said[1..3], ["chat:a", "chat:b"]);
}

#[test]
fn the_folders_and_chats_of_history_stand_where_their_reader_placed_them() {
    let days = vec![
        section("today", &[("one", &["a"]), ("two", &["b"])]),
        section("yesterday", &[("one", &["c"]), ("three", &["d"])]),
    ];
    let (mut board, lists) = past(days);
    let mut own = Arranged::default();
    let ids =
        |items: &[Item]| -> Vec<String> { items.iter().map(|item| item.id.to_string()).collect() };
    // Within its session, whose folders move among themselves.
    let (lines, _) = arranged(&board, &lists, &own, &|_| None);
    let at = lines
        .iter()
        .position(|own| own.line == Line::Folder(1, 1))
        .unwrap();
    let (space, items, at) = items_of(&lines, at, &board, Scope::History).unwrap();
    assert_eq!(
        (space, at, ids(&items)),
        (Space::Folders, 1, vec!["one".into(), "three".into()])
    );
    // As folders alone they are one list, and so are the chats of each.
    own.side.past = Past::Folders;
    let ranks = |ids: &[(&str, &str)]| {
        let own = |(id, rank): &(&str, &str)| (id.to_string().into(), rank.to_string().into());
        ids.iter().map(own).collect()
    };
    let order = Order {
        folders: ranks(&[("one", "b"), ("three", "a")]),
        chats: ranks(&[("a", "b"), ("c", "a")]),
        ..Order::default()
    };
    board.past = whole(&board.groups.history, &order);
    let (lines, _) = arranged(&board, &lists, &own, &|_| None);
    let of = |id: &str| {
        let line = format!("folder:{id}");
        let found = lines
            .iter()
            .position(|own| own.line.key(&board, Scope::History) == line);
        found.or_else(|| {
            let line = format!("chat:{id}");
            lines
                .iter()
                .position(|own| own.line.key(&board, Scope::History) == line)
        })
    };
    let (space, items, _) = items_of(&lines, of("one").unwrap(), &board, Scope::History).unwrap();
    assert_eq!(
        (space, ids(&items)),
        (
            Space::Folders,
            vec!["three".into(), "one".into(), "two".into()]
        )
    );
    let (space, items, at) = items_of(&lines, of("a").unwrap(), &board, Scope::History).unwrap();
    assert_eq!(
        (space, at, ids(&items)),
        (Space::Chats, 1, vec!["c".into(), "a".into()])
    );
}

#[test]
fn an_empty_list_says_so() {
    let (lines, _) = laid(&Board::default(), &Lists::default(), &[]);
    assert_eq!(lines[0].line, Line::Empty(Empty::Active));
}
