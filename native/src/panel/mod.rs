//! Beside the chat (docs/standards/native-window.md): its work with four small instruments, what it changed, the skills
//! and memories it used, what it made with its pull requests, and what its model is given. Something of any of these
//! opens inside it, one thing at a time, until one goes back. It stands beside the page, over it in a narrow window, or
//! below it, as wide as its reader made whatever stands there.
//!
//! What stands in it is the frame's to say (`frame::Panel`), and what draws a page or a file lives with its
//! chat (`panels/`). A sub-agent has a page of its own in the chat's place (`chat/whose.rs`), beside which this
//! stays its chat's.
mod changes;
mod context;
mod crew;
mod details;
mod diff;
mod file;
mod map;
mod memory;
mod native;
mod opened;
mod page;
mod pull;
pub mod pulls;
mod results;
#[cfg(test)]
pub(crate) mod tests;
mod time;
mod work;

pub use diff::diff;
pub use map::squares;
pub use memory::{ago as moment_name, at_memory, at_skill, each_link};
pub use opened::{at_large, is_opened, large, within};
pub use page::{Where as PageWhere, result_name, result_page, view as page_view};
pub use pulls::{Pull, Pulls, State as PullState};
pub use time::{Line, bar as time_bar, scale_of};

use crate::{
    composer,
    format::{self, Millis},
    frame::{self, At, Fit, Lay, window_keys},
    kit::{self, Child, El, el, grip, grip_held, ib, item, menu_here, scrolled_by, tabs_within},
    look::{
        self, HasLook,
        arranged::{Arranged, PanelAt, Tab},
    },
    model::{Chat, HasModel, Reading},
    panels::{self, Beside, SidePanels},
    ui::{account_color, made_of},
    usage::panel::{Shown, limits as usage_limits},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityId, Global, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Render,
    RenderOnce, ScrollHandle, SharedString, StyleRefinement, Styled as _, Window,
    base::input::InputState, div, px,
};
use std::{collections::HashMap, rc::Rc};

/// How high it is at least below the page, and how far in it is pulled before it closes.
const LEAST_HIGH: f32 = 120.;
const SHUTS: [f32; 2] = [190., 100.];

/// What the reader of the side panel opened in it. One for all chats: which chat it is of goes with the
/// window.
pub struct Side {
    /// Where each thing it showed was scrolled to, by what it is of.
    scrolls: HashMap<SharedString, ScrollHandle>,
    crew: crew::Shows,
    changes: changes::Shows,
    context: context::Shows,
    memory: memory::Shows,
    time: time::Shows,
    details: details::Shows,
    map: map::Shows,
    files: file::Shows,
    results: results::Shows,
    native: native::Shows,
}

/// The side panel as the window draws it.
struct View(Entity<Side>);

struct Shared(Entity<Side>, Entity<View>);

impl Global for Shared {}

/// What draws in it is told: the chat it is of, held whole, and how wide it lies.
#[derive(Clone)]
pub struct Of {
    pub side: Entity<Side>,
    pub id: SharedString,
    pub chat: Entity<Chat>,
    pub wide: Pixels,
}

impl Of {
    /// A message of the chat, as the parts of the chat take one.
    fn message(&self, id: &SharedString) -> crate::chat::Of {
        crate::chat::Of {
            chat: self.chat.clone(),
            chat_id: self.id.clone(),
            message: id.clone(),
            last: false,
            read_only: false,
        }
    }

    /// Which part of the list of what the chat changed is in sight, with some room around it.
    fn sight(&self, cx: &App) -> Option<[f32; 2]> {
        let key = format!("panel/{}/{}", self.id, Tab::Changes.word());
        let side = self.side.read(cx);
        let handle = side.scrolls.get(key.as_str())?;
        let (top, high) = (
            -handle.offset().y.as_f32(),
            handle.bounds().size.height.as_f32(),
        );
        let high = if high > 0. { high } else { 1000. };
        Some([top - 400., top + high + 400.])
    }

