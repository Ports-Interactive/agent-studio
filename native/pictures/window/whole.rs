//! The app's own window over the sample world (../workspaces/world.json), used as its user does: what
//! moves and sizes it and its own buttons as the system asks for them, what goes on while the system has a loop of
//! its own on the window's thread, more tabs than have room, the keyboard with an input method, what opens over the
//! page and gives the keyboard back, a web page beside its chat with something over it, made wider, gone back from and
//! as the chat is rewound, Customize in its place, the window
//! on displays of other scales, and lines longer than their box, which go with its bar.
use crate::{files::differ, shot::Shot, window::Stage};
use agent_studio_native::{
    composer, frame, history, look,
    model::{HasModel, How, Place},
    web::{self, Phase},
};
use anyhow::{Context as _, Result, ensure};
use gpui_kit::{App, AsyncApp, Window};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    UI::{
        Input::{
            Ime::{
                COMPOSITIONFORM, COMPOSITIONSTRING, GCS_COMPSTR, GCS_CURSORPOS, GCS_RESULTSTR,
                ImmCreateIMCC, ImmGetCompositionWindow, ImmGetContext, ImmLockIMC, ImmLockIMCC,
                ImmReSizeIMCC, ImmReleaseContext, ImmUnlockIMC, ImmUnlockIMCC,
            },
            KeyboardAndMouse::{VK_CONTROL, VK_DOWN, VK_ESCAPE},
        },
        WindowsAndMessaging::{
            DispatchMessageW, GetClientRect, GetMessageW, GetWindowRect, HTBOTTOMRIGHT, HTCAPTION,
            HTCLIENT, HTCLOSE, HTLEFT, HTMAXBUTTON, HTMINBUTTON, HTTOP, IsIconic, IsZoomed,
            KillTimer, MSG, PostQuitMessage, SC_MINIMIZE, SC_RESTORE, SW_SHOWNOACTIVATE,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SendMessageW, SetTimer, SetWindowPos,
            ShowWindow, TranslateMessage, WM_DPICHANGED, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE,
            WM_EXITMENULOOP, WM_EXITSIZEMOVE, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
            WM_IME_STARTCOMPOSITION, WM_MOUSEMOVE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
            WM_SYSCOMMAND, WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1,
        },
    },
};

/// A chat with a page, files and pictures among its results, open at its end.
const CHAT: &str = "00000000-0000-4000-8000-000000000021";
/// The message there whose reply made the page.
const ASKED: &str = "00000000-0000-4000-8000-000000000013";
/// A chat whose reply changed a file.
const CHANGED: &str = "00000000-0000-4000-8000-000000000062";
const WINDOW: [f32; 2] = [1294., 860.];
/// How wide Windows has each button of its captions.
const CAPTION: f32 = 46.;
/// Dots of an inch at 100%.
const DPI: f32 = 96.;

fn world() -> Result<Value> {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/pictures/workspaces/world.json"
    );
    Ok(serde_json::from_slice(&std::fs::read(file)?)?)
}

/// The window over the sample world, at its chat.
pub async fn open(size: [f32; 2], scale: f32, cx: &mut AsyncApp) -> Result<Stage> {
    open_over(world()?, size, scale, cx).await
}

async fn open_over(world: Value, size: [f32; 2], scale: f32, cx: &mut AsyncApp) -> Result<Stage> {
    let shot = Shot {
        now: world["now"].as_str().map(str::to_owned),
        workspace: Some(world),
        place: Some(CHAT.into()),
        ..Shot::of("window", size, scale)
    };
    let stage = Stage::of_shot(&shot, scale, cx).await?;
    stage.rest(900, cx).await;
    Ok(stage)
}

pub async fn the_window_works(
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let mut stage = open(WINDOW, scale, cx).await?;
    the_frame_is_the_systems(&stage, say, cx).await?;
    it_goes_on_in_a_loop_of_the_systems(&stage, say, cx).await?;
    it_comes_back_from_what_moves(&stage, say, cx).await?;
    the_tabs_take_the_wheel(&stage, say, cx).await?;
    an_input_method_writes(&stage, say, cx).await?;
    what_opens_gives_the_keyboard_back(&stage, say, cx).await?;
    a_page_stands_beneath_what_opens(&stage, say, folder, scale, cx).await?;
    a_page_has_a_width_of_its_own(&stage, say, folder, scale, cx).await?;
    customize_has_its_place(&stage, say, folder, scale, cx).await?;
    it_is_sharp_on_every_display(&mut stage, say, folder, scale, cx).await?;
    stage.close(cx).await;
    a_bar_goes_with_the_pointer(say, scale, cx).await?;
    it_goes_back_over_a_page(say, scale, cx).await?;
    a_page_stands_through_a_rewind(say, folder, scale, cx).await
}

impl Stage {
    fn handle(&self) -> HWND {
        self.native() as _
    }

    /// Where the window lies on the screen, and its content in it.
    fn lies(&self) -> (RECT, RECT) {
        let mut both = [RECT::default(); 2];
        // SAFETY: reads where this thread's own window is.
        unsafe {
            GetWindowRect(self.handle(), &mut both[0]);
            GetClientRect(self.handle(), &mut both[1]);
        }
        (both[0], both[1])
    }

    /// What the system takes a place of the screen for, whose pointer is `at` in the window.
    fn area(&self, at: [f32; 2], (x, y): (i32, i32)) -> u32 {
        let screen = ((y as u32 & 0xffff) << 16 | x as u32 & 0xffff) as i32 as isize;
        // SAFETY: messages of plain numbers to this thread's own window, which nothing uses now.
        unsafe {
            // It hears nothing of a pointer that comes to where it was last.
            SendMessageW(
                self.handle(),
                WM_MOUSEMOVE,
                0,
                self.packed([at[0] + 2., at[1]]),
            );
            SendMessageW(self.handle(), WM_MOUSEMOVE, 0, self.packed(at));
            SendMessageW(self.handle(), WM_NCHITTEST, 0, screen) as u32
        }
    }

    /// What it takes a place of the window for.
    fn part_at(&self, at: [f32; 2]) -> u32 {
        let packed = self.packed(at);
        let mut place = POINT {
            x: (packed & 0xffff) as i32,
            y: (packed >> 16 & 0xffff) as i32,
        };
        // SAFETY: reads where this thread's own window is.
        unsafe { ClientToScreen(self.handle(), &mut place) };
        self.area(at, (place.x, place.y))
    }

