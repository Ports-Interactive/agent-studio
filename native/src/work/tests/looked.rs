//! The pictures an agent looked at, for its reader to see as well: small beneath the line that says so, and
//! whole in what that opens to.
use super::*;
use crate::{look, viewers::tests::viewer_shows};
use base64::Engine as _;
use gpui_kit::{Bounds, Pixels};

const RESULT: &str = "read_tool_output";
const PICTURE: &str = "read_tool_output_image";
/// How large the pictures here are.
const SIZE: (u32, u32) = (1200, 750);

/// A picture of one color, as the app answers it.
fn picture() -> Value {
    let mut file = std::io::Cursor::new(Vec::new());
    ::image::RgbImage::from_pixel(SIZE.0, SIZE.1, ::image::Rgb([60, 140, 50]))
        .write_to(&mut file, ::image::ImageFormat::Png)
        .unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(file.into_inner());
    json!({ "mediaType": "image/png", "data": data, "bytes": 400 })
}

/// What a computer keeps of a call that returned so many pictures of `size`, and `text`.
fn returned(count: u64, (width, height): (u32, u32), text: &str) -> Value {
    let stream = |text: &str| json!({ "text": text, "bytes": text.len(), "complete": true });
    let image = |index: u64| {
        json!({ "index": index, "mediaType": "image/png", "bytes": 400, "width": width,
            "height": height })
    };
    let images: Vec<Value> = (0..count).map(image).collect();
    json!({ "truncated": false, "imagesOmitted": 0, "stdout": stream(text), "stderr": stream(""),
        "images": images })
}

/// A look at the picture `name`, as Claude Code's Read of one is recorded.
fn views(id: &str, name: &str, more: Value) -> Value {
    let seen = json!({ "name": "View image", "operation": "viewImage",
        "path": format!("C:\\studio\\shots\\{name}"), "status": "complete", "revision": 2,
        "output": { "lines": 0, "bytes": 0, "images": 1 } });
    call(id, with(seen, more))
}

/// Looks at so many pictures, one after another.
fn looks(count: usize) -> Vec<Value> {
    let look = |at: usize| views(&format!("p{at}"), &format!("{at}.png"), json!({}));
    (0..count).map(look).collect()
}

fn answers(shown: &Shown) {
    shown.app.answers(RESULT, |_| Ok(returned(1, SIZE, "")));
    shown.app.answers(PICTURE, |_| Ok(picture()));
}

/// A reply that did this and ended, whose history its reader has open.
fn ended(calls: Vec<Value>, cx: &mut TestAppContext) -> Shown<'_> {
    let mut blocks: Vec<Value> = calls.into_iter().map(block).collect();
    blocks.push(answer("The crown matches now."));
    let mut shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    answers(&shown);
    shown.click(&part("history"));
    shown
}

fn begun(cx: &mut TestAppContext) -> Shown<'_> {
    let shown = open(vec![asked("ask"), reply("running", vec![], json!({}))], cx);
    answers(&shown);
    shown
}

impl Shown<'_> {
    fn at(&mut self, name: &str) -> Option<Bounds<Pixels>> {
        place(&part(name), self.cx)
    }

    /// Where the picture of the call `id` lies beneath a line.
    fn small(&mut self, id: &str) -> Option<Bounds<Pixels>> {
        self.at(&format!("came/{id}/image-0/open"))
    }

    /// Where it lies whole in what the call opens to.
    fn whole(&mut self, id: &str) -> Option<Bounds<Pixels>> {
        self.at(&format!("in/{id}/image-0/open"))
    }

    fn count(&mut self, begins: &str, ends: &str) -> usize {
        let places = testing::places(&part(begins), self.cx);
        places
            .iter()
            .filter(|(name, _)| name.ends_with(ends))
            .count()
    }
}

/// One small enough to stand beside others, and large enough to be seen.
#[track_caller]
fn is_small(at: Bounds<Pixels>) {
    let (width, height) = (at.size.width.as_f32(), at.size.height.as_f32());
    assert!((100. ..260.).contains(&width), "{at:?}");
    assert!((60. ..190.).contains(&height), "{at:?}");
}