    fn runs(&self, cx: &App) -> bool {
        self.chat.read(cx).running().is_some()
    }

    /// Whether the chat is the user's to write in and to change, as none is that a workflow's run started: of one
    /// of those the panel offers nothing that does.
    fn is_users(&self, cx: &App) -> bool {
        !crate::workflows::read_only(&self.id, cx)
    }
}

impl Side {
    /// The window's one.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(own) = cx.try_global::<Shared>() {
            return own.0.clone();
        }
        let own = cx.new(|_| Self {
            scrolls: HashMap::new(),
            crew: crew::Shows::default(),
            changes: changes::Shows::default(),
            context: context::Shows::default(),
            memory: memory::Shows::default(),
            time: time::Shows::default(),
            details: details::Shows::default(),
            map: map::Shows::default(),
            files: file::Shows::default(),
            results: results::Shows::default(),
            native: native::Shows::default(),
        });
        let view = cx.new(|_| View(own.clone()));
        cx.set_global(Shared(own.clone(), view));
        own
    }

    fn view(cx: &mut App) -> Entity<View> {
        Self::of(cx);
        cx.global::<Shared>().1.clone()
    }

    /// Begins again over the app a picture or a test stages.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn forget(cx: &mut App) {
        if cx.has_global::<Shared>() {
            cx.remove_global::<Shared>();
        }
        Pulls::forget(cx);
    }

    fn scroll(&mut self, key: SharedString) -> ScrollHandle {
        self.scrolls.entry(key).or_default().clone()
    }

    /// Asks the side to be drawn again, as something it keeps for itself changed.
    fn change<R>(side: &Entity<Self>, cx: &mut App, change: impl FnOnce(&mut Self) -> R) -> R {
        side.update(cx, |side, cx| {
            cx.notify();
            change(side)
        })
    }
}

/// A field that has the panel drawn anew as something is typed in it.
fn finds(
    side: &Entity<Side>,
    says: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let own = cx.new(|cx| InputState::new(window, cx).placeholder(says));
    side.update(cx, |_, cx| {
        cx.observe(&own, |_, _, cx| cx.notify()).detach()
    });
    own
}

/// The color of the account a connection is of.
pub fn color_of(connection: &str, cx: &App) -> Option<Hsla> {
    let settings = cx.model().workspace.read(cx).settings();
    let account = settings.fleet.account_of(connection)?;
    Some(account_color(
        settings.account_color(&account.id),
        &cx.look(),
    ))
}

/// How long ago something was: Now, 12 min, 3 h, Yesterday, 4 days.
pub fn ago(at: Millis, now: Millis) -> String {
    let seconds = (now - at).max(0) as f64 / 1000.;
    match seconds {
        ..90. => "Now".into(),
        ..3600. => format!("{} min", (seconds / 60.).round()),
        ..36_000. => format!("{} h", (seconds / 3600.).round()),
        ..130_000. => "Yesterday".into(),
        _ => format!("{} days", (seconds / 86_400.).round()),
    }
}

/// When something was: by the clock today, and how long ago before.
pub fn when(at: Millis, now: Millis) -> String {
    match format::start_of_day(at) == format::start_of_day(now) {
        true => format::time(at, format::Look::Time),
        false => ago(at, now),
    }
}

/// The pull request of the chat's own that its head shows a chip of: the open one, else what ended last.
pub fn pull_of(chat: &str, cx: &App) -> Option<Rc<Pull>> {
    Pulls::get(cx)?.read(cx).of_chat(chat).first().cloned()
}

/// Opens a pull request of the chat in its side panel.
pub fn open_pull(chat: &SharedString, url: &SharedString, cx: &mut App) {
    panels::show(chat, Tab::Results, Some(At::of("pr", url.clone())), cx);
    Pulls::of(cx).update(cx, |pulls, cx| pulls.look(cx));
}

/// Shows where the time of the chat went and what it cost, with that of the reply, or of its last one.
pub fn show_time(chat: &SharedString, reply: Option<&SharedString>, cx: &mut App) {
    let at = At::of("time", reply.cloned().unwrap_or_default());
    panels::show(chat, Tab::Work, Some(at), cx);
}