    /// Presses one of the window's own buttons, as the system does for its caption.
    async fn presses(&self, name: &str, part: u32, cx: &mut AsyncApp) -> Result<()> {
        let at = self.middle(name, cx).await?;
        ensure!(self.part_at(at) == part, "{name} is none of the system's");
        self.post(self.native(), WM_NCLBUTTONDOWN, part as usize, 0);
        self.rest(60, cx).await;
        self.post(self.native(), WM_NCLBUTTONUP, part as usize, 0);
        self.rest(500, cx).await;
        Ok(())
    }

    async fn has(&self, name: &str, cx: &mut AsyncApp) -> Result<bool> {
        Ok(self.places(cx).await?.contains_key(name))
    }

    /// The first part whose name begins so.
    async fn named(&self, begins: &str, cx: &mut AsyncApp) -> Result<String> {
        let places = self.places(cx).await?;
        let own = places.into_keys().find(|name| name.starts_with(begins));
        own.with_context(|| format!("nothing is named {begins}"))
    }
}

/// Its frame moves and sizes it, and its buttons are the caption's, under which the system opens its snap
/// layouts.
async fn the_frame_is_the_systems(
    stage: &Stage,
    say: &impl Fn(&str),
    cx: &mut AsyncApp,
) -> Result<()> {
    let places = stage.places(cx).await?;
    let place = |name: &str| {
        places
            .get(name)
            .with_context(|| format!("it has no {name}"))
    };
    let middle = |[x, y, width, height]: [f32; 4]| [x + width / 2., y + height / 2.];
    for (name, part) in [
        ("minimize", HTMINBUTTON),
        ("maximize", HTMAXBUTTON),
        ("close", HTCLOSE),
        ("new-tab", HTCLIENT),
        ("search", HTCLIENT),
        ("message", HTCLIENT),
        // These lie in the head of the chat, which moves the window as well.
        ("project", HTCLIENT),
        ("name", HTCLIENT),
        ("branch", HTCLIENT),
        ("more", HTCLIENT),
        ("side-panel", HTCLIENT),
    ] {
        let is = stage.part_at(middle(*place(name)?));
        ensure!(is == part, "the system takes {name} for {is}, not {part}");
    }
    for name in ["minimize", "maximize", "close"] {
        let [_, _, wide, _] = *place(name)?;
        ensure!(wide == CAPTION, "{name} is {wide} wide, not {CAPTION}");
    }
    // The room between the tabs and the window's buttons.
    let [new, keys] = [*place("new-tab")?, *place("minimize")?];
    let free = [(new[0] + new[2] + keys[0]) / 2., middle(keys)[1]];
    let is = stage.part_at(free);
    ensure!(
        is == HTCAPTION,
        "beside the tabs it is {is}, which moves nothing"
    );
    let (window, client) = stage.lies();
    let across = (window.left + window.right) / 2;
    let down = (window.top + window.bottom) / 2;
    let nowhere = WINDOW.map(|length| length / 2.);
    for (edge, at, part) in [
        ("top", (across, window.top + 1), HTTOP),
        ("left", (window.left + 1, down), HTLEFT),
        (
            "corner",
            (window.right - 2, window.bottom - 2),
            HTBOTTOMRIGHT,
        ),
    ] {
        let is = stage.area(nowhere, at);
        ensure!(is == part, "its {edge} is {is}, not {part}");
    }
    say(
        "ok - the window is moved by what is free of its head, sized by its edges, and its buttons are the system's and as wide",
    );

    // SAFETY: questions about this thread's own window here and below.
    let zoomed = |stage: &Stage| unsafe { IsZoomed(stage.handle()) } != 0;
    let wide = client.right;
    stage.presses("maximize", HTMAXBUTTON, cx).await?;
    ensure!(zoomed(stage), "it does not fill the screen");
    let whole = stage.lies().1.right;
    let scale =
        whole as f32 / stage.update(cx, |window, _| window.viewport_size().width.as_f32())?;
    let close = stage.places(cx).await?["close"];
    let end = whole as f32 / scale;
    let left = end - close[0] - close[2];
    ensure!(
        whole > wide && left.abs() < 0.1,
        "its buttons stay behind, {left} from its end"
    );
    // Where a pointer ends that is thrown into the corner of the screen.
    let is = stage.part_at([end - 1. / scale, 0.]);
    ensure!(is == HTCLOSE, "the corner of the screen is {is}");
    stage.presses("maximize", HTMAXBUTTON, cx).await?;
    ensure!(
        !zoomed(stage) && stage.lies().1.right == wide,
        "it is not what it was"
    );
    stage.presses("minimize", HTMINBUTTON, cx).await?;
    ensure!(
        unsafe { IsIconic(stage.handle()) } != 0,
        "it is still there"
    );
    unsafe { ShowWindow(stage.handle(), SW_SHOWNOACTIVATE) };
    stage.rest(500, cx).await;
    ensure!(stage.has("message", cx).await?, "it came back empty");
    let none = std::ptr::null_mut();
    let [narrow, high] = [window.right - window.left - 200, window.bottom - window.top];
    let kept = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe { SetWindowPos(stage.handle(), none, 0, 0, narrow, high, kept) };
    stage.rest(500, cx).await;
    let now = stage.places(cx).await?["close"][0];
    unsafe { SetWindowPos(stage.handle(), none, 0, 0, narrow + 200, high, kept) };
    stage.rest(500, cx).await;
    let then = stage.places(cx).await?["close"][0];
    ensure!(
        now < then && then == place("close")?[0],
        "its head does not follow: {now}, {then}"
    );
    say(
        "ok - it fills the screen, whose corner closes it, goes to the taskbar and comes back, and its head follows its size",
    );
    Ok(())
}

/// A loop on this thread as the system has one while a window is moved or a menu is open: the window hears that it
/// begins and ends, and all messages are taken in it meanwhile. The system's own hold the mouse besides, and that is the
/// one of whoever is at the computer, also from a desktop nobody sees: a move put their pointer on the window's head, and
/// their next click ended it and did nothing where it was meant.
#[derive(Default)]
struct Loop {
    goes: Cell<bool>,
    is_to_end: Cell<bool>,
}

