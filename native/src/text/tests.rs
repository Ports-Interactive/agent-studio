//! What a user does with a text: follow its links, copy and run its code, and choose any of it.
use super::{
    Artifacts, Markdown,
    links::{Icons, Opener},
    markdown, piece, region, selectable,
};
use crate::{
    model::{HasModel, Model, Place, staged::Staged},
    testing::{click, focused, keys, place, reads, settle, stage, told_now},
    ui::measured,
};
use base64::Engine;
use gpui_kit::{
    AnyElement, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement,
    Pixels, Point, SharedString, Styled, TestAppContext, VisualTestContext, div, point, px,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// How wide a letter is in a window of a test, for its size, and how large an answer's are.
const WIDE: f32 = 0.6;
const SIZE: f32 = 14.;

/// Words that take more than one line of a window of a test.
const LONG: &str = "Each of these words is one of many, which go on until there is no more room for them \
                    on the line they began on, and then on the one after that.";

/// As a block of a page at the side of another is: a message is as wide as what it says.
#[gpui_kit::test]
fn a_text_left_to_itself_takes_as_much_room_as_it_needs(cx: &mut TestAppContext) {
    let (_, cx) = stage(cx, |_, _| {
        let said = |name: &'static str, text: &'static str| {
            measured(name, div().child(selectable(name, text)))
        };
        let aside = div().w(px(400.)).flex().flex_col().items_end();
        let both = aside
            .child(said("short", "Look at it."))
            .child(said("long", LONG));
        both.into_any_element()
    });
    let short = place("short", cx).unwrap();
    assert!((px(50.)..px(200.)).contains(&short.size.width), "{short:?}");
    assert_eq!(short.right(), px(400.));
    let long = place("long", cx).unwrap();
    assert_eq!(long.size.width, px(400.));
    assert!(long.size.height > short.size.height * 2.);
}

/// A comment too long to be read within a frame, whose reply ends while it is read as one still being
/// written: it stayed blank.
#[gpui_kit::test]
fn a_long_text_shows_though_its_reply_ends_while_it_is_read(cx: &mut TestAppContext) {
    let runs = Rc::new(Cell::new(true));
    let text = SharedString::from("A line of it.\n\n".repeat(4_000));
    let shown = runs.clone();
    let (_, cx) = stage(cx, move |_, _| {
        let artifacts = match shown.replace(false) {
            true => Artifacts::Writing,
            false => Artifacts::Cards,
        };
        let text = markdown("long", text.clone()).artifacts(artifacts);
        div().child(text).into_any_element()
    });
    assert!(!runs.get());
    settle(cx);
    assert!(place("long/0", cx).is_some(), "it shows nothing");
}

/// A window that shows one text, 600 pixels wide.
fn shows<'a>(source: &'static str, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    shows_as(source, |text| text, cx)
}

fn shows_as<'a>(
    source: &'static str,
    of: fn(Markdown) -> Markdown,
    cx: &'a mut TestAppContext,
) -> &'a mut VisualTestContext {
    let draw = move || {
        let text = of(markdown("text", source));
        div().p(px(20.)).w(px(640.)).child(text).into_any_element()
    };
    stage(cx, move |_, _| draw()).1
}

/// The place of a letter: in which block, in which line of that, and before which letter there.
fn letter(name: &str, line: usize, column: f32, cx: &mut VisualTestContext) -> Point<Pixels> {
    let bounds = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let across = column * WIDE * SIZE;
    bounds.origin + point(px(across), px(23.1 * line as f32 + 12.))
}

fn press(at: Point<Pixels>, times: usize, modifiers: Modifiers, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, modifiers);
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers,
        click_count: times,
        first_mouse: false,
    });
}

fn release(at: Point<Pixels>, times: usize, cx: &mut VisualTestContext) {
    cx.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: times,
    });
    settle(cx);
}

fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    press(from, 1, Modifiers::default(), cx);
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    release(to, 1, cx);
}

