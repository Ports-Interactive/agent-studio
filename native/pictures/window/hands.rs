//! What hands do on a Mac with pages in a window, and what comes of it in the page itself, which is asked in its own
//! frame: two fingers over a touchpad, the pointer over a menu that lies over a page, presses on a video, fields
//! written in, and pages that come and go.
use crate::{
    scenes::web::{RUN, TOOL},
    window::{Part, Stage},
};
use agent_studio_native::{
    look::HasLook,
    model::Model,
    web::{Content, Phase, Site, Source, WebPage, web_view},
};
use anyhow::{Context as _, Result, bail, ensure};
use block2::RcBlock;
use futures::channel::oneshot;
use gpui_kit::{
    Action as _, AnyView, App, AppContext as _, AsyncApp, Context, Entity, IntoElement,
    ParentElement, Render, ScrollHandle, Styled, Task, Window,
    base::input::{Redo, Undo},
    div, point,
    prelude::*,
    px,
};
use objc2::{msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::NSView;
use objc2_foundation::{NSArray, NSError, NSString};
use objc2_web_kit::{WKContentWorld, WKFrameInfo, WKWebView};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

const WINDOW: [f32; 2] = [900., 720.];
/// Where the pages lie, and how high the words between them are.
const PAGE: f32 = 260.;
const WORDS: f32 = 60.;
/// The middle of the first page and of the second, while nothing is scrolled.
const STILL: [f32; 2] = [450., WORDS + PAGE / 2.];
const SCROLLS: [f32; 2] = [450., 2. * WORDS + 1.5 * PAGE];
/// How long what a page is to come to may take.
const COMES: Duration = Duration::from_secs(10);
/// What a page writes down of what it hears.
const HEARS: &str = "<script>window.heard=[];for(const type of ['pointerenter','pointerleave','pointermove',\
    'mouseenter','mouseleave','wheel','pointerdown','click'])document.documentElement.addEventListener(type,\
    (event)=>heard.push(type),{passive:true});</script>";

struct Hands {
    pages: Vec<Entity<WebPage>>,
    scroll: ScrollHandle,
    menu: bool,
}

impl Render for Hands {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let words = |high: f32| {
            div()
                .flex_none()
                .h(px(high))
                .child("What lies between them.")
        };
        let mut rows = Vec::new();
        for page in &self.pages {
            rows.push(words(WORDS));
            rows.push(
                div()
                    .flex_none()
                    .h(px(PAGE))
                    .px(px(40.))
                    .child(web_view(page).rounded(look.radius_xl)),
            );
        }
        rows.push(words(4000.));
        let chat = div()
            .id("hands")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .children(rows);
        div()
            .relative()
            .size_full()
            .bg(look.bg)
            .text_color(look.text_muted)
            .child(chat)
            .when(self.menu, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(300.))
                        .top(px(WORDS + 40.))
                        .size(px(180.))
                        .occlude()
                        .rounded(look.radius_xl)
                        .bg(look.border)
                        .child("A menu"),
                )
            })
    }
}

/// A window with the scene, and what it shows.
struct Shown {
    stage: Stage,
    hands: Entity<Hands>,
    /// When a part of a stroke last went anywhere.
    went: Cell<Instant>,
}

impl Shown {
    async fn of(contents: Vec<Content>, scale: f32, cx: &mut AsyncApp) -> Result<Self> {
        let pages = contents.into_iter().map(Source::App);
        Self::with(pages.collect(), scale, cx).await
    }

    async fn with(pages: Vec<Source>, scale: f32, cx: &mut AsyncApp) -> Result<Self> {
        let made = Rc::new(RefCell::new(None));
        let keeps = made.clone();
        let view = move |_: &mut Window, cx: &mut App| -> AnyView {
            let view = cx.new(|cx| Hands {
                pages: pages
                    .into_iter()
                    .map(|page| WebPage::new(page, cx))
                    .collect(),
                scroll: ScrollHandle::new(),
                menu: false,
            });
            *keeps.borrow_mut() = Some(view.clone());
            view.into()
        };
        let stage = Stage::over(view, WINDOW, scale, cx).await?;
        let hands = made.borrow().clone().context("the window is not open")?;
        let went = Cell::new(Instant::now());
        let shown = Self { stage, hands, went };
        shown.ready(cx).await?;
        Ok(shown)
    }