impl Loop {
    /// How long it goes on where nothing of the app's does, which is what ends it.
    const LONGEST: Duration = Duration::from_secs(5);

    fn goes_round(&self, window: isize, [begins, ends]: [u32; 2]) {
        let (began, none) = (Instant::now(), std::ptr::null_mut());
        self.goes.set(true);
        // Of a menu both messages say that it is one that opened by itself, as the tray's.
        let says = usize::from(begins == WM_ENTERMENULOOP);
        // SAFETY: messages of plain numbers to this thread's own window, and a timer and messages of this thread's own.
        unsafe {
            SendMessageW(window as _, begins, says, 0);
            let wakes = SetTimer(none, 0, 500, None);
            let mut message = MSG::default();
            while !self.is_to_end.get() && began.elapsed() < Self::LONGEST {
                if GetMessageW(&mut message, none, 0, 0) <= 0 {
                    // The app ends, which is for its own loop to hear.
                    PostQuitMessage(message.wParam as i32);
                    break;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            KillTimer(none, wakes);
            SendMessageW(window as _, ends, says, 0);
        }
        self.goes.set(false);
    }
}

/// Does `what` within a message of this thread's, as what a press on the window's head begins.
fn in_a_message(what: impl FnOnce() + 'static) {
    thread_local! {
        static DOES: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    }
    unsafe extern "system" fn comes(_: HWND, _: u32, timer: usize, _: u32) {
        // SAFETY: the timer whose message this is.
        unsafe { KillTimer(std::ptr::null_mut(), timer) };
        if let Some(what) = DOES.take() {
            what();
        }
    }
    DOES.set(Some(Box::new(what)));
    // SAFETY: a timer of this thread's own, which ends with its first message.
    unsafe { SetTimer(std::ptr::null_mut(), 0, 0, Some(comes)) };
}

/// What moves in it and what the app does go on while the system has a loop of its own on this thread: as the window is
/// moved, which begins in a message, and with a menu of the system's open, as the tray's, which begins in what the app
/// does.
async fn it_goes_on_in_a_loop_of_the_systems(
    stage: &Stage,
    say: &impl Fn(&str),
    cx: &mut AsyncApp,
) -> Result<()> {
    fn moves_on(count: Rc<Cell<[u32; 2]>>, goes: Rc<Cell<bool>>, window: &mut Window) {
        if goes.get() {
            let [frames, tasks] = count.get();
            count.set([frames + 1, tasks]);
            window.refresh();
            window.moves_on(move |window, _| moves_on(count, goes, window));
        }
    }
    let (count, goes) = (Rc::new(Cell::new([0; 2])), Rc::new(Cell::new(true)));
    let (counts, on) = (count.clone(), goes.clone());
    stage.update(cx, |window, _| moves_on(counts, on, window))?;
    let (counts, on) = (count.clone(), goes.clone());
    cx.spawn(async move |cx| {
        while on.get() {
            cx.background_executor()
                .timer(Duration::from_millis(5))
                .await;
            let [frames, tasks] = counts.get();
            counts.set([frames, tasks + 1]);
        }
    })
    .detach();
    /// How many frames were drawn and how many tasks run in a while.
    async fn went(stage: &Stage, count: &Cell<[u32; 2]>, cx: &AsyncApp) -> [u32; 2] {
        let before = count.get();
        stage.rest(600, cx).await;
        [0, 1].map(|at| count.get()[at] - before[at])
    }
    let own = stage.native();
    let usual = went(stage, &count, cx).await;
    for (what, tells) in [
        ("while it is moved", [WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE]),
        ("with a menu open", [WM_ENTERMENULOOP, WM_EXITMENULOOP]),
    ] {
        let here = Rc::new(Loop::default());
        let begins = here.clone();
        if tells[0] == WM_ENTERSIZEMOVE {
            in_a_message(move || begins.goes_round(own, tells));
        } else {
            cx.spawn(async move |_| begins.goes_round(own, tells))
                .detach();
        }
        stage.rest(200, cx).await;
        ensure!(here.goes.get(), "{what}: nothing goes on in its loop");
        let meanwhile = went(stage, &count, cx).await;
        ensure!(here.goes.get(), "{what}: nothing went on in its loop");
        here.is_to_end.set(true);
        stage.rest(200, cx).await;
        ensure!(!here.goes.get(), "{what}: its loop goes on");
        let after = went(stage, &count, cx).await;
        for (at, kind) in ["frames", "tasks"].into_iter().enumerate() {
            ensure!(
                meanwhile[at] > usual[at] / 4 && after[at] > usual[at] / 4,
                "{what}: {} {kind}, and {} after it, of {} at other times",
                meanwhile[at],
                after[at],
                usual[at]
            );
        }
    }
    goes.set(false);
    stage.rest(200, cx).await;
    say(
        "ok - what moves in it goes on in a loop as the system's while it is moved or a menu is open, and so does the app",
    );
    Ok(())
}

/// Minimized while something in it moves, it comes back as soon as it is asked to, though the app has something to do all
/// the time: nobody asks for a frame of it any more, for which what moves would be waited for.
async fn it_comes_back_from_what_moves(
    stage: &Stage,
    say: &impl Fn(&str),
    cx: &mut AsyncApp,
) -> Result<()> {
    fn moves_on(goes: Rc<Cell<bool>>, window: &mut Window) {
        if goes.get() {
            window.refresh();
            window.moves_on(move |window, _| moves_on(goes, window));
        }
    }
    // SAFETY: a question about this thread's own window.
    let is_away = || unsafe { IsIconic(stage.handle()) } != 0;
    for _ in 0..6 {
        let goes = Rc::new(Cell::new(true));
        let on = goes.clone();
        stage.update(cx, |window, _| moves_on(on, window))?;
        let on = goes.clone();
        cx.spawn(async move |_| {
            while on.get() {
                // Something else is dispatched each time this is run.
                let mut waited = false;
                std::future::poll_fn(|task| {
                    task.waker().wake_by_ref();
                    match std::mem::replace(&mut waited, true) {
                        true => std::task::Poll::Ready(()),
                        false => std::task::Poll::Pending,
                    }
                })
                .await;
            }
        })
        .detach();
        stage.rest(150, cx).await;
        stage.post(stage.native(), WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        stage.rest(250, cx).await;
        ensure!(is_away(), "it is still there");
        stage.post(stage.native(), WM_SYSCOMMAND, SC_RESTORE as usize, 0);
        stage.rest(250, cx).await;
        ensure!(!is_away(), "it stays away, however it is asked");
        goes.set(false);
        stage.rest(100, cx).await;
    }
    say(
        "ok - minimized while something moves and the app is busy, it comes back as it is asked to",
    );
    Ok(())
}

/// Of more tabs than have room those under the pointer go with the wheel, a press lists the ones out of
/// sight, and what is free beside them still moves the window.
async fn the_tabs_take_the_wheel(
    stage: &Stage,
    say: &impl Fn(&str),
    cx: &mut AsyncApp,
) -> Result<()> {
    let (first, shown) = stage.update(cx, |_, cx| {
        let model = cx.model().clone();
        let chats = model.workspace.read(cx).rows().map(|row| row.id.clone());
        let chats: Vec<_> = chats.filter(|id| *id != CHAT).take(14).collect();
        model.nav.update(cx, |nav, cx| {
            let first = nav.tab();
            let middle = chats[chats.len() / 2].clone();
            for chat in chats {
                nav.go_as(Place::Chat(chat), How::Apart, cx);
            }
            nav.go(Place::Chat(middle), cx);
            (first, nav.tab())
        })
    })?;
    stage.rest(900, cx).await;
    // A press on one would move the window where the system took it for the bar beneath.
    let strip = stage.middle("tabs-strip", cx).await?;
    let is = stage.part_at(stage.middle(&format!("tab-{shown}"), cx).await?);
    ensure!(is == HTCLIENT, "the system takes a tab for {is}");
    let name = format!("tab-{first}");
    for end in ["tabs-before", "tabs-after"] {
        let is = stage.part_at(stage.middle(end, cx).await?);
        ensure!(is == HTCLIENT, "the system takes {end} for {is}");
        stage.click(end, cx).await?;
        stage.rest(300, cx).await;
        ensure!(stage.has("menu", cx).await?, "{end} lists nothing");
        stage.code(VK_ESCAPE, &[], cx).await;
        stage.rest(200, cx).await;
        ensure!(!stage.has("menu", cx).await?, "the list of {end} stays");
    }
    let begins = stage.places(cx).await?[&name][0];
    stage.wheel(strip, -1);
    stage.rest(700, cx).await;
    let places = stage.places(cx).await?;
    let now = places[&name][0];
    // By how much a turn takes it is the system's to say.
    ensure!(
        now > begins + 20.,
        "a turn up took them from {begins} to {now}"
    );
    let [new, keys] = ["new-tab", "minimize"].map(|name| places[name]);
    let is = stage.part_at([(new[0] + new[2] + keys[0]) / 2., strip[1]]);
    ensure!(is == HTCAPTION, "beside so many tabs it is {is}");
    stage.update(cx, |_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.close_others(first, cx));
    })?;
    stage.rest(600, cx).await;
    say("ok - more tabs than have room go with the wheel, and each end lists those out of sight");
    Ok(())
}

/// Lines longer than their box is wide go along with the bar beneath them, which shows with the pointer
/// alone: that comes straight onto it, and takes it along though it leaves the box meanwhile.
async fn a_bar_goes_with_the_pointer(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    // Below the bar the box is at its end.
    const BY: [f32; 2] = [30., 60.];
    let mut world = world()?;
    let mut chats = world["conversations"].as_array_mut().into_iter().flatten();
    let chat = chats.find(|chat| chat["id"] == CHANGED);
    let hunk = "/messages/1/fileChanges/edits/0/files/0/hunks/0/lines/3";
    let line = chat.and_then(|chat| chat.pointer_mut(hunk));
    let long = format!("+  const told = [{}];", "heights, ".repeat(40));
    *line.context("the sample has no such change")? = long.into();
    let stage = open_over(world, WINDOW, scale, cx).await?;
    stage.update(cx, |_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat(CHANGED.into()), cx));
    })?;
    stage.rest(900, cx).await;
    let name = stage.named("thumb/across/0000", cx).await?;
    let [x, y, wide, high] = stage.places(cx).await?[&name];
    let at = [x + wide / 2., y + high / 2.];
    // How much lighter it is there than beside the bar, on the ground of the same box.
    let stands_out = async |by: f32, cx: &mut AsyncApp| {
        let size = WINDOW.map(|length| (length * scale) as u32);
        let whole = stage.picture(size, cx).await?;
        let light = |across: f32| {
            let [across, down] = [across + by, at[1]].map(|at| (at * scale) as u32);
            i32::from(whole.get_pixel(across, down).0[1])
        };
        anyhow::Ok(light(at[0]) - light(x + wide + 20.))
    };
    let away = stands_out(0., cx).await?;
    stage.point_at(at, cx).await;
    stage.rest(100, cx).await;
    let shows = stands_out(0., cx).await?;
    ensure!(
        away.abs() < 4 && shows > 60,
        "it stands out by {away} without the pointer, and by {shows} with that on it"
    );
    stage.button(at, true);
    for step in 1..=5 {
        stage.rest(30, cx).await;
        let part = step as f32 / 5.;
        stage.moves([at[0] + BY[0] * part, at[1] + BY[1] * part], true);
    }
    stage.rest(60, cx).await;
    let taken = stage.places(cx).await?[&name][0];
    let held = stands_out(BY[0], cx).await?;
    // Nothing but the release tells that it is over.
    stage.button([at[0] + BY[0], at[1] + BY[1]], false);
    stage.rest(100, cx).await;
    let left = stands_out(BY[0], cx).await?;
    ensure!(
        held > 60 && left.abs() < 4,
        "it stands out by {held} while it is held, and by {left} once it was let go of"
    );
    stage.moves([at[0], at[1] + BY[1]], true);
    let stays = stage.places(cx).await?[&name][0];
    ensure!(
        (taken - x - BY[0]).abs() < 1.5 && (stays - taken).abs() < 0.1,
        "the bar went from {x} to {taken}, and to {stays} once it was let go of"
    );
    stage.close(cx).await;
    say("ok - lines longer than their box go with its bar, wherever the pointer takes that");
    Ok(())
}

