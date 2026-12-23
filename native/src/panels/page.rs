//! A claude.ai artifact inside the window (ClaudePageViewer.svelte), in the claude.ai session of the
//! account that published it: an artifact is private to that account, so each has a browser profile
//! of its own, in which the user signs in once. 1.x keeps them in the same folders.
use super::{
    artifact::close,
    frame::{Room, header, turn},
    opens::Version,
};
use crate::{
    look::HasLook,
    model::{HasModel, PublishedArtifact},
    ui::{Button, TextStyles, account_color, aloud, icon, measured, within_lines},
    web::{Site, Source, WebPage, web_view},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, IntoElement, ParentElement,
    SharedString, Styled, Window, div, px,
};
use std::path::PathBuf;

/// The names of its parts, and of itself.
pub const ID: &str = "claude-page-viewer";

pub struct PageViewer {
    chat: SharedString,
    pub page: PublishedArtifact,
    /// Which card of the chat it last loaded.
    pub version: Option<Version>,
    /// The Claude account whose session shows it.
    pub account: SharedString,
    pub web: Entity<WebPage>,
    /// Another version was published since it loaded.
    stale: bool,
    /// What closes it, which has the keyboard as it opens.
    pub close: FocusHandle,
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
        chat: &SharedString,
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
        cx.new(|cx| Self {
            chat: chat.clone(),
            page,
            version,
            account,
            web,
            stale: false,
            close: cx.focus_handle(),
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

pub fn draw(
    viewer: &Entity<PageViewer>,
    room: Room,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let stale = viewer.update(cx, |viewer, _| std::mem::take(&mut viewer.stale));
    let own = viewer.read(cx);
    let (chat, web) = (own.chat.clone(), own.web.clone());
    let (title, address) = (own.page.title.clone(), own.page.url.clone());
    let closing = own.close.clone();
    if stale {
        web.update(cx, |web, cx| web.reload(window, cx));
    }
    let settings = cx.model().workspace.read(cx).settings();
    let account = viewer.read(cx).account.clone();
    let name = settings.fleet.account(&account).map(|it| it.name.clone());
    let color = settings
        .account_colors
        .iter()
        .find(|color| color.account_id == account)
        .map(|color| color.color.clone());
    let color = account_color(color.as_deref(), &look);
    let named = |name: SharedString| {
        within_lines(look.text_xs, look.text_md, &look)
            .weight(500.)
            .text_color(look.text_muted)
            .child(aloud(name))
    };
    let kind = match name {
        None => named("claude.ai".into()).into_any_element(),
        // The dot stands on the letters' line, as in the page.
        Some(name) => div()
            .relative()
            .pl(px(13.))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(look.baseline(look.text_md) - px(3. * look.text_scale + 4.))
                    .size(px(8.))
                    .rounded_full()
                    .bg(color),
            )
            .child(named(name))
            .into_any_element(),
    };
    let button = |part: &str, mark: &'static str, size: f32, name: &'static str| {
        Button::icon(
            SharedString::from(format!("{ID}/{part}")),
            icon(mark, size),
            name,
        )
    };
    let reloads = web.clone();
    let reload = button("reload", "rotate-ccw", 16., "Reload").on_click(move |_, window, cx| {
        reloads.update(cx, |web, cx| web.reload(window, cx));
    });
    let browser = button("browser", "external-link", 16., "Open in browser")
        .on_click(move |_, _, cx| cx.open_url(&address));
    let left = chat.clone();
    let closes = button("close", "x", 19., "Close artifact")
        .track_focus(&closing)
        .on_click(move |_, _, cx| close(&left, cx));
    let actions = [reload, browser, turn(ID, &chat, room.mode), closes];
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            header(kind, &title, actions, cx)
                .border_b_1()
                .border_color(look.border),
        )
        // Clear of the viewer's rounded corners.
        .child(measured(
            SharedString::from(format!("{ID}/page")),
            div().flex_1().min_h(px(0.)).mx(px(6.)).mb(px(6.)).child(
                web_view(&web).named(title).on(match room.docked {
                    true => look.bg,
                    false => look.surface_overlay,
                }),
            ),
        ))
        .into_any_element()
}