    /// Waits until every page shows.
    async fn ready(&self, cx: &mut AsyncApp) -> Result<Duration> {
        let hands = self.hands.clone();
        let are_shown = move |_: &mut Window, cx: &mut App| {
            let mut pages = hands.read(cx).pages.iter();
            pages.all(|page| *page.read(cx).phase() == Phase::Shown)
        };
        self.stage.until("the pages", cx, are_shown).await
    }

    fn offset(&self, cx: &mut AsyncApp) -> f32 {
        cx.update(|cx| -self.hands.read(cx).scroll.offset().y.as_f32())
    }

    fn change(&self, cx: &mut AsyncApp, change: impl FnOnce(&mut Hands, &mut Context<Hands>)) {
        cx.update(|cx| {
            self.hands.update(cx, |hands, cx| {
                change(hands, cx);
                cx.notify();
            })
        });
    }

    /// Has others take the place of the pages so many milliseconds from now, the last closed first.
    fn after(
        &self,
        milliseconds: u64,
        cx: &mut AsyncApp,
        others: impl FnOnce(&mut App) -> Vec<Entity<WebPage>> + 'static,
    ) -> Task<()> {
        let hands = self.hands.clone();
        cx.spawn(async move |cx| {
            let waits = Duration::from_millis(milliseconds);
            cx.background_executor().timer(waits).await;
            cx.update(|cx| {
                let others = others(cx);
                hands.update(cx, |hands, cx| {
                    for page in std::mem::replace(&mut hands.pages, others)
                        .into_iter()
                        .rev()
                    {
                        page.update(cx, |page, cx| page.close(cx));
                    }
                    cx.notify();
                });
            });
        })
    }

    /// How far the page that scrolls went.
    async fn top(&self, cx: &AsyncApp) -> Result<f32> {
        let top = self.ask("Scrolls", "Math.round(scrollY)", cx).await?;
        Ok(top.parse()?)
    }

    /// Has the chat and its pages where they began, and forgets what those heard.
    async fn back(&self, cx: &mut AsyncApp) -> Result<()> {
        self.change(cx, |hands, _| {
            hands.scroll.set_offset(point(px(0.), px(0.)));
        });
        let begins = "scrollTo(0, 0); heard.length = 0";
        for title in ["Scrolls", "Still"] {
            self.ask(title, begins, cx).await?;
        }
        self.stage.rest(700, cx).await;
        Ok(())
    }

    /// What `script` comes to in the page whose title is `title`, and the view that page is in.
    async fn find(
        &self,
        title: &str,
        script: &str,
        cx: &AsyncApp,
    ) -> Result<(String, Retained<NSView>)> {
        for view in self.stage.web_views() {
            let Some(frame) = inner(&view).await else {
                continue;
            };
            let own = asked(&view, Some(&frame), "document.title", cx).await?;
            if own == title {
                return Ok((asked(&view, Some(&frame), script, cx).await?, view));
            }
        }
        bail!("no page is called {title}")
    }

    async fn ask(&self, title: &str, script: &str, cx: &AsyncApp) -> Result<String> {
        Ok(self.find(title, script, cx).await?.0)
    }

    /// Asks the page that shows a video, wherever that is now.
    async fn ask_own(&self, script: &str, cx: &AsyncApp) -> Result<String> {
        for view in self.stage.web_views() {
            let has = "document.querySelector('video') ? 'yes' : ''";
            if !asked(&view, None, has, cx).await?.is_empty() {
                return asked(&view, None, script, cx).await;
            }
        }
        bail!("no video plays here")
    }

    async fn stroke_at(&self, at: [f32; 2], by: f32, steps: [usize; 2], cx: &AsyncApp) -> f32 {
        self.stroke([at, at], by, steps, cx).await
    }

    /// Gives one part of a stroke, and answers how far that went.
    fn part(&self, at: [f32; 2], by: f32, part: Part) -> f32 {
        let went = self.stage.stroke(at, by, part);
        if went != 0. {
            self.went.set(Instant::now());
        }
        went
    }