/// Has the input method of this thread hold `text`, being written or written, and tell the window.
fn composes(window: isize, text: &str, written: bool) -> Result<()> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let head = size_of::<COMPOSITIONSTRING>();
    let whole = (head + units.len() * 2) as u32;
    let (length, begins) = (units.len() as u32, head as u32);
    let mut holds = COMPOSITIONSTRING {
        dwSize: whole,
        ..COMPOSITIONSTRING::default()
    };
    match written {
        true => (holds.dwResultStrLen, holds.dwResultStrOffset) = (length, begins),
        false => {
            (holds.dwCompStrLen, holds.dwCompStrOffset) = (length, begins);
            holds.dwCursorPos = length;
        }
    }
    let news = match written {
        true => GCS_RESULTSTR,
        false => GCS_COMPSTR | GCS_CURSORPOS,
    };
    // SAFETY: the input context of this thread's own window, whose memory is made as large as what is
    // written into it, and which is let go of before anyone else reads it.
    unsafe {
        let own = ImmGetContext(window as _);
        ensure!(!own.is_null(), "no input method writes there");
        let context = ImmLockIMC(own);
        ensure!(!context.is_null(), "its input method is locked");
        let room = match (*context).hCompStr.is_null() {
            true => ImmCreateIMCC(whole),
            false => ImmReSizeIMCC((*context).hCompStr, whole),
        };
        (*context).hCompStr = room;
        let at = ImmLockIMCC(room).cast::<u8>();
        ensure!(!at.is_null(), "there is no room for it");
        at.cast::<COMPOSITIONSTRING>().write_unaligned(holds);
        let words = at.add(head).cast::<u16>();
        words.copy_from_nonoverlapping(units.as_ptr(), units.len());
        ImmUnlockIMCC(room);
        ImmUnlockIMC(own);
        ImmReleaseContext(window as _, own);
        SendMessageW(window as _, WM_IME_COMPOSITION, 0, news as isize);
    }
    Ok(())
}