/// Shows how full the chat's context is, and with what.
pub fn show_context(chat: &SharedString, cx: &mut App) {
    panels::show(chat, Tab::Context, None, cx);
}

/// Shows what its account has left.
pub fn show_limits(chat: &SharedString, cx: &mut App) {
    panels::show(chat, Tab::Work, Some(At::new("limits")), cx);
}

/// Shows its instructions, and where it runs.
pub fn show_details(chat: &SharedString, cx: &mut App) {
    panels::show(chat, Tab::Details, None, cx);
}

/// Sends `text` in the chat as a button of the panel does.
fn say(chat: &SharedString, text: &str, cx: &mut App) {
    composer::say(chat, text, cx);
}

/// Whether the window shows the side panel, of which chat, and whether it lies over the page. It goes with
/// what can be seen: the chat before stays in the room it was drawn in until the next place shows.
pub fn stands(window: &Window, cx: &App) -> Option<(SharedString, bool)> {
    let model = cx.model();
    let chat = model.nav.read(cx).chat_on_screen()?.clone();
    let fit = Fit::of(window);
    // The runs of a comparison have all of the page.
    let compares = crate::comparisons::on_screen_with(&chat, cx).len() > 1;
    let frame = model.frame.read(cx);
    if compares || !frame.shows_panel(&chat, fit, cx) {
        return None;
    }
    // Around a workflow's chat stands its graph, which leaves no room beside it.
    let graph = crate::workflows::made_at(model.nav.read(cx).on_screen(), cx);
    match graph.is_some() && !fit.slim() {
        true => frame.sheet.then_some((chat, true)),
        false => Some((chat, fit.slim())),
    }
}

pub fn name(tab: Tab) -> &'static str {
    match tab {
        Tab::Work => "Work",
        Tab::Changes => "Changes",
        Tab::Context => "Context",
        Tab::Results => "Results",
        Tab::Details => "Details",
    }
}

/// What its edge is of: that of what a reply `made` moves nothing else. Two names, so that one which is
/// held as the other takes its place lets go.
fn edge_of(made: bool) -> &'static str {
    match made {
        true => "artifact",
        false => "side panel",
    }
}

/// Its edge, dragged to make it wider, or higher below the page, and pulled far enough to close it.
fn edge(chat: &SharedString, lay: Lay, window: &mut Window, cx: &mut App) -> El {
    let (own, made) = (cx.own(), lay.made);
    let below = own.panel.at == PanelAt::Bottom;
    let shuts = {
        let (chat, least) = (chat.clone(), SHUTS[usize::from(below)]);
        move |want: f32, cx: &mut App| {
            let out = want < least;
            let frame = cx.model().frame.clone();
            let open = frame.read(cx).panel(&chat, cx).open;
            if open == out {
                frame.update(cx, |frame, cx| {
                    frame.change_panel(&chat, |panel| panel.open = !out, cx);
                });
            }
            out
        }
    };
    let first = Arranged::default().panel.size(made);
    let (at, bounds, first) = match below {
        true => {
            let most = Fit::of(window).high * 0.75;
            let high = own.panel.size(made).high;
            let at = high.clamp(LEAST_HIGH, most.max(LEAST_HIGH));
            (at, [LEAST_HIGH, most], first.high)
        }
        false => {
            let least = frame::panel_least(window, cx);
            (lay.right, [least, lay.most_right], first.width)
        }
    };
    grip(edge_of(made), at, bounds, first, move |to, cx| {
        look::drift(cx, |own: &mut Arranged| {
            let own = &mut own.panel;
            match (below, made) {
                (false, false) => own.width = to,
                (false, true) => own.made.width = to,
                (true, false) => own.high = to,
                (true, true) => own.made.high = to,
            }
        });
    })
    .flat(below)
    .flip(true)
    .shut(shuts)
    .draw(window, cx)
}

