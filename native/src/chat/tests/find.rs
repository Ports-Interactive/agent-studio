//! What a reader does who looks for words in a chat (Ctrl+F).
use super::{super::find::Finder, *};
use crate::{
    identity::VERSION,
    text::{Hit, Passage, Said},
    work,
};
use gpui_kit::{base::ScrollbarHandle as _, size};

/// The chats the scenes of `name` are of (native/pictures), over which the window opens.
fn scenes(name: &str) -> Value {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures/workspaces");
    let text = std::fs::read_to_string(format!("{folder}/{name}.json")).unwrap();
    serde_json::from_str(&text.replace("$version", VERSION)).unwrap()
}

/// Has every piece of the chat shown say what it is drawn with, all of them on screen.
fn says_what_it_shows(chat: &str, shown: &mut Shown) -> usize {
    let column = shown.column();
    let rows = column.with(|column| {
        let rows = column.shown().iter();
        let rows = rows.map(|(at, _)| (at.number(), column.piece(*at).clone()));
        rows.collect::<Vec<_>>()
    });
    let region = column.region().expect("it was laid out");
    let mut texts = 0;
    for (number, piece) in rows {
        let (drawn, said) = shown.cx.update(|window, cx| {
            let said = match piece.passage(cx) {
                Some(Passage::Piece(_, said)) => said,
                passage => {
                    assert!(passage.is_none(), "{} is drawn", piece.key);
                    Vec::new()
                }
            };
            let runs = |said: &Said| said.runs().map(str::to_owned).collect::<Vec<_>>();
            (
                region.texts(number, window, cx),
                said.iter().map(runs).collect::<Vec<_>>(),
            )
        });
        assert_eq!(drawn, said, "{chat}: {}", piece.key);
        texts += said.len();
    }
    texts
}

/// Goes through the chats of some scenes, as they are and with everything in them open.
fn all_say_what_they_show(name: &str, least: usize, cx: &mut TestAppContext) {
    let workspace = scenes(name);
    let chats: Vec<String> = workspace["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|chat| {
            chat["messages"]
                .as_array()
                .is_some_and(|all| !all.is_empty())
        })
        .map(|chat| chat["id"].as_str().unwrap().to_owned())
        .collect();
    let mut shown = open(workspace, Place::NewChat, cx);
    // As high as any of them, so that every piece is drawn.
    shown.cx.simulate_resize(size(px(1200.), px(60_000.)));
    let mut texts = 0;
    for chat in chats {
        shown.go(Place::Chat(chat.clone().into()));
        texts += says_what_it_shows(&chat, &mut shown);
        let held = shown.page.read_with(shown.cx, |page, cx| {
            page.messages.as_ref().unwrap().read(cx).chat().clone()
        });
        shown.cx.update(|_, cx| {
            let messages = &held.read(cx).messages;
            let ids: Vec<SharedString> = messages.iter().map(|own| own.id.clone()).collect();
            for message in ids {
                let of = super::super::Of {
                    chat: held.clone(),
                    chat_id: chat.clone().into(),
                    message,
                    last: false,
                    read_only: false,
                };
                work::open_everything(&of, cx);
            }
        });
        settle(shown.cx);
        texts += says_what_it_shows(&format!("{chat}, open"), &mut shown);
    }
    assert!(texts > least, "{texts} texts");
}

#[gpui_kit::test]
fn every_piece_of_a_chat_says_what_it_shows(cx: &mut TestAppContext) {
    all_say_what_they_show("chat", 80, cx);
}

#[gpui_kit::test]
fn every_piece_of_a_replys_work_says_what_it_shows(cx: &mut TestAppContext) {
    all_say_what_they_show("work", 40, cx);
}

#[gpui_kit::test]
fn every_piece_of_long_replies_says_what_it_shows(cx: &mut TestAppContext) {
    all_say_what_they_show("time", 100, cx);
}