/// What is written shows while an input method still composes it, at its place in the text, and stays as it
/// is chosen.
async fn an_input_method_writes(
    stage: &Stage,
    say: &impl Fn(&str),
    cx: &mut AsyncApp,
) -> Result<()> {
    stage.click("message", cx).await?;
    stage.write("Wind é ", cx).await;
    let text = |cx: &mut AsyncApp| cx.update(|cx| composer::text(cx));
    ensure!(text(cx) == "Wind é ", "{:?} was written", text(cx));
    let field = stage.keyboard();
    let mut form = COMPOSITIONFORM::default();
    // SAFETY: messages of plain numbers to this thread's own window, and where its input method shows.
    unsafe {
        SendMessageW(field as _, WM_IME_STARTCOMPOSITION, 0, 0);
        let own = ImmGetContext(field as _);
        ensure!(!own.is_null(), "no input method writes there");
        ImmGetCompositionWindow(own, &mut form);
        ImmReleaseContext(field as _, own);
    }
    let [x, y, width, height] = stage.places(cx).await?["message"];
    let wide = stage.lies().1.right as f32;
    let scale = wide / stage.update(cx, |window, _| window.viewport_size().width.as_f32())?;
    let at = [form.ptCurrentPos.x, form.ptCurrentPos.y].map(|at| at as f32 / scale);
    ensure!(
        at[0] > x && at[0] < x + width && at[1] >= y && at[1] <= y + height + 1.,
        "its input method shows at {at:?}, and the message is at {x}, {y}, {width} by {height}"
    );
    for part in ["か", "かz", "かぜ"] {
        composes(field, part, false)?;
        stage.rest(60, cx).await;
        let now = text(cx);
        ensure!(now == format!("Wind é {part}"), "it shows {now:?}");
    }
    composes(field, "風", true)?;
    // SAFETY: as above.
    unsafe { SendMessageW(field as _, WM_IME_ENDCOMPOSITION, 0, 0) };
    stage.write("!", cx).await;
    ensure!(text(cx) == "Wind é 風!", "{:?} was written", text(cx));
    say("ok - letters are written, and what an input method composes, which shows at the caret");
    Ok(())
}

/// A menu and the window's field that finds everything open by the pointer and by keys, and once they are
/// closed the message has the keyboard as before.
async fn what_opens_gives_the_keyboard_back(
    stage: &Stage,
    say: &impl Fn(&str),
    cx: &mut AsyncApp,
) -> Result<()> {
    let text = |cx: &mut AsyncApp| cx.update(|cx| composer::text(cx));
    stage.click("more", cx).await?;
    ensure!(stage.has("menu", cx).await?, "no menu opens");
    stage.code(VK_DOWN, &[], cx).await;
    stage.code(VK_ESCAPE, &[], cx).await;
    stage.rest(300, cx).await;
    ensure!(!stage.has("menu", cx).await?, "Escape leaves the menu open");
    stage.click("message", cx).await?;
    stage.code(u16::from(b'K'), &[VK_CONTROL], cx).await;
    stage.rest(300, cx).await;
    ensure!(stage.has("palette", cx).await?, "Ctrl+K opens nothing");
    stage.write("tide", cx).await;
    ensure!(
        text(cx) == "Wind é 風!",
        "the message took what was meant for the field"
    );
    stage.code(VK_ESCAPE, &[], cx).await;
    stage.rest(300, cx).await;
    ensure!(
        !stage.has("palette", cx).await?,
        "Escape leaves the field open"
    );
    stage.write("?", cx).await;
    ensure!(
        text(cx) == "Wind é 風!?",
        "{:?} is in the message",
        text(cx)
    );
    say(
        "ok - a menu and the field that finds everything open and close by keys, and give the keyboard back",
    );
    Ok(())
}

/// Opens the page the chat made beside it. Answers what lists it, and how long it took to show.
async fn open_page(stage: &Stage, cx: &mut AsyncApp) -> Result<(String, Duration)> {
    stage.click("tab/Results", cx).await?;
    stage.rest(300, cx).await;
    let page = stage.named("made/made/", cx).await?;
    stage.click(&page, cx).await?;
    let took = stage.until("the page", cx, |_, cx| page_shows(cx)).await?;
    stage.rest(900, cx).await;
    stage.point_at([2., WINDOW[1] - 2.], cx).await;
    Ok((page, took))
}

