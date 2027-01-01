//! What stands where in the window: the sidebar's box, the tabs above, and the
//! page on its sheet with the side panel beside it. This holds what is no
//! part of the look (`look::Arranged`) and is no place (`Nav`): which list stands at the side, what
//! each chat's side panel shows, and what lies over the page in a narrow window. `shell.rs` draws it.
mod head;
pub mod keys;
pub mod mac_buttons;
mod tabs;
mod window_keys;

pub use head::{clear, clear_over, head_of, page_head, page_head_beneath, titled};
pub use tabs::{TopTabs, Within, go_back, leading, leads_back, leads_out};
pub use window_keys::window_keys;

use crate::{
    composer, customize,
    look::{
        self, HasLook,
        arranged::{Edge, PanelAt, PanelOf, Row, SideKind, Start, Tab},
    },
    model::{Device, HasModel, How, Nav, Next, Place, Stop, Told, Went, Workspace},
    panels, sidebar,
};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Window};
use std::collections::{HashMap, HashSet};

/// Where the tabs that are open are kept from start to start.
pub const TABS: &str = "agent-studio.tabs";
/// What the page keeps beside whatever stands at its sides.
const PAGE: f32 = 360.;
/// How narrow a side panel can be made, and where the window's own buttons end its head, which would leave
/// nothing of its tabs.
const PANEL_LEAST: [f32; 2] = [230., 276.];
/// How wide the sidebar is as it shows prints alone.
pub const RAIL: f32 = 52.;

/// How large the window is, by which its parts stand beside one another or over one another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub wide: f32,
    pub high: f32,
}

impl Fit {
    pub fn of(window: &Window) -> Self {
        let size = window.viewport_size();
        Self {
            wide: size.width.as_f32(),
            high: size.height.as_f32(),
        }
    }

    /// As wide as a phone: the list or the page, never both.
    pub fn phone(self) -> bool {
        self.wide < 640.
    }

    /// Too narrow for a side panel beside the page: it lies over that.
    pub fn slim(self) -> bool {
        self.wide < 900.
    }

    /// Too low for all that can stand above and below a list, which would have no room left itself.
    pub fn low(self) -> bool {
        self.high < 340.
    }
}

/// What stands in the side panel in place of one of its tabs, as a file or a sub-agent does until one
/// goes back.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct At {
    pub kind: &'static str,
    pub id: SharedString,
    /// It opened by itself, and gives way to the next that does.
    pub itself: bool,
}

impl At {
    pub fn new(kind: &'static str) -> Self {
        Self::of(kind, SharedString::default())
    }

    pub fn of(kind: &'static str, id: impl Into<SharedString>) -> Self {
        Self {
            kind,
            id: id.into(),
            itself: false,
        }
    }

    pub fn by_itself(mut self) -> Self {
        self.itself = true;
        self
    }

    /// Something a reply made, as an artifact, a visual or a file: the panel has a size of its own for it.
    pub fn is_made(&self) -> bool {
        matches!(self.kind, "result" | "visual")
    }

    /// A reply that is lit, or something it used.
    fn is_of_reply(&self) -> bool {
        matches!(self.kind, "reply" | "memory" | "skill")
    }
}

/// What a chat's side panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub open: bool,
    pub tab: Tab,
    pub at: Option<At>,
    /// The chat whose reader was led there, and which of all that was done with panels that was.
    pub of: SharedString,
    pub led: u64,
}

impl Panel {
    /// Open, with `at` in it for the reader of `chat`.
    pub fn led_to(chat: &SharedString, tab: Tab, at: Option<At>) -> Self {
        Self {
            open: true,
            tab,
            at,
            of: chat.clone(),
            led: 0,
        }
    }
}

#[derive(Default)]
pub struct Frame {
    /// On a phone the page shows, rather than the list.
    pub deep: bool,
    /// The list lies over the page, where nothing stands at the side.
    pub drawer: bool,
    /// The side panel lies over the page, where it has no room beside it.
    pub sheet: bool,
    /// The open chat is given another name in its head.
    pub naming: bool,
    /// What each chat's side panel shows, or the one of all of them.
    panels: HashMap<SharedString, Panel>,
    /// How often anything was done with one.
    led: u64,
    /// The part of the window that is customized where Settings shows Look and behavior.
    pub part: &'static str,
    /// How wide what one can choose of it was made, beside its sample.
    pub choices: Option<f32>,
    /// Where the window was as it last went somewhere.
    last: Option<Place>,
    /// The tabs of the last time, until they are open again.
    pub(crate) before: Option<String>,
}

