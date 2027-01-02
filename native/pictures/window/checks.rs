//! What web pages do in a real window, with what the system sends one.
use crate::{
    scenes::web::{
        Chat, ROW, SCROLLS, SWATCH, Stack, State, Swatches, VISUAL, VISUALS, colors, shown,
    },
    window::{Held, Key, Stage, keep_zoom},
};
use agent_studio_native::{
    frame::keys,
    look::{self, HasLook, Mode},
    web::{Content, Phase, Source, WebPage},
};
use anyhow::{Result, bail, ensure};
use gpui_kit::{App, AsyncApp, Entity, Window, WindowAppearance, point, px};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// How far a color of a page may be from the same one beside it: on a Mac a picture has the colors of the display, a
/// step of which is up to two of sRGB's.
const ALIKE: u8 = if cfg!(target_os = "macos") { 2 } else { 1 };

/// How far beneath what dims both. On a Mac the system dims a live page, by the colors of the display, and the window
/// what it draws itself, by those of sRGB: grays come out alike, and of a strong color what is dark a little brighter.
const DIMMED: u8 = if cfg!(target_os = "macos") { 21 } else { 3 };

/// How long what was drawn may take to be on the display.
const COMES: Duration = Duration::from_secs(10);

/// Every check there is on this system.
const ALL: &[&str] = &[
    "frame",
    #[cfg(windows)]
    "whole",
    "colors",
    "pages",
    "made",
    "chat",
    "opens",
    #[cfg(windows)]
    "returns",
    "files",
    #[cfg(target_os = "macos")]
    "strokes",
    #[cfg(target_os = "macos")]
    "covered",
    #[cfg(target_os = "macos")]
    "films",
    #[cfg(target_os = "macos")]
    "fields",
    #[cfg(target_os = "macos")]
    "many",
    #[cfg(target_os = "macos")]
    "saves",
    "photo",
    "pace",
];

/// Whether the check `name` runs: with none named, all of them do.
pub fn is_asked(name: &str, named: &[String]) -> bool {
    assert!(ALL.contains(&name), "{name} is not among the checks");
    named.is_empty() || named.iter().any(|named| named == name)
}

pub async fn run(
    named: &[String],
    say: &impl Fn(&str),
    folder: &Path,
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    if let Some(name) = named.iter().find(|name| !ALL.contains(&name.as_str())) {
        bail!("there is no check {name} here, but {}", ALL.join(", "));
    }
    let is_asked = |name: &str| is_asked(name, named);
    if is_asked("frame") {
        the_frame_follows_the_look(say, scale, cx).await?;
    }
    #[cfg(windows)]
    if is_asked("whole") {
        crate::whole::the_window_works(say, folder, scale, cx).await?;
    }
    if is_asked("colors") {
        colors_match(say, scale, cx).await?;
        what_is_drawn_later_covers(say, scale, cx).await?;
    }
    if is_asked("pages") {
        pages_work(say, scale, cx).await?;
    }
    if is_asked("made") {
        crate::made::a_page_follows_the_look(say, scale, cx).await?;
    }
    if is_asked("chat") {
        a_chat_scrolls(say, scale, cx).await?;
        crate::carried::a_visual_is_carried_along(say, scale, cx).await?;
    }
    if is_asked("opens") {
        crate::opens::a_closed_page_comes_back(say, scale, cx).await?;
        crate::opens::one_published_elsewhere_loads_again(say, scale, cx).await?;
    }
    #[cfg(windows)]
    if is_asked("returns") {
        crate::returns::a_chat_is_at_its_end_on_return(say, scale, cx).await?;
    }
    if is_asked("files") {
        crate::files::files_work(say, scale, cx).await?;
        crate::plays::videos_play_at_once(say, scale, cx).await?;
    }
    #[cfg(target_os = "macos")]
    crate::hands::run(is_asked, say, folder, scale, cx).await?;
    if is_asked("photo") {
        crate::photo::a_photo_shows(say, scale, cx).await?;
    }
    if is_asked("pace") {
        crate::pace::frames_keep_pace(say, scale, cx).await?;
    }
    Ok(())
}

/// The system draws the frame of a window dark or light as the look is, and as itself under System.
async fn the_frame_follows_the_look(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let stage = Stage::open("colors", [400., 300.], scale, cx).await?;
    let system = cx.update(|cx| {
        look::set("mode", "system", cx);
        cx.window_appearance() == WindowAppearance::Dark
    });
    for (preference, dark) in [
        ("light", false),
        ("dark", true),
        ("system", system),
        ("light", false),
    ] {
        cx.update(|cx| look::set("mode", preference, cx));
        stage.rest(400, cx).await;
        let is_dark = stage.is_framed_dark()?;
        ensure!(is_dark == dark, "under {preference} it is dark: {is_dark}");
        let mode = cx.update(|cx| cx.look().mode);
        ensure!((mode == Mode::Dark) == dark, "{preference} is {mode:?}");
    }
    let another = Stage::open("colors", [400., 300.], scale, cx).await?;
    ensure!(!another.is_framed_dark()?, "a new window is dark");
    say("ok - the frame of a window follows the look, and the system under System");
    another.close(cx).await;
    stage.close(cx).await;
    cx.update(|cx| look::set("mode", "dark", cx));
    Ok(())
}