fn page_shows(cx: &App) -> bool {
    web::on_screen(cx).contains(&Phase::Shown)
}

/// The page alone: beside it a reply goes on.
async fn page_pictured(stage: &Stage, scale: f32, cx: &mut AsyncApp) -> Result<image::RgbaImage> {
    let place = stage.places(cx).await?;
    let place = *place.get("page/in").context("nothing is beside the chat")?;
    let size = WINDOW.map(|length| (length * scale) as u32);
    let whole = stage.picture(size, cx).await?;
    let [x, y, width, height] = place.map(|length| (length * scale).round() as u32);
    Ok(image::imageops::crop_imm(&whole, x, y, width, height).to_image())
}

/// What goes back is no part of the bar the system moves the window by, and the button at the side of a mouse goes back
/// too where the pointer is on a page, which the browser would go back in by itself.
async fn it_goes_back_over_a_page(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let stage = open(WINDOW, scale, cx).await?;
    let shows = async |name: &str, place: Place, cx: &mut AsyncApp| {
        let is_it = |_: &mut Window, cx: &mut App| *cx.model().nav.read(cx).on_screen() == place;
        stage.until(name, cx, is_it).await
    };
    stage.click("now", cx).await?;
    shows("Now", Place::Now, cx).await?;
    stage.rest(300, cx).await;
    let arrow = stage.middle("go-back", cx).await?;
    ensure!(
        stage.part_at(arrow) == HTCLIENT,
        "the system takes what goes back for a part of its own"
    );
    stage.click("go-back", cx).await?;
    shows("the chat before", Place::Chat(CHAT.into()), cx).await?;
    stage.click("now", cx).await?;
    shows("Now", Place::Now, cx).await?;
    stage.click(&format!("chat:{CHAT}"), cx).await?;
    shows("the chat", Place::Chat(CHAT.into()), cx).await?;
    open_page(&stage, cx).await?;
    let over = stage.packed(stage.middle("page/in", cx).await?);
    let (first, held) = (usize::from(XBUTTON1) << 16, 0x20);
    stage.post(stage.native(), WM_XBUTTONDOWN, first | held, over);
    stage.post(stage.native(), WM_XBUTTONUP, first, over);
    shows("Now, by the mouse", Place::Now, cx).await?;
    stage.close(cx).await;
    say(
        "ok - what goes back is no part of the bar, and the button at the side of a mouse goes back over a page",
    );
    Ok(())
}

/// A page shows on beside its chat, as it ran, while that goes back to before the reply that made it, and
/// forward again.
async fn a_page_stands_through_a_rewind(
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    // Only a chat that rests is rewound.
    let mut world = world()?;
    let mut chats = world["conversations"].as_array_mut().into_iter().flatten();
    let chat = chats.find(|chat| chat["id"] == CHAT);
    let messages = chat.and_then(|chat| chat["messages"].as_array_mut());
    for message in messages.context("the sample has no such chat")? {
        message["status"] = "complete".into();
    }
    let stage = open_over(world, WINDOW, scale, cx).await?;
    open_page(&stage, cx).await?;
    let before = page_pictured(&stage, scale, cx).await?;
    before.save(folder.join("page-of-a-reply.png"))?;
    let stays = async |name: &str, rewound: bool, cx: &mut AsyncApp| {
        let mut shows = true;
        let is_it = |_: &mut Window, cx: &mut App| {
            shows &= page_shows(cx);
            let workspace = cx.model().workspace.read(cx);
            workspace
                .row(CHAT)
                .is_some_and(|row| row.rewind.is_some() == rewound)
        };
        stage.until(name, cx, is_it).await?;
        for _ in 0..100 {
            stage.rest(10, cx).await;
            shows &= stage.update(cx, |_, cx| page_shows(cx))?;
        }
        ensure!(shows, "{name}: the page went, or loaded again");
        let after = page_pictured(&stage, scale, cx).await?;
        after.save(folder.join(format!("page-{name}.png")))?;
        let changed = differ(&before, &after, 24);
        ensure!(changed == 0, "{name}: {changed} pixels of the page changed");
        anyhow::Ok(())
    };
    cx.update(|cx| history::rewind(&CHAT.into(), None, cx));
    stage.rest(600, cx).await;
    stage.click(&format!("rewind/to/{ASKED}"), cx).await?;
    stage.click("rewind/confirm", cx).await?;
    stays("rewound", true, cx).await?;
    stage.click("undo-rewind", cx).await?;
    stays("taken-back", false, cx).await?;
    stage.close(cx).await;
    say("ok - and it shows on as its chat is rewound to before the reply that made it, and back");
    Ok(())
}

/// A page of the chat shows beside it, what opens over the window lies over the page too, and the page
/// shows as before once that is closed.
async fn a_page_stands_beneath_what_opens(
    stage: &Stage,
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let (page, took) = open_page(stage, cx).await?;
    let before = page_pictured(stage, scale, cx).await?;
    stage.code(u16::from(b'K'), &[VK_CONTROL], cx).await;
    stage.rest(900, cx).await;
    let over = page_pictured(stage, scale, cx).await?;
    let changed = differ(&before, &over, 8);
    ensure!(changed > 2_000, "only {changed} pixels of it changed");
    stage.code(VK_ESCAPE, &[], cx).await;
    stage.rest(1500, cx).await;
    let after = page_pictured(stage, scale, cx).await?;
    for (name, picture) in [("before", &before), ("over", &over), ("after", &after)] {
        picture.save(folder.join(format!("page-{name}.png")))?;
    }
    let changed = differ(&before, &after, 24);
    ensure!(changed == 0, "{changed} pixels of it are not as they were");
    say(&format!(
        "ok - a page of the chat shows beside it within {} ms, and beneath what opens over the window",
        took.as_millis()
    ));
    // Back among the results it is listed as it looked.
    let size = WINDOW.map(|length| (length * scale) as u32);
    let listed = async |cx: &mut AsyncApp| {
        let place = stage.places(cx).await?;
        let place = *place.get(&page).context("it is not listed")?;
        let whole = stage.picture(size, cx).await?;
        let [x, y, width, height] = place.map(|length| (length * scale).round() as u32);
        anyhow::Ok(image::imageops::crop_imm(&whole, x, y, width, height).to_image())
    };
    stage.click("panel/back", cx).await?;
    stage.rest(1500, cx).await;
    let looks = listed(cx).await?;
    looks.save(folder.join("page-listed.png"))?;
    let light = looks
        .pixels()
        .filter(|pixel| pixel.0[..3].iter().all(|own| *own > 200));
    let light = light.count() as u32 * 100 / (looks.width() * looks.height());
    ensure!(
        light > 30,
        "its picture does not show: {light}% of it is light"
    );
    say("ok - and among what the chat made it is listed as it looked");
    Ok(())
}

