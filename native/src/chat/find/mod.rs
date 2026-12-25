//! Finds words in the chat shown (Ctrl+F), as a browser finds them in a page: in all that its messages
//! show as text, those out of sight too. The bar for it (bar.rs) lies over the chat's top corner, what
//! it finds is marked, and the reader goes from one match to the next.
//!
//! What the messages say is asked of their pieces (`Piece::says`), a few at a time between frames, and
//! looked through away from the window's thread (search.rs). What a reply goes on to say is found as
//! well, while the view stays where its reader is.
mod bar;
mod search;

use super::{
    answer,
    column::{Goal, Handle, Messages},
    list::{self, Shown},
    page, recall,
};
use crate::{
    model::{Chat, HasModel},
    text::{Artifacts, Ends, Found, Hit, Passing, Sought},
    window::with_ctrl,
    work,
};
use gpui_kit::{
    App, AppContext as _, AsyncWindowContext, BackgroundExecutor, Context, Entity, FocusHandle,
    Focusable, Global, KeyBinding, SharedString, Subscription, Task, WeakEntity, Window, actions,
    base::input::{InputEvent, InputState},
    point, px,
};
use search::{Goes, Look, Rows, Search, Spot, Step, Way};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

actions!(chat, [Find, FindNext, FindPrevious]);

/// How long the text of messages is taken at a time, and how long the window has to itself between.
const AT_A_TIME: Duration = Duration::from_millis(2);
const BETWEEN: Duration = Duration::from_millis(4);
/// How often a reply that goes on is gone through again.
const AGAIN: Duration = Duration::from_millis(150);
/// How much text is read away from the window's thread for the messages that come next.
const AHEAD: usize = 512 * 1024;

/// The keys were bound, which a window built again finds so.
struct Bound;

impl Global for Bound {}

/// The keys of it, which work whatever the window has the keyboard on, a web page too.
pub fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.on_action(|_: &Find, cx| ask(Ask::Open, cx));
    cx.on_action(|_: &FindNext, cx| ask(Ask::Go(Way::On), cx));
    cx.on_action(|_: &FindPrevious, cx| ask(Ask::Go(Way::Back), cx));
    cx.bind_keys([
        KeyBinding::new(with_ctrl!("f"), Find, None),
        KeyBinding::new("f3", FindNext, None),
        KeyBinding::new("shift-f3", FindPrevious, None),
    ]);
}

/// What a key asks for.
#[derive(Clone, Copy)]
pub enum Ask {
    Open,
    Go(Way),
}

/// Asks it of the chat shown, unless a dialog lies over that.
fn ask(ask: Ask, cx: &mut App) {
    let covered = cx.model().nav.read(cx).over().next().is_some();
    if let Some(page) = page::shown(cx).filter(|_| !covered) {
        page.update(cx, |page, cx| page.find(ask, cx));
    }
}

/// Opens the search of the chat shown, as its key does.
pub fn open(cx: &mut App) {
    ask(Ask::Open, cx);
}

/// The words looked for last, which the next search begins with.
#[derive(Default)]
struct LastWords(SharedString);

impl Global for LastWords {}

/// What comes next for the search.
enum Next {
    /// Texts of the next messages, which would take long to read here.
    Read(Vec<(SharedString, Artifacts)>),
    Look(Look),
    Wait(Duration),
    Nothing,
}

pub struct Finder {
    list: WeakEntity<list::MessageList>,
    chat: Entity<Chat>,
    handle: Handle,
    field: Entity<InputState>,
    /// The bar's own place for the keyboard, around everything in it.
    bar: FocusHandle,
    search: Search,
    /// The messages whose text was taken, by the number that changes with what they show
    /// (`Messages::generation`).
    taken: HashMap<SharedString, u64>,
    /// Those whose text has yet to be, by their places, the next first, and how many of them have
    /// their long texts read, which are these.
    left: VecDeque<(usize, SharedString)>,
    ready: usize,
    read: Passing,
    /// Something of the chat changed since `left` was made, which was then.
    stale: bool,
    listed: Option<Instant>,
    /// The match its reader is at, with its ends once it was in sight.
    at: Option<Spot>,
    ends: Option<Ends>,
    /// Where its reader goes next, as soon as it is known where that leads, and from where.
    steps: VecDeque<Step>,
    from: Option<Spot>,
    /// Who had the keyboard as the bar opened.
    before: Option<FocusHandle>,
    goes_on: Option<Task<()>>,
    executor: BackgroundExecutor,
    _hears: Vec<Subscription>,
}

