//! What an agent sends its user on the way stands in the work of its reply, where it was sent or where a
//! text places it, and stays what it is as the reply takes it from place to place
//! (tests/shown-places.spec.ts).
use super::*;
use crate::{viewers::tests::viewer_shows, web::tests::Browsing};
use base64::Engine as _;

/// A picture of one color, as the app answers it.
fn picture() -> Value {
    let mut file = std::io::Cursor::new(Vec::new());
    ::image::RgbImage::from_pixel(96, 64, ::image::Rgb([60, 140, 50]))
        .write_to(&mut file, ::image::ImageFormat::Png)
        .unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(file.into_inner());
    json!({ "mediaType": "image/png", "data": data, "bytes": 400 })
}

/// A reply that runs, whose app has a picture for every file.
fn begun(cx: &mut TestAppContext) -> Shown<'_> {
    let shown = open(vec![asked("ask"), reply("running", vec![], json!({}))], cx);
    shown
        .app
        .answers("read_tool_output_image", |_| Ok(picture()));
    shown.cx.update(|_, cx| Browsing::stand_in(cx));
    shown
}

fn mark(id: &str) -> String {
    format!("<!-- files:{id} -->")
}

/// A comparison of two pictures as its call sends it, or one picture alone.
fn sends(id: &str, pictures: u64) -> Vec<Value> {
    let name = match pictures {
        1 => "mcp__agent_studio__send_files",
        _ => "mcp__agent_studio__compare_files",
    };
    let called = |more| {
        let call = call(&format!("claude:toolu_{id}"), json!({ "name": name }));
        tool(with(call, more))
    };
    let files: Vec<Value> = (0..pictures)
        .map(|index| {
            json!({ "index": index, "name": format!("{id}-{index}.png"), "mediaType": "image/png",
                "bytes": 400, "width": 96, "height": 64 })
        })
        .collect();
    let mut group = json!({ "id": id, "revision": 1, "runId": RUN, "toolId": format!("toolu_{id}"),
        "caption": format!("The {id}"), "files": files });
    if pictures > 1 {
        group["compare"] = true.into();
    }
    let sent = json!({ "kind": "sentfiles", "sentFiles": group });
    vec![called(json!({})), sent, called(done(2))]
}

/// What the names of everything in a comparison's card hold.
fn card(id: &str) -> String {
    format!("toolu_{id}")
}

impl Shown<'_> {
    /// Where the part whose name holds `name` begins, if it shows.
    fn top_of(&mut self, name: &str) -> Option<f32> {
        let places = testing::places("", self.cx);
        let mut tops: Vec<f32> = places
            .iter()
            .filter(|(known, _)| known.contains(name))
            .map(|(_, at)| at.top().as_f32())
            .collect();
        tops.sort_by(f32::total_cmp);
        tops.first().copied()
    }

    /// Opens a comparison large from its card.
    fn expands(&mut self, id: &str) {
        let places = testing::places("compare-bar", self.cx);
        let mut names = places.into_iter().map(|(name, _)| name);
        let own = |name: &String| name.contains(&card(id)) && name.ends_with("Expand comparison");
        let name = names.find(own).expect("a comparison can be opened");
        self.click(&name);
    }

    /// That these follow one another down the window.
    fn follow(&mut self, names: &[&str]) {
        let tops: Vec<f32> = names
            .iter()
            .map(|name| {
                self.top_of(name)
                    .unwrap_or_else(|| panic!("there is no {name}"))
            })
            .collect();
        assert!(tops.is_sorted_by(|a, b| a < b), "{names:?} at {tops:?}");
    }

    fn comments(&mut self, id: &str, revision: u64, text: &str) {
        self.says(vec![
            json!({ "kind": "progress", "id": id, "revision": revision, "text": text }),
        ]);
    }

    fn answers(&mut self, text: &str) {
        self.says(vec![json!({ "kind": "text", "text": text })]);
        self.ends("complete");
    }
}

#[gpui_kit::test]
fn a_comparison_stands_where_it_was_sent_until_a_text_takes_it_over(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let run = |id: &str, line: &str, more| tool(command(id, line, more));
    shown.says(vec![run("first", "crop crown.png", done(2))]);
    shown.says(sends("oak", 2));
    let (oak, grass, sky) = (card("oak"), card("grass"), card("sky"));
    assert!(shown.top_of(&oak).is_some());
    // The work goes on below it.
    shown.comments("p1", 1, "The crown reads too dark.");
    shown.says(vec![run("second", "cargo run", json!({}))]);
    let (dark, running) = ("comment/2", "tool:second/row");
    shown.follow(&["tools:first", &oak, dark, running]);
    // A text that places it takes it over, and what follows is written under it.
    shown.says(vec![run("second", "cargo run", done(2))]);
    shown.says(sends("grass", 2));
    shown.comments("p2", 1, "The crown matches now:");
    shown.follow(&[dark, &grass, "comment/5"]);
    let matches = "progress:p2";
    let marked = format!(
        "The crown matches now:\n\n{}\n\nNext, the trunk.",
        mark("oak")
    );
    shown.comments("p2", 2, &marked);
    shown.says(vec![run("third", "cargo test", json!({}))]);
    let next = "progress:p2/text:1:0";
    shown.follow(&[&grass, matches, &oak, next, "tool:third/row"]);

    // The answer has what was sent right before it, and the rest folds away with the work.
    shown.says(vec![run("third", "cargo test", done(2))]);
    shown.says(sends("sky", 2));
    shown.comments("p3", 1, "The oak is done.");
    shown.answers("The oak is done.");
    assert_eq!(shown.rows()[0], "Work history");
    shown.follow(&["work//history", "answer/text:0:0", &sky]);
    assert_eq!((shown.top_of(&oak), shown.top_of(&grass)), (None, None));
    shown.click(&format!("{REPLY}/work//history"));
    shown.follow(&[dark, &grass, matches, &oak, next, "answer/text:0:0", &sky]);
}

