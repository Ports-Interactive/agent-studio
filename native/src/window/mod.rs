//! The app's window (docs/MIGRATION-2.0.md, ticket 2): opened, hidden in the tray as it closes,
//! built again on demand, and what the app does as it quits or restarts to update. `Studio` holds
//! what stands behind it, for the app's life, whichever window shows.
pub mod handle;

use crate::{
    badge::Badge,
    chats::Chats,
    client::Client,
    desktop::{Ask, Desktop},
    health::{Reason, Said},
    identity::{IDENTIFIER, PRODUCT_NAME},
    look,
    shell::{Place, Shell},
    tray::Tray,
    updates::{Status, Updates},
    watchdog::Watchdog,
};
use agent_studio_core::{App as Core, has_owned_work, owned_tokens, panics, release_owned_work};
use agent_studio_core::{runtime, sends, thaw_held};
use anyhow::Context as _;
use futures::{StreamExt, channel::mpsc::UnboundedReceiver};
use gpui_kit::{
    App, AppContext as _, BorrowAppContext, Bounds, Entity, Focusable, Global, IntoElement,
    KeyBinding, KeyDownEvent, MouseDownEvent, MouseMoveEvent, ScrollEvent, Styled, Task,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, actions, base::Root,
    canvas, point, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

actions!(window, [ReloadWindow, ZoomIn, ZoomOut, ZoomReset]);

/// A key held with Ctrl, or with Command on macOS.
macro_rules! with_ctrl {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

/// How large the window opens and how small it may be, as 1.x's (src-tauri/tauri.conf.json).
const SIZE: (f32, f32) = (1380., 900.);
const SMALLEST: (f32, f32) = (840., 640.);

/// What stands behind the window, for the app's life.
pub struct Studio {
    pub core: Core,
    pub client: Client,
    pub desktop: Desktop,
    pub badge: Badge,
    pub tray: Tray,
    pub updates: Updates,
    pub update_status: Entity<Status>,
    pub watchdog: Watchdog,
    pub chats: Entity<Chats>,
    window: Option<(WindowHandle<Root>, Entity<Shell>)>,
    /// Quit was chosen, so closing the window ends the app.
    quitting: bool,
    /// The app releases its work and then ends.
    ending: bool,
    frame: Frame,
}

impl Global for Studio {}

/// The frame the window was last asked for, which tells whether it draws (health.rs).
#[derive(Default)]
struct Frame {
    asked: bool,
    drawn: Rc<Cell<bool>>,
}

/// Presses, pointer moves, keys and wheel turns that reached the window since it last said so.
static INPUTS: AtomicU64 = AtomicU64::new(0);

/// Everything `Studio` starts with but its windows.
pub struct Parts {
    pub core: Core,
    pub client: Client,
    pub desktop: Desktop,
    pub tray: Tray,
    pub updates: Updates,
    pub update_status: Entity<Status>,
    pub watchdog: Watchdog,
}

impl Studio {
    /// Keeps `parts` for the app's life, and does what other threads ask of the window from now
    /// on (`asked`).
    pub fn start(parts: Parts, mut asked: UnboundedReceiver<Ask>, cx: &mut App) {
        let chats = Chats::new(&parts.client, cx);
        let badge = Badge::new();
        let counted = badge.clone();
        cx.observe(&chats, move |chats, cx| {
            counted.show(chats.read(cx).pending())
        })
        .detach();
        cx.set_global(Self {
            core: parts.core,
            client: parts.client,
            desktop: parts.desktop,
            badge,
            tray: parts.tray,
            updates: parts.updates,
            update_status: parts.update_status,
            watchdog: parts.watchdog,
            chats,
            window: None,
            quitting: false,
            ending: false,
            frame: Frame::default(),
        });
        cx.on_action(|_: &ReloadWindow, cx| reload(cx));
        bind_keys(cx);
        cx.spawn(async move |cx| {
            while let Some(ask) = asked.next().await {
                cx.update(|cx| match ask {
                    Ask::Show => show(cx),
                    Ask::Open(target) => {
                        show(cx);
                        if let Some((_, shell)) = &cx.global::<Studio>().window {
                            let shell = shell.clone();
                            shell.update(cx, |shell, cx| shell.open(&target, cx));
                        }
                    }
                    Ask::Reload => reload(cx),
                    Ask::Quit => quit(cx),
                });
            }
        })
        .detach();
    }

    pub fn update<R>(
        cx: &mut impl BorrowAppContext,
        update: impl FnOnce(&mut Self, &mut dyn std::any::Any) -> R,
    ) -> R {
        cx.update_global(|studio: &mut Self, _| update(studio, &mut ()))
    }
}

/// The keys that work whatever the window shows, web pages included (src/web/page.rs).
pub fn bind_keys(cx: &mut App) {
    cx.on_action(|_: &ZoomIn, cx| look::step_zoom(Some(true), cx));
    cx.on_action(|_: &ZoomOut, cx| look::step_zoom(Some(false), cx));
    cx.on_action(|_: &ZoomReset, cx| look::step_zoom(None, cx));
    cx.bind_keys([
        KeyBinding::new(with_ctrl!("r"), ReloadWindow, None),
        KeyBinding::new(with_ctrl!("="), ZoomIn, None),
        KeyBinding::new(with_ctrl!("+"), ZoomIn, None),
        KeyBinding::new(with_ctrl!("-"), ZoomOut, None),
        KeyBinding::new(with_ctrl!("0"), ZoomReset, None),
    ]);
}

/// How a window shows.
struct Opening {
    bounds: Option<WindowBounds>,
    place: Place,
    shown: bool,
    minimized: bool,
    focused: bool,
}

/// Opens the window, or only builds it, for the tray to show later.
pub fn open(shown: bool, cx: &mut App) -> Task<anyhow::Result<()>> {
    open_as(
        Opening {
            bounds: None,
            place: Place::default(),
            shown,
            minimized: false,
            focused: shown,
        },
        cx,
    )
}

fn open_as(opening: Opening, cx: &mut App) -> Task<anyhow::Result<()>> {
    let chats = cx.global::<Studio>().chats.clone();
    let bounds = opening.bounds.unwrap_or_else(|| {
        let display = cx.primary_display().map(|display| display.bounds().size);
        let within = |length: f32, display: Option<gpui_kit::Pixels>| {
            display.map_or(px(length), |display| px(length).min(display))
        };
        let open = size(
            within(SIZE.0, display.map(|display| display.width)),
            within(SIZE.1, display.map(|display| display.height)),
        );
        WindowBounds::Windowed(Bounds::centered(None, open, cx))
    });
    let options = WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(PRODUCT_NAME.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(19.))),
        }),
        focus: opening.focused,
        show: opening.shown,
        window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
        app_id: Some(IDENTIFIER.into()),
        ..WindowOptions::default()
    };
    let made = Rc::new(RefCell::new(None));
    let making = made.clone();
    let window = cx.open_window(options, move |window, cx| {
        let shell = cx.new(|cx| Shell::new(opening.place, chats, cx));
        *making.borrow_mut() = handle::of(window).map(|native| (shell.clone(), native));
        window.focus(&shell.focus_handle(cx), cx);
        if opening.minimized {
            window.minimize_window();
        }
        window.on_window_should_close(cx, should_close);
        window
            .observe_window_appearance(|window, cx| look::system_changed(window.appearance(), cx))
            .detach();
        cx.new(|cx| Root::new(shell, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = window.await?;
        let made = made.borrow_mut().take();
        let (shell, native) = made.context("the window has no handle")?;
        cx.update(|cx| {
            let studio = cx.global_mut::<Studio>();
            studio.window = Some((window, shell));
            studio.frame = Frame::default();
            studio.desktop.attach(native);
            studio.badge.attach(native);
        });
        Ok(())
    })
}

/// Shows the window in front, wherever it is: hidden in the tray, minimized or behind others.
pub fn show(cx: &mut App) {
    let studio = cx.global::<Studio>();
    let native = studio.desktop.window();
    let Some((window, _)) = studio.window.clone() else {
        // It is being built.
        return;
    };
    if let Some(native) = native {
        handle::reveal(native);
    }
    if cfg!(target_os = "macos") {
        cx.activate(true);
    }
    let _ = window.update(cx, |_, window, _| window.activate_window());
}

/// Builds the window again, on what it showed, with replies and everything else running on: the
/// tray's Reload window and Ctrl+R, whatever froze its picture, and a window that stopped drawing.
pub fn reload(cx: &mut App) {
    let studio = cx.global_mut::<Studio>();
    if studio.ending || studio.updates.installing() {
        return;
    }
    // None while one is being built.
    let Some((old, shell)) = studio.window.take() else {
        return;
    };
    studio.watchdog.keep_minutes(Reason::Reload);
    let native = studio.desktop.window();
    let place = shell.read(cx).place().clone();
    let bounds = old.update(cx, |_, window, _| {
        (window.window_bounds(), window.is_window_active())
    });
    let (bounds, focused) = bounds.map_or((None, true), |(bounds, active)| (Some(bounds), active));
    let opening = Opening {
        bounds,
        place,
        shown: native.is_none_or(handle::visible),
        minimized: native.is_some_and(handle::minimized),
        focused,
    };
    let opened = open_as(opening, cx);
    cx.spawn(async move |cx| match opened.await {
        Ok(()) => {
            let _ = old.update(cx, |_, window, _| window.remove_window());
        }
        Err(error) => {
            eprintln!("The window could not be built again: {error:#}");
            // The old one stays, as it is.
            cx.update(|cx| cx.global_mut::<Studio>().window = Some((old, shell)));
        }
    })
    .detach();
}

/// Whether the window may close now, and what happens as it does.
fn should_close(_: &mut Window, cx: &mut App) -> bool {
    let studio = cx.global_mut::<Studio>();
    // Restart to update is already stopping work; its installer ends the app.
    if studio.updates.installing() || studio.ending {
        return false;
    }
    // The app keeps running in the tray, with its replies, relay jobs and parked CLIs, until Quit
    // is chosen there.
    if studio.tray.keeps_running() && !studio.quitting {
        if let Some(window) = studio.desktop.window() {
            handle::hide(window);
        }
        if cfg!(target_os = "macos") {
            cx.hide();
        }
        return false;
    }
    end(cx)
}

/// Closes the window as its own button does.
pub fn close(window: &mut Window, cx: &mut App) {
    if should_close(window, cx) {
        window.remove_window();
    }
}

/// Ends the app as closing its window did before the tray: owned work is released and an idle app
/// installs a downloaded update.
pub fn quit(cx: &mut App) {
    let studio = cx.global_mut::<Studio>();
    if studio.ending || studio.updates.installing() {
        return;
    }
    studio.quitting = true;
    end(cx);
}

/// Ends the app, at once when nothing it owns runs, or once that was released. Returns whether the
/// window may go now.
fn end(cx: &mut App) -> bool {
    let studio = cx.global_mut::<Studio>();
    studio.ending = true;
    // The window's last minutes, which tell what a window quit for freezing did.
    studio.watchdog.keep_minutes(Reason::Quit);
    // An idle app installs a downloaded update as it closes, without starting again.
    let update = studio.updates.take_for_close();
    let core = studio.core.clone();
    if update.is_none() && !has_owned_work(&core) {
        leave(cx);
        return true;
    }
    // Nothing the app sends by itself begins while it quits.
    let paused = sends::pause(&core);
    for token in owned_tokens(&core) {
        token.cancel();
    }
    let updates = studio.updates.clone();
    let work = runtime::spawn(async move {
        release_owned_work(&core).await;
        if let Some(update) = update {
            let _ = panics::spawn_blocking(move || updates.install_on_close(update)).await;
        }
        // The app ends with it.
        std::mem::forget(paused);
    });
    cx.spawn(async move |cx| {
        let _ = work.await;
        cx.update(leave);
    })
    .detach();
    false
}

/// Ends the app now.
fn leave(cx: &mut App) {
    let studio = cx.global::<Studio>();
    studio.watchdog.stop();
    thaw_held(&studio.core);
    cx.quit();
}

/// Installs the ready update and starts the app again, once the work it owns was released, or says
/// why it must wait.
pub fn restart_to_update(cx: &mut App) -> Result<(), String> {
    let studio = cx.global::<Studio>();
    let package = studio.updates.take()?;
    // The window's last minutes, as for any quit.
    studio.watchdog.keep_minutes(Reason::Update);
    let (core, updates) = (studio.core.clone(), studio.updates.clone());
    // Nothing the app sends by itself begins meanwhile, and what is due goes if it stays.
    let paused = sends::pause(&core);
    runtime::spawn(async move {
        release_owned_work(&core).await;
        let _ = panics::spawn_blocking(move || updates.install(package)).await;
        drop(paused);
    });
    Ok(())
}

/// What the window says of itself, for the watch (health.rs): whether the frame it was asked for
/// last came, and asks for another.
pub fn say(cx: &mut App) -> Option<Said> {
    let studio = cx.try_global::<Studio>()?;
    let (window, _) = studio.window.clone()?;
    let visible = studio.desktop.window().is_some_and(handle::shown);
    let (asked, drawn) = (studio.frame.asked, studio.frame.drawn.take());
    let mark = Rc::new(Cell::new(false));
    let next = mark.clone();
    let focused = window
        .update(cx, |_, window, _| {
            if visible {
                window.on_next_frame(move |_, _| next.set(true));
            }
            window.is_window_active()
        })
        .ok()?;
    cx.global_mut::<Studio>().frame = Frame {
        asked: visible,
        drawn: mark,
    };
    Some(Said {
        visible,
        painted: (visible && asked).then_some(drawn),
        inputs: INPUTS.swap(0, Ordering::Relaxed),
        focused,
    })
}

/// Counts what the user does over the window. It draws nothing.
pub fn counts_input() -> impl IntoElement {
    fn count() {
        INPUTS.fetch_add(1, Ordering::Relaxed);
    }
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseDownEvent, phase, _, _| {
                if phase.capture() {
                    count();
                }
            });
            window.on_mouse_event(|_: &MouseMoveEvent, phase, _, _| {
                if phase.capture() {
                    count();
                }
            });
            window.on_mouse_event(|_: &ScrollEvent, phase, _, _| {
                if phase.capture() {
                    count();
                }
            });
            window.on_key_event(|_: &KeyDownEvent, phase, _, _| {
                if phase.capture() {
                    count();
                }
            });
        },
    )
    .absolute()
}
