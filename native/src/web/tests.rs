//! What the pages do as the reader scrolls, opens a dialog or works in them, over a browser that
//! draws nothing.
use super::{
    page::SETTLE,
    pool::{KEPT, SETTLED},
    *,
};
use crate::{
    kit, look,
    testing::{Stage, button, focused, keys, reads, settle, stage},
};
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::{
    Context, Corners, Entity, Focusable, InteractiveElement, IntoElement, Modifiers, NativeView,
    ParentElement, Pixels, Point, Rgba, ScrollHandle, StatefulInteractiveElement, Styled,
    TestAppContext, VisualTestContext, Window, black, canvas, div, point, px, size,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    ptr::NonNull,
    time::Duration,
};

/// A view the stand-in opened, for one page after another.
pub(crate) struct Opened {
    told: RefCell<UnboundedSender<Told>>,
    view: NativeView,
    /// What it opened for, until it is told what to show.
    source: String,
    heard: RefCell<Vec<Value>>,
    /// It loaded what it was last told to show.
    loaded: Cell<bool>,
    visible: Cell<bool>,
    /// It waits for the next page.
    rests: Cell<bool>,
    closed: Cell<bool>,
    entered: Cell<Option<bool>>,
    /// How large it was made for a page nobody sees yet, and where it was pressed for one it had not
    /// loaded.
    room: Cell<Option<(i32, i32)>>,
    pressed: Cell<Option<Point<Pixels>>>,
    /// Whether its pictures take their time, and who waits for one.
    slow: Cell<bool>,
    taking: Cell<Option<Taken>>,
}

impl Opened {
    /// Loads and shows what it was given, as a browser does.
    pub(crate) fn load(&self, cx: &mut VisualTestContext) {
        self.loaded.set(true);
        if self.heard("show").is_empty() {
            self.say(Told::Ready, cx);
        }
        self.say(Told::Shown, cx);
    }

    /// What it shows, or is to show.
    fn shows(&self) -> String {
        let shown = self.heard("show");
        let page = shown.last().map(|shown| shown["page"].clone());
        let named = page.and_then(|page| {
            let name = page["source"].as_str().or(page["name"].as_str());
            name.map(str::to_owned)
        });
        named.unwrap_or_else(|| self.source.clone())
    }

    /// Whether a page has it.
    fn serves(&self) -> bool {
        !self.closed.get() && !self.rests.get()
    }

    pub(crate) fn say(&self, told: Told, cx: &mut VisualTestContext) {
        let _ = self.told.borrow().unbounded_send(told);
        settle(cx);
    }

    pub(crate) fn heard(&self, kind: &str) -> Vec<Value> {
        let heard = self.heard.borrow();
        let of = heard.iter().filter(|message| message["type"] == kind);
        of.cloned().collect()
    }
}

struct Handle(Rc<Opened>);

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.closed.set(true);
    }
}

impl Live for Handle {
    fn hand_over(&self, _: &Source, told: UnboundedSender<Told>) {
        self.0.heard.borrow_mut().clear();
        let _ = told.unbounded_send(Told::Ready);
        *self.0.told.borrow_mut() = told;
        self.0.rests.set(false);
        self.0.loaded.set(false);
    }
    fn rest(&self) {
        self.0.rests.set(true);
        self.0.visible.set(false);
    }
    fn view(&self) -> NativeView {
        self.0.view.clone()
    }
    fn send(&self, message: &Value) {
        self.0.heard.borrow_mut().push(message.clone());
    }
    fn show(&self, visible: bool) {
        self.0.visible.set(visible);
    }
    fn room(&self, size: (i32, i32)) {
        self.0.room.set(Some(size));
    }
    fn press(&self, at: Point<Pixels>) {
        self.0.pressed.set(Some(at));
    }
    fn scale(&self, _: f32) {}
    fn surface(&self, _: Rgba) {}
    fn dark(&self, _: bool) {}
    fn moved(&self) {}
    fn picture(&self, taken: Taken) {
        if self.0.slow.get() {
            return self.0.taking.set(Some(taken));
        }
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]));
        let mut file = std::io::Cursor::new(&mut png);
        picture
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        taken(Some(png));
    }
    fn enter(&self, back: bool) {
        self.0.entered.set(Some(back));
    }
    fn load_again(&self) {
        self.send(&json!({ "type": "load again" }));
    }
}

/// Every view it opened, the last one last.
#[derive(Clone, Default)]
pub(crate) struct Browsing(Rc<RefCell<Vec<Rc<Opened>>>>);

impl Browser for Browsing {
    fn open(
        &self,
        opening: Opening,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Rc<dyn Live>> {
        let opened = Rc::new(Opened {
            told: RefCell::new(opening.told),
            // SAFETY: GPUI's test platform never reads the view it is given.
            view: unsafe { NativeView::new(NonNull::dangling(), window, cx) }?,
            source: match opening.source {
                Source::App(Content::Visual { source }) => source.clone(),
                Source::App(Content::Video { name, .. }) => name.clone(),
                Source::App(Content::Screen { source, .. }) => source.clone(),
                Source::App(Content::Model { name, .. } | Content::Audio { name, .. }) => {
                    name.clone()
                }
                Source::App(Content::Views { url, .. }) => url.clone(),
                Source::App(Content::Artifact { source, .. }) => source.clone(),
                Source::Site(site) => site.url.clone(),
            },
            heard: RefCell::default(),
            loaded: Cell::new(false),
            visible: Cell::new(true),
            rests: Cell::new(false),
            closed: Cell::new(false),
            entered: Cell::new(None),
            room: Cell::new(None),
            pressed: Cell::new(None),
            slow: Cell::new(false),
            taking: Cell::new(None),
        });
        self.0.borrow_mut().push(opened.clone());
        Ok(Rc::new(Handle(opened)))
    }
}

impl Browsing {
    /// Stands in for the browser of all that opens from now on.
    pub(crate) fn stand_in(cx: &mut App) -> Self {
        let browsing = Self::default();
        Pool::init(Rc::new(browsing.clone()), cx);
        browsing
    }