/// What Ctrl+C gives, or nothing when it copies nothing.
fn copied(cx: &mut VisualTestContext) -> Option<String> {
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before".into()));
    let key = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    keys(key, cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    copied.filter(|text| text != "before")
}

/// A text that becomes another while all of it is chosen: the choice ended within a letter of that one,
/// where nothing can be cut.
#[gpui_kit::test]
fn a_choice_ends_between_two_letters_of_a_text_that_changed(cx: &mut TestAppContext) {
    let text = Rc::new(Cell::new("Wind"));
    let shown = text.clone();
    let (stage, cx) = stage(cx, move |_, _| {
        let text = div().child(selectable("text", shown.get()));
        div().p(px(20.)).child(text).into_any_element()
    });
    let first = letter("text/0", 0, 1., cx);
    for times in 1..=3 {
        press(first, times, Modifiers::default(), cx);
        release(first, times, cx);
    }
    assert_eq!(copied(cx).as_deref(), Some("Wind"));
    let becomes = |now: &'static str, cx: &mut VisualTestContext| {
        text.set(now);
        stage.update(cx, |_, cx| cx.notify());
        settle(cx);
    };
    becomes("Caf\u{e9}s", cx);
    assert_eq!(copied(cx).as_deref(), Some("Caf"));
    // Of two letters nothing is left within one that takes three bytes: what was copied before stays.
    becomes("Wind", cx);
    let (from, to) = (letter("text/0", 0, 0.1, cx), letter("text/0", 0, 2., cx));
    drag(from, to, cx);
    assert_eq!(copied(cx).as_deref(), Some("Wi"));
    becomes("\u{2026}", cx);
    assert_eq!(copied(cx), None);
    let kept = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(kept.as_deref(), Some("before"));
}

/// The pages opened so far, and whether the next can be.
#[derive(Clone, Default)]
struct Opened(Rc<RefCell<Vec<String>>>, Rc<RefCell<bool>>);

fn opens(cx: &mut TestAppContext) -> Opened {
    let opened = Opened::default();
    let (pages, fails) = (opened.0.clone(), opened.1.clone());
    let open = move |address: &str| {
        if *fails.borrow() {
            return Err("nothing opens it".into());
        }
        pages.borrow_mut().push(address.into());
        Ok(())
    };
    cx.update(|cx| cx.set_global(Opener(Rc::new(open))));
    opened
}

const LINKS: &str = "See [the page](https://example.com/a?b=1 \"The page\") and \
                     [the mail](mailto:someone@example.com), [the file](docs/README.md).";

/// The name of a link in the first item of a block.
fn link(block: u64, number: usize) -> String {
    format!("text-{}/link {number}", block << 32)
}

#[gpui_kit::test]
fn a_link_opens_its_page_and_one_to_no_page_opens_nothing(cx: &mut TestAppContext) {
    let opened = opens(cx);
    let cx = shows(LINKS, cx);
    click(&link(0, 0), cx);
    assert_eq!(*opened.0.borrow(), ["https://example.com/a?b=1"]);
    // The words of the two others, which stand further on in the line.
    for column in [22., 34.] {
        let other = letter("text/0", 0, column, cx);
        press(other, 1, Modifiers::default(), cx);
        release(other, 1, cx);
    }
    assert_eq!(opened.0.borrow().len(), 1);
    // The keyboard reaches the one that opens something, and no other.
    keys("tab", cx);
    assert_eq!(focused(cx), Some(link(0, 0)));
    keys("enter", cx);
    assert_eq!(opened.0.borrow().len(), 2);
    // The middle button opens it too.
    let at = place(&link(0, 0), cx).unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Middle, Modifiers::default());
    assert_eq!(opened.0.borrow().len(), 3);
}

#[gpui_kit::test]
fn a_link_that_cannot_be_opened_says_so(cx: &mut TestAppContext) {
    let opened = opens(cx);
    *opened.1.borrow_mut() = true;
    cx.update(|cx| Model::stage(json!({}), 0, cx));
    let cx = shows(LINKS, cx);
    click(&link(0, 0), cx);
    let notice = cx.update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    assert_eq!(notice.as_deref(), Some("Could not open this link."));
}

