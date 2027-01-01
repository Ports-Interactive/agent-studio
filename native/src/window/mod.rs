//! The app's window: opened, hidden in the tray as it closes,
//! built again on demand, and what the app does as it quits or restarts to update. `Studio` holds
//! what stands behind it, for the app's life, whichever window shows.
mod alerted;
pub mod handle;

use crate::{
    badge::Badge,
    composer,
    desktop::{Ask, Desktop},
    health::{Reason, Said},
    identity::{IDENTIFIER, PRODUCT_NAME},
    look,
    model::HasModel,
    shell::Shell,
    sidebar,
    start_times::mark,
    tray::Tray,
    updates::{Status, Updates},
    watchdog::Watchdog,
    web,
};
use agent_studio_core::{
    App as Core, has_owned_work, owned_tokens, panics, release_for_good, release_owned_work,
};
use agent_studio_core::{cut_off, runtime, sends, thaw_held};
use anyhow::Context as _;
use futures::{FutureExt, StreamExt, channel::mpsc::UnboundedReceiver, future};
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
    time::Duration,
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

/// How long the app waits, as it ends, for what was written and changed a moment ago to be saved.
const SAVED_WITHIN: Duration = Duration::from_secs(2);

/// How long after an update began to install the app sees whether it still does, where the system has it quit.
const ASKED_AGAIN: Duration = Duration::from_millis(500);