/// The edge of a page makes that wider, and what the browser shows of it with it. The tabs of the panel stay
/// as wide as they are, and theirs leaves the page as it is.
async fn a_page_has_a_width_of_its_own(
    stage: &Stage,
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let wide = async |cx: &mut AsyncApp| {
        let places = stage.places(cx).await?;
        let [_, _, wide, _] = places.get("panel").context("there is no panel")?;
        anyhow::Ok(wide.round())
    };
    let drags = async |edge: &str, by: f32, cx: &mut AsyncApp| {
        let [x, y] = stage.middle(edge, cx).await?;
        stage.point_at([x, y], cx).await;
        stage.button([x, y], true);
        for part in 1..=6 {
            stage.rest(16, cx).await;
            stage.moves([x + by * part as f32 / 6., y], true);
        }
        stage.rest(60, cx).await;
        stage.button([x + by, y], false);
        stage.rest(900, cx).await;
        anyhow::Ok(())
    };
    // The page is on paper of its own, up to its edges.
    let fills = async |name: &str, cx: &mut AsyncApp| {
        let picture = page_pictured(stage, scale, cx).await?;
        picture.save(folder.join(format!("page-{name}.png")))?;
        let light = |x: u32| {
            let own = picture.get_pixel(x, picture.height() - 40);
            own.0[..3].iter().all(|own| *own > 200)
        };
        let bare = (4..picture.width() - 24).filter(|x| !light(*x)).count();
        ensure!(bare == 0, "{name}: {bare} columns of it are bare");
        anyhow::Ok(())
    };
    let whole = async |name: &str, cx: &mut AsyncApp| {
        let size = WINDOW.map(|length| (length * scale) as u32);
        let picture = stage.picture(size, cx).await?;
        picture.save(folder.join(format!("beside-{name}.png")))?;
        anyhow::Ok(())
    };
    let first = wide(cx).await?;
    open_page(stage, cx).await?;
    ensure!(wide(cx).await? == first, "it was never made wider");
    drags("grip/artifact", -180., cx).await?;
    let own = wide(cx).await?;
    ensure!(own == first + 180., "it is {own} wide, and was {first}");
    fills("wider", cx).await?;
    whole("the-page", cx).await?;
    stage.click("panel/back", cx).await?;
    stage.rest(600, cx).await;
    ensure!(wide(cx).await? == first, "the tabs went with it");
    whole("the-tabs", cx).await?;
    drags("grip/side panel", 70., cx).await?;
    ensure!(wide(cx).await? == first - 70., "the tabs have an edge too");
    open_page(stage, cx).await?;
    ensure!(wide(cx).await? == own, "it is no longer as it was made");
    fills("again", cx).await?;
    stage.click("panel/back", cx).await?;
    drags("grip/side panel", -70., cx).await?;
    say(
        "ok - a page has a width of its own beside its chat, and the tabs of the panel have theirs",
    );
    Ok(())
}