    /// The view of `source`, now that a page has one.
    pub(crate) fn of(&self, source: &str) -> Rc<Opened> {
        let opened = self.0.borrow();
        let mut serving = opened.iter().filter(|view| view.serves());
        let found = serving.find(|view| view.shows() == source);
        found
            .unwrap_or_else(|| panic!("{source} did not open"))
            .clone()
    }
    /// What the views show that a page has.
    pub(crate) fn shown(&self) -> Vec<String> {
        let opened = self.0.borrow();
        let serving = opened.iter().filter(|view| view.serves());
        serving.map(|view| view.shows()).collect()
    }
    /// What the views showed that the window still has in its last frame though no page has them any
    /// more, or which are out of sight: a box with nothing in it.
    pub(crate) fn blank(&self, window: &Window) -> BTreeSet<String> {
        let opened = self.0.borrow();
        let gone = opened
            .iter()
            .filter(|view| !view.serves() || !view.visible.get());
        let blank = gone.filter(|view| view.view.is_painted(window));
        blank.map(|view| view.shows()).collect()
    }
    /// How many views opened.
    pub(crate) fn count(&self) -> usize {
        self.0.borrow().len()
    }
    /// Loads what the views show and have not loaded yet.
    pub(crate) fn load(&self, cx: &mut VisualTestContext) {
        let opened = self.0.borrow().clone();
        for view in opened
            .iter()
            .filter(|view| view.serves() && !view.loaded.get())
        {
            view.load(cx);
        }
    }
}

/// A chat of visuals in a window 700 pixels high, each 200 high.
struct Chat {
    pages: Vec<Entity<WebPage>>,
    scroll: ScrollHandle,
    dialog: bool,
    /// Something lies over it that blurs what is behind.
    blur: bool,
}

fn chat(
    count: usize,
    content: impl Fn(usize) -> Content,
    cx: &mut TestAppContext,
) -> (
    Browsing,
    Rc<RefCell<Chat>>,
    Entity<Stage>,
    &mut VisualTestContext,
) {
    let browsing = Browsing::default();
    let browser = browsing.clone();
    let pages = cx.update(|cx| {
        Pool::init(Rc::new(browser), cx);
        (0..count)
            .map(|at| WebPage::new(Source::App(content(at)), cx))
            .collect()
    });
    let chat = Rc::new(RefCell::new(Chat {
        pages,
        scroll: ScrollHandle::new(),
        dialog: false,
        blur: false,
    }));
    let drawn = chat.clone();
    let (view, cx) = stage(cx, move |window, cx| {
        let chat = drawn.borrow();
        let over = chat
            .dialog
            .then(|| kit::dialog("over", "Over it").draw(window, cx));
        let pages = chat.pages.iter().map(|page| {
            let page = web_view(page).rounded(px(8.));
            div().flex_none().h(px(200.)).child(page)
        });
        div()
            .size_full()
            .child(button("before", "Before"))
            .child(
                div()
                    .id("chat")
                    .h(px(600.))
                    .overflow_y_scroll()
                    .track_scroll(&chat.scroll)
                    .flex()
                    .flex_col()
                    .children(pages),
            )
            .child(button("after", "After"))
            .children(over)
            .child(over_all(chat.blur))
            .into_any_element()
    });
    (browsing, chat, view, cx)
}

/// What lies over all of it, and `blurs` what is behind.
fn over_all(blurs: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            if blurs {
                let tint = black().opacity(0.4);
                window.paint_backdrop_blur(bounds, Corners::default(), px(4.), tint);
            }
            look_behind(window, cx);
        },
    )
    .absolute()
    .inset_0()
}

fn visual(at: usize) -> Content {
    Content::Visual {
        source: format!("visual {at}"),
    }
}

/// Changes what the chat shows and draws it.
fn change(
    chat: &Rc<RefCell<Chat>>,
    view: &Entity<Stage>,
    cx: &mut VisualTestContext,
    change: impl FnOnce(&mut Chat),
) {
    change(&mut chat.borrow_mut());
    view.update(cx, |_, cx: &mut Context<Stage>| cx.notify());
    settle(cx);
}

/// Shows the `at`th page at the top.
fn scroll_to(
    at: usize,
    chat: &Rc<RefCell<Chat>>,
    view: &Entity<Stage>,
    cx: &mut VisualTestContext,
) {
    change(chat, view, cx, |chat| {
        chat.scroll.set_offset(point(px(0.), px(-200. * at as f32)));
    });
}

fn phase(page: &Entity<WebPage>, cx: &mut VisualTestContext) -> Phase {
    page.read_with(cx, |page, _| page.phase().clone())
}