/// Colors look the same in a page and beside it, whatever the display's own profile makes of them,
/// also dimmed.
async fn colors_match(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    // So high that the dialog lies below the swatches.
    let stage = Stage::open("swatches", [800., 900.], scale, cx).await?;
    let is_drawn = |_: &mut Window, cx: &mut App| {
        let page = &shown::<Swatches>(cx).read(cx).page;
        *page.read(cx).phase() == Phase::Shown
    };
    stage.until("the swatches", cx, is_drawn).await?;
    // A slow display shows the page a while after it was drawn.
    let began = Instant::now();
    loop {
        stage.rest(600, cx).await;
        let off = furthest(&stage, scale, cx).await?;
        if off <= ALIKE {
            break;
        }
        ensure!(
            began.elapsed() < COMES,
            "a color is {off} away from the page's"
        );
    }
    say("ok - pages and the window show 576 colors alike");
    cx.update(|cx| {
        let state = shown::<Swatches>(cx).clone();
        state.update(cx, |state, cx| {
            state.open = true;
            cx.notify();
        });
    });
    stage.rest(1200, cx).await;
    let off = furthest(&stage, scale, cx).await?;
    ensure!(
        off <= DIMMED,
        "under a dialog a color is {off} away from the page's"
    );
    say("ok - and so they do under a dialog");
    stage.close(cx).await;
    Ok(())
}

/// Pages and what the window draws cover one another in the order they are drawn in.
async fn what_is_drawn_later_covers(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let stage = Stage::open("stack", [400., 320.], scale, cx).await?;
    let are_drawn = |_: &mut Window, cx: &mut App| {
        let mut pages = shown::<Stack>(cx).read(cx).0.iter();
        pages.all(|page| *page.read(cx).phase() == Phase::Shown)
    };
    stage.until("both pages", cx, are_drawn).await?;
    let size = [400., 300.].map(|length| (length * scale) as u32);
    // A slow display shows them a while after they were drawn.
    let began = Instant::now();
    loop {
        stage.rest(600, cx).await;
        let picture = stage.picture(size, cx).await?;
        let wrong = [
            ([50., 50.], 0, "the first page"),
            ([125., 50.], 1, "the window over it"),
            ([175., 150.], 2, "the second page over both"),
            ([250., 150.], 2, "the second page over the window"),
            ([320., 250.], 2, "the second page alone"),
        ]
        .into_iter()
        .find_map(|(at, channel, what)| {
            let [x, y] = at.map(|at: f32| (at * scale) as u32);
            let pixel = picture.get_pixel(x, y).0;
            let strongest = (0..3).max_by_key(|channel| pixel[*channel]);
            (strongest != Some(channel)).then_some((what, pixel))
        });
        let Some((what, pixel)) = wrong else { break };
        ensure!(began.elapsed() < COMES, "not {what}: {pixel:?}");
    }
    say("ok - pages and the window's own drawing cover one another in their order");
    stage.close(cx).await;
    Ok(())
}

/// How far any swatch of the page is from the one drawn beside it, by the channel furthest apart.
async fn furthest(stage: &Stage, scale: f32, cx: &AsyncApp) -> Result<u8> {
    let wide = ROW as f32 * SWATCH;
    let size = [wide * 2., 400.].map(|length| (length * scale) as u32);
    let picture = stage.picture(size, cx).await?;
    let mut furthest = 0;
    for at in 0..colors().len() {
        let (row, column) = (at / ROW, at % ROW);
        // A blur mixes the outermost ones with what lies beside them.
        if column == 0 || column + 1 == ROW || row == 0 {
            continue;
        }
        let pixel = |left: f32| {
            let x = (left + (column as f32 + 0.5) * SWATCH) * scale;
            let y = (row as f32 + 0.5) * SWATCH * scale;
            picture.get_pixel(x as u32, y as u32).0
        };
        for (page, window) in pixel(0.).into_iter().zip(pixel(wide)) {
            furthest = furthest.max(page.abs_diff(window));
        }
    }
    Ok(furthest)
}

/// Where the sample screen has its parts, in the window (../samples/screen.html).
const RUN: [f32; 2] = [1036., 235.];
const NAME: [f32; 2] = [907., 235.];

