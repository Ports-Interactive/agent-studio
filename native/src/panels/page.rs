//! A claude.ai artifact inside the window (ClaudePageViewer.svelte), in the claude.ai session of the
//! account that published it: an artifact is private to that account, so each has a browser profile
//! of its own, in which the user signs in once. 1.x keeps them in the same folders. What draws it is
//! `panel/page.rs`.
use super::opens::{Version, newest_page, page_versions};
use crate::{
    model::{Chat, HasModel, PublishedArtifact},
    web::{Looks, Site, Source, WebPage},
};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString};
use std::{collections::HashSet, path::PathBuf};

pub struct PageViewer {
    pub page: PublishedArtifact,
    /// Which card of the chat it last loaded.
    pub version: Option<Version>,
    /// The cards the chat has had of it by then.
    had: HashSet<Version>,
    /// The Claude account whose session shows it.
    pub account: SharedString,
    pub web: Entity<WebPage>,
    /// Another version was published since it loaded, by whichever chat.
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

/// What names the picture of a claude.ai artifact, as a card of `message` has it.
pub fn looks(id: &str, message: &str, revision: u64) -> Looks {
    Looks::of(format!("claude/{id}"), format!("{message}/{revision}"))
}

impl PageViewer {
    /// The artifact `id` of the chat `chat`, whose link shows the latest version, whichever reply's card
    /// opened it.
    pub fn new(
        chat: &Entity<Chat>,
        id: &str,
        account: SharedString,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        let messages = &chat.read(cx).messages;
        let (page, version) = newest_page(messages, id)?;
        let (page, had) = (page.clone(), page_versions(messages, id));
        let site = Site {
            url: page.url.to_string(),
            profile: profile(&account, cx),
        };
        let web = WebPage::new(Source::Site(site), cx);
        Some(cx.new(|cx: &mut Context<Self>| {
            let own = Self {
                page,
                version: Some(version),
                had: had.into_iter().collect(),
                account,
                web,
                stale: false,
            };
            own.is_loaded(cx);
            own
        }))
    }

    /// Goes on to the newest card its chat has of it. One the chat has had before is no news: a rewind,
    /// or its taking back, makes that the newest again, and leaves the page on claude.ai as it is.
    pub fn follow(&mut self, chat: &Entity<Chat>, cx: &mut Context<Self>) {
        let messages = &chat.read(cx).messages;
        let Some((page, version)) = newest_page(messages, &self.page.id) else {
            return;
        };
        let news = (!self.had.contains(&version)).then(|| page.clone());
        if news.is_some() {
            self.had = page_versions(messages, &self.page.id).into_iter().collect();
        }
        if self.version.as_ref() == Some(&version) {
            return;
        }
        match news {
            Some(page) => self.renew(page, version, cx),
            None => {
                self.version = Some(version);
                self.is_loaded(cx);
            }
        }
    }

    /// What its page shows from now on is the version it is at.
    pub fn is_loaded(&self, cx: &mut App) {
        if let Some(own) = &self.version {
            let looks = looks(&self.page.id, &own.message, own.revision);
            self.web.update(cx, |web, _| web.known_as(looks));
        }
    }

    /// Shows `page` from now on, which is the same one, published again.
    fn renew(&mut self, page: PublishedArtifact, version: Version, cx: &mut Context<Self>) {
        self.page = page;
        self.version = Some(version);
        self.stale = true;
        cx.notify();
    }

    /// Another chat published the page again, so it loads again, and is its own chat's newest card still.
    pub fn outdated(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        cx.notify();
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
        self.is_loaded(cx);
        cx.notify();
    }
}