/// Customize has the place of a chat with a page beside it, which is as it was once its reader is back. Where no tabs stand
/// above, its heads move the window but where something of their own stands in them. The window of its sample is looked at
/// from elsewhere by the wheel and by a drag, and Center leads back; a template shows there while the pointer is on it,
/// and stays once it is pressed.
async fn customize_has_its_place(
    stage: &Stage,
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    /// Of a hundred pixels of the sample as many change by themselves at most, where its chats are at work.
    const BY_ITSELF: f32 = 3.;
    const RAIL: &str = "template/sidebar/rail";
    open_page(stage, cx).await?;
    let page = page_pictured(stage, scale, cx).await?;
    let place = stage.places(cx).await?["page/in"];
    cx.update(|cx| frame::customize("sidebar", cx));
    stage.rest(1500, cx).await;
    let whole = async |cx: &mut AsyncApp| {
        let size = WINDOW.map(|length| (length * scale) as u32);
        stage.picture(size, cx).await
    };
    let cut = |whole: &image::RgbaImage, place: [f32; 4]| {
        let [x, y, width, height] = place.map(|length| (length * scale).round() as u32);
        image::imageops::crop_imm(whole, x, y, width, height).to_image()
    };
    let places = stage.places(cx).await?;
    ensure!(!places.contains_key("page/in"), "the page shows on");
    // Its paper is white, and nothing there is now.
    let first = whole(cx).await?;
    first.save(folder.join("customize.png"))?;
    let over = cut(&first, place);
    let white = |pixel: &&image::Rgba<u8>| pixel.0[..3].iter().all(|own| *own > 235);
    let light = over.pixels().filter(white).count() * 100 / over.pixels().len();
    ensure!(light < 5, "the page shows through: {light}% of it is white");

    let tabs = async |on: bool, cx: &mut AsyncApp| {
        cx.update(|cx| look::set("top.tabs", on, cx));
        stage.rest(700, cx).await;
    };
    tabs(false, cx).await;
    for (name, part) in [
        ("settings/back", HTCLIENT),
        ("customize/restore", HTCLIENT),
        ("customize/view/Focused", HTCLIENT),
        ("customize/undo", HTCLIENT),
        ("customize/redo", HTCLIENT),
        ("customize/original", HTCLIENT),
        ("tab/Choices", HTCLIENT),
        ("minimize", HTMINBUTTON),
        ("maximize", HTMAXBUTTON),
        ("close", HTCLOSE),
    ] {
        let is = stage.part_at(stage.middle(name, cx).await?);
        ensure!(is == part, "the system takes {name} for {is}, not {part}");
    }
    let heads = stage.places(cx).await?;
    let [restores, choices] = ["customize/restore", "tab/Choices"].map(|name| heads[name]);
    for own in [restores, choices] {
        let free = [own[0] + own[2] + 24., own[1] + own[3] / 2.];
        let is = stage.part_at(free);
        ensure!(is == HTCAPTION, "a head of it is {is}, which moves nothing");
    }
    tabs(true, cx).await;
    // Away from every template, and from what stands in the head.
    let aside = [places["settings/back"][0] + 90., 12.];

    let floor = places["customize/window"];
    let middle = [floor[0] + floor[2] / 2., floor[1] + floor[3] / 2.];
    // How many of a hundred pixels of the sample are others than at first.
    let changed = async |name: &str, cx: &mut AsyncApp| {
        let now = whole(cx).await?;
        now.save(folder.join(format!("customize-{name}.png")))?;
        let [was, is] = [&first, &now].map(|whole| cut(whole, floor));
        anyhow::Ok(differ(&was, &is, 24) as f32 * 100. / is.pixels().len() as f32)
    };
    let is_as_at_first = async |name: &str, cx: &mut AsyncApp| {
        stage.rest(900, cx).await;
        let share = changed(name, cx).await?;
        ensure!(
            share < BY_ITSELF,
            "{name}: {share}% of the sample is another"
        );
        anyhow::Ok(())
    };
    let is_another = async |name: &str, cx: &mut AsyncApp| {
        stage.rest(900, cx).await;
        let share = changed(name, cx).await?;
        ensure!(
            share > BY_ITSELF * 2.,
            "{name}: only {share}% of the sample is another"
        );
        anyhow::Ok(())
    };
    is_as_at_first("rests", cx).await?;
    for way in [-1, 1] {
        for _ in 0..3 {
            stage.wheel(middle, way);
            stage.rest(40, cx).await;
        }
        is_another(if way < 0 { "nearer" } else { "further" }, cx).await?;
        stage.click("customize/center", cx).await?;
        is_as_at_first("centered", cx).await?;
    }
    stage.point_at(middle, cx).await;
    stage.button(middle, true);
    for part in 1..=6 {
        stage.rest(16, cx).await;
        stage.moves(
            [middle[0] + 30. * part as f32, middle[1] - 15. * part as f32],
            true,
        );
    }
    stage.button([middle[0] + 180., middle[1] - 90.], false);
    is_another("dragged", cx).await?;
    stage.click("customize/center", cx).await?;
    is_as_at_first("brought back", cx).await?;

    let own = |cx: &mut AsyncApp| cx.update(|cx| look::chosen(cx));
    let before = own(cx);
    // It is the last of them, below those in sight.
    let column = stage.middle("customize/body", cx).await?;
    for _ in 0..20 {
        stage.wheel(column, 1);
        stage.rest(40, cx).await;
    }
    stage.rest(700, cx).await;
    let at = stage.middle(RAIL, cx).await?;
    stage.point_at(at, cx).await;
    is_another("tried", cx).await?;
    ensure!(own(cx) == before, "to try one changed the look");
    stage.point_at(aside, cx).await;
    is_as_at_first("left", cx).await?;
    stage.click_at(at, cx).await;
    is_another("worn", cx).await?;
    ensure!(own(cx) != before, "a press on it changed nothing");
    stage.click("customize/undo", cx).await?;
    is_as_at_first("undone", cx).await?;
    ensure!(own(cx) == before, "Undo left something of it");

    stage.click("settings/back", cx).await?;
    stage.rest(1500, cx).await;
    ensure!(
        !stage.has("customize", cx).await?,
        "one does not come back from it"
    );
    let after = page_pictured(stage, scale, cx).await?;
    after.save(folder.join("page-after-customize.png"))?;
    let changed = differ(&page, &after, 24);
    ensure!(
        changed == 0,
        "{changed} pixels of the page are not as they were"
    );
    stage.click("panel/back", cx).await?;
    stage.rest(600, cx).await;
    say(
        "ok - Customize has the place of a chat, its sample goes with the wheel and a drag and shows what is tried, and the page that was left for it is as it was",
    );
    Ok(())
}

/// Moved to a display of another scale, everything is as large there as it was, drawn for that display's
/// pixels.
async fn it_is_sharp_on_every_display(
    stage: &mut Stage,
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let first = stage.places(cx).await?;
    for to in [1., 2., scale] {
        let (window, client) = stage.lies();
        let frame = [
            window.right - window.left - client.right,
            window.bottom - window.top - client.bottom,
        ];
        let [wide, high] = WINDOW.map(|length| (length * to).round() as i32);
        let moved = RECT {
            left: 40,
            top: 40,
            right: 40 + wide + frame[0],
            bottom: 40 + high + frame[1],
        };
        let dpi = (to * DPI).round() as usize;
        // SAFETY: as the system tells a window of its new display, with a place that lives as long.
        unsafe {
            let place = (&raw const moved) as isize;
            SendMessageW(stage.handle(), WM_DPICHANGED, dpi << 16 | dpi, place);
        }
        stage.set_scale(to);
        stage.rest(900, cx).await;
        let is = stage.update(cx, |window, _| window.scale_factor())?;
        ensure!(is == to, "at {to} it draws for {is}");
        let places = stage.places(cx).await?;
        for name in ["message", "search", "close", "new-tab", "send"] {
            let [was, is] = [&first, &places].map(|places| places.get(name).copied());
            let (was, is) = (was.context(name.to_owned())?, is.context(name.to_owned())?);
            let far = was
                .iter()
                .zip(is)
                .map(|(was, is)| (was - is).abs())
                .fold(0., f32::max);
            ensure!(
                far <= 1.5,
                "at {to} {name} is at {is:?}, and was at {was:?}"
            );
        }
        let part = stage.part_at(stage.middle("maximize", cx).await?);
        ensure!(part == HTMAXBUTTON, "at {to} its button is {part}");
        let size = WINDOW.map(|length| (length * to) as u32);
        let file = format!("whole-{}.png", (to * 100.).round());
        stage.picture(size, cx).await?.save(folder.join(file))?;
    }
    say("ok - on a display at 100%, 200% and back everything stands where it stood");
    Ok(())
}