#[gpui_kit::test]
fn a_page_opens_once_it_stays_on_screen(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    // Three of them fit, and the rest open nothing.
    assert_eq!(browsing.count(), 3);
    let first = browsing.of("visual 0");
    first.load(cx);
    let shown = first.heard("show");
    assert_eq!(shown.len(), 1);
    let page = json!({ "kind": "visual", "source": "visual 0", "height": null });
    assert_eq!(shown[0]["page"], page);
    assert_eq!(shown[0]["look"]["mode"], "dark");
    let page = chat.borrow().pages[0].clone();
    assert_eq!(phase(&page, cx), Phase::Shown);
    first.say(Told::Said(json!({ "type": "height", "height": 321.5 })), cx);
    assert_eq!(page.read_with(cx, |page, _| page.height()), px(321.5));
    // One scrolled past opens nothing either.
    for at in 1..12 {
        chat.borrow()
            .scroll
            .set_offset(point(px(0.), px(-200. * at as f32)));
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.executor().advance_clock(SETTLE / 4);
    }
    assert_eq!(browsing.count(), 3);
    settle(cx);
    // Two of the three take the views of pages out of sight, all but the last of which they can.
    assert_eq!(browsing.count(), 4);
    for at in 11..14 {
        browsing.of(&format!("visual {at}"));
    }
}

#[gpui_kit::test]
fn a_page_that_lies_still_waits_for_nothing(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    let opened = browsing.count();
    // It came with one movement, as a chat that opens there, and no scroll follows.
    chat.borrow().scroll.set_offset(point(px(0.), px(-1200.)));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let opens = |cx: &mut VisualTestContext| phase(&chat.borrow().pages[7], cx) != Phase::Closed;
    assert!(!opens(cx) && browsing.count() == opened);
    cx.executor().advance_clock(SETTLE / 3);
    cx.run_until_parked();
    assert!(opens(cx));
}

#[gpui_kit::test]
fn a_view_waits_for_the_page_that_opens_next(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(0, visual, cx);
    cx.update(|window, cx| wait_in(Some(window.window_handle()), cx));
    cx.executor().advance_clock(SETTLED / 2);
    settle_briefly(cx);
    assert_eq!(browsing.count(), 0, "the window has not settled");
    cx.executor().advance_clock(SETTLED);
    settle_briefly(cx);
    let waits = |browsing: &Browsing| {
        let views = browsing.0.borrow();
        let waiting = views
            .iter()
            .filter(|view| view.rests.get() && !view.closed.get());
        waiting.count()
    };
    assert_eq!((browsing.count(), waits(&browsing)), (1, 1));
    // The first page has it at once, and another takes its place once that one stands.
    let page = cx.update(|_, cx| WebPage::new(Source::App(visual(0)), cx));
    change(&chat, &view, cx, |chat| chat.pages.push(page));
    browsing.load(cx);
    assert_eq!((browsing.count(), waits(&browsing)), (1, 0));
    cx.executor().advance_clock(SETTLED);
    settle_briefly(cx);
    assert_eq!((browsing.count(), waits(&browsing)), (2, 1));
    // One whose browser ends is no page's.
    let gone = browsing.0.borrow()[1].clone();
    gone.say(Told::Ended, cx);
    assert!(gone.closed.get());
    // However long nothing opens, one waits, until nobody sees the window.
    let page = cx.update(|_, cx| WebPage::new(Source::App(visual(1)), cx));
    change(&chat, &view, cx, |chat| chat.pages.push(page));
    change(&chat, &view, cx, |chat| chat.pages.clear());
    cx.executor().advance_clock(Duration::from_secs(200));
    settle(cx);
    assert_eq!(waits(&browsing), 1);
    // One that is soon seen again finds it there, and one nobody sees for long gives it back.
    cx.update(|_, cx| wait_in(None, cx));
    cx.executor().advance_clock(Duration::from_secs(50));
    settle(cx);
    assert_eq!(waits(&browsing), 1);
    cx.update(|window, cx| wait_in(Some(window.window_handle()), cx));
    cx.executor().advance_clock(Duration::from_secs(50));
    settle(cx);
    assert_eq!(waits(&browsing), 1);
    cx.update(|_, cx| wait_in(None, cx));
    cx.executor().advance_clock(Duration::from_secs(61));
    settle(cx);
    assert_eq!(waits(&browsing), 0);
}

/// Lets what is due come, without the time `settle` takes.
fn settle_briefly(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_page_gets_ready_beside_the_view(cx: &mut TestAppContext) {
    let video = |at: usize| match at {
        9 => Content::Video {
            name: "A video".into(),
            url: "http://studio-file.localhost/run/0/tool".into(),
            time: 0.,
            ended: false,
        },
        at => visual(at),
    };
    let (browsing, chat, view, cx) = chat(20, video, cx);
    browsing.load(cx);
    let page = chat.borrow().pages[9].clone();
    let get_ready = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let room = size(px(640.), px(360.));
            page.update(cx, |page, cx| {
                page.get_ready(room, gpui_kit::black(), window, cx)
            })
        })
    };
    assert!(get_ready(cx));
    let video = browsing.of("A video");
    let scale = cx.update(|window, _| window.scale_factor());
    let room = [640., 360.].map(|side| (side * scale) as i32);
    assert_eq!(video.room.get(), Some((room[0], room[1])));
    // Pictured once it has drawn, it rests, and is awake from the frame that brings it on screen.
    video.load(cx);
    assert!(!video.visible.get());
    assert_eq!(phase(&page, cx), Phase::Shown);
    let opened = browsing.count();
    scroll_to(8, &chat, &view, cx);
    assert!(video.visible.get() && video.shows() == "A video");
    assert_eq!(video.heard("show").len(), 1);
    assert!(browsing.count() <= opened + 1);
    // On screen it is no longer one beside the view.
    assert!(!get_ready(cx));
}