impl Frame {
    pub fn new(
        nav: &Entity<Nav>,
        workspace: &Entity<Workspace>,
        next: &Entity<Next>,
        device: &Entity<Device>,
        cx: &mut App,
    ) -> Entity<Self> {
        let before = device.read(cx).get(TABS).map(str::to_owned);
        let (part, choices) = customize::left_on(device.read(cx));
        let frame = cx.new(|_| Self {
            before,
            part,
            choices,
            deep: true,
            ..Self::default()
        });
        let (own, kept) = (frame.downgrade(), device.downgrade());
        let (next, mut written) = (next.downgrade(), None);
        cx.observe(nav, move |nav, cx| {
            // It is heard of for much else, as a menu that opens, and a way may be long.
            let stands = Some(nav.read(cx).stands());
            if stands != written {
                written = stands;
                // A new chat with nothing in it is not there at the next start.
                let next = next.upgrade();
                let new = next
                    .as_ref()
                    .map_or(&[][..], |next| next.read(cx).scratches());
                let is_empty = |own: &Stop| {
                    let mut new = new.iter().filter(|new| !new.filled);
                    own.place == Place::NewChat && new.any(|new| new.id == own.page)
                };
                let tabs = nav.read(cx).write_tabs(|own| !is_empty(own));
                let _ = kept.update(cx, |device, cx| device.set(TABS, Some(tabs), cx));
            }
            let goes = |frame: &Self, cx: &App| {
                frame.naming && frame.last.as_ref() != Some(nav.read(cx).place())
            };
            if own.read_with(cx, goes).unwrap_or_default() {
                crate::chat::ends_naming(cx);
            }
            // Going somewhere puts away what lay over the page.
            let _ = own.update(cx, |frame, cx| {
                let place = nav.read(cx).place();
                if frame.last.as_ref() != Some(place) {
                    frame.last = Some(place.clone());
                    frame.deep = true;
                    frame.drawer = false;
                    frame.sheet = false;
                    frame.naming = false;
                    cx.notify();
                }
            });
        })
        .detach();
        let to = nav.downgrade();
        cx.subscribe(workspace, move |_, told, cx| {
            if let Told::Removed(chats) = told {
                let gone = |place: &Place| place.needs().is_some_and(|chat| chats.contains(chat));
                let _ = to.update(cx, |nav, cx| nav.forget(gone, cx));
            }
        })
        .detach();
        let own = frame.downgrade();
        cx.subscribe(nav, move |_, _: &Went, cx| {
            // The place its reader goes to may be the one that is open already, on a phone behind the list, which shows
            // in the place of the page there.
            let _ = own.update(cx, |frame, cx| {
                if !std::mem::replace(&mut frame.deep, true) {
                    cx.notify();
                }
            });
        })
        .detach();
        frame
    }

    fn key(chat: &str, cx: &App) -> SharedString {
        match look::acts(cx).panel {
            PanelOf::Each => chat.to_owned().into(),
            PanelOf::All => SharedString::default(),
        }
    }

    /// What was led to in the side panel of `chat`. Where all chats have the one, what a reply opened there stands
    /// beside its own chat alone, until its reader does something with the panel there.
    fn known(&self, chat: &str, cx: &App) -> Panel {
        let itself = |panel: &&Panel| panel.open && panel.at.as_ref().is_some_and(|at| at.itself);
        let opened = self.panels.get(chat).filter(itself);
        let known = opened.or_else(|| self.panels.get(&Self::key(chat, cx)));
        known.cloned().unwrap_or(Panel {
            open: cx.own().panel.open,
            tab: Tab::Work,
            at: None,
            of: SharedString::default(),
            led: 0,
        })
    }

    /// What the side panel of `chat` shows.
    pub fn panel(&self, chat: &str, cx: &App) -> Panel {
        let (mut panel, own) = (self.known(chat, cx), cx.own());
        // Where all chats have the one, a reply of one of them is nothing of another, though a copy of that chat has
        // the same replies.
        if panel.of != chat && panel.at.as_ref().is_some_and(At::is_of_reply) {
            panel.at = None;
        }
        // What something led to shows without its tab, which its reader took away.
        if panel.at.is_none()
            && !own.tabs.contains(&panel.tab)
            && let Some(first) = own.tabs.first()
        {
            panel.tab = *first;
        }
        panel
    }

    pub fn change_panel(
        &mut self,
        chat: &str,
        change: impl FnOnce(&mut Panel),
        cx: &mut Context<Self>,
    ) {
        let mut panel = self.known(chat, cx);
        change(&mut panel);
        self.led += 1;
        panel.led = self.led;
        self.panels.remove(chat);
        self.panels.insert(Self::key(chat, cx), panel);
        cx.notify();
    }