/// One in its own shape, as large as its column has it.
#[track_caller]
fn is_whole(at: Bounds<Pixels>) {
    let (width, height) = (at.size.width.as_f32(), at.size.height.as_f32());
    let shape = SIZE.0 as f32 / SIZE.1 as f32;
    assert!(width > 400., "{at:?}");
    assert!((width / height - shape).abs() < 0.02, "{at:?}");
}

#[gpui_kit::test]
fn a_look_at_a_picture_shows_it_and_opens_to_all_of_it(cx: &mut TestAppContext) {
    let mut shown = ended(looks(1), cx);
    shown.is_read("Viewed");
    is_small(shown.small("p0").expect("the picture beneath its line"));
    shown.is_read("Open 0.png, 1200 × 750");
    assert!(shown.app.asked(RESULT).is_empty(), "it is read alone");
    shown.click(&part("tool:p0"));
    is_whole(shown.whole("p0").expect("the picture whole"));
    assert_eq!(shown.small("p0"), None, "it shows once");
    shown.is_read("C:\\studio\\shots\\0.png");
    // A press on it has it as large as the window.
    shown.click(&part("in/p0/image-0/open"));
    assert_eq!(viewer_shows(shown.cx), Some(("0.png".into(), Some(0), 1)));
}

/// What the user met: of several files read one after another none showed, opened or not.
#[gpui_kit::test]
fn pictures_looked_at_one_after_another_show_side_by_side(cx: &mut TestAppContext) {
    let mut shown = ended(looks(3), cx);
    shown.is_read("Viewed 3 images");
    let all = ["p0", "p1", "p2"].map(|id| shown.small(id).expect("each beneath their line"));
    all.iter().for_each(|at| is_small(*at));
    assert!(all.iter().all(|at| at.top() == all[0].top()), "{all:?}");
    assert!(all.is_sorted_by(|one, next| one.right() < next.left()));
    // A press opens one large among them all.
    shown.click(&part("came/p1/image-0/open"));
    assert_eq!(viewer_shows(shown.cx), Some(("1.png".into(), Some(1), 3)));
    testing::keys("escape", shown.cx);
    // Opened, its list has each by itself, whose line opens to all of it.
    shown.click(&part("looks:p0"));
    assert_eq!(shown.small("p1"), Some(all[1]), "nothing moved");
    shown.click(&part("tool:p1"));
    let whole = shown.whole("p1").expect("the picture whole");
    is_whole(whole);
    assert!(whole.top() > all[1].bottom());
    assert_eq!(shown.count("in/", "/image-0/open"), 1);
}

#[gpui_kit::test]
fn pictures_of_one_name_are_told_apart_by_the_folder_that_differs(cx: &mut TestAppContext) {
    let paths = [
        "a\\page.png",
        "b\\page.png",
        "a\\full\\door.png",
        "b\\full\\door.png",
        "icon.png",
    ];
    let calls = paths.iter().enumerate();
    let calls = calls.map(|(at, path)| views(&format!("p{at}"), path, json!({})));
    let mut shown = ended(calls.collect(), cx);
    for name in [
        "a/page.png",
        "b/page.png",
        "a/door.png",
        "b/door.png",
        "icon.png",
    ] {
        shown.is_read(&format!("Open {name}, 1200 × 750"));
    }
}

#[gpui_kit::test]
fn a_picture_among_files_shows_beneath_their_line(cx: &mut TestAppContext) {
    let text = json!({ "status": "complete", "output": { "lines": 3, "bytes": 12 } });
    let calls = vec![
        read("code", "C:\\studio\\app.ts", text),
        views("shot", "after.png", json!({})),
    ];
    let mut shown = ended(calls, cx);
    shown.is_read("Read 2 files");
    shown.is_read("app.ts");
    is_small(shown.small("shot").expect("the picture"));
    assert_eq!(shown.small("code"), None);
}

#[gpui_kit::test]
fn of_many_pictures_the_first_show_until_all_are_asked_for(cx: &mut TestAppContext) {
    let mut shown = ended(looks(12), cx);
    assert_eq!(shown.count("came/", "/image-0/open"), 8);
    assert_eq!(shown.app.asked(PICTURE).len(), 8, "nobody sees the others");
    shown.is_read("4 more images");
    shown.click(&part("more/looks:p0"));
    assert_eq!(shown.count("came/", "/image-0/open"), 12);
    assert!(!shown.reads("more images"));
}