/// The picture of a red bar, as the app hands a site's icon to the window.
fn icon() -> String {
    let red = image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 0, 0, 255]));
    let mut file = std::io::Cursor::new(Vec::new());
    red.write_to(&mut file, image::ImageFormat::Png).unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(file.into_inner());
    format!("data:image/png;base64,{data}")
}

#[gpui_kit::test]
fn each_site_is_asked_once_for_the_icon_before_its_links(cx: &mut TestAppContext) {
    let staged = staged("here", cx);
    staged.answers("site_icon", |asked| {
        let has = asked["origin"] == "https://example.com";
        Ok(if has { icon().into() } else { Value::Null })
    });
    let text = "[a](https://example.com/a) [b](https://example.com/b) [c](https://other.example/) \
                [d](mailto:d@example.com)";
    let cx = shows(text, cx);
    let asked = staged.asked("site_icon");
    let origins: Vec<_> = asked.iter().map(|asked| asked["origin"].as_str()).collect();
    assert_eq!(
        origins,
        [Some("https://example.com"), Some("https://other.example")]
    );
    let drawn = |origin: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| Icons::of(&origin.into(), 20, true, cx))
    };
    let own = drawn("https://example.com", cx).expect("its icon");
    assert_eq!(own.size(0).map(|side| side.0), gpui_kit::size(20, 20));
    // Blue first, as GPUI has them: red in the middle, and nothing above and beneath the bar.
    let pixels = own.as_bytes(0).unwrap();
    let pixel = |x: usize, y: usize| &pixels[(y * 20 + x) * 4..][..4];
    assert_eq!(pixel(10, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(10, 1)[3], 0);
    assert!(drawn("https://other.example", cx).is_none());
}

const CODE: &str = "Run it:\n\n```bash\nnpm test\nnpm run check\n```\n\nThen look.";

#[gpui_kit::test]
fn copy_gives_the_code_as_it_shows_and_says_so(cx: &mut TestAppContext) {
    let cx = shows(CODE, cx);
    click(&format!("code-{}/copy", 1u64 << 32), cx);
    let code = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(code.as_deref(), Some("npm test\nnpm run check"));
    assert_eq!(told_now(cx).as_deref(), Some("Copied."));
}

#[gpui_kit::test]
fn code_still_being_written_has_no_controls(cx: &mut TestAppContext) {
    let cx = shows("```bash\nnpm te", cx);
    assert!(place("code-0/copy", cx).is_none());
}

/// A chat of this computer, or of another one.
fn workspace(environment: &str) -> Value {
    json!({
        "installation": {"id": "here", "computerId": "pc", "name": "PC", "platform": "windows"},
        "fleet": {
            "computers": [{"id": "pc", "name": "PC"}, {"id": "mac", "name": "Mac"}],
            "environments": [
                {"id": "here", "computerId": "pc", "name": "Windows", "platform": "windows"},
                {"id": "there", "computerId": "mac", "name": "macOS", "platform": "macos"},
            ],
            "accounts": [
                {"id": "me", "name": "Me", "provider": "claude", "purpose": "personal"},
            ],
            "connections": [{
                "id": "login", "environmentId": environment, "accountId": "me",
                "profile": "existing",
            }],
        },
        "conversations": [{
            "id": "chat",
            "title": "Tests",
            "settings": {"provider": "claude", "model": "opus", "connectionId": "login"},
            "location": {"computerId": "pc", "environmentId": environment, "path": "C:\\app"},
            "createdAt": "2026-12-22T14:50:00.000Z",
            "updatedAt": "2026-12-22T14:50:00.000Z",
            "messages": [],
        }],
    })
}

fn staged(environment: &str, cx: &mut TestAppContext) -> Staged {
    cx.update(|cx| {
        let staged = Model::stage(workspace(environment), 0, cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("chat".into()), cx));
        staged
    })
}