    /// Moves two fingers `by` so far in `steps`, and has it go on by itself for `after` more, with the pointer at one
    /// place for the first half and at another from there on. Answers how far all of it went, once that is done.
    async fn stroke(
        &self,
        [first, at]: [[f32; 2]; 2],
        by: f32,
        [steps, after]: [usize; 2],
        cx: &AsyncApp,
    ) -> f32 {
        self.stage.point_at(first, cx).await;
        self.stage.rest(200, cx).await;
        let step = by / steps as f32;
        let mut went = self.part(first, step, Part::Begins);
        for now in 1..steps {
            self.stage.rest(16, cx).await;
            let at = if now < steps / 2 { first } else { at };
            went += self.part(at, step, Part::Goes);
        }
        self.stage.rest(16, cx).await;
        self.part(at, 0., Part::Ends);
        for now in 0..after {
            self.stage.rest(16, cx).await;
            let goes = step * 0.92_f32.powi(now as i32 + 1);
            let part = Part::GoesOn { first: now == 0 };
            went += self.part(at, goes, part);
        }
        if after > 0 {
            self.stage.rest(16, cx).await;
            self.part(at, 0., Part::Rests);
        }
        self.stage.rest(900, cx).await;
        went
    }
}

/// The frame a page of the chat's lies in.
async fn inner(view: &NSView) -> Option<Retained<WKFrameInfo>> {
    let (tells, told) = oneshot::channel();
    let tells = Cell::new(Some(tells));
    let then = RcBlock::new(move |node: *mut AnyObject| {
        // SAFETY: a node of WebKit's tree of frames, or none (_WKFrameTreeNode.h).
        let frame = unsafe { node.as_ref() }.and_then(|node| unsafe {
            let inside: Retained<NSArray<AnyObject>> = msg_send![node, childFrames];
            let first = inside.firstObject()?;
            msg_send![&*first, info]
        });
        if let Some(tells) = tells.take() {
            let _ = tells.send(frame);
        }
    });
    // SAFETY: WebKit's own, which no header names (WKWebViewPrivate.h).
    let () = unsafe { msg_send![view, _frames: &*then] };
    told.await.ok().flatten()
}

/// What `script` comes to in a frame, as text.
async fn asked(
    view: &NSView,
    frame: Option<&WKFrameInfo>,
    script: &str,
    cx: &AsyncApp,
) -> Result<String> {
    let (tells, told) = oneshot::channel::<Result<String, String>>();
    let tells = Cell::new(Some(tells));
    let then = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
        // SAFETY: what lives through the call, or none.
        let said = unsafe {
            match (value.as_ref(), error.as_ref()) {
                (_, Some(error)) => Err(error.localizedDescription().to_string()),
                (Some(value), _) => {
                    let text: Retained<NSString> = msg_send![value, description];
                    Ok(text.to_string())
                }
                _ => Ok(String::new()),
            }
        };
        if let Some(tells) = tells.take() {
            let _ = tells.send(said);
        }
    });
    // SAFETY: a live web view, by its name (on_mac.rs), asked on the main thread.
    unsafe {
        let view = &*std::ptr::from_ref(view).cast::<WKWebView>();
        let world = WKContentWorld::pageWorld(objc2::MainThreadMarker::new().context("elsewhere")?);
        view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &NSString::from_str(script),
            frame,
            &world,
            Some(&then),
        );
    }
    let waits = cx.background_executor().timer(Duration::from_secs(5));
    match futures::future::select(told, Box::pin(waits)).await {
        futures::future::Either::Left((said, _)) => said?.map_err(anyhow::Error::msg),
        _ => bail!("{script} has no answer"),
    }
}

fn artifact(title: &str, body: &str) -> Content {
    Content::Artifact {
        source: format!("<!doctype html><title>{title}</title>{HEARS}{body}"),
        visual: false,
        scroll: Vec::new(),
    }
}

/// What a page has to be scrolled for.
fn lines() -> String {
    (0..80).map(|line| format!("<p>Line {line}</p>")).collect()
}

fn two_pages() -> Vec<Content> {
    vec![
        artifact("Still", "<h3>One that cannot scroll</h3>"),
        artifact("Scrolls", &lines()),
    ]
}