#[gpui_kit::test]
fn the_line_of_one_more_picture_shows_that_instead(cx: &mut TestAppContext) {
    let mut shown = ended(looks(9), cx);
    assert_eq!(shown.count("came/", "/image-0/open"), 9);
    assert!(!shown.reads("more image"));
}

#[gpui_kit::test]
fn pictures_have_their_room_before_they_come(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.app.holds(PICTURE);
    shown.says(looks(2).into_iter().map(tool).collect());
    let room = shown.at("call:p0").expect("their entry").size;
    is_small(shown.small("p1").expect("room for the second"));
    assert!(shown.reads("Loading"));
    shown.app.release(PICTURE, Ok(picture()));
    shown.app.release(PICTURE, Err("Gone.".into()));
    settle(shown.cx);
    assert!(!shown.reads("Loading"), "{:#?}", shown.lines());
    assert_eq!(shown.at("call:p0").unwrap().size, room, "nothing moved");
    // One that could not be read says why, and a press reads it again.
    shown.is_read(".png, Gone.");
    answers(&shown);
    let again = testing::places(&part("came/"), shown.cx).into_iter();
    let again = again.map(|(name, _)| name);
    let again: Vec<String> = again.filter(|name| name.ends_with("/retry")).collect();
    assert_eq!(again.len(), 1, "{again:?}");
    shown.click(&again[0]);
    assert_eq!(shown.count("came/", "/image-0/open"), 2);
    assert_eq!(shown.at("call:p0").unwrap().size, room);
}

#[gpui_kit::test]
fn a_look_whose_result_is_gone_says_why_as_it_is_opened(cx: &mut TestAppContext) {
    let gone = "This result was not kept on the computer that ran it.";
    let mut blocks: Vec<Value> = looks(1).into_iter().map(block).collect();
    blocks.push(answer("Done."));
    let mut shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    for name in [RESULT, PICTURE] {
        shown.app.answers(name, move |_| Err(gone.into()));
    }
    shown.click(&part("history"));
    shown.is_read(&format!("0.png, {gone}"));
    shown.click(&part("tool:p0"));
    assert!(!shown.reads("0.png, This"), "{:#?}", shown.lines());
    shown.is_read(gone);
    answers(&shown);
    shown.click(&part("in/p0/retry"));
    is_whole(shown.whole("p0").expect("the picture whole"));
}

/// A connected tool's screenshot is what the agent saw as well.
#[gpui_kit::test]
fn what_a_connected_tool_pictured_shows_beneath_its_line(cx: &mut TestAppContext) {
    let shot = json!({ "name": "mcp__browser__screenshot", "status": "complete",
        "output": { "lines": 1, "bytes": 12, "images": 2 } });
    let mut shown = begun(cx);
    let two = |_: &Value| Ok(returned(2, SIZE, "Took 2 shots"));
    shown.app.answers(RESULT, two);
    shown.says(vec![tool(call("shot", shot))]);
    assert_eq!(shown.count("came/shot/", "/open"), 2);
    is_small(shown.small("shot").expect("the first"));
    shown.click(&part("tool:shot"));
    shown.is_read("Output text: Took 2 shots");
    assert_eq!(shown.count("in/shot/image-", "/open"), 2);
    is_whole(shown.whole("shot").expect("the first whole"));
}

#[gpui_kit::test]
fn a_running_reply_shows_what_it_sees_in_every_way_its_work_does(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let runs = json!({ "status": "running", "revision": 1, "output": null });
    shown.says(vec![tool(views("p0", "0.png", runs))]);
    shown.is_read("Viewing");
    assert_eq!(shown.small("p0"), None, "it is not there yet");
    shown.says(looks(1).into_iter().map(tool).collect());
    is_small(shown.small("p0").expect("the picture as it was seen"));
    // Summed up, the look inside the step has it.
    shown.cx.update(|_, cx| look::set("chat.work", "steps", cx));
    settle(shown.cx);
    let glance = shown.at("glance/p0/image-0").expect("in the look");
    let height = glance.size.height.as_f32();
    assert!((60. ..100.).contains(&height), "{glance:?}");
    assert_eq!(shown.small("p0"), None);
    // The steps it is summed up in open to it as well.
    shown.says(vec![tool(command("run", "npm test", json!({})))]);
    shown.click(&part("work:p0"));
    shown.click(&part("tool:p0"));
    is_whole(shown.whole("p0").expect("the picture whole"));
}
