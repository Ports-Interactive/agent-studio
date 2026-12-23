//! What the window itself keeps of its settings, which no call of the app's answers: whether closing it
//! keeps the app running, whether the app starts with the computer, its updates, and the fonts of
//! this computer. The app behind the window holds them (window::Studio); a test and a picture, which
//! have none, play them (played.rs).
use super::appearance::Installed;
use crate::{
    autostart,
    updates::{Channel, Status},
    window::{self, Studio},
};
use agent_studio_core::{panics, runtime};
use futures::{FutureExt, future::BoxFuture};
use gpui_kit::{App, Entity, Global, SharedString};
use std::rc::Rc;

/// What happens as the window closes and as the computer starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Behavior {
    pub close_to_tray: bool,
    /// Its icon stands in the menu bar, as on macOS, and not in a system tray.
    pub menu_bar: bool,
    /// Why this computer shows no icon, so that closing the window quits.
    pub unavailable: Option<SharedString>,
    /// Whether the app starts as the user signs in, or none where the system offers no way to.
    pub starts: Option<bool>,
}

pub type Answer<T> = BoxFuture<'static, Result<T, String>>;

/// The window as its settings read and change it.
pub trait Own {
    fn behavior(&self, cx: &App) -> Behavior;
    /// Keeps the app running as the window closes, or not, on this computer.
    fn keep_running(&self, enabled: bool, cx: &mut App) -> Result<(), String>;
    /// Starts the app as the user signs in, or not.
    fn start_with_computer(&self, enabled: bool, cx: &mut App) -> Result<(), String>;
    /// Where the app's updates stand, told as it changes.
    fn updates(&self, cx: &mut App) -> Entity<Status>;
    /// Whether replies run on this computer, which an update waits for.
    fn replies_running(&self, cx: &App) -> bool;
    /// Looks for an update.
    fn check_updates(&self, cx: &mut App) -> Answer<()>;
    /// Follows the releases of `channel` from now on.
    fn follow(&self, channel: Channel, cx: &mut App) -> Answer<()>;
    /// Installs the ready update and starts the app again, once what was written and changed is
    /// saved, or says why it cannot now.
    fn restart_to_update(&self, cx: &mut App) -> Answer<()>;
    /// The fonts installed on this computer.
    fn installed_fonts(&self, cx: &App) -> Answer<Vec<Installed>>;
}

/// What stands in for the app behind the window.
pub struct StandIn(pub Rc<dyn Own>);

impl Global for StandIn {}

/// The window, or what stands in for it.
pub fn own(cx: &App) -> Rc<dyn Own> {
    own_window(cx).unwrap_or_else(|| Rc::new(Behind))
}

/// The same where there is either, which a test may do without.
pub fn own_window(cx: &App) -> Option<Rc<dyn Own>> {
    match cx.try_global::<StandIn>() {
        Some(stand_in) => Some(stand_in.0.clone()),
        None => cx.has_global::<Studio>().then(|| Rc::new(Behind) as _),
    }
}

/// The app behind the window.
struct Behind;

/// Does `work` on the core's runtime.
fn on_runtime<T: Send + 'static>(
    work: impl Future<Output = Result<T, String>> + Send + 'static,
) -> Answer<T> {
    let work = runtime::spawn(work);
    async move { work.await.unwrap_or_else(|error| Err(error.to_string())) }.boxed()
}

impl Own for Behind {
    fn behavior(&self, cx: &App) -> Behavior {
        let tray = &cx.global::<Studio>().tray;
        let starts = cfg!(any(windows, target_os = "macos"));
        Behavior {
            close_to_tray: tray.close_to_tray(),
            menu_bar: cfg!(target_os = "macos"),
            unavailable: tray.unavailable().map(Into::into),
            starts: starts.then(autostart::enabled),
        }
    }

    fn keep_running(&self, enabled: bool, cx: &mut App) -> Result<(), String> {
        Studio::update(cx, |studio, _| {
            let core = studio.core.clone();
            studio.tray.set_close_to_tray(enabled, &core)
        })
    }

    fn start_with_computer(&self, enabled: bool, _: &mut App) -> Result<(), String> {
        autostart::set(enabled)
    }

    fn updates(&self, cx: &mut App) -> Entity<Status> {
        cx.global::<Studio>().update_status.clone()
    }

    fn replies_running(&self, cx: &App) -> bool {
        cx.global::<Studio>().updates.replies_running()
    }

    fn check_updates(&self, cx: &mut App) -> Answer<()> {
        let updates = cx.global::<Studio>().updates.clone();
        on_runtime(async move {
            updates.check().await;
            Ok(())
        })
    }

    fn follow(&self, channel: Channel, cx: &mut App) -> Answer<()> {
        let updates = cx.global::<Studio>().updates.clone();
        on_runtime(async move { updates.follow(channel).await })
    }

    fn restart_to_update(&self, cx: &mut App) -> Answer<()> {
        window::restart_to_update(cx).boxed()
    }

    fn installed_fonts(&self, _: &App) -> Answer<Vec<Installed>> {
        on_runtime(async {
            let read = panics::spawn_blocking(super::appearance::installed).await;
            read.unwrap_or_else(|error| Err(error.to_string()))
        })
    }
}
