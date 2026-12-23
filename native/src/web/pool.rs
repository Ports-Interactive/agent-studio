//! Which pages are live. A web view holds a process of a browser's and tens of megabytes, so only
//! what is on screen has to have one: a few more stay as they left the screen, for a reader who
//! comes back, and the others rest as stills until they show again. What the reader worked in goes
//! last, since its page starts again from the beginning.
use super::{
    browser::{Browser, Live},
    page::{Source, WebPage},
};
use gpui_kit::{AnyWindowHandle, App, Entity, EntityId, Global, WeakEntity, Window};
use std::{rc::Rc, time::Duration};

/// How many live views stay beside those on screen.
pub(super) const KEPT: usize = 4;
/// How many of those a page that opens leaves alone. It takes the view of any other, which is there
/// at once, before it has one made: a browser that makes one takes graphics memory for it, and the
/// display then shows a frame or two late, wherever it scrolls.
const LEFT_ALONE: usize = 1;
/// How many views no page has any more wait for the next one, which they show at once where a new
/// one takes a browser some hundred milliseconds, and how long the last of them wait.
const SPARE: usize = 2;
const WAITS: Duration = Duration::from_secs(60);

pub(super) struct Pool {
    browser: Rc<dyn Browser>,
    /// Nothing opens: a page waits for as long as it is there.
    idle: bool,
    pages: Vec<WeakEntity<WebPage>>,
    /// Each with the window it is in.
    spare: Vec<(AnyWindowHandle, Rc<dyn Live>)>,
    /// How often one was given back.
    given: usize,
}

impl Global for Pool {}

impl Pool {
    pub(super) fn init(browser: Rc<dyn Browser>, cx: &mut App) {
        cx.set_global(Self {
            browser,
            idle: false,
            pages: Vec::new(),
            spare: Vec::new(),
            given: 0,
        });
    }

    /// Has nothing open, for a picture no browser is in.
    #[cfg(feature = "pictures")]
    pub(super) fn rest(cx: &mut App) {
        cx.global_mut::<Self>().idle = true;
    }

    pub(super) fn is_idle(cx: &App) -> bool {
        cx.global::<Self>().idle
    }

    pub(super) fn add(page: &Entity<WebPage>, cx: &mut App) {
        let pool = cx.global_mut::<Self>();
        pool.pages.retain(|page| page.upgrade().is_some());
        pool.pages.push(page.downgrade());
    }

    pub(super) fn browser(cx: &App) -> Rc<dyn Browser> {
        cx.global::<Self>().browser.clone()
    }

    /// A view for the page `own` in `window`, which every page of the app's own can have: one that
    /// waits, or that of a page out of sight.
    pub(super) fn take(
        source: &Source,
        own: EntityId,
        window: &Window,
        cx: &mut App,
    ) -> Option<Rc<dyn Live>> {
        let here = window.window_handle();
        let spare = &mut cx.global_mut::<Self>().spare;
        // Those of a window that is gone, or built again, went with it.
        spare.retain(|(of, _)| *of == here);
        if !matches!(source, Source::App(_)) {
            return None;
        }
        if spare.is_empty() {
            let resting = Self::resting(Some((own, here)), cx);
            if resting.len() > LEFT_ALONE && !resting[0].read(cx).touched() {
                resting[0].update(cx, |page, cx| page.close(cx));
            }
        }
        let waits = cx.global_mut::<Self>().spare.pop();
        waits.map(|(_, live)| live)
    }

    /// The pages whose live view another can have, those nobody misses first: what the reader did
    /// nothing in, and what has been out of sight longest. For a page that opens they are those of
    /// its window, without itself.
    fn resting(opens: Option<(EntityId, AnyWindowHandle)>, cx: &App) -> Vec<Entity<WebPage>> {
        let (own, window) = opens.unzip();
        let mut resting: Vec<_> = Self::pages(cx)
            .into_iter()
            .filter(|page| Some(page.entity_id()) != own && page.read(cx).rests(window))
            .collect();
        resting.sort_by_key(|page| {
            let page = page.read(cx);
            (page.touched(), page.seen())
        });
        resting
    }

    /// Keeps a view of `window` its page has no more use for.
    pub(super) fn give_back(live: Rc<dyn Live>, window: AnyWindowHandle, cx: &mut App) {
        let pool = cx.global_mut::<Self>();
        if pool.spare.len() == SPARE {
            return;
        }
        live.rest();
        pool.spare.push((window, live));
        pool.given += 1;
        let given = pool.given;
        cx.spawn(async move |cx| {
            cx.background_executor().timer(WAITS).await;
            cx.update(|cx| {
                let pool = cx.global_mut::<Self>();
                if pool.given == given {
                    pool.spare.clear();
                }
            });
        })
        .detach();
    }

    fn pages(cx: &App) -> Vec<Entity<WebPage>> {
        let pages = cx.try_global::<Self>().map(|pool| pool.pages.iter());
        let pages = pages.into_iter().flatten();
        pages.filter_map(WeakEntity::upgrade).collect()
    }

    /// Lets the live views go that are off screen and past those kept, once what called this is
    /// done with its page.
    pub(super) fn balance(cx: &mut App) {
        cx.defer(|cx| {
            let resting = Self::resting(None, cx);
            let extra = resting.len().saturating_sub(KEPT);
            for page in resting.into_iter().take(extra) {
                page.update(cx, |page, cx| page.close(cx));
            }
        });
    }

    #[cfg(test)]
    pub(super) fn live(cx: &App) -> usize {
        let pages = Self::pages(cx);
        pages.iter().filter(|page| page.read(cx).is_live()).count()
    }
}

/// How each page on screen stands, for a picture of a window that waits for them.
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub fn on_screen(cx: &App) -> Vec<super::Phase> {
    let pages = Pool::pages(cx).into_iter();
    let pages = pages.filter(|page| page.read(cx).is_on_screen());
    pages.map(|page| page.read(cx).phase().clone()).collect()
}

/// Something in this frame blurs what lies beneath it, or no longer does: once the frame is drawn,
/// stills take the place of the live pages behind it, which nothing the window draws could blur.
pub fn look_behind(window: &mut Window, cx: &mut App) {
    window.defer(cx, |window, cx| {
        for page in Pool::pages(cx) {
            page.update(cx, |page, cx| page.look_behind(window, cx));
        }
    });
}