impl Shown<'_> {
    pub(super) fn finder(&mut self) -> Option<Entity<Finder>> {
        self.page.read_with(self.cx, |page, cx| {
            page.messages.as_ref()?.read(cx).finder().cloned()
        })
    }

    /// Lets the search come to its end.
    fn finish(&mut self) {
        for _ in 0..200 {
            settle(self.cx);
            let finder = self.finder();
            if finder.is_none_or(|finder| finder.read_with(self.cx, |own, _| own.is_done())) {
                return;
            }
        }
        panic!("the search never ends");
    }

    /// Opens the search, as its key does in the window.
    fn opens(&mut self) {
        self.cx.update(|_, cx| super::super::open_find(cx));
        self.cx.run_until_parked();
        settle(self.cx);
    }

    /// Looks for `words`, as someone who presses Ctrl+F and writes them.
    pub(super) fn look_for(&mut self, words: &str) {
        self.opens();
        self.cx.simulate_input(words);
        self.finish();
    }

    pub(super) fn press(&mut self, key: &str) {
        keys(key, self.cx);
        self.finish();
    }

    /// Which match the bar says its reader is at, and of how many.
    fn count(&mut self) -> Option<String> {
        let lines = reads(self.cx).into_iter();
        let mut counts = lines.filter_map(|line| Some(line.strip_prefix("Status ")?.to_owned()));
        counts.find(|count| {
            count == "None" || count.starts_with(|first: char| first.is_ascii_digit())
        })
    }

    fn matched(&mut self) -> (SharedString, Hit) {
        let finder = self.finder().expect("the bar is open");
        let at = finder.read_with(self.cx, |finder, _| finder.at());
        at.expect("there is a match")
    }

    /// The row its reader was brought to, and how far down the view it begins.
    fn at(&mut self) -> (String, f64) {
        let (row, _) = self.matched();
        let y = self
            .row(&row)
            .unwrap_or_else(|| panic!("{row} is not in sight"));
        (row.to_string(), y)
    }

    /// Whether the match its reader was brought to is in sight, from its one end to the other.
    fn sees_it(&mut self) -> bool {
        let (row, hit) = self.matched();
        let column = self.column();
        let number = column.with(|column| {
            let mut shown = column.shown().iter();
            let shown = shown.find(|(at, _)| column.piece(*at).key == row);
            shown.expect("its row is in sight").0.number()
        });
        let (region, view) = (column.region().unwrap(), column.viewport_bounds());
        self.cx.update(|window, cx| {
            let lies = region.lies(number, &hit, window, cx).expect("it is drawn");
            let sight = lies.sight.intersect(&view).dilate(px(1.));
            sight.contains(&lies.bounds.origin) && sight.contains(&lies.bounds.bottom_right())
        })
    }
}

#[gpui_kit::test]
fn words_are_found_in_all_of_a_chat_and_gone_through(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 40)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    // From the view on, which is at the end, and from there round to the beginning.
    shown.look_for("question 2");
    assert_eq!(shown.count().as_deref(), Some("1 of 11"));
    let (row, y) = shown.at();
    assert_eq!(row, "one-u2/mine");
    // About a third down the view.
    let view = place("messages", shown.cx).unwrap().size.height;
    let share = y / f64::from(view.as_f32());
    assert!((0.2..0.4).contains(&share), "{y} of {view:?}");
    shown.press("enter");
    assert_eq!(shown.count().as_deref(), Some("2 of 11"));
    assert_eq!(shown.at().0, "one-u20/mine");
    shown.press("f3");
    assert_eq!(shown.at().0, "one-u21/mine");
    shown.press("shift-f3");
    shown.press("shift-enter");
    assert_eq!(shown.at().0, "one-u2/mine");
    // The one before the first is the last.
    shown.press("shift-enter");
    assert_eq!(shown.count().as_deref(), Some("11 of 11"));
    assert_eq!(shown.at().0, "one-u29/mine");
    // Words that go on stay where they are while that is still one of them.
    shown.cx.simulate_input("9");
    shown.finish();
    assert_eq!(shown.count().as_deref(), Some("1 of 1"));
    assert_eq!(shown.at().0, "one-u29/mine");
    shown.cx.simulate_input("x");
    shown.finish();
    assert_eq!(shown.count().as_deref(), Some("None"));
}

