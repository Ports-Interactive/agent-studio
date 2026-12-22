//! Web content in the window (docs/MIGRATION-2.0.md, ticket 5): artifacts, screens, visuals,
//! claude.ai pages, 3D models, videos and sounds, each in a web view that shows beneath the
//! window's own drawing, so that the chat clips it and menus lie over it (the fork's native views).
//!
//! A `WebPage` is one piece of it, whatever draws it now: a live view while it is on screen, and a
//! still of it, its last picture, where a live one would cost too much or could not be drawn over,
//! as under a dialog, which blurs what lies beneath it. `web_view` is the element that shows one.
//! The pages share a pool (pool.rs) that keeps few of them live, so a chat full of visuals scrolls
//! as one of text does. What a page shows is 1.x's own, by its own modules (native/web).
mod browser;
#[cfg_attr(
    not(any(windows, test)),
    allow(dead_code, reason = "only Windows has web views yet")
)]
mod files;
mod page;
mod pool;
#[cfg(windows)]
mod site;
#[cfg(test)]
mod tests;
mod view;
#[cfg(windows)]
mod webview2;
#[cfg(any(windows, test))]
mod wheel;

use crate::client::Client;
pub use browser::{Browser, Live, Opening, Taken, Told};
pub use files::{built, model_address};
use gpui_kit::App;
pub use page::{Content, Named, PageEvent, Phase, Site, Source, WebPage};
use pool::Pool;
pub use pool::look_behind;
use std::rc::Rc;
pub use view::{WebView, web_view};

/// Readies the pages, once, before a window shows one. `client` reads what replies show; a
/// picture check has none.
pub fn init(client: Option<Client>, cx: &mut App) {
    #[cfg(windows)]
    Pool::init(Rc::new(webview2::WebViews::new(client)), cx);
    #[cfg(not(windows))]
    {
        let _ = client;
        Pool::init(Rc::new(browser::None), cx);
    }
}