    /// Lets go of what the panel of a chat that is gone showed.
    pub fn forget(&mut self, chat: &str) {
        self.panels.remove(chat);
    }

    /// Opens `at` beside `chat` for a reply of that, whether its reader had closed the panel or not.
    pub fn opens_by_itself(&mut self, chat: &SharedString, at: At, cx: &mut Context<Self>) {
        self.led += 1;
        let panel = Panel {
            led: self.led,
            ..Panel::led_to(chat, Tab::Results, Some(at.by_itself()))
        };
        self.panels.insert(chat.clone(), panel);
        cx.notify();
    }

    /// Whether the side panel of `chat` shows.
    pub fn shows_panel(&self, chat: &str, fit: Fit, cx: &App) -> bool {
        match fit.slim() {
            true => self.sheet,
            false => self.panel(chat, cx).open,
        }
    }
}

/// How the window is divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lay {
    /// How wide what stands at the side is.
    pub side: f32,
    /// How wide what stands at the right is while it does: the side panel, or the settings of a step. It has
    /// the width its reader gave it, and with something a reply `made` in it the one they gave that, as long
    /// as the page has room beside it.
    pub right: f32,
    pub most_right: f32,
    pub made: bool,
    /// How wide the page is, with the panel beside it and without.
    pub beside: f32,
    pub page: f32,
}

/// Whether something a reply made shows in the side panel that can be seen. Around the chat of a workflow
/// stands its graph, with the settings of a step at the right.
fn shows_made(cx: &App) -> bool {
    let model = cx.model();
    let place = model.nav.read(cx).on_screen();
    let chat = place.of_chat();
    chat.is_some_and(|chat| {
        crate::workflows::made_at(place, cx).is_none() && panels::shows_made(chat, cx)
    })
}

/// How narrow what stands at the right can be made.
pub fn panel_least(window: &Window, cx: &App) -> f32 {
    PANEL_LEAST[usize::from(!cfg!(target_os = "macos") && !tabbed(window, cx))]
}

/// What stands at the side of the page that can be seen. Settings has its list there, without which nothing would lead to
/// its pages, whether its reader has a list there otherwise or not.
pub fn side_kind(cx: &App) -> SideKind {
    match cx.model().nav.read(cx).on_screen() {
        Place::Settings => SideKind::List,
        _ => cx.own().side.kind,
    }
}

pub fn lay(window: &Window, cx: &App) -> Lay {
    let (fit, own) = (Fit::of(window), cx.own());
    let side = match side_kind(cx) {
        _ if fit.phone() => 0.,
        SideKind::Hidden => 0.,
        SideKind::Rail => RAIL,
        SideKind::List => own.side.width.min(most_side(fit)),
    };
    let inset = !fit.phone() && own.frame == look::arranged::Frame::Inset;
    // It stands off the edges of the window, but for the one the sidebar is at. Where that is hidden it stands
    // off the left as well, and not off the right (`.no-side .sheet`).
    let around = match (inset, side > 0. || own.side.at == Edge::Right) {
        (false, _) => 0.,
        (true, true) => 7.,
        (true, false) => 14.,
    };
    let page = (fit.wide - side - around).max(0.);
    let least = panel_least(window, cx);
    let most_right = (fit.wide - side - PAGE).max(least);
    let made = shows_made(cx);
    let right = own.panel.size(made).width.clamp(least, most_right);
    // Beside a wide sidebar there can be less than that for all of the page.
    let right = right.min(page).round();
    let below = own.panel.at == PanelAt::Bottom;
    Lay {
        side,
        right,
        most_right,
        made,
        beside: if below { page } else { page - right },
        page,
    }
}

/// How high the page is, its head among it.
pub fn page_high(window: &Window, cx: &App) -> f32 {
    let (fit, own) = (Fit::of(window), cx.own());
    let full = fit.phone() || own.frame == look::arranged::Frame::Full;
    // The row of tabs above it, and what the sheet stands off the window's edges.
    let tabs = if tabbed(window, cx) { 40. } else { 0. };
    fit.high - tabs - if full { 0. } else { 14. }
}

/// How wide the sidebar can be made.
pub fn most_side(fit: Fit) -> f32 {
    (fit.wide * 0.5).min(560.)
}

/// How wide the page is that shows now.
pub fn page_wide(window: &Window, cx: &App) -> f32 {
    let lay = lay(window, cx);
    let model = cx.model();
    let chat = model.nav.read(cx).of_chat().cloned();
    let fit = Fit::of(window);
    let with_panel =
        chat.is_some_and(|chat| !fit.slim() && model.frame.read(cx).shows_panel(&chat, fit, cx));
    if with_panel { lay.beside } else { lay.page }
}