#[gpui_kit::test]
fn what_the_reader_worked_in_leaves_less_room_beside_the_view(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    let room = |cx: &mut VisualTestContext| cx.update(|_, cx| has_room_for(cx));
    browsing.load(cx);
    assert_eq!(room(cx), KEPT);
    for (at, left) in [(0, KEPT), (3, KEPT - 1), (6, KEPT - 2)] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
        browsing.of(&format!("visual {at}")).say(Told::Touched, cx);
        assert_eq!(room(cx), left, "at {at}");
    }
    scroll_to(9, &chat, &view, cx);
    assert_eq!(room(cx), KEPT - 3);
}

#[gpui_kit::test]
fn a_press_on_what_stands_for_a_page_is_the_pages(cx: &mut TestAppContext) {
    let video = |at: usize| match at {
        0 => Content::Video {
            name: "A video".into(),
            url: "http://studio-file.localhost/run/0/tool".into(),
            time: 0.,
            ended: false,
        },
        at => visual(at),
    };
    let (browsing, chat, view, cx) = chat(20, video, cx);
    let origin = chat.borrow().pages[0].read_with(cx, |page, _| page.lies.get().origin);
    let press = |down: f32, cx: &mut VisualTestContext| {
        cx.simulate_click(origin + point(px(30.), px(down)), Modifiers::default());
        cx.run_until_parked();
    };
    // The visual below the video shows nothing to press yet.
    press(250., cx);
    // Whoever presses a video that still comes asks it to play.
    press(150., cx);
    let first = browsing.of("A video");
    assert_eq!(first.pressed.get(), None, "it is not there yet");
    browsing.load(cx);
    assert_eq!(first.pressed.take(), Some(point(px(30.), px(150.))));
    let below = browsing.of("visual 1");
    assert_eq!(below.pressed.get(), None);
    // Once they show, what is pressed goes to them by itself.
    press(150., cx);
    assert_eq!(first.pressed.get(), None);
    // Their pictures stand for both where they come back, and pass a press on.
    for at in [3, 6, 9, 12] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
    }
    chat.borrow().scroll.set_offset(point(px(0.), px(0.)));
    view.update(cx, |_, cx| cx.notify());
    settle_briefly(cx);
    let page = chat.borrow().pages[1].clone();
    assert_eq!(phase(&page, cx), Phase::Closed, "it has only its picture");
    press(250., cx);
    assert_eq!(
        phase(&page, cx),
        Phase::Opening,
        "a press waits for nothing"
    );
    browsing.load(cx);
    let again = browsing.of("visual 1");
    assert_eq!(again.pressed.take(), Some(point(px(30.), px(50.))));
    // One that comes long after the press leaves it.
    for at in [3, 6, 9, 12, 0] {
        scroll_to(at, &chat, &view, cx);
        if at > 0 {
            browsing.load(cx);
        }
    }
    press(250., cx);
    cx.executor().advance_clock(Duration::from_secs(6));
    browsing.load(cx);
    assert_eq!(browsing.of("visual 1").pressed.get(), None);
}

/// A video that still comes, above visuals, and its reader's press on it.
struct Pressed<'a> {
    browsing: Browsing,
    chat: Rc<RefCell<Chat>>,
    view: Entity<Stage>,
    cx: &'a mut VisualTestContext,
}

impl Pressed<'_> {
    fn page(&self) -> Entity<WebPage> {
        self.chat.borrow().pages[0].clone()
    }

    /// Whether the page of the video has the keyboard.
    fn has_keyboard(&mut self) -> bool {
        let page = self.page();
        self.cx
            .update(|window, cx| page.read(cx).has_focus(window, cx))
    }

    /// The video is there: whether it was pressed, and whether it was told to play.
    fn comes(&mut self) -> (bool, bool) {
        let video = self.browsing.of("A video");
        video.load(self.cx);
        settle(self.cx);
        (
            video.pressed.take().is_some(),
            !video.heard("playing").is_empty(),
        )
    }
}

fn pressed(cx: &mut TestAppContext) -> Pressed<'_> {
    let content = |at: usize| match at {
        0 => Content::Video {
            name: "A video".into(),
            url: "http://studio-file.localhost/run/0/tool".into(),
            time: 0.,
            ended: false,
        },
        at => visual(at),
    };
    let (browsing, chat, view, cx) = chat(20, content, cx);
    let origin = chat.borrow().pages[0].read_with(cx, |page, _| page.lies.get().origin);
    cx.simulate_click(origin + point(px(30.), px(60.)), Modifiers::default());
    settle_briefly(cx);
    Pressed {
        browsing,
        chat,
        view,
        cx,
    }
}