pub async fn run(
    is_asked: impl Fn(&str) -> bool,
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    if is_asked("strokes") {
        two_fingers_scroll(say, scale, cx).await?;
    }
    if is_asked("covered") {
        a_menu_covers_a_page(say, folder, scale, cx).await?;
    }
    if is_asked("films") {
        a_video_answers_a_press(say, scale, cx).await?;
    }
    if is_asked("fields") {
        each_page_takes_back_its_own(say, scale, cx).await?;
    }
    if is_asked("many") {
        many_come_and_go(say, scale, cx).await?;
    }
    if is_asked("saves") {
        a_site_saves_files(say, scale, cx).await?;
    }
    Ok(())
}

/// A stroke is the chat's or a page's from its beginning to its end.
async fn two_fingers_scroll(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    let shown = Shown::of(two_pages(), scale, cx).await?;
    let stage = &shown.stage;
    for at in [STILL, SCROLLS] {
        stage.point_at(at, cx).await;
    }
    stage.rest(300, cx).await;

    let went = shown.stroke_at(STILL, 120., [10, 30], cx).await;
    let wheels = "heard.filter((type) => type === 'wheel').length";
    let (chat, heard) = (shown.offset(cx), shown.ask("Still", wheels, cx).await?);
    ensure!(
        (chat - went).abs() < 3. && heard == "0",
        "over a page that cannot scroll the chat went {chat} of {went}, and the page heard {heard} turns"
    );
    say("ok - two fingers over a page that cannot scroll have the chat go, as far as they do");

    shown.back(cx).await?;
    let went = shown.stroke_at(SCROLLS, 300., [15, 30], cx).await;
    let (chat, page) = (shown.offset(cx), shown.top(cx).await?);
    ensure!(
        chat == 0. && page > went * 0.95,
        "over one that can scroll that went {page} of {went}, and the chat {chat}"
    );
    shown.stroke_at(SCROLLS, 6000., [40, 40], cx).await;
    let chat = shown.offset(cx);
    ensure!(
        chat == 0.,
        "past the end of a page the chat went on by {chat}"
    );
    let went = shown.stroke_at(SCROLLS, 60., [6, 0], cx).await;
    let chat = shown.offset(cx);
    ensure!(
        (chat - went).abs() < 3.,
        "the next stroke at its end had the chat go {chat} of {went}"
    );
    say(
        "ok - over one that can they have it go, to its end, from where the next ones have the chat",
    );

    shown.back(cx).await?;
    let went = shown.stroke_at(STILL, 1500., [40, 30], cx).await;
    let chat = shown.offset(cx);
    ensure!(
        (chat - went).abs() < 5.,
        "with its page out of sight the chat went {chat} of {went}"
    );
    say("ok - the chat goes on once the page they began over is out of sight");

    shown.back(cx).await?;
    let went = shown.stroke([SCROLLS, STILL], 300., [16, 30], cx).await;
    let (chat, page) = (shown.offset(cx), shown.top(cx).await?);
    ensure!(
        chat == 0. && page > went * 0.95,
        "with the pointer over another page the one it began over went {page} of {went}, and the chat {chat}"
    );
    say("ok - and a page where the pointer has left it");

    // The page had strokes of its own before.
    shown.back(cx).await?;
    shown.stroke_at(SCROLLS, 60., [6, 0], cx).await;
    let before = shown.top(cx).await?;
    ensure!(before > 0. && shown.offset(cx) == 0., "the page did not go");
    let words = [450., WORDS + PAGE + WORDS / 2.];
    let went = shown.stroke_at(words, 200., [20, 20], cx).await;
    let (chat, page) = (shown.offset(cx), shown.top(cx).await?);
    ensure!(
        (chat - went).abs() < 3. && page == before,
        "over a page that came under them the chat went {chat} of {went}, and the page from {before} to {page}"
    );
    say("ok - and goes on over one that comes under them, though that can scroll");
    shown.stage.close(cx).await;

    // What goes on by itself is all of the view it began over, which the pool has no more use for.
    let pages = ["Still", "Another", "One more"].map(|title| artifact(title, ""));
    let shown = Shown::of(pages.into(), scale, cx).await?;
    let views = shown.stage.web_views().len();
    // It goes on by itself from 440 ms after it was asked for (`stroke`).
    let closes = shown.after(700, cx, |_| Vec::new());
    // So short that this begins over the first page still, whose view alone the pool lets go of.
    let went = shown.stroke_at(STILL, 120., [10, 60], cx).await;
    closes.await;
    let (chat, left) = (shown.offset(cx), shown.stage.web_views().len());
    ensure!(left < views, "all of its {views} views are there still");
    ensure!(
        (chat - went).abs() < 5.,
        "with its view let go of the chat went {chat} of {went}"
    );
    say("ok - and once the view they began over is let go of");
    shown.stage.close(cx).await;

    // Others take the views of both pages, whichever has which, while a stroke goes on by itself, from 900 ms to
    // 2500 after it was asked for.
    let shown = Shown::of(two_pages(), scale, cx).await?;
    let (_, own) = shown.find("Scrolls", "''", cx).await?;
    let closes = shown.after(1000, cx, |cx| {
        let pages = ["Scrolls", "Scrolls too"].map(|title| artifact(title, &lines()));
        pages
            .map(|content| WebPage::new(Source::App(content), cx))
            .into()
    });
    let hands = shown.hands.clone();
    let comes = cx.spawn(async move |cx| {
        closes.await;
        let are_shown = |cx: &mut App| {
            let mut pages = hands.read(cx).pages.iter();
            pages.all(|page| *page.read(cx).phase() == Phase::Shown)
        };
        while !cx.update(are_shown) {
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        Instant::now()
    });
    let began = Instant::now();
    shown.stroke_at(SCROLLS, 6000., [40, 100], cx).await;
    let came = comes.await.duration_since(began);
    let (chat, went) = (shown.offset(cx), shown.went.get().duration_since(began));
    let mut takes_it = false;
    for title in ["Scrolls", "Scrolls too"] {
        let (page, view) = shown.find(title, "Math.round(scrollY)", cx).await?;
        takes_it |= std::ptr::eq(&raw const *view, &raw const *own);
        ensure!(
            chat == 0. && page == "0",
            "a page that took the view of another went {page} with what was that one's, and the chat {chat}"
        );
    }
    ensure!(
        takes_it && came < went,
        "the pages came {came:?} after it began, which last went somewhere after {went:?}, and one took its view: \
         {takes_it}"
    );
    say("ok - pages that take the views of others have nothing of what was theirs");
    shown.stage.close(cx).await;
    Ok(())
}

/// What the window draws over a page keeps the pointer from it.
async fn a_menu_covers_a_page(
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let shown = Shown::of(two_pages(), scale, cx).await?;
    let stage = &shown.stage;
    let within = |step: usize| [320. + step as f32 * 10., WORDS + 70.];
    // What the page hears as the pointer goes over that part of it.
    let hears = async |cx: &AsyncApp| -> Result<String> {
        for step in 0..12 {
            stage.passes(within(step));
            stage.rest(30, cx).await;
        }
        stage.rest(300, cx).await;
        shown.ask("Still", "heard.splice(0).join(' ')", cx).await
    };
    let before = hears(cx).await?;
    ensure!(
        before.contains("pointermove"),
        "it hears nothing at first: {before:?}"
    );
    // GPUI has its window take files, and none of its views.
    let (takes, would) = stage.takes_drops(STILL);
    ensure!(
        takes.is_none(),
        "a file that is dropped there goes to {takes:?}, and not to the message box"
    );
    ensure!(
        would,
        "nothing would take a file there, whatever a page leaves to the window"
    );
    say("ok - a page leaves what is dropped on it to the window");
    shown.change(cx, |hands, _| hands.menu = true);
    stage.rest(200, cx).await;
    let under = hears(cx).await?;
    ensure!(
        under.matches("pointerleave").count() == 1 && under.ends_with("leave"),
        "under a menu it hears more than that the pointer left: {under:?}"
    );
    let size = WINDOW.map(|length| (length * scale) as u32);
    let picture = stage.picture(size, cx).await?;
    picture.save(folder.join("covered.png"))?;
    stage.click_at(within(5), cx).await;
    stage.rest(200, cx).await;
    let pressed = hears(cx).await?;
    ensure!(
        pressed.is_empty(),
        "it hears a press on the menu: {pressed:?}"
    );
    shown.change(cx, |hands, _| hands.menu = false);
    stage.rest(200, cx).await;
    let after = hears(cx).await?;
    ensure!(
        after.contains("pointerenter") && after.contains("pointermove"),
        "it does not hear the pointer again: {after:?}"
    );
    say(
        "ok - a page under a menu hears that the pointer left, and nothing more until that is gone",
    );
    shown.stage.close(cx).await;
    Ok(())
}

/// A press on a video's picture plays it, and only that; another pauses it. It fills the screen, and is in its place
/// again after Escape.
async fn a_video_answers_a_press(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    // The one of nine seconds: it must not end between two presses, however slow the Mac is.
    let film = Content::Video {
        name: "film.webm".into(),
        url: format!("http://studio-file.localhost/{RUN}/2/{TOOL}"),
        time: 0.,
        ended: false,
    };
    let shown = Shown::of(vec![film], scale, cx).await?;
    let stage = &shown.stage;
    // What it did since it was asked last, and whether it plays and fills the screen.
    let film = async |does: &str, cx: &AsyncApp| {
        let video = "const v = document.querySelector('video');";
        shown
            .ask_own(&format!("(() => {{ {video} {does} }})()"), cx)
            .await
    };
    film(
        "window.told = []; v.volume = 0.001; for (const type of ['play', 'pause']) \
         v.addEventListener(type, () => told.push(type));",
        cx,
    )
    .await?;
    let told = "return told.splice(0).join(' ') + (v.paused ? ', rests' : ', plays')";
    for (which, expected) in [("a", "play, plays"), ("another", "pause, rests")] {
        stage.click_at(STILL, cx).await;
        stage.rest(700, cx).await;
        let did = film(told, cx).await?;
        ensure!(did == expected, "{which} press on its picture: {did}");
    }
    say("ok - a press on a video's picture plays it, and another pauses it");
    let place = "const own = v.getBoundingClientRect(); return [own.width, own.height].join(' ')";
    let fills =
        "return !!(document.fullscreenElement || v.webkitDisplayingFullscreen) ? 'yes' : 'no'";
    let before = film(place, cx).await?;
    ensure!(
        film(fills, cx).await? == "no",
        "it fills the screen at first"
    );
    // The system takes its time to fill the screen with it and to give that back, longer on a slow Mac.
    let comes = async |expected: &str, cx: &AsyncApp| -> Result<bool> {
        stage.rest(2500, cx).await;
        let began = Instant::now();
        while film(fills, cx).await? != expected {
            if began.elapsed() > COMES {
                return Ok(false);
            }
            stage.rest(100, cx).await;
        }
        Ok(true)
    };
    stage.click_twice_at(STILL, cx).await;
    ensure!(comes("yes", cx).await?, "it does not fill the screen");
    stage.escapes_in_front(cx).await;
    ensure!(comes("no", cx).await?, "it still fills the screen");
    let after = film(place, cx).await?;
    ensure!(
        after == before,
        "it was {before} before it filled the screen, and is {after}"
    );
    say("ok - it fills the screen, and Escape has it in its place again");
    shown.stage.close(cx).await;
    Ok(())
}

/// What Undo takes back was written in the page that has the keyboard, whatever was written in another since.
async fn each_page_takes_back_its_own(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let field = "<input style='position:fixed;inset:20px;font:20px sans-serif'>";
    let pages = ["First", "Second"].map(|title| artifact(title, field));
    let shown = Shown::of(pages.into(), scale, cx).await?;
    let stage = &shown.stage;
    let hold = async |cx: &AsyncApp| -> Result<[String; 2]> {
        let value = "document.querySelector('input').value";
        let first = shown.ask("First", value, cx).await?;
        Ok([first, shown.ask("Second", value, cx).await?])
    };
    // A Mac writes the first letter of a sentence large by itself, unless its user turned that off.
    for (at, text, expected) in [
        (STILL, "One", ["One", ""]),
        (SCROLLS, "Two", ["One", "Two"]),
    ] {
        stage.click_at(at, cx).await;
        stage.write(text, cx).await;
        let began = Instant::now();
        let mut written = hold(cx).await?;
        while written != expected {
            ensure!(began.elapsed() < COMES, "they hold {written:?}");
            stage.rest(50, cx).await;
            written = hold(cx).await?;
        }
        stage.rest(300, cx).await;
    }
    stage.click_at(STILL, cx).await;
    for (action, expected) in [
        (Undo.boxed_clone(), ["", "Two"]),
        (Redo.boxed_clone(), ["One", "Two"]),
    ] {
        let name = action.name();
        stage.update(cx, |window, cx| window.dispatch_action(action, cx))?;
        stage.rest(500, cx).await;
        let now = hold(cx).await?;
        ensure!(
            now == expected,
            "after {name} in the first they hold {now:?}"
        );
    }
    say("ok - Undo and Redo go by what was written in the page that has the keyboard");
    shown.stage.close(cx).await;
    Ok(())
}

/// What a process takes of the memory, in megabytes, as the system counts it for the user.
fn takes(process: i32) -> Result<f64> {
    unsafe extern "C" {
        fn proc_pid_rusage(process: i32, kind: i32, into: *mut u64) -> i32;
    }
    // `rusage_info_v4`: a name of 16 bytes and 35 numbers, of which the eighth is the footprint.
    let mut info = [0u64; 64];
    // SAFETY: there is more room than the system writes.
    let failed = unsafe { proc_pid_rusage(process, 4, info.as_mut_ptr()) };
    ensure!(failed == 0 && info[2 + 7] > 0, "the system does not say");
    Ok(info[2 + 7] as f64 / 1_048_576.)
}

/// The processes that draw pages now, of the web views the window has.
fn processes(stage: &Stage) -> BTreeSet<i32> {
    let views = stage.web_views().into_iter();
    // SAFETY: WebKit's own, which no header names (WKWebViewPrivate.h).
    let all = views.map(|view| unsafe { msg_send![&*view, _webProcessIdentifier] });
    // A view that never showed a page has none.
    all.filter(|process| *process > 0).collect()
}

/// Pages that come and go share the few views the pool has, and leave nothing behind.
async fn many_come_and_go(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    const ROUNDS: usize = 50;
    /// How much more memory the app may take after the last round than after the first ten, in megabytes, and the
    /// processes of its pages.
    const GROWS: [f64; 2] = [40., 30.];
    let bars = "<div style='height:200px;background:linear-gradient(teal,plum)'></div>";
    let shown = Shown::of(vec![artifact("First", bars)], scale, cx).await?;
    let take = |stage: &Stage| -> Result<[f64; 2]> {
        let pages = processes(stage);
        ensure!(!pages.is_empty(), "nothing says what draws the pages");
        let pages = pages.into_iter().map(takes);
        Ok([
            takes(std::process::id() as i32)?,
            pages.sum::<Result<f64>>()?,
        ])
    };
    let (mut seen, mut most, mut slowest) = (BTreeSet::new(), 0, Duration::ZERO);
    let mut settled = [0.; 2];
    for round in 0..ROUNDS {
        if round == 10 {
            settled = take(&shown.stage)?;
        }
        // Two at a time and then none, for more views than wait for the next page to end.
        for titles in [vec![], vec!["Page", "Beside"]] {
            shown.change(cx, |hands, cx| {
                let next = titles.iter().map(|title| {
                    let page = Source::App(artifact(&format!("{title} {round}"), bars));
                    WebPage::new(page, cx)
                });
                let next = next.collect();
                for page in std::mem::replace(&mut hands.pages, next) {
                    page.update(cx, |page, cx| page.close(cx));
                }
            });
            shown.stage.rest(50, cx).await;
        }
        let began = Instant::now();
        shown.ready(cx).await?;
        slowest = slowest.max(began.elapsed());
        seen.extend(processes(&shown.stage));
        most = most.max(shown.stage.web_views().len());
    }
    let now = take(&shown.stage)?;
    let grew = [now[0] - settled[0], now[1] - settled[1]];
    ensure!(
        most <= 5 && seen.len() <= 5,
        "{most} views were there at once, drawn by {} processes",
        seen.len()
    );
    ensure!(
        grew[0] < GROWS[0] && grew[1] < GROWS[1],
        "the app took {:.0} MB more after them, and the processes of its pages {:.0}",
        grew[0],
        grew[1]
    );
    say(&format!(
        "ok - {} pages that come and go share {most} views and {} processes, the slowest there within {} ms; the app \
         took {:.0} MB more after them, and those processes {:.0}",
        2 * ROUNDS,
        seen.len(),
        slowest.as_millis(),
        grew[0],
        grew[1]
    ));
    shown.stage.close(cx).await;
    Ok(())
}

/// What a page of a site saves gets a name of its own and is there once it is whole, though its page is closed by then.
/// Without the app's core around it a file goes where temporary ones do, which is this run's own (native-web-smoke.mjs,
/// which plays the site as well: each file is full of its own name).
async fn a_site_saves_files(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    const COMES: Duration = Duration::from_secs(20);
    let folder = std::env::temp_dir();
    let account = std::env::var("NATIVE_SITE_ACCOUNT")?;
    // By which the app knows where a file goes, and says that one came.
    cx.update(|cx| Model::stage(serde_json::json!({}), 0, cx));
    // What is there, by its name, and what is on its way.
    let files = || -> Result<(BTreeMap<String, String>, usize)> {
        let (mut whole, mut coming) = (BTreeMap::new(), 0);
        for file in std::fs::read_dir(&folder)? {
            let file = file?;
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with(".agent-studio-") {
                coming += 1;
            } else if name.ends_with(".csv") {
                whole.insert(name, std::fs::read_to_string(file.path())?);
            }
        }
        Ok((whole, coming))
    };
    let until = async |what: &str, is_so: &dyn Fn(usize, usize) -> bool, cx: &AsyncApp| {
        let began = Instant::now();
        loop {
            let (whole, coming) = files()?;
            if is_so(whole.len(), coming) {
                return Ok(());
            }
            ensure!(
                began.elapsed() < COMES,
                "{what}: {:?} are there, and {coming} on their way",
                whole.keys()
            );
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
    };
    let site = Source::Site(Site {
        url: "https://claude.ai/saves".into(),
        profile: folder.join(account),
    });
    let shown = Shown::with(vec![site], scale, cx).await?;
    let saves = async |name: &str, cx: &AsyncApp| -> Result<()> {
        for view in shown.stage.web_views() {
            if asked(&view, None, "location.pathname", cx).await? == "/saves" {
                asked(&view, None, &format!("save('{name}')"), cx).await?;
                return Ok(());
            }
        }
        bail!("the site's page is not there")
    };
    // Most disks take these two for one name. The first is still on its way as the second begins.
    let two = ["Slow tides.csv", "SLOW TIDES.csv"];
    for (at, name) in two.into_iter().enumerate() {
        saves(name, cx).await?;
        let goes = |_, coming| coming == at + 1;
        until("two files were to come at once", &goes, cx).await?;
    }
    until("both files", &|whole, coming| (whole, coming) == (2, 0), cx).await?;
    let is_whole = |name: &str| -> Result<()> {
        let (whole, _) = files()?;
        let is_it = |text: &&String| **text == name.repeat(20_000);
        let found = whole.values().filter(is_it).count();
        ensure!(
            found == 1,
            "{name} is there {found} times, whole, in {:?}",
            whole.keys()
        );
        Ok(())
    };
    for name in two {
        is_whole(name)?;
    }
    say(
        "ok - two files a site's page saves at once are both there, though a disk may take their names for one",
    );
    saves("Breaks off.csv", cx).await?;
    until("one that breaks off", &|_, coming| coming == 1, cx).await?;
    until(
        "what there is of it goes",
        &|whole, coming| (whole, coming) == (2, 0),
        cx,
    )
    .await?;
    say("ok - one that breaks off leaves nothing");
    let last = "Slow as its page closes.csv";
    saves(last, cx).await?;
    until("the last file", &|_, coming| coming == 1, cx).await?;
    shown.change(cx, |hands, cx| {
        for page in std::mem::take(&mut hands.pages) {
            page.update(cx, |page, cx| page.close(cx));
        }
    });
    until(
        "one whose page closed",
        &|whole, coming| (whole, coming) == (3, 0),
        cx,
    )
    .await?;
    is_whole(last)?;
    say("ok - and one whose page is closed meanwhile comes all the same");
    shown.stage.close(cx).await;
    Ok(())
}