/// How wide what is read and written is on a page `page` wide: the column of a chat.
pub fn column_wide(page: f32, window: &Window, cx: &App) -> f32 {
    let aside = if Fit::of(window).phone() { 28. } else { 40. };
    (page - aside).min(cx.own().chat_width()).max(0.)
}

#[cfg(test)]
thread_local! {
    /// Has a test see the window as it is on macOS, wherever that runs.
    pub static AS_ON_A_MAC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the window is one of macOS, which draws its buttons itself and has other uses for some keys.
pub fn on_mac() -> bool {
    #[cfg(test)]
    if AS_ON_A_MAC.get() {
        return true;
    }
    cfg!(target_os = "macos")
}

/// Whether the tabs stand above the page.
pub fn tabbed(window: &Window, cx: &App) -> bool {
    cx.own().top.tabs && !Fit::of(window).phone()
}

/// How those that stand there give their room to what is gone to, or nothing where nobody sees any.
pub fn rooms(window: &Window, cx: &App) -> Option<Row> {
    tabbed(window, cx).then(|| look::acts(cx).row)
}

/// What stands in the panel where it is led to `tab`. The one for the context is from many places, and by a reader who
/// took it away as well: for them it stands there as what a reply led to does, with the last one.
pub fn led_to(tab: Tab, at: Option<At>, cx: &App) -> Option<At> {
    let is_away = tab == Tab::Context && !cx.own().tabs.contains(&tab);
    at.or_else(|| is_away.then(|| At::new("reply")))
}

/// Whether the side panel of the chat that shows is on `tab` already, with nothing inside that.
pub fn is_in_panel(tab: Tab, cx: &App) -> bool {
    let model = cx.model();
    let Some(chat) = model.nav.read(cx).of_chat() else {
        return false;
    };
    let frame = model.frame.read(cx);
    let panel = frame.panel(chat, cx);
    let slim = crate::panels::SidePanels::get(cx).is_some_and(|sides| sides.read(cx).slim);
    let shows = if slim { frame.sheet } else { panel.open };
    shows && panel.tab == tab && panel.at.is_none()
}

/// Opens the side panel of the chat that shows on one of its tabs, or on something inside that.
pub fn show_in_panel(tab: Tab, at: Option<At>, cx: &mut App) {
    let at = led_to(tab, at, cx);
    let model = cx.model().clone();
    let place = model.nav.read(cx).behind().clone();
    let Place::Chat(chat) = place.clone() else {
        return;
    };
    // It stands beside the page of a sub-agent as beside the chat itself.
    let is_there = model.nav.read(cx).of_chat() == Some(&chat);
    // The runs of a comparison have all of the page, and nothing opens in the place of those.
    let compares = crate::comparisons::on_screen_with(&chat, cx).len() > 1;
    let opens = !compares && at.as_ref().is_some_and(crate::panel::is_opened);
    model.nav.update(cx, |nav, cx| match is_there {
        true if opens => nav.opens_within(cx),
        true => {}
        false => nav.go_for(place, cx),
    });
    model.frame.update(cx, |frame, cx| {
        frame.change_panel(&chat, |panel| *panel = Panel::led_to(&chat, tab, at), cx);
        frame.sheet = true;
    });
}

/// Opens or closes the side panel of the chat that shows.
pub fn toggle_panel(window: &Window, cx: &mut App) {
    let model = cx.model().clone();
    let Some(chat) = model.nav.read(cx).of_chat().cloned() else {
        return;
    };
    let fit = Fit::of(window);
    model.frame.update(cx, |frame, cx| {
        if fit.slim() {
            frame.sheet = !frame.sheet;
            return cx.notify();
        }
        let on = frame.shows_panel(&chat, fit, cx);
        frame.change_panel(&chat, |panel| panel.open = !on, cx);
    });
}

/// Goes to a page of Usage: `limits`, `costs`, `time` or `computer`.
pub fn go_usage(page: impl Into<SharedString>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    let to = Stop::at(Place::Usage, page);
    nav.update(cx, |nav, cx| nav.go_to(to, How::Here, cx));
}

/// Goes to a page of Settings by its name.
pub fn go_setting(page: impl Into<SharedString>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    let to = Stop::at(Place::Settings, page);
    nav.update(cx, |nav, cx| nav.go_to(to, How::Here, cx));
}

/// What showed the last time, until the tabs of that are open again.
pub fn showed(cx: &App) -> Option<Stop> {
    Nav::showed(cx.model().frame.read(cx).before.as_deref()?)
}

/// Opens the tabs of the last time again, once the chats are read, on what the app is to open on.
/// Whoever went somewhere or wrote something meanwhile stays there.
pub fn open_again(cx: &mut App) {
    let model = cx.model().clone();
    let before = model.frame.update(cx, |frame, _| frame.before.take());
    let went = !model.nav.read(cx).is_new() || !composer::is_empty(cx);
    let stays = went.then(|| {
        let nav = model.nav.read(cx);
        Stop::at(nav.place().clone(), nav.page(nav.place()))
    });
    let workspace = model.workspace.clone();
    let began = model.nav.read(cx).tab();
    let shown = model.nav.update(cx, |nav, cx| {
        let rows = workspace.read(cx).rows();
        let chats: HashSet<SharedString> = rows.map(|row| row.id.clone()).collect();
        let there = |place: &Place| place.needs().is_none_or(|chat| chats.contains(chat));
        nav.read_tabs(&before?, there, cx)
    });
    let opens = match look::acts(cx).start {
        Start::Last => {
            let first = || {
                sidebar::active_chats(cx)
                    .into_iter()
                    .next()
                    .map(Place::Chat)
            };
            shown.or_else(first).unwrap_or(Place::NewChat)
        }
        Start::New => Place::NewChat,
        Start::Now => Place::Now,
    };
    let to = stays.unwrap_or_else(|| Stop::at(opens, ""));
    let writes = !went && to.place.has_box();
    model.nav.update(cx, |nav, cx| {
        // Nobody was at what the window began with, so nothing leads back to that.
        let begins = !went && nav.tab() == began;
        nav.go_to(to, if begins { How::Turned } else { How::Here }, cx);
    });
    if writes {
        composer::focus(cx);
    }
}

/// The part of the window that is customized now, if Settings shows that.
pub fn customized(cx: &App) -> Option<&'static str> {
    let (model, nav) = (cx.model(), cx.model().nav.read(cx));
    let shows = *nav.place() == Place::Settings && nav.page(&Place::Settings) == "look";
    shows.then(|| model.frame.read(cx).part)
}