#[gpui_kit::test]
fn the_keyboard_goes_with_a_press_and_not_once_the_page_comes(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    assert!(video.has_keyboard(), "as a press on a page moves it");
    // A look elsewhere and a turn of the wheel leave the press what it is.
    video
        .cx
        .simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::default());
    let (chat, view) = (video.chat.clone(), video.view.clone());
    change(&chat, &view, video.cx, |chat| {
        chat.scroll.set_offset(point(px(0.), px(-40.)));
    });
    assert_eq!(video.comes(), (true, false));
    assert!(video.has_keyboard());
}

#[gpui_kit::test]
fn a_press_elsewhere_keeps_the_keyboard_and_the_video_plays(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    crate::testing::click("before", video.cx);
    assert!(!video.has_keyboard());
    // A press on its page would bring the keyboard along.
    assert_eq!(video.comes(), (false, true));
    assert!(!video.has_keyboard());
}

#[gpui_kit::test]
fn a_press_where_nothing_takes_the_keyboard_counts_as_well(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    let nowhere = point(px(400.), px(690.));
    video.cx.simulate_click(nowhere, Modifiers::default());
    assert_eq!(video.comes(), (false, true));
}

#[gpui_kit::test]
fn a_key_that_leads_on_keeps_the_keyboard_and_the_video_plays(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    keys("tab", video.cx);
    let next = video.chat.borrow().pages[1].clone();
    let led =
        |cx: &mut VisualTestContext| cx.update(|window, cx| next.read(cx).has_focus(window, cx));
    assert!(led(video.cx), "Tab goes on to the page below");
    assert_eq!(video.comes(), (false, true));
    assert!(led(video.cx));
}

#[gpui_kit::test]
fn what_takes_the_keyboard_by_itself_keeps_it(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    let elsewhere = video.cx.update(|window, cx| {
        let elsewhere = cx.focus_handle();
        elsewhere.focus(window, cx);
        elsewhere
    });
    assert_eq!(video.comes(), (false, true));
    let kept = video.cx.update(|window, _| elsewhere.is_focused(window));
    assert!(kept || !video.has_keyboard());
}

#[gpui_kit::test]
fn a_dialog_over_it_ends_the_press(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    let (chat, view) = (video.chat.clone(), video.view.clone());
    change(&chat, &view, video.cx, |chat| chat.dialog = true);
    assert_eq!(video.comes(), (false, false));
    assert!(!video.has_keyboard(), "the dialog keeps it");
    // Nor does it play as the dialog closes, long after.
    change(&chat, &view, video.cx, |chat| chat.dialog = false);
    assert_eq!(video.comes(), (false, false));
}

/// A window with a dialog open, which goes away with it, as Ctrl R has it, or stays.
fn window_with_a_dialog(goes: bool, cx: &mut TestAppContext) {
    let (_, chat, view, cx) = chat(1, visual, cx);
    change(&chat, &view, cx, |chat| chat.dialog = true);
    if goes {
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_dialog_whose_window_is_gone_keeps_no_press(cx: &mut TestAppContext) {
    window_with_a_dialog(true, cx);
    assert_eq!(pressed(cx).comes(), (true, false));
}

#[gpui_kit::test]
fn a_dialog_of_another_window_keeps_no_press(cx: &mut TestAppContext) {
    window_with_a_dialog(false, cx);
    assert_eq!(pressed(cx).comes(), (true, false));
}

#[gpui_kit::test]
fn another_place_ends_the_press(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    let (chat, view) = (video.chat.clone(), video.view.clone());
    let page = video.page();
    change(&chat, &view, video.cx, |chat| {
        chat.pages.remove(0);
    });
    let shown = video.browsing.of("A video");
    shown.load(video.cx);
    change(&chat, &view, video.cx, |chat| chat.pages.insert(0, page));
    assert_eq!(video.comes(), (false, false));
}

#[gpui_kit::test]
fn a_window_that_hides_in_the_tray_ends_the_press(cx: &mut TestAppContext) {
    let mut video = pressed(cx);
    video.cx.update(|_, cx| wait_in(None, cx));
    assert_eq!(video.comes(), (false, false));
}

#[gpui_kit::test]
fn a_page_left_for_something_else_is_not_pressed_late(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    browsing.load(cx);
    for at in [3, 6, 9, 12] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
    }
    let press_still = |cx: &mut VisualTestContext| {
        chat.borrow().scroll.set_offset(point(px(0.), px(0.)));
        view.update(cx, |_, cx| cx.notify());
        settle_briefly(cx);
        let page = chat.borrow().pages[0].clone();
        assert_eq!(phase(&page, cx), Phase::Closed, "it has only its picture");
        let origin = page.read_with(cx, |page, _| page.lies.get().origin);
        cx.simulate_click(origin + point(px(30.), px(60.)), Modifiers::default());
        settle_briefly(cx);
        page
    };
    let page = press_still(cx);
    crate::testing::click("before", cx);
    let shown = browsing.of("visual 0");
    shown.load(cx);
    assert_eq!(shown.pressed.take(), None, "it does nothing by itself");
    assert_eq!(phase(&page, cx), Phase::Shown);
    let in_page = cx.update(|window, cx| page.read(cx).has_focus(window, cx));
    assert!(!in_page);
}

#[gpui_kit::test]
fn few_pages_stay_live_out_of_sight(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    let page = |at: usize| chat.borrow().pages[at].clone();
    browsing.load(cx);
    // The reader works in the second one.
    let (first, second) = (browsing.of("visual 0"), browsing.of("visual 1"));
    second.say(Told::Touched, cx);
    for at in [3, 6, 9, 12] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
        assert_eq!(cx.update(|_, cx| Pool::live(cx)), 4, "at {at}");
    }
    // The one worked in stayed, asleep, and the others rest as stills.
    assert!(second.serves() && !second.visible.get());
    assert_eq!(second.shows(), "visual 1");
    assert_eq!(phase(&page(0), cx), Phase::Closed);
    assert!(page(0).read_with(cx, |page, _| page.still().is_some()));
    // Its view went on to another, so that few had to open.
    assert!(!first.serves() || first.shows() != "visual 0");
    assert_eq!(browsing.count(), 4);
    // Back at the top, it is awake at once and the first opens again over its still.
    scroll_to(0, &chat, &view, cx);
    assert!(second.visible.get() && second.shows() == "visual 1");
    assert_eq!(phase(&page(1), cx), Phase::Shown);
    assert_eq!(phase(&page(0), cx), Phase::Opening);
    assert!(page(0).read_with(cx, |page, _| page.still().is_some()));
    assert_eq!(browsing.count(), 4);
    browsing.load(cx);
    assert!(page(0).read_with(cx, |page, _| page.still().is_none()));
}