#[gpui_kit::test]
fn run_opens_a_console_in_the_folder_of_the_chat(cx: &mut TestAppContext) {
    let staged = staged("here", cx);
    staged.answers("run_in_console", |_| Ok(json!({"shell": "Git Bash"})));
    let cx = shows(CODE, cx);
    staged.holds("run_in_console");
    let run = format!("code-{}/run", 1u64 << 32);
    click(&run, cx);
    // Another press while a console opens does nothing.
    click(&run, cx);
    let asked = staged.asked("run_in_console");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["conversationId"], "chat");
    assert_eq!(asked[0]["connectionId"], "login");
    assert_eq!(asked[0]["provider"], "claude");
    assert_eq!(asked[0]["location"]["path"], "C:\\app");
    assert_eq!(asked[0]["shell"], "posix");
    assert_eq!(asked[0]["code"], "npm test\nnpm run check");
    // It names the shell that opened.
    staged.lets_go("run_in_console");
    settle(cx);
    assert_eq!(told_now(cx).as_deref(), Some("Opened in Git Bash."));
    click(&run, cx);
    assert_eq!(staged.asked("run_in_console").len(), 2);
}

#[gpui_kit::test]
fn a_console_that_does_not_open_says_why_beneath_the_code(cx: &mut TestAppContext) {
    let staged = staged("here", cx);
    staged.answers("run_in_console", |_| Err("The folder is gone.".into()));
    let cx = shows(CODE, cx);
    let run = format!("code-{}/run", 1u64 << 32);
    let after = |cx: &mut VisualTestContext| place("text/2", cx).unwrap().top();
    let before = after(cx);
    click(&run, cx);
    assert!(after(cx) > before + px(15.), "{:?}", after(cx) - before);
    // Its next attempt starts without it.
    staged.answers("run_in_console", |_| Ok(json!({"shell": "Git Bash"})));
    click(&run, cx);
    assert_eq!(after(cx), before);
}

#[gpui_kit::test]
fn code_runs_only_where_its_chat_does(cx: &mut TestAppContext) {
    staged("there", cx);
    let cx = shows(CODE, cx);
    assert!(place(&format!("code-{}/run", 1u64 << 32), cx).is_none());
    assert!(place(&format!("code-{}/copy", 1u64 << 32), cx).is_some());
}

const TEXT: &str = "One two three.\n\nFour five six.\n\n- seven\n- eight\n  - nine\n\n\
                    1. ten\n2. eleven\n\n| a | b |\n|---|---|\n| c | d |\n\n```\nlet x;\n  y();\n```\n\nEnd.";

#[gpui_kit::test]
fn a_drag_chooses_from_one_block_into_another(cx: &mut TestAppContext) {
    let cx = shows(TEXT, cx);
    let (from, to) = (letter("text/0", 0, 4., cx), letter("text/1", 0, 9., cx));
    drag(from, to, cx);
    assert_eq!(copied(cx).as_deref(), Some("two three.\n\nFour five"));
    // The other way around it is the same.
    drag(to, from, cx);
    assert_eq!(copied(cx).as_deref(), Some("two three.\n\nFour five"));
    // A press elsewhere lets go of it.
    let beside = place("text/0", cx).unwrap().origin - point(px(10.), px(10.));
    press(beside, 1, Modifiers::default(), cx);
    release(beside, 1, cx);
    assert_eq!(copied(cx), None);
}

#[gpui_kit::test]
fn copying_keeps_marks_cells_and_code(cx: &mut TestAppContext) {
    let cx = shows(TEXT, cx);
    let (from, to) = (letter("text/0", 0, 0., cx), letter("text/6", 0, 4., cx));
    drag(from, to, cx);
    let text = "One two three.\n\nFour five six.\n\n- seven\n- eight\n  - nine\n1. ten\n2. eleven\n\
                a\tb\nc\td\nlet x;\n  y();\nEnd.";
    assert_eq!(copied(cx).as_deref(), Some(text));
}