/// The pointer, the keyboard and the wheel reach the pages, and leave them.
async fn pages_work(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    let stage = Stage::open("web", [1200., 720.], scale, cx).await?;
    // With the keys the app gives its window, one of which is Shift and Tab.
    cx.update(keys::follow);
    let took = stage.shown(cx).await?;
    say(&format!(
        "ok - six pages show within {} ms",
        took.as_millis()
    ));
    let heard = |what: &'static str| {
        move |_: &mut Window, cx: &mut App| {
            let state = shown::<State>(cx).read(cx);
            state.heard.iter().any(|heard| heard == what)
        }
    };
    let forget = |cx: &mut AsyncApp| {
        cx.update(|cx| {
            let state = shown::<State>(cx).clone();
            state.update(cx, |state, _| state.heard.clear());
        });
    };

    stage.point_at(RUN, cx).await;
    stage.until("the hover", cx, heard("hovered")).await?;
    names_its_cursor(&stage, cx).await?;
    say("ok - a page answers the pointer and names its cursor");

    stage.click_at(RUN, cx).await;
    stage.until("the click", cx, heard("clicked")).await?;
    let in_page = |name: &'static str| {
        move |window: &mut Window, cx: &mut App| {
            let page = shown::<State>(cx).read(cx).page(name).clone();
            page.read(cx).has_focus(window, cx)
        }
    };
    stage.until("the focus", cx, in_page("screen")).await?;
    stage.click_at(NAME, cx).await;
    stage.until("the field", cx, heard("focus name")).await?;
    stage.write("abc", cx).await;
    let typed = stage.until("the text", cx, heard("typed abc")).await;
    typed.map_err(|error| {
        let all = cx.update(|cx| shown::<State>(cx).read(cx).heard.join(", "));
        error.context(format!("the page heard {all}"))
    })?;
    say("ok - clicks and typing reach it, and the window knows it has the keyboard");

    forget(cx);
    stage.key(Key::Tab, &[], cx).await;
    stage
        .until("Tab to the button", cx, heard("focus run"))
        .await?;
    stage.key(Key::Tab, &[], cx).await;
    stage
        .until("Tab to the link", cx, heard("focus link"))
        .await?;
    stage.key(Key::Tab, &[], cx).await;
    stage
        .until("Tab past the last", cx, in_page("model"))
        .await?;
    forget(cx);
    stage.key(Key::Tab, &[Held::Shift], cx).await;
    stage.until("Shift+Tab back", cx, in_page("screen")).await?;
    stage
        .until("its last element", cx, heard("focus link"))
        .await?;
    forget(cx);
    stage.key(Key::Tab, &[Held::Shift], cx).await;
    stage
        .until("Shift+Tab to the button", cx, heard("focus run"))
        .await?;
    say("ok - Tab goes through a page and on, and Shift+Tab back into it and through it");

    let zoom = |cx: &App| look::settings(cx).zoom;
    let before = cx.update(|cx| zoom(cx));
    stage.key(Key::Plus, &[Held::Main], cx).await;
    stage
        .until("the zoom", cx, move |_, cx| zoom(cx) > before)
        .await?;
    // It names Ctrl alone, which a Mac's key has not.
    for key in ["key Ctrl+=", "key ="] {
        ensure!(
            !stage.update(cx, |window, cx| heard(key)(window, cx))?,
            "the page heard a key of the window's"
        );
    }
    cx.update(|cx| {
        look::step_zoom(None, cx);
        keep_zoom(scale, cx);
    });
    stage.rest(300, cx).await;
    say("ok - the window's own keys work while a page has the keyboard");

    stage.wheel([594., 174.], 2);
    stage
        .until("the artifact's scroll", cx, |_, cx| {
            let artifact = shown::<State>(cx).read(cx).page("artifact").read(cx);
            matches!(
                artifact.source(),
                Source::App(Content::Artifact { scroll, .. }) if !scroll.is_empty()
            )
        })
        .await?;
    say("ok - the wheel scrolls an artifact, which says where it was left");
    stage.close(cx).await;
    Ok(())
}

/// Where the sample screen has its link, and nothing.
const LINK: [f32; 2] = [879., 277.];
const BARE: [f32; 2] = [1100., 300.];

/// The cursor is what the page wants it to be.
#[cfg(target_os = "macos")]
async fn names_its_cursor(stage: &Stage, cx: &AsyncApp) -> Result<()> {
    use objc2::sel;
    for (at, name, cursor) in [
        (LINK, "hand", sel!(pointingHandCursor)),
        (NAME, "text", sel!(IBeamCursor)),
        (BARE, "arrow", sel!(arrowCursor)),
    ] {
        let began = std::time::Instant::now();
        while !stage.is_cursor(at, cursor, cx).await {
            ensure!(began.elapsed() < Duration::from_secs(5), "no {name} cursor");
        }
    }
    Ok(())
}

