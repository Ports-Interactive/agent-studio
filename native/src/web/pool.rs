//! Which pages are live. A web view holds a process of a browser's and tens of megabytes, so only
//! what is on screen has to have one: a few more stay as they left the screen, for a reader who
//! comes back, and the others rest as stills until they show again. What the reader worked in goes
//! last, since its page starts again from the beginning. One view more waits for the page that opens
//! next, so that none waits for a browser to start or for a view to be made.
use super::{
    browser::{Browser, Live, Opening, Told},
    page::{Content, Source, WebPage},
};
use crate::look::HasLook;
use futures::{
    StreamExt,
    channel::mpsc::{UnboundedReceiver, unbounded},
};
use gpui_kit::{AnyWindowHandle, App, Entity, EntityId, Global, Task, WeakEntity, Window};
use std::{rc::Rc, time::Duration};

/// How many live views stay beside those on screen.
pub(super) const KEPT: usize = 4;
/// How many of those a page that opens leaves alone. It takes the view of any other, which is there
/// at once, before it has one made: a browser that makes one takes graphics memory for it, and the
/// display then shows a frame or two late, wherever it scrolls.
const LEFT_ALONE: usize = 1;
/// How many views no page has any more wait for the next one, which they show at once where a new
/// one takes a browser some hundred milliseconds, and how long those past the first wait.
const SPARE: usize = 2;
const WAITS: Duration = Duration::from_secs(60);
/// How long after a page took the view that waited, or the window opened, another is made to wait: the
/// reader is busy with what they opened first, and so is the computer.
pub(super) const SETTLED: Duration = Duration::from_millis(1500);

/// A view no page has, waiting for one.
struct Spare {
    window: AnyWindowHandle,
    live: Rc<dyn Live>,
    /// Hears whether what draws it ends, for no page to be handed that.
    _hears: Task<()>,
}