/// Tells how long a chat of thousands of messages, with answers of 200 KB among them, holds the window's
/// thread as it is searched.
#[gpui_kit::test]
#[ignore = "measures"]
fn a_very_long_chat_is_searched(cx: &mut TestAppContext) {
    // Some answers are of blocks as an agent writes them, and one of the shortest there are.
    let prose = "It goes on for some lines, with **some** `code` of it. ".repeat(6);
    let code = "let lines = lines.iter().map(|line| line.len());\n".repeat(12);
    let part = format!(
        "## A heading\n\n{prose}\n\n- {prose}\n- {prose}\n\n| a | table |\n| --- | --- |\n\
         | of | lines |\n\n```rust\n{code}```\n\n"
    );
    let short = "## A heading\n\nIt goes on.\n\n";
    let mut chat = long("one", 2500);
    let answers = chat["messages"].as_array_mut().unwrap().iter_mut();
    for (at, answer) in answers.skip(1).step_by(500).enumerate() {
        let part = if at == 4 { short } else { &part };
        answer["blocks"][0]["text"] = part.repeat(200 * 1024 / part.len()).into();
    }
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let milliseconds = |took: Duration| took.as_secs_f64() * 1000.;
    super::super::search_held();
    let began = std::time::Instant::now();
    shown.cx.update(|_, cx| super::super::open_find(cx));
    shown.cx.run_until_parked();
    let opened = milliseconds(began.elapsed());
    assert!(shown.finder().is_some());
    shown.cx.simulate_input("lines");
    shown.finish();
    println!("opens in {opened:.1} ms, and finds {:?}", shown.count());
    println!("each step held it for at most, in milliseconds:");
    for (step, held) in super::super::search_held() {
        println!("  {step}: {:.1}", milliseconds(held));
    }
    let began = std::time::Instant::now();
    shown.cx.simulate_keystrokes("escape");
    println!("closes in {:.1} ms", milliseconds(began.elapsed()));
}

#[gpui_kit::test]
fn a_key_pressed_before_the_words_are_found_counts(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 200)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.opens();
    shown.cx.simulate_input("question 2");
    shown
        .cx
        .simulate_keystrokes("enter enter shift-enter enter f3");
    shown.finish();
    // The first of them is that of question 2, and question 20 the next.
    assert_eq!(shown.count().as_deref(), Some("4 of 11"));
    assert_eq!(shown.at().0, "one-u22/mine");
}

#[gpui_kit::test]
fn f3_goes_on_with_the_last_words_once_the_bar_is_closed(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 40)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    // There are none yet.
    shown.press("f3");
    assert!(shown.finder().is_some());
    assert_eq!(shown.count(), None);
    shown.cx.simulate_input("question 2");
    shown.finish();
    assert_eq!(shown.at().0, "one-u2/mine");
    // From the match that was left chosen, on and back.
    shown.press("escape");
    shown.press("f3");
    assert_eq!(shown.count().as_deref(), Some("2 of 11"));
    assert_eq!(shown.at().0, "one-u20/mine");
    shown.press("escape");
    shown.press("shift-f3");
    assert_eq!(shown.at().0, "one-u2/mine");
}

#[gpui_kit::test]
fn a_dialog_over_the_chat_keeps_the_keys_to_itself(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 2)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let sure = crate::kit::sure("Undo the changes?", "Undo");
    shown
        .cx
        .update(|window, cx| sure.ask(|_, _| {}, window, cx));
    settle(shown.cx);
    shown.opens();
    keys("f3", shown.cx);
    assert!(shown.finder().is_none());
    keys("escape", shown.cx);
    shown.opens();
    assert!(shown.finder().is_some());
}