/// The cursor is what the page wants it to be.
#[cfg(windows)]
async fn names_its_cursor(stage: &Stage, cx: &AsyncApp) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDC_ARROW, IDC_HAND, IDC_IBEAM, LoadCursorW,
    };
    for (at, name, cursor) in [
        (LINK, "hand", IDC_HAND),
        (NAME, "text", IDC_IBEAM),
        (BARE, "arrow", IDC_ARROW),
    ] {
        // SAFETY: the system's own cursors.
        let expected = unsafe { LoadCursorW(std::ptr::null_mut(), cursor) };
        let began = std::time::Instant::now();
        while stage.cursor_at(at, cx).await != expected {
            ensure!(began.elapsed() < Duration::from_secs(5), "no {name} cursor");
        }
    }
    Ok(())
}

/// A long chat of visuals keeps few of them live and scrolls as one of text does.
async fn a_chat_scrolls(say: &impl Fn(&str), scale: f32, cx: &mut AsyncApp) -> Result<()> {
    let stage = Stage::open("chat", [1200., 720.], scale, cx).await?;
    let on_screen_show = |_: &mut Window, cx: &mut App| {
        let chat = shown::<Chat>(cx).read(cx);
        let pages = chat.on_screen(cx);
        !pages.is_empty() && pages.iter().all(|(_, phase)| *phase == Phase::Shown)
    };
    let first = stage.until("the first visuals", cx, on_screen_show).await?;
    say(&format!(
        "ok - a chat's first visuals show within {} ms",
        first.as_millis()
    ));
    stage.rest(500, cx).await;

    let offset = |cx: &App| shown::<Chat>(cx).read(cx).scroll.offset().y.as_f32();
    let place = |at: usize, down: f32| [600., at as f32 * VISUAL + down];
    // One that cannot scroll leaves the wheel to the chat, once it is as high as what it shows.
    let began = Instant::now();
    while cx.update(|cx| offset(cx)) == 0. {
        ensure!(began.elapsed() < COMES, "the chat's scroll never came");
        stage.wheel(place(0, 120.), 1);
        stage.rest(1000, cx).await;
    }
    let moved = cx.update(|cx| offset(cx));
    say(&format!(
        "ok - the wheel over a visual scrolls the chat, by {} px",
        -moved
    ));
    // One that scrolls keeps it until it is at its end, and then gives it to the next movement.
    stage.rest(700, cx).await;
    let over = place(SCROLLS, 130. + moved);
    stage.point_at(over, cx).await;
    stage.rest(200, cx).await;
    stage.wheel(over, 1);
    stage.rest(700, cx).await;
    ensure!(
        cx.update(|cx| offset(cx)) == moved,
        "the chat scrolled with the visual"
    );
    for _ in 0..40 {
        stage.wheel(over, 2);
        stage.rest(20, cx).await;
    }
    ensure!(
        cx.update(|cx| offset(cx)) == moved,
        "one movement went on in the chat"
    );
    stage.rest(900, cx).await;
    stage.wheel(over, 1);
    stage
        .until("the chat's scroll again", cx, move |_, cx| {
            offset(cx) < moved
        })
        .await?;
    say("ok - a visual that scrolls keeps the wheel until its end, then the chat has it");

    // Through the whole chat, a visual at a time.
    let mut slowest = Duration::ZERO;
    let mut most = 0;
    for at in (3..VISUALS - 3).step_by(3) {
        scroll_to(at, cx);
        stage.rest(60, cx).await;
        slowest = slowest.max(stage.until("the visuals", cx, on_screen_show).await?);
        most = most.max(cx.update(|cx| shown::<Chat>(cx).read(cx).live(cx)));
    }
    ensure!(most <= 9, "{most} of {VISUALS} visuals were live at once");
    say(&format!(
        "ok - at most {most} of {VISUALS} visuals are live, the slowest shown within {} ms",
        slowest.as_millis()
    ));
    scroll_to(0, cx);
    stage.rest(60, cx).await;
    let page =
        |at: usize, cx: &App| -> Entity<WebPage> { shown::<Chat>(cx).read(cx).pages[at].clone() };
    let stands = cx.update(|cx| page(0, cx).read(cx).stands());
    ensure!(stands, "nothing stood for a visual scrolled back to");
    stage
        .until("the first visuals again", cx, on_screen_show)
        .await?;
    say("ok - a visual scrolled back to shows its last picture until it is live");
    stage.close(cx).await;
    Ok(())
}

fn scroll_to(at: usize, cx: &mut AsyncApp) {
    cx.update(|cx| {
        let state = shown::<Chat>(cx).clone();
        state.update(cx, |chat, cx| {
            let down = at as f32 * VISUAL;
            chat.scroll.set_offset(point(px(0.), px(-down)));
            cx.notify();
        });
    });
}