#[gpui_kit::test]
fn two_presses_choose_a_word_and_three_a_paragraph(cx: &mut TestAppContext) {
    let cx = shows(TEXT, cx);
    let two = letter("text/0", 0, 5.5, cx);
    press(two, 2, Modifiers::default(), cx);
    release(two, 2, cx);
    assert_eq!(copied(cx).as_deref(), Some("two"));
    press(two, 3, Modifiers::default(), cx);
    release(two, 3, cx);
    assert_eq!(copied(cx).as_deref(), Some("One two three."));
    // A drag after two presses goes on word by word.
    press(two, 2, Modifiers::default(), cx);
    let five = letter("text/1", 0, 6., cx);
    cx.simulate_mouse_move(five, MouseButton::Left, Modifiers::default());
    release(five, 2, cx);
    assert_eq!(copied(cx).as_deref(), Some("two three.\n\nFour five"));
}

#[gpui_kit::test]
fn shift_goes_on_from_what_is_chosen(cx: &mut TestAppContext) {
    let cx = shows(TEXT, cx);
    let (from, to) = (letter("text/0", 0, 4., cx), letter("text/0", 0, 7., cx));
    drag(from, to, cx);
    let on = letter("text/1", 0, 4., cx);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    press(on, 1, shift, cx);
    release(on, 1, cx);
    assert_eq!(copied(cx).as_deref(), Some("two three.\n\nFour"));
}

#[gpui_kit::test]
fn all_of_it_is_chosen_with_ctrl_a_after_a_press_in_it(cx: &mut TestAppContext) {
    let cx = shows("One.\n\nTwo.", cx);
    let all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    keys(all, cx);
    assert_eq!(copied(cx), None);
    let one = letter("text/0", 0, 1., cx);
    press(one, 1, Modifiers::default(), cx);
    release(one, 1, cx);
    keys(all, cx);
    assert_eq!(copied(cx).as_deref(), Some("One.\n\nTwo."));
}

#[gpui_kit::test]
fn text_is_chosen_across_texts_and_not_out_of_their_region(cx: &mut TestAppContext) {
    let draw = || {
        let one = div().child(markdown("one", "Alpha beta."));
        let two = div().child(selectable("two", "gamma\ndelta"));
        let chat = region("chat", div().child(one).child(two));
        let beside = selectable("beside", "epsilon");
        div().p(px(20.)).w(px(640.)).child(chat).child(beside)
    };
    let (_, cx) = stage(cx, move |_, _| draw().into_any_element());
    let from = letter("one/0", 0, 6., cx);
    let last = place("two/0", cx).unwrap();
    drag(from, last.bottom_right() - point(px(1.), px(1.)), cx);
    assert_eq!(copied(cx).as_deref(), Some("beta.\n\ngamma\ndelta"));
    let below = place("beside/0", cx).unwrap().bottom_right() - point(px(1.), px(1.));
    drag(from, below, cx);
    assert_eq!(copied(cx).as_deref(), Some("beta.\n\ngamma\ndelta"));
}

/// And each of its frames shows, as of a turn of the wheel.
#[gpui_kit::test]
fn a_drag_past_the_edge_scrolls_until_it_is_let_go(cx: &mut TestAppContext) {
    let past = Rc::new(Cell::new(px(0.)));
    let scrolled = past.clone();
    let draw = move || {
        let past = past.clone();
        let chat = region("chat", markdown("one", "Alpha.\n\nBeta."));
        let chat = chat.scrolls(move |by, _, _| past.set(past.get() + by));
        div().p(px(20.)).w(px(640.)).child(chat).into_any_element()
    };
    let (_, cx) = stage(cx, move |_, _| draw());
    let from = letter("one/0", 0, 1., cx);
    let below = from + point(px(0.), px(300.));
    press(from, 1, Modifiers::default(), cx);
    cx.simulate_mouse_move(below, MouseButton::Left, Modifiers::default());
    let frames = |cx: &mut VisualTestContext| {
        [(); 4].map(|()| {
            let before = scrolled.get();
            let moves = cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.is_in_motion()
            });
            (scrolled.get() > before, moves)
        })
    };
    assert_eq!(frames(cx), [(true, true); 4]);
    release(below, 1, cx);
    assert_eq!(frames(cx), [(false, false); 4]);
}