#[gpui_kit::test]
fn pages_worked_in_keep_their_views_longest(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    for at in [0, 3, 6, 9, 12] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
        for shown in at..at + 3 {
            browsing
                .of(&format!("visual {shown}"))
                .say(Told::Touched, cx);
        }
        let live = cx.update(|_, cx| Pool::live(cx));
        assert_eq!(live, 3 + KEPT.min(at), "at {at}");
    }
    // None was taken from them, but past those kept the first ones went.
    let live = |at: usize| chat.borrow().pages[at].read_with(cx, |page, _| page.is_live());
    let lives: Vec<usize> = (0..20).filter(|at| live(*at)).collect();
    assert_eq!(lives, [8, 9, 10, 11, 12, 13, 14]);
}

#[gpui_kit::test]
fn a_view_shows_its_page_until_it_was_pictured(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    browsing.load(cx);
    let first = browsing.of("visual 0");
    first.slow.set(true);
    for at in [3, 6] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
        assert_eq!(first.shows(), "visual 0", "it is not pictured yet");
    }
    let taken = first.taking.take().expect("a picture was asked for");
    taken(None);
    settle(cx);
    scroll_to(9, &chat, &view, cx);
    assert_ne!(first.shows(), "visual 0");
}

#[gpui_kit::test]
fn a_page_nothing_draws_any_more_goes_to_rest(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(2, visual, cx);
    browsing.load(cx);
    let first = browsing.of("visual 0");
    let page = chat.borrow().pages[0].clone();
    // Its chat drops it from what it lays out, as a long one does, or shows another chat.
    change(&chat, &view, cx, |chat| {
        chat.pages.remove(0);
    });
    assert!(!page.read_with(cx, |page, _| page.is_on_screen()));
    assert!(!first.visible.get());
    change(&chat, &view, cx, |chat| chat.pages.insert(0, page.clone()));
    assert!(first.visible.get());
    // Without anything that holds it, its view waits for another page, and goes when none comes.
    change(&chat, &view, cx, |chat| chat.pages.clear());
    drop(page);
    settle(cx);
    assert!(
        browsing
            .0
            .borrow()
            .iter()
            .all(|view| view.rests.get() && !view.visible.get())
    );
    cx.executor().advance_clock(Duration::from_secs(61));
    settle(cx);
    assert!(browsing.0.borrow().iter().all(|view| view.closed.get()));
}

#[gpui_kit::test]
fn a_still_stands_behind_what_blurs(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(2, visual, cx);
    browsing.of("visual 0").load(cx);
    let covered = |at: usize, cx: &mut VisualTestContext| {
        let page = chat.borrow().pages[at].clone();
        page.read_with(cx, |page, _| page.still().is_some())
    };
    assert!(!covered(0, cx));
    change(&chat, &view, cx, |chat| chat.blur = true);
    assert!(covered(0, cx), "what blurs has a still of it");
    assert!(!covered(1, cx), "the second has nothing to show yet");
    // What shows only now is covered as well.
    browsing.of("visual 1").load(cx);
    assert!(covered(1, cx));
    change(&chat, &view, cx, |chat| chat.blur = false);
    assert!(!covered(0, cx) && !covered(1, cx));
    assert!(browsing.0.borrow().iter().all(|page| page.visible.get()));
}

#[gpui_kit::test]
fn another_look_reaches_the_open_pages(cx: &mut TestAppContext) {
    let (browsing, _, _, cx) = chat(1, visual, cx);
    let page = browsing.of("visual 0");
    page.load(cx);
    assert!(page.heard("look").is_empty());
    cx.update(|_, cx| look::set("chatText", 16, cx));
    settle(cx);
    let looks = page.heard("look");
    assert_eq!(looks.len(), 1);
    let appearance = looks[0]["look"]["appearance"].as_str().unwrap();
    let appearance: Value = serde_json::from_str(appearance).unwrap();
    assert_eq!(appearance["sizes"]["chat"], 16.);
}