/// Goes to where the part of the window that is named is customized, or what it does (`do`). Where none is, it goes to
/// where that was left, or back from there.
pub fn customize(part: &str, cx: &mut App) {
    if part.is_empty() && customized(cx).is_some() {
        return leave_settings(cx);
    }
    if !part.is_empty() {
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, cx| {
            frame.part = customize::part(part).id;
            cx.notify();
        });
    }
    go_setting("look", cx);
}

/// Goes back from Settings to where its reader was, be that a chat, a sub-agent or a page. Where the list of Settings
/// filled the window, as on a phone, that of the chats does again.
pub fn leave_settings(cx: &mut App) {
    let model = cx.model().clone();
    let of_list = !model.frame.read(cx).deep;
    model.nav.update(cx, |nav, cx| nav.leave(false, cx));
    if of_list {
        show_list(cx);
    }
    writes_again(cx);
}

/// The message that was left for Settings has the keyboard again, whether opening a chat gives it that or not.
fn writes_again(cx: &mut App) {
    if cx.model().nav.read(cx).place().has_box() {
        composer::focus(cx);
    }
}

/// Closes the tab `id`.
pub fn close_tab(id: u64, cx: &mut App) {
    let nav = cx.model().nav.clone();
    let leaves = nav.read(cx).tab() == id && *nav.read(cx).place() == Place::Settings;
    nav.update(cx, |nav, cx| nav.close_tab(id, cx));
    if leaves {
        writes_again(cx);
    }
}

/// Goes to Settings, or back from it: what its button does. That one stands in the list, in whose place the one of
/// Settings shows, also where that fills the window.
pub fn toggle_settings(cx: &mut App) {
    let model = cx.model().clone();
    if *model.nav.read(cx).place() == Place::Settings {
        return leave_settings(cx);
    }
    let of_list = !model.frame.read(cx).deep;
    model.nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    if of_list {
        show_list(cx);
    }
}

/// Has the list show in place of the page, where a window has room for one of the two alone: also as its reader just
/// went somewhere, which has the page show.
pub fn show_list(cx: &mut App) {
    let frame = cx.model().frame.clone();
    cx.defer(move |cx| {
        frame.update(cx, |frame, cx| {
            frame.deep = false;
            cx.notify();
        });
    });
}

/// Goes to `place` from a list: in a tab of its own where one asks for that.
pub fn go(place: Place, apart: bool, cx: &mut App) {
    let nav = cx.model().nav.clone();
    let how = if apart { How::Apart } else { How::Here };
    nav.update(cx, |nav, cx| nav.go_as(place, how, cx));
}