#[cfg(test)]
thread_local! {
    static HELD: std::cell::RefCell<std::collections::BTreeMap<&'static str, Duration>> =
        std::cell::RefCell::default();
}

/// The longest that each step of a search held the window's thread since this was last asked, for the
/// checks that measure it.
#[cfg(test)]
pub fn held() -> std::collections::BTreeMap<&'static str, Duration> {
    HELD.take()
}

/// Does a step of a search, which holds the window's thread.
fn holding<R>(_step: &'static str, step: impl FnOnce() -> R) -> R {
    #[cfg(test)]
    let began = Instant::now();
    let done = step();
    #[cfg(test)]
    HELD.with_borrow_mut(|held| {
        let longest = held.entry(_step).or_default();
        *longest = began.elapsed().max(*longest);
    });
    done
}

impl Finder {
    /// Opens over the messages of `list`, with the words chosen among them, or the last ones.
    pub fn new(
        list: WeakEntity<list::MessageList>,
        chat: Entity<Chat>,
        handle: Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx));
        let changed = |finder: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            finder.stale = true;
            finder.go_on(window, cx);
        };
        let (opened, recalls) = (work::opened(cx), recall::Recalls::of(cx));
        let hears = vec![
            cx.subscribe_in(&field, window, |finder, _, event, window, cx| match event {
                InputEvent::Change => finder.write(window, cx),
                InputEvent::PressEnter { shift, .. } => {
                    finder.go(if *shift { Way::Back } else { Way::On }, window, cx)
                }
                _ => {}
            }),
            // What its messages say, and what its reader opens of them.
            cx.observe_in(&chat, window, move |finder, _, window, cx| {
                changed(finder, window, cx)
            }),
            cx.observe_in(&opened, window, move |finder, _, window, cx| {
                changed(finder, window, cx)
            }),
            cx.observe_in(&recalls, window, move |finder, _, window, cx| {
                changed(finder, window, cx)
            }),
        ];
        Self {
            list,
            chat,
            handle,
            field,
            bar: cx.focus_handle(),
            search: Search::default(),
            taken: HashMap::new(),
            left: VecDeque::new(),
            ready: 0,
            read: Passing::default(),
            stale: true,
            listed: None,
            at: None,
            ends: None,
            steps: VecDeque::new(),
            from: None,
            before: window.focused(cx),
            goes_on: None,
            executor: cx.background_executor().clone(),
            _hears: hears,
        }
    }

    /// Goes to the field, with what its reader chose in the chat, or whatever it holds, chosen in it.
    /// Opened by a key that goes on, it does so with the last words, from what they chose.
    pub fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if !self.bar.contains_focused(window, cx) {
            self.before = window.focused(cx);
        }
        let region = self.handle.region();
        let chosen = region.and_then(|region| region.words(window, cx));
        let chosen = chosen.map(SharedString::from);
        let is_new = self.field.read(cx).value().is_empty();
        let last = cx.try_global::<LastWords>().filter(|_| is_new);
        let last = last.map(|last| last.0.clone());
        let words = match ask {
            Ask::Open => chosen.or(last),
            Ask::Go(_) => last.or(chosen),
        };
        self.field.update(cx, |field, cx| {
            if let Some(words) = words {
                field.set_value(words, window, cx);
            }
            field.select_all(window, cx);
        });
        self.field.focus_handle(cx).focus(window, cx);
        self.write(window, cx);
        if let (Ask::Go(way), Some(first)) = (ask, self.steps.front_mut()) {
            *first = Step::Next(way);
        }
    }

    /// Closes: the match its reader is at is chosen, and the keyboard goes back to who had it.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ends) = self.ends.take().filter(|_| self.at.is_some()) {
            ends.choose(window, cx);
        }
        if self.bar.contains_focused(window, cx) {
            match self.before.take() {
                Some(before) => before.focus(window, cx),
                None => window.blur(cx),
            }
        }
        let list = self.list.clone();
        cx.defer(move |cx| {
            let _ = list.update(cx, |list, cx| list.stop_finding(cx));
        });
    }

    /// Whether nothing is left to take or to look through.
    #[cfg(test)]
    pub fn is_done(&self) -> bool {
        self.goes_on.is_none()
    }

    /// The match its reader was brought to, by its piece.
    #[cfg(test)]
    pub fn at(&self) -> Option<(SharedString, Hit)> {
        self.at.as_ref().map(|at| (at.row.clone(), at.hit.clone()))
    }

    /// What is marked in the piece `row` of a message.
    pub fn found(&self, message: &str, row: &SharedString) -> Option<Found> {
        let sought = self.search.marked(message, row)?.clone();
        let at = self.at.as_ref().filter(|at| at.row == *row);
        Some(Found {
            sought,
            at: at.map(|at| at.hit.clone()),
        })
    }

    /// Which of the matches its reader is at, counted from one, and how many there are.
    pub fn count(&self) -> (usize, usize) {
        self.search.count(self.at.as_ref())
    }

    /// Other words were written, unless they are the same.
    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.field.read(cx).value();
        let sought = Sought::new(&words);
        if sought.as_ref() == self.search.sought().map(|own| &**own) {
            return;
        }
        if sought.is_some() {
            cx.set_global(LastWords(words));
        }
        // From where they are: words that go on from those they were at still are there.
        let from = self.at.take().or(self.from.take());
        let from = from.or_else(|| self.begins(window, cx));
        self.ends = None;
        let message = from.as_ref().map(|from| from.message.clone());
        self.search.look_for(sought, message.as_deref());
        self.steps.clear();
        if self.search.sought().is_some() {
            self.from = from;
            self.steps.push_back(Step::First);
        }
        self.go_on(window, cx);
        cx.notify();
    }

    /// Where a search begins: at what its reader chose or pressed, or at the top of what they see.
    fn begins(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Spot> {
        let seen = self.seen(window, cx);
        seen.or_else(|| {
            let first = self.chat.read(cx).messages.first()?;
            Some(Spot {
                message: first.id.clone(),
                row: SharedString::default(),
                hit: Hit::default(),
            })
        })
    }

    fn seen(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Spot> {
        use gpui_kit::base::ScrollbarHandle as _;
        let region = self.handle.region()?;
        let view = self.handle.viewport_bounds();
        let corner = view.origin + point(px(0.), px(1.));
        let begun = region.begun(window, cx);
        let (piece, hit) = begun.or_else(|| region.nearest(corner, window, cx))?;
        self.handle.with(|column| {
            let (message, row) = column.names(piece)?;
            Some(Spot { message, row, hit })
        })
    }

    /// Goes to the next match, or the one before.
    pub fn go(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.sought().is_none() {
            return;
        }
        if self.steps.is_empty() {
            // Whoever pressed somewhere else since goes on from there.
            let region = self.handle.region();
            let pressed = region.and_then(|region| region.begun(window, cx));
            let at = self.at.clone().filter(|_| pressed.is_none());
            self.from = at.or_else(|| self.begins(window, cx));
        }
        self.steps.push_back(Step::Next(way));
        self.settle(window, cx);
    }

    fn go_to(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(region) = self.handle.region() {
            region.let_go(window, cx);
        }
        let own = cx.weak_entity();
        let is_at = spot.clone();
        self.handle.go_to(Goal {
            message: spot.message.clone(),
            row: spot.row.clone(),
            hit: spot.hit.clone(),
            reached: Rc::new(move |ends, cx| {
                let _ = own.update(cx, |finder, _| {
                    if finder.at.as_ref() == Some(&is_at) {
                        finder.ends = Some(ends);
                    }
                });
            }),
        });
        self.at = Some(spot);
        self.ends = None;
        cx.notify();
    }

    /// Goes where its reader asked to as far as it is known where that leads, and stays with the match
    /// they are at as the text around it changes.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut to = None;
        while let (Some(step), Some(from)) = (self.steps.front(), &self.from) {
            match self.search.go(from, *step) {
                Goes::To(spot) => {
                    self.steps.pop_front();
                    self.from = Some(spot.clone());
                    to = Some(spot);
                }
                Goes::Nowhere => self.steps.clear(),
                Goes::Later => break,
            }
        }
        if self.steps.is_empty() {
            self.from = None;
        }
        if let Some(spot) = to {
            self.go_to(spot, window, cx);
        } else if let Some(at) = &self.at {
            let still = self.search.still(at);
            if still.as_ref() != Some(at) {
                self.ends = None;
                self.at = still;
            }
        }
        cx.notify();
    }

    /// Goes through the chat until nothing of it is left.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.goes_on.is_some() || self.search.sought().is_none() {
            return;
        }
        let going = cx.spawn_in(window, async move |finder, cx: &mut AsyncWindowContext| {
            loop {
                let next = finder.update_in(cx, Self::next);
                let done = match next {
                    Ok(Next::Read(texts)) => {
                        let read = cx.background_spawn(async move { Passing::new(texts) });
                        let read = read.await;
                        finder.update(cx, |finder, _| finder.read = read)
                    }
                    Ok(Next::Look(look)) => {
                        let looked = cx.background_spawn(async move { look.run() }).await;
                        finder.update_in(cx, |finder, window, cx| {
                            holding("found", || finder.search.found(looked));
                            holding("settle", || finder.settle(window, cx));
                        })
                    }
                    Ok(Next::Wait(time)) => {
                        cx.background_executor().timer(time).await;
                        Ok(())
                    }
                    Ok(Next::Nothing) | Err(_) => break,
                };
                if done.is_err() {
                    break;
                }
            }
            let _ = finder.update(cx, |finder, _| finder.goes_on = None);
        });
        self.goes_on = Some(going);
    }

    /// Lists the messages whose text has to be taken: those that changed since, from the one the
    /// reader is at on and then from the first.
    fn list(&mut self, messages: &Shown, cx: &mut Context<Self>) {
        self.stale = false;
        self.listed = Some(cx.background_executor().now());
        let order = self.chat.read(cx).messages.iter();
        let order: Vec<SharedString> = order.map(|message| message.id.clone()).collect();
        let at = self.at.as_ref().or(self.from.as_ref());
        let first = at.and_then(|at| order.iter().position(|id| *id == at.message));
        let first = first.unwrap_or(0);
        let mut changed = VecDeque::new();
        for at in (first..order.len()).chain(0..first) {
            let id = &order[at];
            let now = messages.generation(at, id, cx);
            if self.taken.get(id) != Some(&now) {
                changed.push_back((at, id.clone()));
            }
        }
        if self.taken.len() > order.len() {
            let stays: HashSet<&SharedString> = order.iter().collect();
            self.taken.retain(|id, _| stays.contains(id));
        }
        self.search.follow(order);
        (self.left, self.ready) = (changed, 0);
        self.read = Passing::default();
    }

    /// Does what comes next here, and answers what does elsewhere.
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Next {
        if self.search.sought().is_none() {
            return Next::Nothing;
        }
        let messages = list::shown(&self.chat, cx);
        let now = cx.background_executor().now();
        let soon = self.listed.map(|listed| listed + AGAIN);
        let soon = soon.map(|soon| soon.saturating_duration_since(now));
        if self.stale && soon.is_none_or(|soon| soon.is_zero()) {
            holding("list", || self.list(&messages, cx));
        }
        if self.ready == 0 && !self.left.is_empty() {
            let long = holding("ahead", || self.look_ahead(&messages, cx));
            if !long.is_empty() {
                return Next::Read(long);
            }
        }
        holding("take", || self.take(&messages, window, cx));
        match self.search.next() {
            Some(look) => Next::Look(look),
            None if !self.left.is_empty() => Next::Wait(BETWEEN),
            None if self.stale => Next::Wait(soon.unwrap_or(AGAIN).max(BETWEEN)),
            None => Next::Nothing,
        }
    }

    /// Looks at what the next messages say, and answers which of those texts are long.
    fn look_ahead(
        &mut self,
        messages: &Shown,
        cx: &mut Context<Self>,
    ) -> Vec<(SharedString, Artifacts)> {
        let (began, mut size, mut texts) = (Instant::now(), 0, Vec::new());
        while self.ready < self.left.len() && size < AHEAD && began.elapsed() < AT_A_TIME {
            let (at, _) = self.left[self.ready];
            if let Some(of) = messages.of(at, cx) {
                let long = answer::long(&of, cx);
                size += long.iter().map(|(text, _)| text.len()).sum::<usize>();
                texts.extend(long);
            }
            self.ready += 1;
        }
        texts
    }

    /// Takes the text of the next messages, those whose texts are read.
    fn take(&mut self, messages: &Shown, window: &mut Window, cx: &mut Context<Self>) {
        let began = Instant::now();
        let read = std::mem::take(&mut self.read);
        let ((), read) = read.during(cx, |cx| {
            while self.ready > 0 && began.elapsed() < AT_A_TIME {
                self.ready -= 1;
                let Some((at, id)) = self.left.pop_front() else {
                    break;
                };
                // One that is gone, or has another place, is listed again.
                if messages.of(at, cx).is_none_or(|of| of.message != id) {
                    continue;
                }
                let of = messages.generation(at, &id, cx);
                let pieces = messages.pieces(at, &id, window, cx);
                let rows: Rows = pieces
                    .iter()
                    .filter_map(|piece| piece.passage(cx))
                    .collect();
                self.search.take(&id, rows);
                self.taken.insert(id.clone(), of);
                drop(pieces);
                work::gone_through(&id, cx);
            }
        });
        self.read = read;
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.handle.cover(Default::default());
        // All the text of a long chat takes its time to free.
        let search = std::mem::take(&mut self.search);
        self.executor.spawn(async move { drop(search) }).detach();
    }
}