/// A page made with the kit takes the window's own arrangement, whatever 1.x has no word for.
#[gpui_kit::test]
fn the_kit_is_told_how_the_window_is_arranged(cx: &mut TestAppContext) {
    let (browsing, _, _, cx) = chat(1, visual, cx);
    let page = browsing.of("visual 0");
    page.load(cx);
    let own = |look: &Value| look["look"]["own"].clone();
    let first = own(&page.heard("show")[0]);
    assert_eq!(first["values"]["--fs"], "13px");
    assert_eq!(first["values"]["--r3"], "12px");
    assert_eq!(first["pixels"], false);
    assert_eq!(first["lines"], "soft");
    // Every value a sheet of the kit names is told, but those a page works out itself (kitVariables in
    // src/lib/kit.ts) and those of the sheet that draws in pixels.
    let sheets = [
        include_str!("../../../src/lib/kit/kit.css"),
        include_str!("../../../src/lib/kit/pixels.css"),
    ];
    for used in sheets
        .iter()
        .flat_map(|sheet| sheet.split("var(--k-").skip(1))
    {
        let name = used.split([')', ',']).next().unwrap();
        let made = [
            "ui", "mono", "tracking", "breath", "edge", "edge-lit", "raised", "p",
        ];
        let shape = name.starts_with("notch-") || name.starts_with("round-") || name == "circle";
        if !shape && !made.contains(&name) {
            let told = &first["values"][format!("--{name}")];
            assert!(told.is_string(), "nothing says --{name}");
        }
    }
    cx.update(|_, cx| look::set("side.width", 300, cx));
    settle(cx);
    assert!(page.heard("look").is_empty(), "no page shows the sidebar");
    cx.update(|_, cx| look::set("game", 1, cx));
    settle(cx);
    let looks = page.heard("look");
    let pixels = own(looks.last().unwrap());
    assert_eq!(pixels["pixels"], true);
    assert_eq!(pixels["values"]["--r3"], "var(--p)");
}

#[gpui_kit::test]
fn a_visual_opens_again_as_high_as_it_was(cx: &mut TestAppContext) {
    let (browsing, chat, view, cx) = chat(20, visual, cx);
    browsing.load(cx);
    let first = browsing.of("visual 0");
    first.say(Told::Said(json!({ "type": "height", "height": 180. })), cx);
    for at in [3, 6, 9, 12] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
    }
    scroll_to(0, &chat, &view, cx);
    let page = chat.borrow().pages[0].clone();
    assert_eq!(page.read_with(cx, |page, _| page.height()), px(180.));
    browsing.load(cx);
    let again = browsing.of("visual 0");
    assert_eq!(again.heard("show")[0]["page"]["height"], 180.);
}

#[gpui_kit::test]
fn a_model_opens_again_where_its_animation_was(cx: &mut TestAppContext) {
    let model = |at: usize| match at {
        0 => Content::Model {
            name: "A model".into(),
            format: "glb".into(),
            url: "http://studio-file.localhost/run/0/tool".into(),
            lighting: "studio".into(),
            chat: true,
            left: Left::default(),
        },
        at => visual(at),
    };
    let (browsing, chat, view, cx) = chat(20, model, cx);
    let shown = browsing.of("A model");
    browsing.load(cx);
    assert!(shown.heard("leaves").is_empty());
    let camera = json!({ "position": [1., 2., 3.], "target": [0., 0., 0.] });
    let shows = |from: usize, cx: &mut VisualTestContext| {
        for at in [from + 3, from + 6, from + 9, from + 12] {
            scroll_to(at, &chat, &view, cx);
            browsing.load(cx);
        }
        scroll_to(0, &chat, &view, cx);
        let again = browsing.of("A model");
        again.load(cx);
        again.heard("show")[0]["page"].clone()
    };
    // It says where it is as it goes out of sight, before another page takes its view.
    shown.slow.set(true);
    scroll_to(3, &chat, &view, cx);
    assert_eq!(shown.heard("leaves").len(), 1);
    let left = json!({ "type": "left", "camera": camera, "time": 2.5 });
    shown.say(Told::Said(left), cx);
    shown.slow.set(false);
    shown.taking.take().expect("a picture was asked for")(None);
    settle(cx);
    let page = shows(0, cx);
    assert_eq!(page["time"], 2.5);
    assert_eq!(page["camera"], camera);
    // Another animation begins at its start.
    let own = chat.borrow().pages[0].clone();
    own.update(cx, |page, _| {
        page.change(&json!({ "type": "clip", "clip": 1 }));
    });
    let page = shows(0, cx);
    assert_eq!(page["clip"], 1);
    assert_eq!(page["time"], Value::Null);
}

#[gpui_kit::test]
fn a_screen_goes_on_out_of_sight(cx: &mut TestAppContext) {
    let content = |at: usize| match at {
        0 => Content::Screen {
            source: "A screen".into(),
            screen: Named {
                id: "id".into(),
                title: "A screen".into(),
            },
            values: json!({}),
            shell: "bash".into(),
        },
        at => visual(at),
    };
    let (browsing, chat, view, cx) = chat(20, content, cx);
    browsing.load(cx);
    let screen = browsing.of("A screen");
    for at in [3, 6, 9, 12, 15] {
        scroll_to(at, &chat, &view, cx);
        browsing.load(cx);
    }
    // Its page keeps what it did, though nobody sees it.
    assert!(screen.serves() && !screen.visible.get());
    assert_eq!(screen.shows(), "A screen");
}