#[gpui_kit::test]
fn a_match_comes_into_sight_where_its_box_scrolls(cx: &mut TestAppContext) {
    let mut chat = long("one", 12);
    let line = "a line that goes on ".repeat(20);
    let row = |cells: [&str; 3]| {
        let [before, own, after] = cells;
        let cells = [[before; 25].as_slice(), &[own], &[after; 5]].concat();
        format!("| {} |", cells.join(" | "))
    };
    let table = [["a name"; 3], ["---"; 3], ["a cell", "needle", "a cell"]].map(row);
    let text = format!("```text\n{line}needle\n```\n\n{}", table.join("\n"));
    chat["messages"][3]["blocks"][0]["text"] = text.into();
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.look_for("needle");
    assert_eq!(shown.count().as_deref(), Some("1 of 2"));
    assert!(shown.sees_it(), "in the code");
    shown.press("enter");
    assert_eq!(shown.count().as_deref(), Some("2 of 2"));
    assert!(shown.sees_it(), "in the table");
    shown.press("shift-enter");
    assert!(shown.sees_it(), "in the code again");
}

/// A long answer is read away from the window's thread, and its blocks are found as they are drawn.
#[gpui_kit::test]
fn a_match_deep_in_a_long_answer_comes_into_sight(cx: &mut TestAppContext) {
    let mut chat = long("one", 12);
    let mut parts: Vec<String> = (0..400)
        .map(|at| format!("Paragraph {at} goes on for a line or so.\n\n- one\n- two"))
        .collect();
    parts[250].push_str("\n- the needle");
    chat["messages"][3]["blocks"][0]["text"] = parts.join("\n\n").into();
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.look_for("needle");
    assert_eq!(shown.count().as_deref(), Some("1 of 1"));
    // Two blocks for each part, and in this one the third item of its list.
    assert_eq!(shown.at().0, "one-a1/answer/text:0:501");
    assert!(shown.sees_it());
    // The words are of the block that is drawn, and chosen there.
    shown.press("escape");
    keys("ctrl-c", shown.cx);
    let copied = shown.cx.read_from_clipboard();
    let copied = copied.and_then(|copied| copied.text());
    assert_eq!(copied.as_deref(), Some("needle"));
}

#[gpui_kit::test]
fn a_match_in_sight_leaves_the_view_where_it_is(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 40)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    // Where the rows stand in the window: the bar takes its room above them.
    let stand = |shown: &mut Shown| {
        let top = shown.column().viewport_bounds().top().as_f32() as f64;
        let rows = shown.rows().into_iter();
        rows.map(|(key, y)| (key, (y + top).round()))
            .collect::<Vec<_>>()
    };
    let before = stand(&mut shown);
    shown.look_for("question 39");
    assert_eq!(shown.count().as_deref(), Some("1 of 1"));
    let after = stand(&mut shown);
    assert!(
        after.iter().all(|row| before.contains(row)),
        "{before:?} {after:?}"
    );
    assert!(shown.column().with(|column| column.is_at_its_end()));
}

#[gpui_kit::test]
fn escape_leaves_the_match_chosen_and_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 40)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    click("message", shown.cx);
    keys("h i", shown.cx);
    let before = focused(shown.cx);
    shown.look_for("QUESTION 7");
    assert_eq!(shown.at().0, "one-u7/mine");
    shown.press("escape");
    assert!(shown.finder().is_none());
    assert_eq!(focused(shown.cx), before);
    // What is written goes on where it was.
    keys("!", shown.cx);
    assert!(
        reads(shown.cx)
            .iter()
            .any(|line| line.contains("Message hi!"))
    );
    keys("ctrl-c", shown.cx);
    let copied = shown
        .cx
        .read_from_clipboard()
        .and_then(|copied| copied.text());
    assert_eq!(copied.as_deref(), Some("Question 7"));
}

