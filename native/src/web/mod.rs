//! Web content in the window: artifacts, screens, visuals,
//! claude.ai pages, 3D models, videos and sounds, each in a web view that shows beneath the
//! window's own drawing, so that the chat clips it and menus lie over it (the fork's native views).
//!
//! A `WebPage` is one piece of it, whatever draws it now: a live view while it is on screen, and a
//! still of it, its last picture, where a live one would cost too much or could not be drawn over,
//! as under what blurs all that lies beneath it. `web_view` is the element that shows one.
//! The pages share a pool (pool.rs) that keeps few of them live, so a chat full of visuals scrolls
//! as one of text does. What a page shows is 1.x's own, by its own modules (native/web).
mod browser;
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, reason = "Linux has no web views yet")
)]
mod files;
mod journal;
mod looked;
mod page;
mod pool;
#[cfg(any(windows, target_os = "macos", test))]
mod said;
#[cfg(any(windows, target_os = "macos"))]
mod site;
#[cfg(test)]
pub(crate) mod tests;
mod unseen;
mod view;
#[cfg(target_os = "macos")]
mod webkit;
#[cfg(windows)]
mod webview2;
#[cfg(any(windows, target_os = "macos", test))]
mod wheel;

use crate::client::Client;
use agent_studio_core::diagnostics;
pub use browser::{Browser, Live, Opening, Taken, Told};
pub use files::{Lent, file_address, model_address};
use gpui_kit::{AnyWindowHandle, App};
pub use looked::{Looks, picture_of};
pub use page::{Content, Left, Named, PageEvent, Phase, Site, Source, WebPage};
use pool::Pool;
#[cfg(feature = "checks")]
pub use pool::films;
pub use pool::look_behind;
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub use pool::on_screen;
use std::rc::Rc;
pub use unseen::{Unmade, made_unseen};
pub use view::{WebView, web_view};

/// Readies the pages, once, before a window shows one. `client` reads what replies show; a
/// picture check has none.
pub fn init(client: Option<Client>, cx: &mut App) {
    let core = client.as_ref().and_then(Client::core);
    if let Some(data) = core.and_then(|core| core.path().app_local_data_dir().ok()) {
        journal::open(data.join(diagnostics::FOLDER));
        looked::open(data);
    }
    #[cfg(windows)]
    let browser = webview2::WebViews::new(client);
    #[cfg(target_os = "macos")]
    let browser = webkit::WebViews::new(client, cx);
    #[cfg(not(any(windows, target_os = "macos")))]
    let browser = {
        let _ = client;
        browser::None
    };
    Pool::init(Rc::new(browser), cx);
}

/// Whether a page of a site can show in the window, in a session of its own that lasts.
pub fn shows_sites() -> bool {
    #[cfg(target_os = "macos")]
    return webkit::keeps_sessions();
    #[cfg(not(target_os = "macos"))]
    cfg!(windows)
}

/// A page that opens from now on finds a view of `window` waiting for it, and the browser with that:
/// it takes a second to start. None does for long once the window is seen by nobody.
pub fn wait_in(window: Option<AnyWindowHandle>, cx: &mut App) {
    Pool::wait_in(window, cx);
}

/// How many pages can get ready beside what is on screen (`WebPage::get_ready`).
pub fn has_room_for(cx: &App) -> usize {
    Pool::has_room_for(cx)
}

/// Readies pages that never come, for pictures no browser is in.
#[cfg(feature = "pictures")]
pub fn init_idle(cx: &mut App) {
    init(None, cx);
    Pool::rest(cx);
}

/// Has `browser` draw the pages, for a window nobody sees.
#[cfg(any(test, feature = "checks"))]
pub fn init_with(browser: Rc<dyn Browser>, cx: &mut App) {
    Pool::init(browser, cx);
}