#[gpui_kit::test]
fn copying_takes_pieces_that_are_out_of_sight(cx: &mut TestAppContext) {
    /// Only the first and the last of its pieces are drawn, as those between are scrolled away.
    fn drawn(number: u64) -> AnyElement {
        let text: SharedString = format!("Piece {number}.\n\n```\ncode {number}\n```").into();
        markdown(("piece", number), text).into_any_element()
    }
    // Their numbers grow, however far apart they are.
    let draw = || {
        let pieces = [100, 4000].map(|number| piece(number, drawn(number)));
        let chat = region("chat", div().children(pieces));
        let chat = chat.draws(|after, _, _| {
            let next = after.map_or(0, |after| after / 100 * 100 + 100);
            (next <= 4200).then(|| (next, drawn(next)))
        });
        div().p(px(20.)).w(px(640.)).child(chat).into_any_element()
    };
    let (_, cx) = stage(cx, move |_, _| draw());
    let from = letter("piece-100/0", 0, 6., cx);
    let last = place("piece-4000/1", cx).unwrap();
    drag(from, last.bottom_right() - point(px(1.), px(1.)), cx);
    let text = |numbers: std::ops::RangeInclusive<u64>| {
        let piece = |number| format!("Piece {number}.\n\ncode {number}");
        let pieces: Vec<_> = numbers.map(|number| piece(number * 100)).collect();
        pieces.join("\n")
    };
    assert_eq!(copied(cx).unwrap(), text(1..=40)["Piece ".len()..]);
    // All of it is more than what is drawn.
    let all = if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    };
    keys(all, cx);
    assert_eq!(copied(cx).unwrap(), text(0..=42));
}

#[gpui_kit::test]
fn what_a_command_printed_of_its_errors_stands_in_the_same_text(cx: &mut TestAppContext) {
    let draw = || {
        let text = selectable("output", "ok\nfailed: x\ndone").warned(Some(3..12));
        div().p(px(20.)).w(px(640.)).child(text).into_any_element()
    };
    let (_, cx) = stage(cx, move |_, _| draw());
    let bounds = place("output/0", cx).unwrap();
    let (from, to) = (bounds.origin, bounds.bottom_right());
    drag(from + point(px(1.), px(1.)), to - point(px(1.), px(1.)), cx);
    assert_eq!(copied(cx).as_deref(), Some("ok\nfailed: x\ndone"));
}

#[gpui_kit::test]
fn assistive_technology_reads_each_block_and_link(cx: &mut TestAppContext) {
    let text =
        "## Plan\n\nSee [the page](https://example.com).\n\n1. one\n2. two\n\n```sh\nls\n```";
    let cx = shows(text, cx);
    let read = reads(cx);
    let has = |line: &str| read.iter().any(|own| own == line);
    for line in [
        "Heading Plan",
        "Label See the page.",
        "Link the page",
        "Label 1. one",
        "Label 2. two",
        "Label ls",
        "Button Copy",
    ] {
        assert!(has(line), "{line} is not in {read:#?}");
    }
}

#[gpui_kit::test]
fn an_answer_that_grows_keeps_what_is_chosen(cx: &mut TestAppContext) {
    let text = Rc::new(RefCell::new(SharedString::from("One two.\n\nThree")));
    let shown = text.clone();
    let draw = move || {
        let text = markdown("text", shown.borrow().clone()).artifacts(Artifacts::Writing);
        div().p(px(20.)).w(px(640.)).child(text).into_any_element()
    };
    let (_, cx) = stage(cx, move |_, _| draw());
    let (from, to) = (letter("text/0", 0, 4., cx), letter("text/1", 0, 5., cx));
    drag(from, to, cx);
    *text.borrow_mut() = "One two.\n\nThree goes on.\n\nAnd more".into();
    settle(cx);
    assert_eq!(copied(cx).as_deref(), Some("two.\n\nThree"));
}