#[gpui_kit::test]
fn the_bar_opens_on_what_is_chosen_or_the_last_words(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 12), long("two", 3)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    // Its last answer alone is in sight.
    shown.cx.simulate_resize(size(px(1200.), px(480.)));
    settle(shown.cx);
    // From what is in sight on, which is the chat's end.
    shown.look_for("answer 1");
    assert_eq!(shown.count().as_deref(), Some("3 of 3"));
    // Going to another chat closes it.
    shown.go(Place::Chat("two".into()));
    assert!(shown.finder().is_none());
    shown.opens();
    assert_eq!(shown.count().as_deref(), Some("1 of 1"), "the last words");
    assert_eq!(shown.at().0, "two-a1/answer/text:0:0");
    // They are chosen, so that what is written takes their place.
    shown.cx.simulate_input("question");
    shown.finish();
    assert_eq!(shown.count().as_deref(), Some("3 of 3"));
    shown.press("escape");
    // The match stays chosen, and is what the next search begins with.
    shown.opens();
    let words = reads(shown.cx);
    assert!(
        words
            .iter()
            .any(|line| line == "TextInput Find in chat Question"),
        "{words:#?}"
    );
}

/// A call that listed some files, and says so in its output alone.
fn listing() -> Value {
    message(
        "listed",
        "assistant",
        "Listed.",
        json!({ "blocks": [
            { "type": "activity", "text": "Run command", "tool": { "id": "ls", "revision": 1,
                "category": "tool", "name": "Run command", "operation": "command",
                "commandRun": true, "command": "ls", "shell": "bash", "status": "complete",
                "facts": [], "sources": [], "agents": [],
                "output": { "lines": 1, "bytes": 14, "exitCode": 0 } } },
            { "type": "markdown", "text": "Listed." },
        ] }),
    )
}

#[gpui_kit::test]
fn of_folded_work_only_what_is_open_is_found(cx: &mut TestAppContext) {
    let mut chat = long("one", 2);
    chat["messages"].as_array_mut().unwrap().push(listing());
    let stream = |text: &str| json!({ "text": text, "bytes": text.len(), "complete": true });
    let listed = "a file\n".repeat(300);
    let output = json!({ "truncated": false,
        "stdout": stream(&format!("{listed}a needle here\n{listed}")),
        "stderr": stream(""), "images": [], "imagesOmitted": 0 });
    let workspace = json!({ "conversations": [chat],
        "answers": { "read_tool_output": output } });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.look_for("needle");
    assert_eq!(shown.count().as_deref(), Some("None"));
    let held = shown.page.read_with(shown.cx, |page, cx| {
        page.messages.as_ref().unwrap().read(cx).chat().clone()
    });
    shown.cx.update(|_, cx| {
        let of = super::super::Of {
            chat: held,
            chat_id: "one".into(),
            message: "listed".into(),
            last: true,
            read_only: false,
        };
        work::open_everything(&of, cx);
    });
    shown.finish();
    // It comes among them without its reader being brought to it.
    assert_eq!(shown.count().as_deref(), Some("0 of 1"));
    shown.press("enter");
    assert_eq!(shown.count().as_deref(), Some("1 of 1"));
    assert!(shown.sees_it(), "in what scrolls by itself");
}

#[gpui_kit::test]
fn what_a_reply_goes_on_to_say_is_found_and_the_view_stays(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 12)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let run = shown.send("one", "Go on");
    shown.look_for("answer 3");
    assert_eq!(shown.count().as_deref(), Some("1 of 1"));
    let before = shown.rows();
    for text in [
        "It is.\n",
        "It is answer 3.\n",
        "It is answer 3 and answer 3.\n",
    ] {
        shown.writes(&run, text);
        shown.finish();
    }
    assert_eq!(shown.count().as_deref(), Some("1 of 3"));
    assert_eq!(shown.rows(), before);
}