#[gpui_kit::test]
fn a_page_whose_browser_ends_opens_again_once(cx: &mut TestAppContext) {
    let (browsing, chat, _, cx) = chat(1, visual, cx);
    browsing.of("visual 0").load(cx);
    browsing.of("visual 0").say(Told::Ended, cx);
    assert_eq!(browsing.count(), 2);
    browsing.of("visual 0").load(cx);
    let page = chat.borrow().pages[0].clone();
    assert_eq!(phase(&page, cx), Phase::Shown);
    // Again so soon, something is wrong with it.
    browsing.of("visual 0").say(Told::Ended, cx);
    assert_eq!(browsing.count(), 2);
    assert!(matches!(phase(&page, cx), Phase::Failed(_)));
    cx.update(|window, cx| page.update(cx, |page, cx| page.reload(window, cx)));
    settle(cx);
    assert_eq!(browsing.count(), 3);
    // Much later it may.
    browsing.of("visual 0").load(cx);
    cx.executor().advance_clock(Duration::from_secs(60));
    browsing.of("visual 0").say(Told::Ended, cx);
    assert_eq!(browsing.count(), 4);
}

#[gpui_kit::test]
fn a_player_goes_on_out_of_sight(cx: &mut TestAppContext) {
    let video = |at: usize| match at {
        0 => Content::Video {
            name: "A video".into(),
            url: "http://studio-file.localhost/run/0/tool".into(),
            time: 0.,
            ended: false,
        },
        at => visual(at),
    };
    let (browsing, chat, view, cx) = chat(20, video, cx);
    let player = browsing.of("A video");
    player.load(cx);
    let media = |playing: bool, time: f64| {
        let ended = !playing;
        Told::Said(json!({ "type": "media", "playing": playing, "time": time, "ended": ended }))
    };
    player.say(media(true, 1.5), cx);
    for at in [3, 6, 9, 12, 15] {
        scroll_to(at, &chat, &view, cx);
    }
    assert!(player.visible.get() && player.shows() == "A video");
    // Once it ends it rests like any other, and opens where it was, to begin again at a press.
    player.say(media(false, 42.), cx);
    for at in [12, 9] {
        scroll_to(at, &chat, &view, cx);
    }
    assert!(!player.serves() || player.shows() != "A video");
    scroll_to(0, &chat, &view, cx);
    let again = browsing.of("A video");
    again.load(cx);
    let page = again.heard("show")[0]["page"].clone();
    assert_eq!((&page["time"], &page["ended"]), (&json!(42.), &json!(true)));
}

#[gpui_kit::test]
fn tab_goes_through_a_page(cx: &mut TestAppContext) {
    let (browsing, chat, _, cx) = chat(1, visual, cx);
    browsing.of("visual 0").load(cx);
    let page = chat.borrow().pages[0].clone();
    let in_page = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let view = page.read(cx).view().unwrap();
            view.focus_handle(cx).is_focused(window)
        })
    };
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("before"));
    keys("tab", cx);
    assert!(in_page(cx));
    assert_eq!(browsing.of("visual 0").entered.take(), Some(false));
    browsing
        .of("visual 0")
        .say(Told::LeftByTab { back: false }, cx);
    assert_eq!(focused(cx).as_deref(), Some("after"));
    cx.simulate_modifiers_change(Modifiers::shift());
    keys("shift-tab", cx);
    assert!(in_page(cx));
    assert_eq!(browsing.of("visual 0").entered.take(), Some(true));
    browsing
        .of("visual 0")
        .say(Told::LeftByTab { back: true }, cx);
    assert_eq!(focused(cx).as_deref(), Some("before"));
    assert!(!in_page(cx));
}

#[gpui_kit::test]
fn a_system_without_web_views_says_so(cx: &mut TestAppContext) {
    struct Nothing;
    impl Browser for Nothing {
        fn open(&self, _: Opening, _: &mut Window, _: &mut App) -> anyhow::Result<Rc<dyn Live>> {
            anyhow::bail!("This build holds no web content.")
        }
    }
    let page = cx.update(|cx| {
        Pool::init(Rc::new(Nothing), cx);
        WebPage::new(Source::App(visual(0)), cx)
    });
    let shown = page.clone();
    let (_, cx) = stage(cx, move |_, _| {
        let page = web_view(&shown).named("Sales visualization");
        page.into_any_element()
    });
    let failed = Phase::Failed("This build holds no web content.".into());
    assert_eq!(phase(&page, cx), failed);
    keys("tab", cx);
    let read = reads(cx);
    for says in [
        "Iframe Sales visualization",
        "Alert",
        "Label This build holds no web content.",
    ] {
        assert!(read.iter().any(|line| line == says), "{says} in {read:?}");
    }
}

#[gpui_kit::test]
fn the_keyboard_goes_past_the_page_of_a_sound(cx: &mut TestAppContext) {
    let sound = |_| Content::Audio {
        name: "A sound".into(),
        url: "http://studio-file.localhost/run/0/tool".into(),
        time: 0.,
        ended: false,
    };
    let (_, _, _, cx) = chat(1, sound, cx);
    keys("tab tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("after"));
}