/// The panel as it was drawn, until something it shows or how what it stands in looks changes.
#[derive(IntoElement)]
struct Kept {
    view: Entity<View>,
    of: u64,
    /// The chat whose words alone show nowhere in it.
    but_for: Option<EntityId>,
    /// It stays as it was drawn last: its chat does, until the place the window went to can be seen.
    stands: bool,
}

impl RenderOnce for Kept {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // Told here, where it stands in its box.
        let of = made_of((self.of, crate::kit::standing(cx)));
        let view = self
            .view
            .cached_while(StyleRefinement::default().size_full(), of);
        view.but_for(self.but_for).stands(self.stands)
    }
}

/// The chat, and a number of all it tells in what shows of the panel but the words its reply writes,
/// many times a second. None where those show too.
fn but_words(id: &SharedString, cx: &mut App) -> Option<(EntityId, u64)> {
    let panel = cx.model().frame.read(cx).panel(id, cx);
    let shows_words = match &panel.at {
        Some(at) if panel.tab == Tab::Context => at.kind == "reads",
        Some(at) => !matches!(at.kind, "time" | "limits" | "plan"),
        None => panel.tab == Tab::Results,
    };
    let chat = panels::whole(id, cx).filter(|_| !shows_words)?;
    // That it writes at all is what it does now.
    Some((chat.entity_id(), context::told_of(&chat, cx)))
}

/// The side panel in its box, with its edge, where the window shows it, and whether it lies over the page.
pub fn side_box(window: &mut Window, cx: &mut App) -> Option<(El, bool)> {
    let lay = frame::lay(window, cx);
    let held = grip_held(edge_of(lay.made), window, cx);
    let (seen, stays) = {
        let nav = cx.model().nav.read(cx);
        let stays = nav.on_screen() != nav.place();
        (nav.chat_on_screen().cloned(), stays)
    };
    SidePanels::of(cx).update(cx, |sides, _| sides.lay_out(window));
    let Some((chat, over)) = stands(window, cx) else {
        // Pulled until it closed, it comes back as it is pulled out again before one lets go.
        let chat = seen.filter(|_| held)?;
        let edge = edge(&chat, lay, window, cx);
        return Some((el("div.panel-box").key("panel-box").child(edge), false));
    };
    // They are read from now on, for its tabs and the head's chip.
    Pulls::of(cx);
    let (side, own) = (Side::view(cx), cx.own());
    let below = own.panel.at == PanelAt::Bottom && !over;
    let edge = (!over).then(|| edge(&chat, lay, window, cx));
    let (but_for, told) = but_words(&chat, cx).unzip();
    let of = made_of((
        (
            chat,
            over,
            told,
            own.panel.at.word(),
            own.tabs.iter().map(|tab| tab.word()).collect::<Vec<_>>(),
        ),
        (
            lay.right.to_bits(),
            own.is_pixels(),
            frame::tabbed(window, cx),
        ),
    ));
    let panel = Kept {
        view: side,
        of,
        but_for,
        stands: stays,
    };
    let panel = match below || over {
        true => div().size_full().child(panel),
        false => div().w(px(lay.right)).h_full().child(panel),
    };
    let place = el("div.panel-box").key("panel-box").class_if(over, "over");
    // A press on it is none of the page's beneath, whose head moves the window and ends with its buttons.
    let place = if over { place.occlude() } else { place };
    let place = match below {
        true => {
            let high = px(own.panel.size(lay.made).high);
            place.adjust(move |style| style.size.height = Some(high.into()))
        }
        false => place,
    };
    let place = place.children(edge).put(panel);
    let place = match stays {
        // What only stands takes no press, which could be done to the next chat.
        true => place.put(div().absolute().inset_0().occlude()),
        false => place,
    };
    Some((place, over))
}

/// What stands in the panel in place of a tab: what it is called, and what is in it.
struct Inside {
    name: SharedString,
    /// It fills the panel by itself, and scrolls what it will.
    bare: bool,
    children: Vec<Child>,
}