/// How long an answer of 200 KB and a table of 300 rows take to read, lay out and draw, with the
/// letters of a real window: `cargo test … how_long -- --ignored --nocapture`.
#[cfg(feature = "pictures")]
#[test]
#[ignore = "measures"]
fn how_long_the_longest_texts_take() {
    use super::{
        document::{Document, Read},
        page::Page,
        style::Sheet,
        unit::Unit,
    };
    use crate::{look, look::HasLook, ui};
    use gpui_kit::{AppContext as _, HeadlessAppContext, base::Root, size};
    use std::time::Instant;

    struct Shown(SharedString, gpui_kit::ScrollHandle);
    impl gpui_kit::Render for Shown {
        fn render(
            &mut self,
            window: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl IntoElement {
            look::follow(window, cx);
            ui::scroll_box("long")
                .track(&self.1)
                .size_full()
                .child(div().p(px(20.)).child(markdown("text", self.0.clone())))
        }
    }

    let sample = include_str!("../../pictures/texts/prose.md");
    let answer: String = (0..)
        .map(|_| sample)
        .scan(0, |size, text| {
            *size += text.len();
            (*size < 200 * 1024).then_some(text)
        })
        .collect();
    let row = |n: usize| {
        format!(
            "| {n} | src/file-{n}.rs | {} | passes, `check {n}` | a note |\n",
            n * 7
        )
    };
    let table = (0..300).map(row).collect::<String>();
    let table = format!("| Row | File | Lines | State | Note |\n|---|---|--:|---|---|\n{table}");
    let system = gpui_kit::platform::current_platform(false).text_system();
    for (name, text) in [("answer", answer), ("table", table)] {
        let mut cx = HeadlessAppContext::new(system.clone());
        cx.update(|cx| {
            look::init(&Default::default(), None, cx);
            ui::init(cx);
        });
        let source: SharedString = text.into();
        let took = |what: &str, began: Instant| {
            println!(
                "{name}, {} KB: {what} {:.1} ms",
                source.len() / 1024,
                began.elapsed().as_secs_f64() * 1e3
            );
        };
        let began = Instant::now();
        let read = Read::new(&source, Artifacts::Code);
        took("read", began);
        let document = Document::new(source.clone(), Artifacts::Code, read);
        let scroll = gpui_kit::ScrollHandle::new();
        let shown = source.clone();
        let handle = scroll.clone();
        let window = cx
            .open_window(size(px(900.), px(900.)), move |window, cx| {
                let view = cx.new(|_| Shown(shown, handle));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            let sheet = Sheet::new(&cx.look(), cx.look().chat_size);
            let shaper = window.text_system().clone();
            for (what, width) in [("laid out", 700), ("laid out again, narrower", 600)] {
                let began = Instant::now();
                let notes = Default::default();
                let page = Page::new(
                    &document.parts,
                    &sheet,
                    Unit::whole(width),
                    &*shaper,
                    &notes,
                );
                took(
                    &format!("{what}, {} px high,", page.height.pixels() as i32),
                    began,
                );
            }
        })
        .unwrap();
        for _ in 0..40 {
            cx.advance_clock(std::time::Duration::from_millis(50));
            cx.run_until_parked();
        }
        let frames = |what: &str, cx: &mut HeadlessAppContext| {
            let mut times = Vec::new();
            for frame in 0..60 {
                cx.update_window(window.into(), |_, window, cx| {
                    scroll.set_offset(point(px(0.), px(-(frame as f32) * 60. - 200.)));
                    window.refresh();
                    let began = Instant::now();
                    window.draw(cx).clear(cx);
                    times.push(began.elapsed().as_secs_f64() * 1e3);
                })
                .unwrap();
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{name}: {what} {:.2} ms a frame, {:.2} at most",
                times[30], times[59]
            );
        };
        frames("scrolled,", &mut cx);
        frames("scrolled again,", &mut cx);
    }
}