/// What stands behind the window, for the app's life.
pub struct Studio {
    pub core: Core,
    pub desktop: Desktop,
    pub badge: Badge,
    pub tray: Tray,
    pub updates: Updates,
    pub update_status: Entity<Status>,
    pub watchdog: Watchdog,
    window: Option<WindowHandle<Root>>,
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
        let badge = Badge::new();
        let counted = badge.clone();
        // What waits for the user, whichever window shows.
        let waiting = sidebar::waiting_chats(cx);
        cx.observe(&waiting, move |waiting, cx| counted.show(*waiting.read(cx)))
            .detach();
        cx.set_global(Self {
            core: parts.core,
            desktop: parts.desktop,
            badge,
            tray: parts.tray,
            updates: parts.updates,
            update_status: parts.update_status,
            watchdog: parts.watchdog,
            window: None,
            quitting: false,
            ending: false,
            frame: Frame::default(),
        });
        cx.on_action(|_: &ReloadWindow, cx| reload(cx));
        bind_keys(cx);
        cx.on_quit_requested(quit_for_the_system);
        cx.spawn(async move |cx| {
            while let Some(ask) = asked.next().await {
                cx.update(|cx| match ask {
                    Ask::Show => show(cx),
                    Ask::Open(target) => {
                        show(cx);
                        alerted::follow(target, cx);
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

/// Has what goes on by itself, in other chats above all, drawn a little at a time while something moves in the window
/// (`App::tell_as_news`). None of these tells of where its user goes or what they open there, which shows at once, and
/// of which assistive technology hears at once.
pub fn draws_news_in_turns(cx: &mut App) {
    let (model, watch) = (cx.model().clone(), sidebar::pending_watch(cx));
    cx.tell_as_news(&model.workspace);
    cx.tell_as_news(&model.replies);
    cx.tell_as_news(&watch);
    cx.tell_as_news(&model.accounts);
    cx.tell_as_news(&model.background);
    cx.tell_as_news(&model.reservations);
    cx.tell_as_news(&model.resources);
    cx.tell_as_news(&model.clock);
    cx.tell_as_news(&model.flows);
    cx.tell_as_news(&model.link);
    cx.tell_as_news(&model.clis);
    cx.tell_as_news(&model.cli_updates);
    cx.tell_as_news(&model.sources);
    cx.tell_at_once(&model.nav);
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
        // Its key without Shift leads to Now, and Windows tells of what Shift makes of it.
        KeyBinding::new(with_ctrl!("shift-0"), ZoomReset, None),
        KeyBinding::new(with_ctrl!(")"), ZoomReset, None),
    ]);
}

/// How a window shows.
struct Opening {
    bounds: Option<WindowBounds>,
    shown: bool,
    minimized: bool,
    focused: bool,
}

/// Opens the window, or only builds it, for the tray to show later.
pub fn open(shown: bool, cx: &mut App) -> Task<anyhow::Result<()>> {
    open_as(
        Opening {
            bounds: None,
            shown,
            minimized: false,
            focused: shown,
        },
        cx,
    )
}

fn open_as(opening: Opening, cx: &mut App) -> Task<anyhow::Result<()>> {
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
            // The shell has them moved with what stands beneath them (frame/mac_buttons.rs).
            traffic_light_position: Some(point(px(18.), px(22.))),
        }),
        focus: opening.focused,
        show: opening.shown,
        // It is moved by its head here (ui/title_bar.rs). macOS 27 would have each press on what stands there wait for a
        // second one, and take two quick ones, as on Back, for a double click that zooms the window.
        app_owns_titlebar_drag: true,
        window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
        app_id: Some(IDENTIFIER.into()),
        // One that stands beside the window its user is in moves as smoothly, as a page does, and so does it all
        // while the computer saves energy: GPUI has it at 30 frames a second then.
        inactive_frame_interval: None,
        low_power_frame_interval: None,
        ..WindowOptions::default()
    };
    let made = Rc::new(RefCell::new(None));
    let making = made.clone();
    let window = cx.open_window(options, move |window, cx| {
        let shell = cx.new(|cx| Shell::new(window, cx));
        *making.borrow_mut() = shell.update(cx, |_, cx| handle::follow(window, cx));
        window.focus(&shell.focus_handle(cx), cx);
        if opening.minimized {
            window.minimize_window();
        }
        window.on_next_frame(|_, _| mark("the first frame"));
        // It hides, or goes with the app, and never by itself.
        window.on_window_should_close(cx, |window, cx| {
            close(window, cx);
            false
        });
        window
            .observe_window_appearance(|window, cx| look::system_changed(window.appearance(), cx))
            .detach();
        cx.new(|cx| Root::new(shell, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = window.await?;
        let made = made.borrow_mut().take();
        let native = made.context("the window has no handle")?;
        cx.update(|cx| {
            let studio = cx.global_mut::<Studio>();
            studio.window = Some(window);
            studio.frame = Frame::default();
            studio.desktop.attach(native);
            studio.badge.attach(native);
            web::wait_in(opening.shown.then(|| window.into()), cx);
        });
        Ok(())
    })
}

/// Shows the window in front, wherever it is: hidden in the tray, minimized or behind others.
pub fn show(cx: &mut App) {
    let studio = cx.global::<Studio>();
    let native = studio.desktop.window();
    let Some(window) = studio.window else {
        // It is being built.
        return;
    };
    if let Some(native) = native {
        handle::reveal(native);
    }
    web::wait_in(Some(window.into()), cx);
    if cfg!(target_os = "macos") {
        cx.activate(true);
    }
    let _ = window.update(cx, |_, window, _| window.activate_window());
}

/// The window, shown in front, for what is asked of it while it is hidden.
pub fn shown(cx: &mut App) -> Option<WindowHandle<Root>> {
    cx.try_global::<Studio>()?;
    show(cx);
    cx.global::<Studio>().window
}

/// Builds the window again, on what it showed, with replies and everything else running on: the
/// tray's Reload window and Ctrl+R, whatever froze its picture, and a window that stopped drawing.
pub fn reload(cx: &mut App) {
    let studio = cx.global_mut::<Studio>();
    if studio.ending || studio.updates.installing() {
        return;
    }
    // None while one is being built.
    let Some(old) = studio.window.take() else {
        return;
    };
    studio.watchdog.keep_minutes(Reason::Reload);
    let native = studio.desktop.window();
    let bounds = old.update(cx, |_, window, _| {
        (window.window_bounds(), window.is_window_active())
    });
    let (bounds, focused) = bounds.map_or((None, true), |(bounds, active)| (Some(bounds), active));
    let opening = Opening {
        bounds,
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
            cx.update(|cx| cx.global_mut::<Studio>().window = Some(old));
        }
    })
    .detach();
}

/// Closes the window, as its own button does and the system asks for it.
pub fn close(_: &mut Window, cx: &mut App) {
    let studio = cx.global_mut::<Studio>();
    // Restart to update is already stopping work; its installer ends the app.
    if studio.updates.installing() || studio.ending {
        return;
    }
    // The app keeps running in the tray, with its replies, relay jobs and parked CLIs, until Quit
    // is chosen there.
    if studio.tray.keeps_running() && !studio.quitting {
        if let Some(window) = studio.desktop.window() {
            handle::hide(window);
        }
        web::wait_in(None, cx);
        return;
    }
    end(cx);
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

/// Quits as macOS has it, from the Dock's menu or because its user logs out: it waits until the app has
/// ended. One that installs an update ends with that, and here where that failed.
fn quit_for_the_system(cx: &mut App) {
    quit(cx);
    if cx.global::<Studio>().updates.installing() {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(ASKED_AGAIN).await;
            cx.update(quit_for_the_system);
        })
        .detach();
    }
}

/// Ends once the drafts and what else the window changed until now are saved.
pub fn written_and_changed(cx: &mut App) -> impl Future<Output = ()> + Send + Unpin + use<> {
    let changed = cx.model().workspace.read(cx).saved();
    future::join(composer::saved(cx), changed).map(drop)
}

/// As `written_and_changed`, and what this device keeps of its interface too, for an app that ends
/// whether or not that comes to be in time.
fn all_saved(cx: &mut App) -> impl Future<Output = ()> + Send + use<> {
    look::keep_waiting(cx);
    let device = cx.model().device.clone();
    let kept = device.update(cx, |device, _| device.saved());
    let late = Box::pin(cx.background_executor().timer(SAVED_WITHIN));
    future::select(future::join(written_and_changed(cx), kept), late).map(drop)
}

/// Ends the app once what was written, sent and changed a moment ago is saved: at once then where
/// nothing it owns runs, or when that was released.
fn end(cx: &mut App) {
    let saved = all_saved(cx);
    let studio = cx.global_mut::<Studio>();
    studio.ending = true;
    // The window's last minutes, which tell what a window quit for freezing did.
    studio.watchdog.keep_minutes(Reason::Quit);
    // An idle app installs a downloaded update as it closes, without starting again.
    let update = studio.updates.take_for_close();
    let (core, updates) = (studio.core.clone(), studio.updates.clone());
    // Nothing the app sends by itself begins while it quits, and the replies it ends were cut off by
    // that: their chats can go on once it is open again.
    let paused = sends::pause(&core);
    let stopping = cut_off::stopping(&core, cut_off::By::Quit);
    for token in owned_tokens(&core) {
        token.cancel();
    }
    let work = runtime::spawn(async move {
        saved.await;
        // A message sent right before is in its chat by now, and its reply is released with the rest.
        if update.is_some() || has_owned_work(&core) {
            release_for_good(&core).await;
        }
        if let Some(update) = update {
            let _ = panics::spawn_blocking(move || updates.install_on_close(update)).await;
        }
        // The app ends with it.
        std::mem::forget((paused, stopping));
    });
    cx.spawn(async move |cx| {
        let _ = work.await;
        // What was written in the window meanwhile is kept, too.
        cx.update(all_saved).await;
        cx.update(leave);
    })
    .detach();
}

/// Ends the app now, and leaves in order what goes on without it.
fn leave(cx: &mut App) {
    let studio = cx.global::<Studio>();
    studio.watchdog.stop();
    thaw_held(&studio.core);
    cx.quit();
}

/// Installs the ready update and starts the app again, once what was written and changed is saved and
/// the work it owns was released, or says why it must wait.
pub fn restart_to_update(cx: &mut App) -> Task<Result<(), String>> {
    let saved = written_and_changed(cx);
    cx.spawn(async move |cx| {
        saved.await;
        cx.update(|cx| {
            let unsaved = cx.model().workspace.read(cx).trouble.clone();
            unsaved.map_or(Ok(()), |why| Err(why.to_string()))?;
            install_update(cx)
        })
    })
}

fn install_update(cx: &mut App) -> Result<(), String> {
    let studio = cx.global::<Studio>();
    let package = studio.updates.take()?;
    // The window's last minutes, as for any quit.
    studio.watchdog.keep_minutes(Reason::Update);
    let (core, updates) = (studio.core.clone(), studio.updates.clone());
    // Nothing the app sends by itself begins meanwhile, and what is due goes if it stays.
    let paused = sends::pause(&core);
    let stopping = cut_off::stopping(&core, cut_off::By::Quit);
    let saved = all_saved(cx);
    runtime::spawn(async move {
        saved.await;
        release_owned_work(&core).await;
        let _ = panics::spawn_blocking(move || updates.install(package)).await;
        drop((stopping, paused));
    });
    Ok(())
}

/// What the window says of itself, for the watch (health.rs): whether the frame it was asked for
/// last came, and asks for another.
pub fn say(cx: &mut App) -> Option<Said> {
    let studio = cx.try_global::<Studio>()?;
    let window = studio.window?;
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
    if visible != asked {
        web::wait_in(visible.then(|| window.into()), cx);
    }
    let rounds = cx.model().rounds.clone();
    rounds.update(cx, |rounds, _| rounds.sees(visible));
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