impl Side {
    fn close(over: bool, window: &Window, cx: &mut App) {
        match over {
            true => {
                let frame = cx.model().frame.clone();
                frame.update(cx, |frame, cx| {
                    frame.sheet = false;
                    cx.notify();
                });
            }
            false => frame::toggle_panel(window, cx),
        }
    }

    /// What `at` shows of the chat, or nothing where the chat has none of it.
    fn inside(of: &Of, at: &At, window: &mut Window, cx: &mut App) -> Option<Inside> {
        let inside = |name: &'static str, children: Vec<Child>| Inside {
            name: name.into(),
            bare: false,
            children,
        };
        Some(match at.kind {
            "time" => inside("Time and cost", time::draw(of, &at.id, window, cx)),
            "limits" => inside("Limits", usage_limits(&Shown::now(cx)?, window, cx)),
            "plan" => {
                let (name, children) = work::plan(of, &at.id, cx)?;
                Inside {
                    name,
                    bare: false,
                    children,
                }
            }
            "reads" => return details::inside(of, at, window, cx),
            "file" => return file::inside(of, at, window, cx),
            "memory" | "skill" => return opened::inside(of, at, window, cx),
            "pr" => {
                let pull = Pulls::of(cx).read(cx).pull(&of.id, &at.id).cloned()?;
                Inside {
                    name: format!("#{}", pull.number).into(),
                    bare: false,
                    children: pull::draw(of, &pull, window, cx),
                }
            }
            "native" => return native::inside(of, at, cx),
            _ => {
                Beside::of(at)?;
                return page::inside(of, at, window, cx);
            }
        })
    }

    /// One of its tabs, or what `at` names of it.
    fn tab(of: &Of, tab: Tab, at: Option<&At>, window: &mut Window, cx: &mut App) -> Vec<Child> {
        match tab {
            Tab::Work => work::draw(of, window, cx),
            Tab::Changes => changes::draw(of, at, window, cx),
            Tab::Context => vec![context::draw(of, at, cx)],
            Tab::Results => results::draw(of, window, cx),
            Tab::Details => details::draw(of, window, cx),
        }
    }

    /// The row of its tabs, with how much each holds.
    fn tabs(of: &Of, now: Tab, window: &mut Window, cx: &mut App) -> El {
        let own = cx.own();
        let some = |count: usize| (count > 0).then(|| count.to_string().into());
        let full = own.tabs.contains(&Tab::Context).then(|| context::count(cx));
        let counts: [(Tab, Option<SharedString>); 3] = [
            (Tab::Changes, some(changes::count(of, cx))),
            (Tab::Context, full.flatten()),
            (Tab::Results, some(results::count(of, cx))),
        ];
        let count = |tab: Tab| {
            let own = counts.iter().find(|(own, _)| *own == tab)?;
            own.1.clone()
        };
        let warns = crate::context::warning(cx);
        let list = own.tabs.iter().map(|tab| kit::Tab {
            of: *tab,
            name: name(*tab).into(),
            more: count(*tab),
            mark: warns.filter(|_| *tab == Tab::Context),
        });
        let list = list.collect();
        let id = of.id.clone();
        let show = move |tab, _: &mut Window, cx: &mut App| panels::show(&id, tab, None, cx);
        let row = kit::row("panel/tabs", of.id.clone());
        tabs_within(row, "Side panel", &now, list, show, window, cx)
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("panel");
        crate::ui::counts_on_the_model(cx);
        let whole = "width:100%;height:100%";
        let empty = || el("aside.panel").key("panel").style(whole);
        let Some((id, over)) = stands(window, cx) else {
            return empty();
        };
        let Some(chat) = panels::whole(&id, cx) else {
            return empty();
        };
        let lay = frame::lay(window, cx);
        let below = cx.own().panel.at == PanelAt::Bottom;
        let wide = match (over, below) {
            // As wide as `.panel-box.over`, which on a phone is all of the page.
            (true, _) if Fit::of(window).phone() => lay.page,
            (true, _) => lay.page.min(460.),
            (false, true) => lay.page,
            (false, false) => lay.right,
        };
        let side = self.0.clone();
        let of = Of {
            side: side.clone(),
            id: id.clone(),
            chat,
            wide: px(wide),
        };
        let panel = cx.model().frame.read(cx).panel(&id, cx);
        // What opens as a page where the chat is leaves the tab as it was, unless this lies over that.
        let is_large = !over && panel.at.as_ref().is_some_and(opened::is_opened);
        let inside = panel.at.clone().filter(|_| !is_large);
        let inside = inside.and_then(|at| Some((Side::inside(&of, &at, window, cx)?, at)));
        let whole = of.chat.read(cx).reading == Reading::Whole;
        let (own, sides) = (id.clone(), side.clone());
        let head = match &inside {
            Some((inside, at)) => vec![
                Child::from({
                    let at = at.clone();
                    ib("arrow-left", "Back")
                        .key("panel/back")
                        .press(move |_, _, cx| memory::goes_back(&sides, &own, &at, cx))
                }),
                el("div.title")
                    .child(el("b.named").role("heading").child(inside.name.clone()))
                    .into(),
            ],
            None => vec![Side::tabs(&of, panel.tab, window, cx).into()],
        };
        // Beside the page or over it, those that end the head of that are out of sight.
        let keys = (over || !below) && !frame::tabbed(window, cx);
        let keys = keys.then(|| window_keys(window)).flatten();
        let whole_head = el("header.head").key("panel/head");
        let whole_head = match over || !below {
            true => frame::clear_over(whole_head, wide, window, cx),
            false => whole_head,
        };
        let head = whole_head
            .comes_out(px(wide))
            .children(head)
            .child(el("span.gap"))
            .child(
                ib("x", "Close")
                    .key("panel/close")
                    .press(move |_, window, cx| Side::close(over, window, cx)),
            )
            .children(keys);
        let at = inside.as_ref().map(|(_, at)| at.clone());
        let key = match &at {
            Some(at) => format!("panel/{id}/{}/{}/{}", panel.tab.word(), at.kind, at.id),
            None => format!("panel/{id}/{}", panel.tab.word()),
        };
        let body = match inside {
            Some((inside, _)) if inside.bare => inside.children,
            other => {
                let children = match other {
                    Some((inside, _)) => inside.children,
                    // Nothing is known of it until it was read.
                    None if !whole && panel.tab != Tab::Details => Vec::new(),
                    None => Side::tab(&of, panel.tab, panel.at.as_ref(), window, cx),
                };
                let handle = side.update(cx, |side, _| side.scroll(key.clone().into()));
                // As wide as the panel, which has no edge at its sides.
                let scroll = el("div.scroll.panel-in")
                    .key("panel/in")
                    .comes_out(px(wide));
                let scroll = scroll.children(children);
                let scroll = scrolled_by(SharedString::from(key), &handle, scroll, window, cx);
                let foot = (at.is_none() && panel.tab == Tab::Context && whole)
                    .then(|| context::foot(&of, cx));
                let foot = foot.flatten().map(Child::from);
                [Child::from(scroll)].into_iter().chain(foot).collect()
            }
        };
        let back = at.or(panel.at.filter(|_| is_large));
        let back = back.map(|at| (side.clone(), id.clone(), at));
        empty()
            .class_if(over, "over")
            .role("complementary")
            .says("Side panel")
            .on_mouse_down(MouseButton::Right, |event: &MouseDownEvent, window, cx| {
                menu_here("part", event.position).label("Side panel").open(
                    |_, _| {
                        let own = item("Customize this").icon("paintbrush");
                        vec![own.press(|_, cx| frame::customize("panel", cx)).into()]
                    },
                    window,
                    cx,
                );
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                // Escape goes back to the tab, as the arrow does.
                let types = crate::ui::typing(window);
                if event.keystroke.key == "escape"
                    && !types
                    && let Some((side, chat, at)) = &back
                {
                    memory::goes_back(side, chat, at, cx);
                    cx.stop_propagation();
                }
            })
            .child(head)
            .children(body)
    }
}
