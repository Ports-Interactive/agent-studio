//! A claude.ai artifact inside the window (ClaudePageViewer.svelte), in the claude.ai session of the
//! account that published it: an artifact is private to that account, so each has a browser profile
//! of its own, in which the user signs in once. 1.x keeps them in the same folders. What draws it is
//! `panel/page.rs`.
use super::opens::Version;
use crate::{
    model::{HasModel, PublishedArtifact},
    web::{Site, Source, WebPage},
};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString};
use std::path::PathBuf;

pub struct PageViewer {
    pub page: PublishedArtifact,
    /// Which card of the chat it last loaded.
    pub version: Option<Version>,
    /// The Claude account whose session shows it.
    pub account: SharedString,
    pub web: Entity<WebPage>,
    /// Another version was published since it loaded.
    pub stale: bool,
}

/// The folder that keeps the claude.ai session of `account`.
fn profile(account: &str, cx: &App) -> PathBuf {
    let client = cx.model().workspace.read(cx).client().clone();
    let data = client.core().map(|core| core.path().app_local_data_dir());
    let data = data.and_then(Result::ok);
    data.unwrap_or_else(|| std::env::temp_dir().join("agent-studio-pictures"))
        .join("claude-ai")
        .join(account.to_lowercase())
}

impl PageViewer {
    pub fn new(
        page: PublishedArtifact,
        version: Option<Version>,
        account: SharedString,
        cx: &mut App,
    ) -> Entity<Self> {
        let site = Site {
            url: page.url.to_string(),
            profile: profile(&account, cx),
        };
        let web = WebPage::new(Source::Site(site), cx);
        cx.new(|_| Self {
            page,
            version,
            account,
            web,
            stale: false,
        })
    }

    /// Shows `page` from now on, which is the same one, published again.
    pub fn renew(&mut self, page: PublishedArtifact, version: Version, cx: &mut Context<Self>) {
        self.follow_live(page, version, cx);
        self.stale = true;
    }

    /// As `renew`, for a page that followed the change as it was written.
    pub fn follow_live(
        &mut self,
        page: PublishedArtifact,
        version: Version,
        cx: &mut Context<Self>,
    ) {
        self.page = page;
        self.version = Some(version);
        cx.notify();
    }
}