pub(super) struct Pool {
    browser: Rc<dyn Browser>,
    /// Nothing opens: a page waits for as long as it is there.
    idle: bool,
    pages: Vec<WeakEntity<WebPage>>,
    spare: Vec<Spare>,
    /// How often one was given back.
    given: usize,
    /// The window a view is to wait in, while somebody sees that.
    window: Option<AnyWindowHandle>,
    /// Makes one wait there soon.
    readies: Option<Task<()>>,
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
            window: None,
            readies: None,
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
        spare.retain(|spare| spare.window == here);
        if !matches!(source, Source::App(_)) {
            return None;
        }
        if spare.is_empty()
            && let Some(page) = Self::gives(Some((own, here)), cx)
        {
            page.update(cx, |page, cx| page.close(cx));
        }
        let waits = cx.global_mut::<Self>().spare.pop();
        Self::ready_soon(cx);
        waits.map(|spare| spare.live)
    }

    /// The page whose view one that opens can have, if any has it to give.
    fn gives(opens: Option<(EntityId, AnyWindowHandle)>, cx: &App) -> Option<Entity<WebPage>> {
        let resting = Self::resting(opens, cx);
        let first = resting.first().filter(|_| resting.len() > LEFT_ALONE)?;
        (!first.read(cx).touched()).then(|| first.clone())
    }

    /// A view waits in `window` for whatever page opens next, from when that has settled and until
    /// nobody has seen it for a while: with nothing else in the browser that ends too, and gives its
    /// memory back. What was pressed in a window that is gone from sight does nothing any more.
    pub(super) fn wait_in(window: Option<AnyWindowHandle>, cx: &mut App) {
        cx.global_mut::<Self>().window = window;
        if window.is_some() {
            return Self::ready_soon(cx);
        }
        for page in Self::pages(cx) {
            page.update(cx, |page, _| page.forget_press());
        }
        let leaves = cx.spawn(async move |cx| {
            cx.background_executor().timer(WAITS).await;
            cx.update(|cx| cx.global_mut::<Self>().spare.clear());
        });
        cx.global_mut::<Self>().readies = Some(leaves);
    }

    fn ready_soon(cx: &mut App) {
        let pool = cx.global::<Self>();
        if pool.window.is_none() || pool.idle {
            return;
        }
        let readies = cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(SETTLED).await;
                // The browser makes one beside what the window draws, which is late for it.
                let still = cx.update(|cx| cx.global::<Self>().browser.is_still());
                if still {
                    break;
                }
            }
            cx.update(|cx| {
                if let Some(window) = cx.global::<Self>().window {
                    let _ = window.update(cx, |_, window, cx| Self::get_ready(window, cx));
                }
            });
        });
        cx.global_mut::<Self>().readies = Some(readies);
    }

    /// Has a view of `window` wait awake, unless a page can give up its own.
    fn get_ready(window: &mut Window, cx: &mut App) {
        let here = window.window_handle();
        let spare = &mut cx.global_mut::<Self>().spare;
        spare.retain(|spare| spare.window == here);
        if let Some(spare) = spare.last() {
            // The page it had may have left it asleep.
            return spare.live.show(true);
        }
        if Self::gives(None, cx).is_some() {
            return;
        }
        let (told, heard) = unbounded();
        let source = nothing();
        let opening = Opening {
            source: &source,
            scale: window.scale_factor(),
            surface: cx.look().bg.into(),
            told,
        };
        // Should it fail, the page that opens next says so.
        if let Ok(live) = Self::browser(cx).open(opening, window, cx) {
            live.rest();
            Self::keep(live, heard, here, cx);
        }
    }

    /// Keeps a view that rests, for as long as what draws it does not end.
    fn keep(
        live: Rc<dyn Live>,
        mut heard: UnboundedReceiver<Told>,
        window: AnyWindowHandle,
        cx: &mut App,
    ) {
        let own = Rc::downgrade(&live);
        let hears = cx.spawn(async move |cx| {
            while let Some(told) = heard.next().await {
                if matches!(told, Told::Failed(_) | Told::Ended) {
                    let own = own.clone();
                    cx.update(|cx| {
                        let spare = &mut cx.global_mut::<Self>().spare;
                        spare.retain(|spare| !own.ptr_eq(&Rc::downgrade(&spare.live)));
                    });
                    break;
                }
            }
        });
        cx.global_mut::<Self>().spare.push(Spare {
            window,
            live,
            _hears: hears,
        });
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
        pool.given += 1;
        let given = pool.given;
        let (told, heard) = unbounded();
        live.hand_over(&nothing(), told);
        live.rest();
        Self::keep(live, heard, window, cx);
        Self::ready_soon(cx);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(WAITS).await;
            cx.update(|cx| {
                let pool = cx.global_mut::<Self>();
                if pool.given == given {
                    // One goes on waiting where the window is seen.
                    pool.spare.truncate(usize::from(pool.window.is_some()));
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

    /// How many pages can be ready beside the view: as many as stay live there beside those the reader
    /// worked in, which go last. One more would have another give up its own at once.
    pub(super) fn has_room_for(cx: &App) -> usize {
        let resting = Self::resting(None, cx).into_iter();
        KEPT.saturating_sub(resting.filter(|page| page.read(cx).touched()).count())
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

/// What a view waits with, which nothing ever tells it to show.
fn nothing() -> Source {
    Source::App(Content::Visual {
        source: String::new(),
    })
}

/// How each page on screen stands, for a picture of a window that waits for them.
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub fn on_screen(cx: &App) -> Vec<super::Phase> {
    let pages = Pool::pages(cx).into_iter();
    let pages = pages.filter(|page| page.read(cx).is_on_screen());
    pages.map(|page| page.read(cx).phase().clone()).collect()
}

/// What each video on screen says of itself: whether it plays, and the second it is at.
#[cfg(feature = "checks")]
pub fn films(cx: &App) -> Vec<(bool, f64)> {
    let pages = Pool::pages(cx).into_iter();
    let pages = pages.filter(|page| page.read(cx).is_on_screen());
    pages.filter_map(|page| page.read(cx).film()).collect()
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