#[gpui_kit::test]
fn an_open_viewer_stays_as_the_reply_takes_its_file_along(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(sends("oak", 2));
    shown.says(sends("grass", 2));
    shown.expands("oak");
    let name = "oak-0.png vs oak-1.png".to_owned();
    assert_eq!(viewer_shows(shown.cx), Some((name.clone(), Some(0), 2)));
    // Another call goes on below it, a comment and then the answer take it over, the reply ends.
    shown.says(vec![tool(command("run", "cargo run", json!({})))]);
    assert_eq!(viewer_shows(shown.cx), Some((name.clone(), Some(0), 2)));
    let both = format!("Both of them:\n\n{}\n\n{}", mark("grass"), mark("oak"));
    shown.comments("p1", 1, &both);
    assert_eq!(viewer_shows(shown.cx), Some((name.clone(), Some(1), 2)));
    shown.answers(&both);
    assert_eq!(viewer_shows(shown.cx), Some((name, Some(1), 2)));
}

#[gpui_kit::test]
fn a_file_that_folds_away_while_it_is_open_stays_until_its_reader_closes_it(
    cx: &mut TestAppContext,
) {
    let mut shown = begun(cx);
    shown.says(sends("oak", 2));
    shown.expands("oak");
    shown.comments("p1", 1, "The crown reads too dark.");
    shown.says(vec![tool(command("run", "cargo run", done(2)))]);
    shown.answers("The crown matches now.");
    let name = "oak-0.png vs oak-1.png".to_owned();
    // It stands nowhere to step from.
    assert_eq!(viewer_shows(shown.cx), Some((name, None, 0)));
    shown.cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.close("file-viewer", cx));
    });
    settle(shown.cx);
    assert_eq!(viewer_shows(shown.cx), None);
    assert_eq!(shown.top_of(&card("oak")), None);
}

#[gpui_kit::test]
fn a_reply_that_ends_with_a_short_word_keeps_its_report_in_sight(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(sends("oak", 2));
    let report = format!(
        "The oak is committed and still uploading:\n\n{}",
        mark("oak")
    );
    shown.comments("p1", 1, &report);
    shown.says(vec![tool(command("push", "git push", done(2)))]);
    let end = "The oak is on GitHub now.";
    shown.comments("p2", 1, end);
    shown.answers(end);
    let rows = shown.rows();
    let folded = rows.iter().filter(|row| *row == "Work history");
    assert_eq!(folded.count(), 2, "{rows:?}");
    let after = "work/after:p1/history";
    shown.follow(&[
        "work//history",
        "told/p1/text:0:0",
        &card("oak"),
        after,
        "answer/text:0:0",
    ]);
}

/// The first words of a comment that places something are the row it had before, so that they do not
/// come anew as its marker arrives.
#[gpui_kit::test]
fn the_words_above_a_marker_stay_the_row_they_were(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(sends("oak", 1));
    let pieces = |shown: &mut Shown| -> Vec<String> {
        shown.cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            let chat = workspace.update(cx, |workspace, cx| workspace.hold(CHAT, cx).unwrap());
            let of = crate::chat::Of {
                chat,
                chat_id: CHAT.into(),
                message: REPLY.into(),
                last: true,
                read_only: false,
            };
            let pieces = crate::work::pieces_of(&of, "", cx).into_iter();
            pieces.map(|piece| piece.key.to_string()).collect()
        })
    };
    shown.comments("p1", 1, "Here it is, one\n\nand two:");
    let row = format!("{REPLY}/work//progress:p1");
    let picture = format!("{REPLY}/files/{RUN}/toolu_oak/0/0");
    let caption = format!("{REPLY}/files/oak/caption");
    let before = [picture.clone(), caption.clone(), row.clone()];
    assert_eq!(pieces(&mut shown)[1..], before);
    let text = format!("Here it is, one\n\nand two:\n\n{}\n\nDone.", mark("oak"));
    shown.comments("p1", 2, &text);
    let after = format!("{row}/text:1:0");
    assert_eq!(pieces(&mut shown)[1..], [row, picture, caption, after]);
}
