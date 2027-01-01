//! Where the window is: the chat or page it shows, the tabs that are open above it, where its reader was before, and
//! what lies over it. Any screen goes elsewhere through it, so none needs to know which other shows what.
mod way;

pub use self::way::Stop;
use self::way::Way;
use crate::look::{self, arranged::Row};
use gpui_kit::{AnyView, App, AppContext as _, Context, Entity, EventEmitter, SharedString};
use serde_json::{Value, json};
use std::time::Duration;

/// What the window's main part shows.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum Place {
    /// A chat, or a new one that has no message yet.
    #[default]
    NewChat,
    Chat(SharedString),
    /// What runs and what needs the user, over all chats.
    Now,
    Settings,
    /// The limits, the costs, the time and the computer.
    Usage,
    /// A workflow or a run of one, by the store's id.
    Workflow(SharedString),
    /// A screen, on the computer that keeps it.
    Screen {
        environment: SharedString,
        id: SharedString,
    },
    /// A page an agent of the chat made, by what the side panel knows it by.
    Result {
        chat: SharedString,
        id: SharedString,
    },
    /// A sub-agent of the chat, by its id among those of that chat's replies.
    Agent {
        chat: SharedString,
        id: SharedString,
    },
}

impl Place {
    /// Whether it shows a chat, saved or new, rather than a page.
    pub fn is_chat(&self) -> bool {
        matches!(self, Self::NewChat | Self::Chat(_))
    }

    /// Whether it has a message box: a chat has one, and a sub-agent, whose page reads as one.
    pub fn has_box(&self) -> bool {
        self.is_chat() || matches!(self, Self::Agent { .. })
    }

    /// The chat it shows, or whose sub-agent it shows.
    pub fn of_chat(&self) -> Option<&SharedString> {
        match self {
            Self::Chat(id) => Some(id),
            Self::Agent { chat, .. } => Some(chat),
            _ => None,
        }
    }

    /// The chat without which it has nothing to show.
    pub fn needs(&self) -> Option<&SharedString> {
        match self {
            Self::Result { chat, .. } => Some(chat),
            _ => self.of_chat(),
        }
    }

    /// Where its page leads back to by itself, whatever showed before it: a sub-agent's to its chat.
    fn leads(&self) -> Option<Self> {
        match self {
            Self::Agent { chat, .. } => Some(Self::Chat(chat.clone())),
            _ => None,
        }
    }

    /// What this device keeps of it.
    fn write(&self) -> Value {
        match self {
            Self::NewChat => json!({"page": "start"}),
            Self::Chat(id) => json!({"page": "chat", "id": id.as_ref()}),
            Self::Now => json!({"page": "now"}),
            Self::Settings => json!({"page": "settings"}),
            Self::Usage => json!({"page": "usage"}),
            Self::Workflow(id) => json!({"page": "workflow", "id": id.as_ref()}),
            Self::Screen { environment, id } => {
                json!({"page": "screen", "id": id.as_ref(), "on": environment.as_ref()})
            }
            Self::Result { chat, id } => {
                json!({"page": "result", "id": id.as_ref(), "of": chat.as_ref()})
            }
            Self::Agent { chat, id } => {
                json!({"page": "agent", "id": id.as_ref(), "of": chat.as_ref()})
            }
        }
    }

    fn read(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().map(|text| text.to_owned().into());
        Some(match value["page"].as_str()? {
            "start" => Self::NewChat,
            "chat" => Self::Chat(text("id")?),
            "now" => Self::Now,
            // Until 2.0.1 the accounts were a page of their own.
            "settings" | "accounts" => Self::Settings,
            "usage" => Self::Usage,
            "workflow" => Self::Workflow(text("id")?),
            "screen" => Self::Screen {
                environment: text("on")?,
                id: text("id")?,
            },
            "result" => Self::Result {
                chat: text("of")?,
                id: text("id")?,
            },
            "agent" => Self::Agent {
                chat: text("of")?,
                id: text("id")?,
            },
            _ => return None,
        })
    }
}

/// A place that is open above the window's page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tab {
    pub id: u64,
    pub place: Place,
    /// Its reader has it stay as another place is gone to.
    pub kept: bool,
    /// It was more than looked into: something was done there, or it was opened in a tab of its own.
    pub used: bool,
    /// What is open in the place, if anything still is, was opened from there and has all of its room.
    within: bool,
    /// The chat that has the room as the page that shows closes, where the one it had that from is gone.
    next: Option<Place>,
    /// Where its reader was in it before.
    way: Way,
}

impl Tab {
    fn new(id: u64, place: Place) -> Self {
        Self {
            id,
            place,
            kept: false,
            used: false,
            within: false,
            next: None,
            way: Way::default(),
        }
    }

    /// Shows `to` in the room of what it did.
    fn takes(&mut self, to: &Stop) {
        self.within = to.within;
        // A page gives its room back to the chat the one before it had that from.
        let next = self.next.take();
        self.next = next.filter(|next| !to.place.is_chat() && *next != to.place);
        // Another new chat in the place of one is there as that was.
        if self.place != to.place {
            self.place = to.place.clone();
            (self.kept, self.used) = (false, false);
        }
    }

    /// Whether it leads to `to` by itself as its page closes: the chat of a sub-agent, the one that came for one that
    /// is gone, or the last that showed there.
    fn behind(&self) -> Option<Stop> {
        if self.place.is_chat() {
            return None;
        }
        let itself = |place: Place| Stop::at(place, SharedString::default());
        let own = self.place.leads().or_else(|| self.next.clone());
        let of_chat = |own: &Stop| match own.place.is_chat() {
            true => Some(own.clone()),
            false => own.place.leads().map(itself),
        };
        own.map(itself)
            .or_else(|| self.way.iter().rev().find_map(of_chat))
    }

    /// Whether it stays as another place is gone to, or gives its room to that. Where places are looked
    /// into in passing, one that was used stays by itself.
    pub fn stays(&self, row: Row) -> bool {
        self.kept || self.used && row != Row::Same
    }
}

/// Which page shows of the places that have several, and which of those that were begun the new chat is.
#[derive(Clone, Debug, PartialEq)]
struct Pages {
    settings: SharedString,
    usage: SharedString,
    begun: SharedString,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            settings: "accounts".into(),
            usage: "limits".into(),
            begun: SharedString::default(),
        }
    }
}

impl Pages {
    fn of(&self, place: &Place) -> Option<&SharedString> {
        match place {
            Place::Settings => Some(&self.settings),
            Place::Usage => Some(&self.usage),
            Place::NewChat => Some(&self.begun),
            _ => None,
        }
    }

    /// The page of `to` shows from now on. Answers whether another one did.
    fn show(&mut self, to: &Stop) -> bool {
        let page = match &to.place {
            Place::Settings => &mut self.settings,
            Place::Usage => &mut self.usage,
            Place::NewChat => &mut self.begun,
            _ => return false,
        };
        !to.page.is_empty() && std::mem::replace(page, to.page.clone()) != to.page
    }
}

/// How a place is gone to.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum How {
    /// In the room of the one that shows, unless that stays.
    #[default]
    Here,
    /// In a tab of its own, beside the one that shows.
    Apart,
    /// The one that shows turns into it, as a workflow does into the chat that makes it: its tab goes on as it is, and
    /// nobody left anything.
    Turned,
}

/// Where what is open leads back to: a page by its button, each tab by what was in it, and the window by all that
/// showed. And how often that went somewhere by then.
#[derive(Clone, Debug)]
pub struct Ways {
    back: Place,
    tabs: Vec<Tab>,
    tab: u64,
    way: Way,
    /// Which of the new chats showed.
    begun: SharedString,
    went: u64,
}

impl Ways {
    fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }
}

/// Where one is and was, for a test that has the window as it stood then.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub struct Stood {
    place: Place,
    tabs: Vec<Tab>,
    tab: u64,
    last: u64,
    way: Way,
    back: Place,
    pages: Pages,
}

/// Something that lies over the window, such as a dialog: the last one is in front.
struct Over {
    id: SharedString,
    view: AnyView,
}

/// What the window shows is another place: the one it last went to can be seen, and what was there
/// before is gone from the screen.
pub struct Came;

impl EventEmitter<Came> for Nav {}

/// Somebody went to a place, which may be the one that shows.
pub struct Went;

impl EventEmitter<Went> for Nav {}

#[derive(Default)]
pub struct Nav {
    /// The places that are open, in their order, the one of them that shows, the one that did before
    /// it, and how many there ever were.
    tabs: Vec<Tab>,
    tab: u64,
    last: u64,
    made: u64,
    place: Place,
    /// What can be seen: until what the place shows was read, the one before it (`shell/shown.rs`).
    on_screen: Place,
    pages: Pages,
    /// Where its reader was in the window, whichever tab that showed in.
    way: Way,
    /// The chat they came to a page from, which its own button leads back to.
    back: Place,
    over: Vec<Over>,
    /// What the window tells the user atop its main part, until they put it away.
    notice: Option<SharedString>,
    /// The connection Settings opens the accounts for.
    pub highlighted: Option<SharedString>,
    /// How often it went somewhere, and what the place it went to last still waits for.
    went: u64,
    awaited: usize,
}

/// How long at most what was there stands while the next place, or a dialog, waits for what it shows first. What takes
/// longer comes with what says that it loads.
pub const STANDS: Duration = Duration::from_millis(250);

/// Something the place that is gone to asked for and shows from the first (`Nav::awaits_first`).
pub struct Awaited(u64);

impl Nav {
    pub fn new(place: Place, cx: &mut App) -> Entity<Self> {
        cx.new(|_| {
            let mut nav = Self {
                on_screen: place.clone(),
                back: place.clone(),
                place: place.clone(),
                ..Self::default()
            };
            let (at, _) = nav.room_for(&place, false, Row::Same);
            nav.shows_tab(at);
            nav
        })
    }

    /// The places that are open, in their order.
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The tab of the place that shows.
    pub fn tab(&self) -> u64 {
        self.tab
    }

    fn shown(&self) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == self.tab)
    }

    fn shown_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == self.tab)
    }

    /// Which page of `place` shows, or did as it was left last.
    pub fn page(&self, place: &Place) -> SharedString {
        self.pages.of(place).cloned().unwrap_or_default()
    }

    /// What a tab shows, as its reader leaves it now.
    fn left(&self, tab: &Tab) -> Stop {
        Stop {
            within: tab.within,
            ..Stop::at(tab.place.clone(), self.page(&tab.place))
        }
    }

    /// Which tab is to show `place`: the one it is open in, else the one that shows, whose room it takes.
    /// Where that one stays it takes the room of the one that showed before it, or of any other that does
    /// not, and where all stay, or `apart`, it has a tab of its own after the one that shows. Answers whether that was
    /// made here, in which nothing showed before.
    fn room_for(&mut self, place: &Place, apart: bool, row: Row) -> (usize, bool) {
        let at = |id: u64| self.tabs.iter().position(|tab| tab.id == id);
        let (now, last) = (at(self.tab), at(self.last));
        let known = self.tabs.iter().position(|tab| tab.place == *place);
        let gives = |at: &usize| !apart && !self.tabs[*at].stays(row);
        let mut rooms = now.into_iter().chain(last).chain(0..self.tabs.len());
        if let Some(at) = known.or_else(|| rooms.find(gives)) {
            return (at, false);
        }
        let at = now.map_or(self.tabs.len(), |at| at + 1);
        self.made += 1;
        let tab = Tab {
            used: apart,
            ..Tab::new(self.made, place.clone())
        };
        self.tabs.insert(at, tab);
        (at, true)
    }

    /// The tab at `at` is the one that shows from now on. Answers whether another one did.
    fn shows_tab(&mut self, at: usize) -> bool {
        let id = self.tabs[at].id;
        let is_other = id != self.tab;
        if is_other {
            self.last = std::mem::replace(&mut self.tab, id);
        }
        is_other
    }

    /// Has the window show `place`.
    fn shows(&mut self, place: Place, cx: &mut Context<Self>) {
        match place.leads() {
            Some(chat) => self.back = chat,
            // Nobody was at what the window began with.
            None if self.place.is_chat() && self.went > 0 => self.back = self.place.clone(),
            // What a sub-agent's page led back to is where one went to it from.
            None => {}
        }
        self.place = place;
        self.leads_elsewhere();
        self.went += 1;
        self.awaited = 0;
        cx.notify();
    }

    /// No page leads back to itself, as Now would that came for a chat which is gone.
    fn leads_elsewhere(&mut self) {
        if self.back == self.place && !self.place.is_chat() {
            self.back = self.chat_behind();
        }
    }

    /// Has `to` show without a step: what shows now was closed or is there no more, and nobody goes back to that.
    fn gives_way(&mut self, to: &Stop, cx: &mut Context<Self>) -> usize {
        let (at, _) = self.room_for(&to.place, false, look::acts(cx).row);
        if self.tabs[at].place != to.place {
            self.tabs[at].way.turns(to);
            self.tabs[at].takes(to);
        }
        self.shows_tab(at);
        self.pages.show(to);
        match self.tabs.len() {
            1 => self.way.goes_back(to),
            _ => self.way.turns(to),
        }
        at
    }

    /// Something was done in the place that shows, or it was pressed twice: its tab stays where places
    /// are looked into in passing.
    pub fn used(&mut self, cx: &mut Context<Self>) {
        self.used_tab(self.tab, cx);
    }

    /// The same in `place`, which its reader may have left meanwhile.
    pub fn used_place(&mut self, place: &Place, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter().find(|tab| tab.place == *place) {
            self.used_tab(tab.id, cx);
        }
    }

    fn used_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id && !tab.used) {
            tab.used = true;
            cx.notify();
        }
    }

    /// Has the tab `id` stay whatever is gone to, or give its room again: what its menu does.
    pub fn toggle_kept(&mut self, id: u64, cx: &mut Context<Self>) {
        let row = look::acts(cx).row;
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
            let stays = tab.stays(row);
            tab.kept = !stays;
            tab.used &= !stays;
            cx.notify();
        }
    }

    /// Leaves the page that shows for where its reader was before it, in whichever tab that is. Its own tab is what it was
    /// before it showed there, and goes where it was nothing. One that was kept open stays, but for whoever `closes` it.
    pub fn leave(&mut self, closes: bool, cx: &mut Context<Self>) {
        let (page, own) = (self.place.clone(), self.tab);
        let last = self.way.iter().next_back().cloned();
        let last = last.unwrap_or_else(|| self.stop_at(self.back.clone()));
        let is_open = |tab: &Tab| tab.id != own && tab.place == last.place;
        let is_open = self.tabs.iter().any(is_open);
        let stays = !closes && self.shown().is_some_and(|tab| tab.kept);
        // Its own tab shows that again, unless another has it or it is to stay.
        let here = (!is_open && !stays).then_some(Row::Same);
        self.returns_to(&last, here, cx);
        let left = self
            .tabs
            .iter()
            .position(|tab| tab.id == own && tab.place == page);
        let Some(at) = left.filter(|_| !stays) else {
            return;
        };
        let chat = self.tabs[at].behind();
        let is_free = |chat: &Stop| self.tabs.iter().all(|tab| tab.place != chat.place);
        match chat.filter(is_free) {
            Some(chat) => {
                self.tabs[at].way.goes_back(&chat);
                self.tabs[at].takes(&chat);
            }
            None => {
                self.tabs.remove(at);
            }
        }
        cx.notify();
    }

    /// Closes a tab. The chat whose room its page took shows again, else the one beside it where it did,
    /// and Now once none is open. Settings leads to where its reader was, as it does however it is left.
    pub fn close_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        let leads = self.place == Place::Settings && self.way.iter().next_back().is_some();
        if self.tab == id && leads {
            return self.leave(true, cx);
        }
        let Some(at) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let mut closed = self.tabs.remove(at);
        cx.notify();
        if self.tab != id {
            return;
        }
        let next = match closed.behind() {
            // One that is open in another by then shows there, as that has it.
            Some(chat) if self.tabs.iter().any(|tab| tab.place == chat.place) => {
                self.stop_at(chat.place)
            }
            Some(chat) => {
                closed.way.goes_back(&chat);
                closed.takes(&chat);
                self.tabs.insert(at, closed);
                chat
            }
            None => {
                let next = self.tabs.get(at.min(self.tabs.len().saturating_sub(1)));
                let next = next.map(|tab| tab.place.clone());
                self.stop_at(next.unwrap_or(Place::Now))
            }
        };
        cx.emit(Went);
        self.gives_way(&next, cx);
        if self.place != next.place {
            self.shows(next.place, cx);
        }
    }

    /// Whether something else shows once `tab` is closed. Now comes where none is open, and that alone with nothing
    /// behind it only comes again.
    pub fn can_close(&self, tab: &Tab) -> bool {
        self.tabs.len() > 1 || tab.place != Place::Now || tab.behind().is_some()
    }

    /// Closes every tab but this one.
    pub fn close_others(&mut self, id: u64, cx: &mut Context<Self>) {
        self.tabs.retain(|tab| tab.id == id);
        if let Some(tab) = self.tabs.first() {
            let to = self.stop_at(tab.place.clone());
            cx.emit(Went);
            self.gives_way(&to, cx);
            if self.place != to.place {
                self.shows(to.place, cx);
            }
        }
        cx.notify();
    }

    /// Has the tab `id` stand where `to` stands, and those between them move up.
    pub fn move_tab(&mut self, id: u64, to: u64, cx: &mut Context<Self>) {
        let at = |id: u64| self.tabs.iter().position(|tab| tab.id == id);
        if let (Some(from), Some(to)) = (at(id), at(to))
            && from != to
        {
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
            cx.notify();
        }
    }

    /// The place that shows is another now, as a new chat is with its first message: its tab is that
    /// one's, and used.
    pub fn becomes(&mut self, place: Place, cx: &mut Context<Self>) {
        self.used(cx);
        self.turns(place, cx);
    }

    /// The place that shows has turned another face, as a workflow does with the chat that makes it.
    pub fn turns(&mut self, place: Place, cx: &mut Context<Self>) {
        self.go_as(place, How::Turned, cx);
    }

    /// The tab that shows is that of `to` from now on.
    fn turns_into(&mut self, to: &Stop) {
        let shows = self.tab;
        self.tabs
            .retain(|tab| tab.id == shows || tab.place != to.place);
        self.way.turns(to);
        if let Some(tab) = self.shown_mut() {
            tab.way.turns(to);
            tab.place = to.place.clone();
        }
    }

    /// The new chat is `to` from now on, which took the place of another by itself: nobody went anywhere by that. Where
    /// it `leaves` one with something written in it, that is gone back to.
    pub fn begun(&mut self, to: &Stop, leaves: bool, cx: &mut Context<Self>) {
        let left = self.stop_at(Place::NewChat);
        if !self.pages.show(to) {
            return;
        }
        let tabs = self.tabs.iter_mut().filter(|tab| tab.place == to.place);
        let window = (self.place == to.place).then_some(&mut self.way);
        for way in tabs.map(|tab| &mut tab.way).chain(window) {
            match leaves {
                true => way.goes_on(left.clone(), to),
                false => way.turns(to),
            }
        }
        cx.notify();
    }

    /// Something was opened in the place that shows, from there, and has all of its room now.
    pub fn opens_within(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.shown_mut().filter(|tab| !tab.within) {
            tab.within = true;
            cx.notify();
        }
    }

    /// What was opened so in `place` is away again, and that shows itself, wherever it is open.
    pub fn leaves_within(&mut self, place: &Place, cx: &mut Context<Self>) {
        let mut tabs = self.tabs.iter_mut();
        if let Some(tab) = tabs.find(|tab| tab.place == *place && tab.within) {
            tab.within = false;
            cx.notify();
        }
    }

    /// Whether what is open in the place that shows, if anything still is, was opened from there.
    pub fn is_within(&self) -> bool {
        self.shown().is_some_and(|tab| tab.within)
    }

    /// Where its reader was, the last one first: what Back leads to. Where tabs are seen, which give their room as `row`
    /// has it, that is in the one that shows: what is open in another shows there alone, and one that stays gives its
    /// room to no other place. Without them it is in all of the window.
    pub fn way(&self, row: Option<Row>) -> impl Iterator<Item = &Stop> {
        let shown = self.shown().filter(|_| row.is_some());
        let own = match row {
            Some(_) => shown.map(|tab| &tab.way),
            None => Some(&self.way),
        };
        let stays = shown.filter(|tab| row.is_some_and(|row| tab.stays(row)));
        let others = || self.tabs.iter().filter(|tab| tab.id != self.tab);
        let can = move |own: &Stop| match stays {
            Some(tab) => tab.place == own.place,
            None => row.is_none() || others().all(|tab| tab.place != own.place),
        };
        let way = own.into_iter().flat_map(|way| way.iter().rev());
        way.filter(move |own| can(own))
    }

    /// Goes back to `to`, one of those on the way: where tabs are seen in the one that shows, as `row` has it, and else
    /// wherever it is to show.
    pub fn go_back(&mut self, to: &Stop, row: Option<Row>, cx: &mut Context<Self>) {
        if self.way(row).any(|own| own == to) {
            self.returns_to(to, row, cx);
        }
    }

    fn returns_to(&mut self, to: &Stop, row: Option<Row>, cx: &mut Context<Self>) {
        cx.emit(Went);
        let shows = self.tabs.iter().position(|tab| tab.id == self.tab);
        let (at, is_new) = match shows.filter(|_| row.is_some()) {
            Some(at) => (at, false),
            None => self.room_for(&to.place, false, look::acts(cx).row),
        };
        let left = self.left(&self.tabs[at]);
        let goes_on = !is_new && !left.is(to);
        match Some(at) == shows {
            true => self.tabs[at].way.goes_back(to),
            false if goes_on => self.tabs[at].way.goes_on(left, to),
            false => {}
        }
        if Some(at) == shows || goes_on {
            self.tabs[at].takes(to);
        }
        // What the others showed since is no part of this tab's way.
        match row.is_none() || self.tabs.len() == 1 {
            true => self.way.goes_back(to),
            false => self.way.turns(to),
        }
        self.shows_tab(at);
        self.pages.show(to);
        // A page leads to the chat it did then. One that has none behind it any more leads to the one that is left now.
        let behind = self.tabs[at].behind();
        if self.place != to.place {
            self.shows(to.place.clone(), cx);
        }
        if let Some(chat) = behind {
            self.back = chat.place;
        }
        cx.notify();
    }

    /// Closes the tabs of what is there no more, but the one that shows, and leaves it out of every way.
    pub fn forget(&mut self, gone: impl Fn(&Place) -> bool, cx: &mut Context<Self>) {
        let (before, shows) = (self.tabs.len(), self.tab);
        self.tabs.retain(|tab| tab.id == shows || !gone(&tab.place));
        if self.tabs.len() != before {
            cx.notify();
        }
        self.leaves_out(|own| gone(&own.place), cx);
        for tab in &mut self.tabs {
            tab.next.take_if(|next| gone(next));
        }
        if gone(&self.back) {
            self.back = self.chat_behind();
        }
    }

    /// The chat the page that shows closes onto, or a new one where there is none.
    fn chat_behind(&self) -> Place {
        let behind = self.shown().and_then(Tab::behind);
        behind.map(|chat| chat.place).unwrap_or_default()
    }

    /// All that is open, and all that Back leads to from there.
    pub fn places(&self) -> impl Iterator<Item = &Place> {
        let ways = self.tabs.iter().map(|tab| &tab.way).chain([&self.way]);
        let stops = ways.flat_map(|way| way.iter().map(|own| &own.place));
        self.tabs.iter().map(|tab| &tab.place).chain(stops)
    }

    /// Nobody goes back to what is `gone`.
    pub fn leaves_out(&mut self, gone: impl Fn(&Stop) -> bool, cx: &mut Context<Self>) {
        let mut lost = self.way.loses(&gone);
        for tab in &mut self.tabs {
            lost |= tab.way.loses(&gone);
        }
        if lost {
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn stood(&self) -> Stood {
        Stood {
            place: self.place.clone(),
            tabs: self.tabs.clone(),
            tab: self.tab,
            last: self.last,
            way: self.way.clone(),
            back: self.back.clone(),
            pages: self.pages.clone(),
        }
    }

    /// Goes back to where one was then, as if nobody had gone anywhere since.
    #[cfg(test)]
    pub fn stands_as(&mut self, was: &Stood, cx: &mut Context<Self>) {
        if self.place != was.place {
            self.go(was.place.clone(), cx);
        }
        if self.stood() != *was {
            let Stood {
                place: _,
                tabs,
                tab,
                last,
                way,
                back,
                pages,
            } = was.clone();
            (self.tabs, self.tab, self.last) = (tabs, tab, last);
            (self.way, self.back, self.pages) = (way, back, pages);
            cx.notify();
        }
    }

    /// All that is kept of the tabs, which two are told apart by without a look at each stop.
    pub fn stands(&self) -> impl PartialEq + use<> {
        (
            self.tabs.clone(),
            self.tab,
            self.way.clone(),
            self.pages.clone(),
        )
    }

    /// What this device keeps of the tabs for the next start, with what of their ways `lasts` until then.
    pub fn write_tabs(&self, lasts: impl Fn(&Stop) -> bool) -> String {
        let tabs = self.tabs.iter().map(|tab| {
            let (page, shows) = (self.page(&tab.place), tab.id == self.tab);
            let mut own = json!({"place": tab.place.write(), "page": page.to_string(),
                "way": tab.way.write(&lasts), "keeps": tab.kept, "used": tab.used, "shows": shows});
            if let Some(next) = &tab.next {
                own["next"] = next.write();
            }
            own
        });
        let tabs = tabs.collect::<Vec<_>>();
        json!({"version": 2, "tabs": tabs, "way": self.way.write(lasts)}).to_string()
    }

    /// What showed the last time, in what `write_tabs` kept.
    pub fn showed(text: &str) -> Option<Stop> {
        let saved: Value = serde_json::from_str(text).ok()?;
        let mut tabs = saved["tabs"].as_array()?.iter();
        Self::read_tab(tabs.find(|own| own["shows"] == true)?)
    }

    /// The place of one of these tabs, with the page that showed of it.
    fn read_tab(own: &Value) -> Option<Stop> {
        let page = own["page"].as_str().unwrap_or_default().to_owned();
        Some(Stop::at(Place::read(&own["place"])?, page))
    }

    /// Opens the tabs of the last time again, those whose place is still `there`, and answers the one
    /// that showed.
    pub fn read_tabs(
        &mut self,
        text: &str,
        there: impl Fn(&Place) -> bool,
        cx: &mut Context<Self>,
    ) -> Option<Place> {
        let saved: Value = serde_json::from_str(text).ok()?;
        // Until 2.0.2 one was kept for what was done in it, and nothing told those apart that were asked to
        // stay.
        let told_apart = saved["version"].as_u64() > Some(1);
        let mut shown = None;
        let mut tabs = Vec::new();
        for own in saved["tabs"].as_array()? {
            let Some(at) = Self::read_tab(own).filter(|own| there(&own.place)) else {
                continue;
            };
            let place = at.place.clone();
            self.made += 1;
            if own["shows"] == true {
                shown = Some((self.made, place.clone()));
            }
            self.pages.show(&at);
            let keeps = own["keeps"] == true;
            tabs.push(Tab {
                kept: keeps && told_apart,
                used: own["used"] == true || keeps && !told_apart,
                next: Place::read(&own["next"]).filter(|next| there(next)),
                way: Way::read(&own["way"], &there, &at),
                ..Tab::new(self.made, place)
            });
        }
        let first = tabs.first()?;
        let shows = shown.as_ref().map_or(first.id, |(id, _)| *id);
        self.tab = shows;
        self.tabs = tabs;
        if let Some(tab) = self.shown() {
            let (at, behind) = (self.left(tab), tab.behind());
            self.way = Way::read(&saved["way"], &there, &at);
            self.back = behind.map_or_else(Place::default, |chat| chat.place);
        }
        cx.notify();
        shown.map(|(_, place)| place)
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    /// What can be seen of the window: the place, or the one before it that stands until then. What a
    /// place on screen shows is let go of by `Came`, and not as the window goes elsewhere.
    pub fn on_screen(&self) -> &Place {
        &self.on_screen
    }

    /// The chat that can be seen, or whose sub-agent can, until the place the window went to can.
    pub fn chat_on_screen(&self) -> Option<&SharedString> {
        self.on_screen.of_chat()
    }

    /// The place the window last went to can be seen.
    pub fn came(&mut self, cx: &mut Context<Self>) {
        if self.on_screen != self.place {
            self.on_screen = self.place.clone();
            cx.emit(Came);
        }
    }

    /// Whether the window shows a chat, saved or new, rather than a page.
    pub fn shows_chat(&self) -> bool {
        self.place.is_chat()
    }

    /// The chat the window shows.
    pub fn chat(&self) -> Option<&SharedString> {
        match &self.place {
            Place::Chat(id) => Some(id),
            _ => None,
        }
    }

    /// The chat the window shows, or whose sub-agent it shows.
    pub fn of_chat(&self) -> Option<&SharedString> {
        self.place.of_chat()
    }

    /// The chat shown, saved or new, or the one the page shown leads back to.
    pub fn behind(&self) -> &Place {
        if self.shows_chat() {
            &self.place
        } else {
            &self.back
        }
    }

    pub fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        self.go_as(place, How::Here, cx);
    }

    /// Goes to a place for something that is to show in it, which moves nothing for whoever is there.
    pub fn go_for(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.place != place {
            self.go(place, cx);
        }
    }

    pub fn go_as(&mut self, place: Place, how: How, cx: &mut Context<Self>) {
        let to = self.stop_at(place);
        self.go_to(to, how, cx);
    }

    /// `place` with the page that shows of it, as one goes there.
    fn stop_at(&self, place: Place) -> Stop {
        let page = self.page(&place);
        Stop::at(place, page)
    }

    /// Goes to a page of a place that has several, or to one of the new chats.
    pub fn go_to(&mut self, to: Stop, how: How, cx: &mut Context<Self>) {
        cx.emit(Went);
        let mut is_other = false;
        if how == How::Turned {
            self.turns_into(&to);
            is_other = self.pages.show(&to);
        }
        let row = look::acts(cx).row;
        let apart = how == How::Apart || row == Row::Own && to.place != Place::NewChat;
        let leaves = self.shown().map(|tab| self.left(tab));
        let (at, is_new) = self.room_for(&to.place, apart, row);
        let left = self.left(&self.tabs[at]);
        let goes_on = !is_new && !left.is(&to);
        if goes_on {
            self.tabs[at].way.goes_on(left, &to);
            self.tabs[at].takes(&to);
        }
        is_other |= self.shows_tab(at) | self.pages.show(&to) | goes_on;
        match leaves {
            Some(left) if left.is(&to) => {}
            Some(left) => self.way.goes_on(left, &to),
            None => self.way.turns(&to),
        }
        if self.place != to.place {
            self.shows(to.place, cx);
        } else if is_other {
            cx.notify();
        }
    }

    /// It shows what it began with: nobody went anywhere yet.
    pub fn is_new(&self) -> bool {
        self.went == 0
    }

    /// The place that is made to be shown waits for something before it does, for a moment at most:
    /// what was there stands until all of these `arrived`.
    pub fn awaits_first(&mut self) -> Awaited {
        self.awaited += 1;
        Awaited(self.went)
    }

    pub fn arrived(&mut self, Awaited(went): Awaited, cx: &mut Context<Self>) {
        if went == self.went {
            self.awaited = self.awaited.saturating_sub(1);
            cx.notify();
        }
    }

    /// Whether the place it went to waits for something it shows from the first.
    pub fn awaits(&self) -> bool {
        self.awaited > 0
    }

    /// Goes to a page, or back to the chat from it, as `way` and `go_back` have it: what its button in the sidebar does.
    pub fn toggle(&mut self, page: Place, row: Option<Row>, cx: &mut Context<Self>) {
        if self.place != page {
            return self.go(page, cx);
        }
        let back = self.back.clone();
        let on_the_way = self.way(row).find(|own| own.place == back).cloned();
        // One that is on no way, as it came for another that is gone, has the room of the page all the same.
        let shown = self
            .shown()
            .filter(|tab| row.is_none_or(|row| !tab.stays(row)));
        let is_open = self.tabs.iter().any(|tab| tab.place == back);
        let has_room = (shown.is_some() && !is_open).then(|| self.stop_at(back.clone()));
        match on_the_way.or(has_room) {
            Some(chat) => self.returns_to(&chat, row, cx),
            None => self.go(back, cx),
        }
    }

    /// Whether the window shows `place`, or goes back to it from the page it shows.
    pub fn leads_to(&self, place: &Place) -> bool {
        self.place == *place || (!self.place.is_chat() && self.back == *place)
    }

    pub fn ways_back(&self) -> Ways {
        Ways {
            back: self.back.clone(),
            tabs: self.tabs.clone(),
            tab: self.tab,
            way: self.way.clone(),
            begun: self.pages.begun.clone(),
            went: self.went,
        }
    }

    /// Something that led from `before` to `after`, as a chat that went, is taken back: each tab is what it was then,
    /// those that closed by it are open again, and all of it leads back to where it did, but for what went another way
    /// since. Whoever went anywhere since chose what shows.
    pub fn take_back(&mut self, before: &Ways, after: &Ways, cx: &mut Context<Self>) {
        let (went, shows) = (self.went != after.went, self.tab);
        let stands = |tab: &Tab| after.tab(tab.id) == Some(tab);
        let others: Vec<Place> = {
            let others = self.tabs.iter().filter(|tab| !stands(tab));
            others.map(|tab| tab.place.clone()).collect()
        };
        for tab in self.tabs.iter_mut().filter(|tab| stands(tab)) {
            let was = before
                .tab(tab.id)
                .filter(|was| !others.contains(&was.place));
            let chose = went && tab.id == shows;
            if let Some(was) = was.filter(|was| !chose || was.place == tab.place) {
                *tab = was.clone();
            }
        }
        for (at, was) in before.tabs.iter().enumerate() {
            let is_open = |tab: &Tab| tab.id == was.id || tab.place == was.place;
            if after.tab(was.id).is_none() && !self.tabs.iter().any(is_open) {
                self.tabs.insert(at.min(self.tabs.len()), was.clone());
            }
        }
        // The new chat that showed then does again, but in a tab that went on with another.
        let new = self.tabs.iter().find(|tab| tab.place == Place::NewChat);
        let is_back = new.is_none_or(|tab| before.tab(tab.id) == Some(tab));
        if is_back && self.pages.begun == after.begun {
            self.pages.begun = before.begun.clone();
        }
        cx.notify();
        if went {
            return;
        }
        if self.way == after.way {
            self.way = before.way.clone();
        }
        let back = match self.back == after.back {
            true => before.back.clone(),
            false => self.back.clone(),
        };
        if self.tab == after.tab && self.tabs.iter().any(|tab| tab.id == before.tab) {
            self.tab = before.tab;
        }
        let shows = self.shown().map(|tab| tab.place.clone());
        if let Some(place) = shows.filter(|place| *place != self.place) {
            self.shows(place, cx);
        }
        self.back = back;
    }

    /// `gone` is there no more, as a deleted chat, whose sub-agents go with it: `by` is shown wherever it
    /// would be. Nobody was at that, so Back leads to neither.
    pub fn replace(&mut self, gone: &Place, by: Place, cx: &mut Context<Self>) {
        let is_gone = |place: &Place| place == gone || place.leads().as_ref() == Some(gone);
        if self.back == *gone {
            self.back = by.clone();
        }
        for tab in &mut self.tabs {
            if tab.behind().is_some_and(|chat| is_gone(&chat.place)) {
                // Now may come for it, which gives its own room to none.
                tab.next = Some(by.clone()).filter(|by| *by != tab.place);
            }
        }
        if is_gone(&self.place) {
            // It is looked into, whatever was done in the one that is gone and whoever kept that.
            if let Some(tab) = self.shown_mut() {
                (tab.kept, tab.used) = (false, false);
            }
            let to = self.stop_at(by);
            let (at, _) = self.room_for(&to.place, false, look::acts(cx).row);
            if self.tabs[at].place != to.place {
                self.tabs[at].way.turns(&to);
                self.tabs[at].takes(&to);
            }
            self.shows_tab(at);
            self.way.turns(&to);
            self.place = to.place;
            cx.notify();
        }
        // Its own tab goes too where the other is open in one of its own.
        self.forget(is_gone, cx);
        self.leads_elsewhere();
    }

    /// Lays `view` over the window under the name `id`, in place of one of that name.
    pub fn open(
        &mut self,
        id: impl Into<SharedString>,
        view: impl Into<AnyView>,
        cx: &mut Context<Self>,
    ) {
        let id = id.into();
        self.over.retain(|over| over.id != id);
        self.over.push(Over {
            id,
            view: view.into(),
        });
        cx.notify();
    }

    /// Takes away what lies over the window under the name `id`.
    pub fn close(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.over.len();
        self.over.retain(|over| over.id != id);
        if self.over.len() != before {
            cx.notify();
        }
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.over.iter().any(|over| over.id == id)
    }

    /// What lies over the window, the front one last.
    pub fn over(&self) -> impl Iterator<Item = (&SharedString, &AnyView)> {
        self.over.iter().map(|over| (&over.id, &over.view))
    }

    pub fn notice(&self) -> Option<&SharedString> {
        self.notice.as_ref()
    }

    /// Tells the user something atop the window's main part.
    pub fn tell(&mut self, notice: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice = Some(notice.into());
        cx.notify();
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;
    use std::collections::HashSet;

    /// Settings leads to where its reader was before it, and Back goes on from there as if nobody had been in it.
    #[gpui_kit::test]
    fn settings_is_left_for_where_its_reader_was(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        let agent = Place::Agent {
            chat: "a".into(),
            id: "maps".into(),
        };
        for closes in [false, true] {
            for from in [chat("b"), agent.clone(), Place::Now, Place::NewChat] {
                shown.goes(from.clone());
                let way = |nav: &Nav| -> Vec<Place> {
                    let stops = nav.way(Some(Row::Same));
                    stops.map(|own| own.place.clone()).collect()
                };
                let before = shown.does(|nav, _| way(nav));
                shown.goes(Place::Settings);
                shown.goes_to(Place::Settings, "look");
                shown.does(|nav, cx| nav.leave(closes, cx));
                assert_eq!(shown.tabs(), (vec![from], 0));
                assert_eq!(shown.does(|nav, _| way(nav)), before);
            }
        }
    }

    /// Where that is open in another tab, the one Settings was in has what it took its room from.
    #[gpui_kit::test]
    fn settings_gives_its_room_back_however_it_is_left(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.keeps(chat("a"));
        shown.goes(chat("b"));
        for closes in [false, true] {
            shown.goes(chat("a"));
            shown.goes(Place::Settings);
            assert_eq!(shown.tabs(), (vec![chat("a"), Place::Settings], 1));
            match closes {
                true => shown.closes(Place::Settings),
                false => shown.does(|nav, cx| nav.leave(false, cx)),
            }
            assert_eq!(shown.tabs(), (vec![chat("a"), chat("b")], 0));
        }
        // In a tab of its own it took none.
        shown.goes_apart(Place::Settings);
        shown.does(|nav, cx| nav.leave(false, cx));
        assert_eq!(shown.tabs(), (vec![chat("a"), chat("b")], 0));
        // One that is kept open stays, but for whoever closes it.
        shown.goes_apart(Place::Settings);
        shown.keeps(Place::Settings);
        shown.does(|nav, cx| nav.leave(false, cx));
        let open = vec![chat("a"), Place::Settings, chat("b")];
        assert_eq!(shown.tabs(), (open, 0));
        shown.goes(Place::Settings);
        shown.closes(Place::Settings);
        assert_eq!(shown.tabs(), (vec![chat("a"), chat("b")], 0));
    }

    fn chat(id: &str) -> Place {
        Place::Chat(id.to_owned().into())
    }

    fn at(place: Place) -> Stop {
        Stop::at(place, "")
    }

    /// The tabs of a window that shows the chat `a`, which opens places as `row` has it.
    struct Shown<'a> {
        nav: Entity<Nav>,
        cx: &'a mut TestAppContext,
        /// Whether tabs stand above.
        seen: bool,
    }

    impl<'a> Shown<'a> {
        fn new(row: &str, cx: &'a mut TestAppContext) -> Self {
            let nav = cx.update(|cx| {
                look::init(&Default::default(), None, cx);
                look::set("do.row", row, cx);
                Nav::new(chat("a"), cx)
            });
            Self {
                nav,
                cx,
                seen: true,
            }
        }

        fn does<T>(&mut self, what: impl FnOnce(&mut Nav, &mut Context<Nav>) -> T) -> T {
            self.nav.update(self.cx, what)
        }

        fn goes(&mut self, to: Place) {
            self.does(|nav, cx| nav.go(to, cx));
        }

        fn goes_apart(&mut self, to: Place) {
            self.does(|nav, cx| nav.go_as(to, How::Apart, cx));
        }

        fn goes_to(&mut self, place: Place, page: &'static str) {
            self.does(|nav, cx| nav.go_to(Stop::at(place, page), How::Here, cx));
        }

        /// What the menu of the tab of `place` does with it.
        fn keeps(&mut self, place: Place) {
            let id = self.id(&place);
            self.does(|nav, cx| nav.toggle_kept(id, cx));
        }

        fn closes(&mut self, place: Place) {
            let id = self.id(&place);
            self.does(|nav, cx| nav.close_tab(id, cx));
        }

        fn rooms(&mut self) -> Option<Row> {
            let row = self.cx.update(|cx| look::acts(cx).row);
            self.seen.then_some(row)
        }

        /// Where Back leads from what shows, the next first.
        fn stops(&mut self) -> Vec<Stop> {
            let rooms = self.rooms();
            self.does(|nav, _| nav.way(rooms).cloned().collect())
        }

        fn way(&mut self) -> Vec<Place> {
            self.stops().into_iter().map(|own| own.place).collect()
        }

        /// Goes back by one, and answers what shows then.
        fn goes_back(&mut self) -> Place {
            if let Some(last) = self.stops().first() {
                self.goes_back_to(last);
            }
            self.does(|nav, _| nav.place().clone())
        }

        /// What the button of `page` does.
        fn toggles(&mut self, page: Place) {
            let rooms = self.rooms();
            self.does(|nav, cx| nav.toggle(page, rooms, cx));
        }

        fn goes_back_to(&mut self, to: &Stop) {
            let rooms = self.rooms();
            self.does(|nav, cx| nav.go_back(to, rooms, cx));
        }

        /// What is kept of it for the next start.
        fn kept(&mut self) -> String {
            self.does(|nav, _| nav.write_tabs(|_| true))
        }

        fn id(&mut self, place: &Place) -> u64 {
            let read = |nav: &Nav, _: &App| {
                let tab = nav.tabs().iter().find(|tab| tab.place == *place);
                tab.expect("it is open").id
            };
            self.nav.read_with(self.cx, read)
        }

        /// The places that are open, and which of them shows.
        fn tabs(&mut self) -> (Vec<Place>, usize) {
            self.nav.read_with(self.cx, |nav, _| {
                let at = nav.tabs().iter().position(|tab| tab.id == nav.tab());
                let at = at.expect("one shows");
                assert_eq!(nav.tabs()[at].place, *nav.place());
                let places = nav.tabs().iter().map(|tab| tab.place.clone());
                (places.collect(), at)
            })
        }
    }

    #[gpui_kit::test]
    fn a_place_takes_the_room_of_the_one_that_shows(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.goes(chat("b"));
        assert_eq!(shown.tabs(), (vec![chat("b")], 0));
        // Whatever was done there, and a new chat as well, which goes on as the one its first message makes.
        shown.does(Nav::used);
        shown.goes(Place::NewChat);
        shown.does(|nav, cx| nav.becomes(chat("c"), cx));
        assert_eq!(shown.tabs(), (vec![chat("c")], 0));
        shown.goes(chat("d"));
        assert_eq!(shown.tabs(), (vec![chat("d")], 0));
        // One that was asked for in a tab of its own gives that its room too, once it shows.
        shown.goes_apart(chat("e"));
        shown.goes(chat("f"));
        assert_eq!(shown.tabs(), (vec![chat("d"), chat("f")], 1));
        // One that is open shows where it is.
        shown.goes(chat("d"));
        assert_eq!(shown.tabs(), (vec![chat("d"), chat("f")], 0));
        shown.goes(Place::Usage);
        assert_eq!(shown.tabs(), (vec![Place::Usage, chat("f")], 0));
    }

    /// Asked for on 2026-12-31: "Add a "go back" button".
    #[gpui_kit::test]
    fn back_leads_through_what_showed_before(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        assert_eq!(shown.way(), []);
        for to in [chat("b"), Place::Now, chat("c"), Place::Now, chat("b")] {
            shown.goes(to);
        }
        // Each once, by when it showed last, or whoever goes from Now to one chat after another would see it in between.
        assert_eq!(shown.way(), [Place::Now, chat("c"), chat("a")]);
        assert_eq!(shown.goes_back(), Place::Now);
        assert_eq!(shown.way(), [chat("c"), chat("a")]);
        assert_eq!(shown.tabs(), (vec![Place::Now], 0));
        // What was left by it is not on the way of what comes next, and one further back is gone to at once.
        for to in [chat("d"), chat("e")] {
            shown.goes(to);
        }
        let way = [chat("d"), Place::Now, chat("c"), chat("a")];
        assert_eq!(shown.way(), way);
        shown.goes_back_to(&at(chat("c")));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("c")], 0), vec![chat("a")])
        );
        // One that is on no way is gone to by going there.
        shown.goes_back_to(&at(chat("d")));
        assert_eq!(shown.tabs(), (vec![chat("c")], 0));
        assert_eq!(
            [shown.goes_back(), shown.goes_back()],
            [chat("a"), chat("a")]
        );
        assert_eq!(shown.way(), []);
        // A new chat goes on as the one its first message makes, and a workflow as the chat that makes it.
        shown.goes(Place::NewChat);
        shown.does(|nav, cx| nav.becomes(chat("f"), cx));
        assert_eq!(shown.way(), [chat("a")]);
        shown.goes(Place::Workflow("w".into()));
        shown.does(|nav, cx| nav.turns(chat("g"), cx));
        assert_eq!(shown.way(), [chat("f"), chat("a")]);
        shown.does(|nav, cx| nav.turns(chat("a"), cx));
        assert_eq!(shown.way(), [chat("f")]);
    }

    /// The owner of the button: "I think this can be per tab (the back behavior)".
    #[gpui_kit::test]
    fn each_tab_has_a_way_of_its_own(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.goes(chat("b"));
        shown.goes_apart(chat("c"));
        assert_eq!(shown.way(), []);
        shown.goes(chat("d"));
        assert_eq!(shown.way(), [chat("c")]);
        shown.goes(chat("b"));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("b"), chat("d")], 0), vec![chat("a")])
        );
        assert_eq!(shown.goes_back(), chat("a"));
        assert_eq!(shown.tabs(), (vec![chat("a"), chat("d")], 0));
        // What is open in another tab shows there alone, and is on the way again once that closed.
        for to in [Place::Now, chat("b")] {
            shown.goes(to);
        }
        shown.goes_apart(Place::Now);
        shown.goes(chat("b"));
        assert_eq!(shown.way(), [chat("a")]);
        shown.closes(Place::Now);
        assert_eq!(shown.way(), [Place::Now, chat("a")]);
        // One that is kept open gives its room to nothing, what showed there before among it.
        shown.keeps(chat("b"));
        assert_eq!((shown.goes_back(), shown.way()), (chat("b"), vec![]));
        shown.goes_back_to(&at(chat("a")));
        assert_eq!(shown.tabs(), (vec![chat("b"), chat("d")], 0));
        shown.keeps(chat("b"));
        assert_eq!(shown.goes_back(), Place::Now);
        // Nor does one that was used, where places are looked into in passing.
        let mut shown = Shown::new("passing", shown.cx);
        shown.goes(chat("b"));
        assert_eq!(shown.way(), [chat("a")]);
        shown.does(Nav::used);
        assert_eq!(shown.way(), []);
    }

    /// What was opened in the place that shows is gone back out of first, also once Back came there again. Whoever goes
    /// there finds it open, and came from elsewhere.
    #[gpui_kit::test]
    fn what_was_opened_in_a_place_is_left_first(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        let is_within = |shown: &mut Shown| shown.does(|nav, _| nav.is_within());
        assert!(!is_within(&mut shown));
        shown.does(Nav::opens_within);
        assert!(is_within(&mut shown));
        shown.goes(chat("b"));
        assert!(!is_within(&mut shown));
        assert_eq!(shown.goes_back(), chat("a"));
        assert!(is_within(&mut shown));
        // It goes on with the other face of a workflow, and not with a chat that took the room of one that is gone.
        shown.does(|nav, cx| nav.turns(chat("c"), cx));
        assert!(is_within(&mut shown));
        shown.goes(chat("b"));
        shown.goes(chat("c"));
        assert!(!is_within(&mut shown));
        shown.does(Nav::opens_within);
        shown.does(|nav, cx| nav.replace(&chat("c"), chat("d"), cx));
        assert!(!is_within(&mut shown));
    }

    /// Where no tabs stand above nobody sees another one: whatever showed before is on the way, be it open in one, and
    /// however the one that shows was kept. The tabs are there all the same, each with what was in it.
    #[gpui_kit::test]
    fn without_tabs_there_is_one_way_for_all(cx: &mut TestAppContext) {
        for row in ["same", "passing", "own"] {
            let mut shown = Shown::new(row, cx);
            shown.goes_apart(chat("b"));
            shown.goes_apart(chat("c"));
            shown.keeps(chat("c"));
            shown.does(Nav::used);
            assert_eq!(shown.way(), [], "{row}");
            shown.seen = false;
            assert_eq!(shown.way(), [chat("b"), chat("a")], "{row}");
            shown.goes(chat("a"));
            shown.does(Nav::used);
            shown.goes_apart(Place::Usage);
            shown.goes(chat("d"));
            let way = [Place::Usage, chat("a"), chat("c"), chat("b")];
            assert_eq!(shown.way(), way, "{row}");
            shown.goes(chat("b"));
            let back = [(); 4].map(|_| shown.goes_back());
            assert_eq!(
                back,
                [chat("d"), Place::Usage, chat("a"), chat("c")],
                "{row}"
            );
            assert_eq!(shown.way(), [], "{row}");
        }
        // What was done meanwhile gave the room of the tab it was done in alone, and the one that is kept is there.
        let mut shown = Shown::new("same", cx);
        shown.goes(chat("b"));
        shown.goes_apart(chat("c"));
        shown.goes(chat("d"));
        shown.keeps(chat("d"));
        shown.seen = false;
        for to in [Place::Settings, chat("e")] {
            shown.goes(to);
        }
        // A page that closes has the chat again whose room it took.
        shown.goes(Place::Usage);
        shown.closes(Place::Usage);
        shown.seen = true;
        assert_eq!(
            (shown.tabs(), shown.way()),
            (
                (vec![chat("e"), chat("d")], 0),
                vec![Place::Settings, chat("b"), chat("a")]
            )
        );
        shown.goes(chat("d"));
        shown.keeps(chat("d"));
        assert_eq!(shown.way(), [chat("c")]);
    }

    /// A page that is closed, by its × or by the button that opened it, is gone back from.
    #[gpui_kit::test]
    fn what_was_closed_is_on_no_way(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        for closes in [true, false] {
            for to in [chat("b"), Place::Settings, Place::Usage] {
                shown.goes(to);
            }
            match closes {
                true => shown.closes(Place::Usage),
                false => shown.toggles(Place::Usage),
            }
            assert_eq!(
                (shown.tabs(), shown.way()),
                ((vec![chat("b")], 0), vec![chat("a")])
            );
        }
        // So is that of a sub-agent, whose chat has its room then, wherever one came from.
        let agent = Place::Agent {
            chat: "c".into(),
            id: "helper".into(),
        };
        shown.goes(agent.clone());
        shown.closes(agent);
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("c")], 0), vec![chat("b"), chat("a")])
        );
        // A page that is gone back to leads to the chat it did, and not to the one that was left.
        for to in [Place::Usage, chat("d")] {
            shown.goes(to);
        }
        assert_eq!(shown.goes_back(), Place::Usage);
        shown.toggles(Place::Usage);
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("c")], 0), vec![chat("b"), chat("a")])
        );
    }

    #[gpui_kit::test]
    fn what_is_gone_is_on_no_way(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        let agent = Place::Agent {
            chat: "b".into(),
            id: "helper".into(),
        };
        for to in [chat("b"), agent, Place::Now, chat("c")] {
            shown.goes(to);
        }
        // One out of sight, with its sub-agents, and one that showed, whose room another has.
        shown.does(|nav, cx| nav.replace(&chat("b"), chat("d"), cx));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("c")], 0), vec![Place::Now, chat("a")])
        );
        shown.does(|nav, cx| nav.replace(&chat("c"), chat("d"), cx));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("d")], 0), vec![Place::Now, chat("a")])
        );
        shown.does(|nav, cx| nav.replace(&chat("d"), chat("a"), cx));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("a")], 0), vec![Place::Now])
        );
        shown.goes(chat("b"));
        let kept = shown.kept();
        shown.does(|nav, cx| nav.forget(|place| *place == chat("a"), cx));
        assert_eq!(shown.way(), [Place::Now]);
        assert_ne!(shown.kept(), kept);
    }

    /// The chat behind a page is another once that is gone. Nobody was at it, so its page closes onto it, and Back leads
    /// past it.
    #[gpui_kit::test]
    fn what_took_the_place_of_another_is_on_no_way(cx: &mut TestAppContext) {
        for closes in [true, false] {
            let mut shown = Shown::new("same", cx);
            for to in [chat("b"), Place::Settings, Place::Usage] {
                shown.goes(to);
            }
            shown.does(|nav, cx| nav.replace(&chat("b"), chat("c"), cx));
            assert_eq!(shown.way(), [Place::Settings, chat("a")]);
            // One that is open in another tab, and was before in this one, leads nowhere either.
            shown.does(|nav, cx| nav.replace(&chat("c"), chat("d"), cx));
            assert_eq!(shown.way(), [Place::Settings, chat("a")]);
            match closes {
                true => shown.closes(Place::Usage),
                false => shown.toggles(Place::Usage),
            }
            assert_eq!(
                (shown.tabs(), shown.way()),
                ((vec![chat("d")], 0), vec![Place::Settings, chat("a")]),
                "closes: {closes}"
            );
        }
        // One nobody names another for, as another device deleted it.
        let mut shown = Shown::new("same", cx);
        for to in [chat("b"), Place::Usage] {
            shown.goes(to);
        }
        shown.does(|nav, cx| nav.forget(|place| *place == chat("b"), cx));
        shown.toggles(Place::Usage);
        assert_eq!(shown.tabs(), (vec![chat("a")], 0));
    }

    /// Each new chat that was begun is a stop of its own, and each tab knows which one was in it.
    #[gpui_kit::test]
    fn a_new_chat_is_known_by_which_one_it_is(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        let new = |id: &'static str| Stop::at(Place::NewChat, id);
        shown.goes_to(Place::NewChat, "one");
        shown.goes_to(Place::NewChat, "two");
        assert_eq!(shown.stops(), [new("one"), at(chat("a"))]);
        shown.goes(chat("b"));
        assert_eq!(shown.stops(), [new("two"), new("one"), at(chat("a"))]);
        shown.goes_apart(chat("c"));
        shown.goes_to(Place::NewChat, "three");
        shown.goes(chat("d"));
        let page = |shown: &mut Shown| shown.does(|nav, _| nav.page(&Place::NewChat));
        shown.goes(chat("b"));
        assert_eq!(
            (shown.goes_back(), &*page(&mut shown)),
            (Place::NewChat, "two")
        );
        assert_eq!(
            (shown.goes_back(), &*page(&mut shown)),
            (Place::NewChat, "one")
        );
        // One that takes the place of another by itself is gone to by nobody.
        shown.does(|nav, cx| nav.begun(&new("four"), false, cx));
        assert_eq!(shown.stops(), [at(chat("a"))]);
        // Unless something is written in the one it took the place of, which is there again.
        shown.does(|nav, cx| nav.begun(&new("one"), true, cx));
        assert_eq!(shown.stops(), [new("four"), at(chat("a"))]);
        shown.goes_back();
        shown.goes(chat("d"));
        assert_eq!(shown.stops(), [at(chat("c"))], "the other tab shows one");
        shown.goes(Place::NewChat);
        shown.goes(chat("e"));
        shown.goes(chat("d"));
        assert_eq!(shown.stops(), [new("three"), at(chat("c"))]);
        shown.does(|nav, cx| nav.leaves_out(|own| own.page == "three", cx));
        assert_eq!(shown.stops(), [at(chat("c"))]);
        // A page that closes has the one again that was in its tab.
        for to in [Place::Usage, chat("e"), Place::Settings] {
            shown.goes(to);
        }
        shown.closes(Place::Settings);
        assert_eq!(shown.tabs().0[shown.tabs().1], chat("e"));
        shown.goes_to(Place::NewChat, "five");
        shown.goes(Place::Settings);
        shown.closes(Place::Settings);
        assert_eq!(&*page(&mut shown), "five");
        // A tab that is kept open holds the new chats, whichever it is, and nothing else that was there.
        shown.keeps(Place::NewChat);
        shown.goes_to(Place::NewChat, "six");
        assert_eq!(shown.stops(), [new("five"), new("four")]);
        assert_eq!(
            (shown.goes_back(), &*page(&mut shown)),
            (Place::NewChat, "five")
        );
        assert_eq!(shown.stops(), [new("four")]);
        shown.keeps(Place::NewChat);
        // The chat a workflow turns into is no step, whichever was open before.
        shown.goes(Place::Workflow("w".into()));
        shown.does(|nav, cx| nav.go_to(new("six"), How::Turned, cx));
        assert_eq!(shown.stops().first(), Some(&new("five")));
        assert_eq!(&*page(&mut shown), "six");
    }

    /// Settings and Usage are one place each, which comes back with the page that was left there.
    #[gpui_kit::test]
    fn a_page_comes_back_as_it_was_left(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        let page = |shown: &mut Shown| shown.does(|nav, _| nav.page(&Place::Settings));
        shown.goes_to(Place::Settings, "about");
        shown.goes_to(Place::Settings, "look");
        assert_eq!(shown.way(), [chat("a")]);
        shown.goes(chat("b"));
        shown.goes_apart(chat("c"));
        shown.goes_to(Place::Settings, "agents");
        shown.goes(chat("d"));
        shown.goes(chat("b"));
        assert_eq!(shown.goes_back(), Place::Settings);
        assert_eq!(&*page(&mut shown), "look");
        // So it does after the next start, in each tab.
        for to in [chat("b"), chat("d")] {
            shown.goes(to);
        }
        let kept = shown.kept();
        let mut again = Shown::new("same", shown.cx);
        let shows = again.does(|nav, cx| nav.read_tabs(&kept, |_| true, cx));
        again.goes(shows.expect("the chat"));
        for (from, was) in [("d", "agents"), ("b", "look")] {
            again.goes(chat(from));
            assert_eq!(again.goes_back(), Place::Settings);
            assert_eq!(&*page(&mut again), was, "from {from}");
            again.goes(chat(from));
        }
    }

    /// Nobody goes anywhere by a chat that is put away: where Now comes for it, or a page is open over it, that closes
    /// as any other.
    #[gpui_kit::test]
    fn a_page_closes_whatever_came_for_the_chat_behind_it(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.goes_apart(chat("b"));
        shown.goes(chat("a"));
        shown.goes(Place::Now);
        shown.does(|nav, cx| nav.replace(&chat("a"), Place::Now, cx));
        assert_eq!(shown.tabs(), (vec![Place::Now, chat("b")], 0));
        shown.closes(Place::Now);
        assert_eq!(shown.tabs(), (vec![chat("b")], 0));
        // Over another page it is what that closes onto, and no step.
        shown.goes(Place::Usage);
        shown.does(|nav, cx| nav.replace(&chat("b"), Place::Now, cx));
        let kept = shown.kept();
        shown.toggles(Place::Usage);
        assert_eq!((shown.tabs(), shown.way()), ((vec![Place::Now], 0), vec![]));
        // Its own button leads elsewhere, as with any page.
        shown.toggles(Place::Now);
        assert_eq!(shown.tabs(), (vec![Place::NewChat], 0));
        // So it is after the next start.
        let mut again = Shown::new("same", shown.cx);
        let shows = again.does(|nav, cx| nav.read_tabs(&kept, |_| true, cx));
        again.does(|nav, cx| nav.turns(shows.unwrap(), cx));
        again.closes(Place::Usage);
        assert_eq!(again.tabs(), (vec![Place::Now], 0));
    }

    /// The button of a page leads to the chat one came from, also where that is on its way no more, since it showed
    /// after the page.
    #[gpui_kit::test]
    fn a_page_leads_to_the_chat_it_was_come_to_from(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        for to in [Place::Settings, chat("b"), chat("a")] {
            shown.goes(to);
        }
        shown.goes_back_to(&Stop::at(Place::Settings, "accounts"));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![Place::Settings], 0), vec![])
        );
        shown.toggles(Place::Settings);
        assert_eq!((shown.tabs(), shown.way()), ((vec![chat("a")], 0), vec![]));
    }

    /// Undo brings back what nobody changed since, though its reader went on meanwhile.
    #[gpui_kit::test]
    fn what_closed_is_open_again_wherever_its_reader_is(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.goes(chat("b"));
        shown.keeps(chat("b"));
        shown.goes_apart(chat("c"));
        let before = shown.does(|nav, _| nav.ways_back());
        shown.does(|nav, cx| nav.forget(|place| *place == chat("b"), cx));
        let after = shown.does(|nav, _| nav.ways_back());
        shown.goes(chat("d"));
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("b"), chat("d")], 1), vec![chat("c")])
        );
        shown.goes(chat("b"));
        shown.keeps(chat("b"));
        assert_eq!(shown.way(), [chat("a")]);
        // What shows is what its reader went to, whatever was there before.
        let before = shown.does(|nav, _| nav.ways_back());
        shown.does(|nav, cx| nav.replace(&chat("b"), chat("e"), cx));
        let after = shown.does(|nav, _| nav.ways_back());
        for to in [chat("d"), chat("e")] {
            shown.goes(to);
        }
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(shown.tabs(), (vec![chat("e"), chat("d")], 0));
        // The new chat that came for one that went makes room for the one before it.
        let new = |id: &'static str| Stop::at(Place::NewChat, id);
        let page = |shown: &mut Shown| shown.does(|nav, _| nav.page(&Place::NewChat));
        shown.goes_to(Place::NewChat, "one");
        shown.goes(chat("d"));
        let before = shown.does(|nav, _| nav.ways_back());
        shown.does(|nav, cx| {
            nav.begun(&new("two"), true, cx);
            nav.replace(&chat("d"), Place::NewChat, cx);
        });
        let after = shown.does(|nav, _| nav.ways_back());
        assert_eq!(
            (&*page(&mut shown), shown.stops()[0].clone()),
            ("two", new("one"))
        );
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(shown.tabs(), (vec![Place::NewChat, chat("d")], 1));
        assert_eq!(&*page(&mut shown), "one");
    }

    /// A chat that is put away and brought back at once shows as if nothing had been, and so do the tabs that closed.
    #[gpui_kit::test]
    fn what_is_taken_back_has_its_way_again(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        for to in [Place::Now, chat("b")] {
            shown.goes(to);
        }
        shown.goes_apart(chat("c"));
        shown.goes(chat("b"));
        let open = shown.tabs();
        let before = shown.does(|nav, _| nav.ways_back());
        shown.does(|nav, cx| {
            nav.replace(&chat("b"), chat("d"), cx);
            nav.forget(|place| *place == chat("c"), cx);
        });
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("d")], 0), vec![Place::Now, chat("a")])
        );
        let after = shown.does(|nav, _| nav.ways_back());
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(
            (shown.tabs(), shown.way()),
            (open, vec![Place::Now, chat("a")])
        );
        // Another tab closed meanwhile stays closed, and the ways are what they were all the same.
        shown.goes(chat("e"));
        let before = shown.does(|nav, _| nav.ways_back());
        shown.does(|nav, cx| nav.forget(|place| *place == chat("b"), cx));
        let after = shown.does(|nav, _| nav.ways_back());
        shown.closes(chat("c"));
        assert_eq!(shown.way(), [Place::Now, chat("a")]);
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("e")], 0), vec![chat("b"), Place::Now, chat("a")])
        );
        // So it is where another took the room of the one that went.
        shown.goes_apart(chat("c"));
        shown.goes(chat("e"));
        let before = shown.does(|nav, _| nav.ways_back());
        shown.does(|nav, cx| nav.replace(&chat("e"), chat("f"), cx));
        let after = shown.does(|nav, _| nav.ways_back());
        shown.closes(chat("c"));
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(
            (shown.tabs(), shown.way()),
            ((vec![chat("e")], 0), vec![chat("b"), Place::Now, chat("a")])
        );
    }

    /// Whatever is done, in whichever order: a way holds each place once and never the one that shows, Back leads to what
    /// showed before, in the tab or, where none are seen, in the window, and what is kept opens to the same.
    #[gpui_kit::test]
    fn ways_hold_whatever_is_done(cx: &mut TestAppContext) {
        let new = |id: &'static str| Stop::at(Place::NewChat, id);
        let places = [
            at(chat("a")),
            at(chat("b")),
            at(chat("c")),
            at(Place::Agent {
                chat: "b".into(),
                id: "helper".into(),
            }),
            new("one"),
            new("two"),
            at(Place::Now),
            Stop::at(Place::Usage, "limits"),
            Stop::at(Place::Usage, "costs"),
            at(Place::Workflow("w".into())),
        ];
        let mut shown = Shown::new("same", cx);
        let mut seed = 0x9e37_79b9_u64;
        let mut next = |most: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % most
        };
        let now = |shown: &mut Shown| {
            shown.does(|nav, _| (nav.stop_at(nav.place().clone()), nav.tab(), nav.went))
        };
        let mut went = None;
        for step in 0..6000 {
            let (does, to) = (next(16), places[next(places.len())].clone());
            let (was, tab, _) = now(&mut shown);
            let kept = shown.does(|nav, _| nav.tabs.iter().any(|own| own.id == tab && own.kept));
            let made = shown.does(|nav, _| nav.made);
            match does {
                0..5 => shown.does(|nav, cx| nav.go_to(to, How::Here, cx)),
                5 => shown.does(|nav, cx| nav.go_to(to, How::Apart, cx)),
                6 | 7 => {
                    let leads = shown.stops().first().cloned();
                    shown.goes_back();
                    let (came, ..) = now(&mut shown);
                    let to = leads.unwrap_or(was.clone());
                    assert!(came.is(&to) && came.page == to.page, "{step}: {came:?}");
                }
                8 => {
                    shown.does(|nav, cx| nav.close_tab(tab, cx));
                    let (shows, ..) = now(&mut shown);
                    let is_last = was.place == Place::Now;
                    assert!(is_last || !shows.is(&was), "{step}: {was:?} stays");
                }
                9 => shown.does(|nav, cx| nav.toggle_kept(tab, cx)),
                10 if matches!(to.place, Place::Chat(_)) => {
                    let by = [Place::NewChat, Place::Now, chat("d")][next(3)].clone();
                    let before = shown.does(|nav, _| nav.ways_back());
                    shown.does(|nav, cx| nav.replace(&to.place, by, cx));
                    went = Some((before, shown.does(|nav, _| nav.ways_back())));
                }
                10 => shown.toggles(to.place),
                11 => shown.does(|nav, cx| nav.go_to(to, How::Turned, cx)),
                12 => shown.does(Nav::opens_within),
                13 if to.place == Place::NewChat => {
                    shown.does(|nav, cx| nav.begun(&to, step % 2 == 0, cx));
                }
                13 => shown.does(|nav, cx| nav.leaves_out(|own| own.is(&to), cx)),
                14 => {
                    if let Some((before, after)) = went.take() {
                        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
                    }
                }
                // Seldom enough that a good deal is done with them and without.
                _ if next(4) == 0 => shown.seen = step % 2 == 0,
                _ => {}
            }
            let (shows, at, _) = now(&mut shown);
            if does < 5 && !shows.is(&was) && (at == tab || !shown.seen) {
                let first = shown.stops().first().cloned().expect("what was left");
                assert!(first.is(&was) && first.page == was.page, "{step}");
                let goes_on = shows.place == was.place;
                assert!(
                    !shown.seen || !kept || goes_on,
                    "{step}: a tab that is kept went on"
                );
            }
            shown.does(|nav, _| {
                let new = nav.tabs.iter().filter(|tab| tab.id > made);
                let mut led = new.map(|tab| tab.way.iter().count());
                assert!(led.all(|count| count == 0), "{step}: was in a new tab");
                let whole = (&nav.way, nav.place().clone());
                let tabs = nav.tabs.iter().map(|tab| (&tab.way, tab.place.clone()));
                for (way, place) in tabs.chain([whole]) {
                    let shows = nav.stop_at(place);
                    let stops: Vec<&Stop> = way.iter().chain([&shows]).collect();
                    for (at, own) in stops.iter().enumerate() {
                        let again = stops[at + 1..].iter().any(|other| other.is(own));
                        assert!(!again, "{step}: {own:?} twice in {stops:?}");
                    }
                }
                // A page closes onto a chat, or onto Now, which may have come for one that is gone.
                for tab in &nav.tabs {
                    let chat = tab.behind().map(|own| own.place);
                    let can = |own: &Place| own.is_chat() || *own == Place::Now;
                    assert!(chat.as_ref().is_none_or(can), "{step}: {tab:?}");
                    assert_ne!(chat.as_ref(), Some(&tab.place), "{step}");
                }
                assert!(nav.place.is_chat() || nav.back != nav.place, "{step}");
                assert_eq!(
                    nav.shown().map(|tab| &tab.place),
                    Some(&nav.place),
                    "{step}"
                );
                let open: HashSet<&Place> = nav.tabs.iter().map(|tab| &tab.place).collect();
                assert_eq!(open.len(), nav.tabs.len(), "{step}: a place in two tabs");
            });
            if step % 40 > 0 {
                continue;
            }
            let kept = shown.kept();
            let mut again = Shown::new("same", shown.cx);
            again.does(|nav, cx| nav.read_tabs(&kept, |_| true, cx));
            assert_eq!(again.kept(), kept, "{step}");
        }
    }

    #[gpui_kit::test]
    fn a_tab_that_is_kept_open_gives_its_room_to_none(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.keeps(chat("a"));
        shown.goes(chat("b"));
        assert_eq!(shown.tabs(), (vec![chat("a"), chat("b")], 1));
        shown.goes(chat("c"));
        assert_eq!(shown.tabs(), (vec![chat("a"), chat("c")], 1));
        // From it the next goes where its reader was last, not into any other.
        shown.goes_apart(chat("d"));
        shown.goes_apart(chat("e"));
        shown.goes(chat("d"));
        shown.goes(chat("a"));
        shown.goes(chat("f"));
        let open = vec![chat("a"), chat("c"), chat("f"), chat("e")];
        assert_eq!(shown.tabs(), (open, 2));
        // Until it is let go of.
        shown.goes(chat("a"));
        shown.keeps(chat("a"));
        shown.goes(chat("g"));
        let open = vec![chat("g"), chat("c"), chat("f"), chat("e")];
        assert_eq!(shown.tabs(), (open, 0));
    }

    #[gpui_kit::test]
    fn a_page_that_closes_gives_a_chat_its_room_back(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.goes_apart(chat("b"));
        shown.goes(Place::Settings);
        shown.goes(Place::Usage);
        assert_eq!(shown.tabs(), (vec![chat("a"), Place::Usage], 1));
        shown.closes(Place::Usage);
        assert_eq!(shown.tabs(), (vec![chat("a"), chat("b")], 1));
        // It is a tab like any other then: the one beside it shows as it closes, and Now after the last.
        shown.closes(chat("b"));
        assert_eq!(shown.tabs(), (vec![chat("a")], 0));
        let can_close = |shown: &mut Shown| {
            shown.does(|nav, _| nav.tabs().iter().all(|tab| nav.can_close(tab)))
        };
        assert!(can_close(&mut shown));
        shown.closes(chat("a"));
        assert_eq!(shown.tabs(), (vec![Place::Now], 0));
        assert!(!can_close(&mut shown), "it only comes again");
        shown.closes(Place::Now);
        assert_eq!(shown.tabs(), (vec![Place::Now], 0));
        // The chat is open in another by then.
        shown.goes(chat("a"));
        shown.goes(Place::Now);
        assert!(can_close(&mut shown), "the chat shows again");
        shown.goes(chat("a"));
        shown.goes(Place::Settings);
        shown.goes_apart(chat("a"));
        shown.goes(Place::Settings);
        shown.closes(Place::Settings);
        assert_eq!(shown.tabs(), (vec![chat("a")], 0));
        // Out of sight a page only goes.
        shown.goes(Place::Settings);
        shown.goes_apart(chat("b"));
        shown.closes(Place::Settings);
        assert_eq!(shown.tabs(), (vec![chat("b")], 0));
    }

    #[gpui_kit::test]
    fn what_is_gone_leaves_no_tab(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        // The chat behind a page is another then.
        shown.goes(Place::Settings);
        shown.does(|nav, cx| nav.replace(&chat("a"), chat("b"), cx));
        assert_eq!(shown.tabs(), (vec![Place::Settings], 0));
        shown.closes(Place::Settings);
        assert_eq!(shown.tabs(), (vec![chat("b")], 0));
        // What takes its place is open in another tab, and shows there.
        shown.goes_apart(chat("c"));
        shown.keeps(chat("c"));
        shown.does(|nav, cx| nav.replace(&chat("c"), chat("b"), cx));
        assert_eq!(shown.tabs(), (vec![chat("b")], 0));
        // Or it has its room, where whoever kept that open kept the other.
        shown.keeps(chat("b"));
        shown.does(|nav, cx| nav.replace(&chat("b"), chat("d"), cx));
        shown.goes(chat("e"));
        assert_eq!(shown.tabs(), (vec![chat("e")], 0));
        // One nothing takes the place of is not gone back to: the chat before it is, and Now once none is there.
        for (gone, shows) in [("e", chat("d")), ("d", Place::Now)] {
            shown.goes(Place::Settings);
            shown.does(|nav, cx| nav.forget(|place| *place == chat(gone), cx));
            shown.closes(Place::Settings);
            assert_eq!(shown.tabs(), (vec![shows], 0));
        }
    }

    #[gpui_kit::test]
    fn a_place_is_looked_into_in_passing_until_something_is_done_in_it(cx: &mut TestAppContext) {
        let mut shown = Shown::new("passing", cx);
        shown.goes(chat("b"));
        assert_eq!(shown.tabs(), (vec![chat("b")], 0));
        shown.does(Nav::used);
        shown.goes(chat("c"));
        shown.goes(Place::Settings);
        assert_eq!(shown.tabs(), (vec![chat("b"), Place::Settings], 1));
        // One in a tab of its own stands beside the one that shows.
        shown.goes(chat("b"));
        shown.goes_apart(Place::NewChat);
        let open = vec![chat("b"), Place::NewChat, Place::Settings];
        assert_eq!(shown.tabs(), (open, 1));
        // A new chat becomes the one its first message makes.
        shown.does(|nav, cx| nav.becomes(chat("d"), cx));
        let open = vec![chat("b"), chat("d"), Place::Settings];
        assert_eq!(shown.tabs(), (open, 1));
        let [b, d] = [chat("b"), chat("d")].map(|place| shown.id(&place));
        shown.does(|nav, cx| nav.move_tab(b, d, cx));
        let open = vec![chat("d"), chat("b"), Place::Settings];
        assert_eq!(shown.tabs(), (open, 0));
        // One that is let go of passes again.
        shown.keeps(chat("d"));
        shown.goes(chat("e"));
        let open = vec![chat("e"), chat("b"), Place::Settings];
        assert_eq!(shown.tabs(), (open, 0));
        // The one beside a tab that closes shows where it did.
        shown.closes(chat("e"));
        assert_eq!(shown.tabs(), (vec![chat("b"), Place::Settings], 0));
    }

    #[gpui_kit::test]
    fn the_next_start_opens_the_tabs_again(cx: &mut TestAppContext) {
        let mut shown = Shown::new("same", cx);
        shown.keeps(chat("a"));
        shown.goes(chat("b"));
        shown.does(Nav::used);
        shown.goes_apart(chat("c"));
        shown.goes(chat("b"));
        let kept = shown.kept();
        let mut starts = |kept: &str, row: &str| {
            let mut shown = Shown::new(row, shown.cx);
            let there = |place: &Place| *place != chat("c");
            let shows = shown.does(|nav, cx| nav.read_tabs(kept, there, cx));
            // On something else than the last time.
            shown.goes(Place::Now);
            (shows, shown.tabs())
        };
        // But for those whose chat is gone. It opens in the room of the one that showed, unless that stays.
        let open = (vec![chat("a"), Place::Now], 1);
        assert_eq!(starts(&kept, "same"), (Some(chat("b")), open));
        let open = (vec![chat("a"), chat("b"), Place::Now], 2);
        assert_eq!(starts(&kept, "passing"), (Some(chat("b")), open));
        // 2.0.2 kept them for what was done in them, which nobody had asked for.
        let before = json!({"version": 1, "tabs": [
            {"place": {"page": "chat", "id": "a"}, "keeps": true, "shows": false},
            {"place": {"page": "chat", "id": "b"}, "keeps": true, "shows": true},
        ]});
        let open = (vec![chat("a"), Place::Now], 1);
        assert_eq!(starts(&before.to_string(), "same"), (Some(chat("b")), open));
        let open = (vec![chat("a"), chat("b"), Place::Now], 2);
        assert_eq!(
            starts(&before.to_string(), "passing"),
            (Some(chat("b")), open)
        );
        // The way back in each is there again, but for what is gone. A release before Back knew of none.
        let mut again = Shown::new("same", shown.cx);
        let there = |place: &Place| *place != chat("c");
        again.does(|nav, cx| nav.read_tabs(&kept, there, cx));
        again.goes(chat("b"));
        assert_eq!(again.way(), []);
        for to in [chat("d"), Place::Now, chat("c"), chat("e")] {
            again.goes(to);
        }
        let kept = again.kept();
        let mut again = Shown::new("same", again.cx);
        let shows = again.does(|nav, cx| nav.read_tabs(&kept, there, cx));
        again.goes(shows.unwrap());
        assert_eq!(again.way(), [Place::Now, chat("d"), chat("b")]);
        // So is that of the window, and what the button of a page leads back to.
        again.goes_apart(chat("f"));
        again.goes(Place::Usage);
        let kept = again.kept();
        let mut again = Shown::new("same", again.cx);
        let shows = again.does(|nav, cx| nav.read_tabs(&kept, there, cx));
        again.does(|nav, cx| nav.turns(shows.unwrap(), cx));
        again.seen = false;
        let way = [
            chat("f"),
            chat("e"),
            Place::Now,
            chat("d"),
            chat("b"),
            chat("a"),
        ];
        assert_eq!(again.way(), way);
        again.toggles(Place::Usage);
        assert_eq!(again.tabs(), (vec![chat("a"), chat("e"), chat("f")], 2));
        // What the next start can't have is not kept for it.
        let kept = again.does(|nav, _| nav.write_tabs(|own| own.place != chat("e")));
        assert!(
            !kept.contains("\"way\":[{\"page\":\"chat\",\"id\":\"e\""),
            "{kept}"
        );
    }

    #[gpui_kit::test]
    fn a_page_leads_back_to_the_chat(cx: &mut TestAppContext) {
        let nav = cx.update(|cx| Nav::new(Place::Chat("a".into()), cx));
        let place = |cx: &mut TestAppContext| nav.read_with(cx, |nav, _| nav.place().clone());
        let toggles = |page: Place, cx: &mut TestAppContext| {
            nav.update(cx, |nav, cx| nav.toggle(page, Some(Row::Same), cx));
        };
        toggles(Place::Settings, cx);
        toggles(Place::Usage, cx);
        assert_eq!(place(cx), Place::Usage);
        toggles(Place::Usage, cx);
        assert_eq!(place(cx), Place::Chat("a".into()));
        assert_eq!(
            nav.read_with(cx, |nav, _| nav.chat().cloned()),
            Some("a".into())
        );
        // A chat that is gone is replaced where a page leads back to it.
        toggles(Place::Settings, cx);
        let gone = Place::Chat("a".into());
        assert!(nav.read_with(cx, |nav, _| nav.leads_to(&gone)));
        nav.update(cx, |nav, cx| nav.replace(&gone, Place::NewChat, cx));
        assert_eq!(place(cx), Place::Settings);
        toggles(Place::Settings, cx);
        assert_eq!(place(cx), Place::NewChat);
    }

    /// One that was gone for a moment alone is what the page leads back to again, by its button and as it closes.
    #[gpui_kit::test]
    fn a_page_leads_back_to_a_chat_that_came_back(cx: &mut TestAppContext) {
        for closes in [false, true] {
            let mut shown = Shown::new("same", cx);
            shown.goes(Place::Settings);
            let before = shown.does(|nav, _| nav.ways_back());
            shown.does(|nav, cx| nav.replace(&chat("a"), chat("b"), cx));
            let after = shown.does(|nav, _| nav.ways_back());
            shown.does(|nav, cx| nav.take_back(&before, &after, cx));
            assert_eq!(shown.does(|nav, _| nav.place().clone()), Place::Settings);
            match closes {
                true => shown.closes(Place::Settings),
                false => shown.toggles(Place::Settings),
            }
            assert_eq!(shown.tabs(), (vec![chat("a")], 0));
        }
    }

    /// Each tab leads back to what it did, whichever chat its page's button names, and what went another way
    /// meanwhile keeps that.
    #[gpui_kit::test]
    fn what_is_taken_back_changes_no_other_way(cx: &mut TestAppContext) {
        // Now took the room of one chat, and is come to from another in a tab of its own.
        fn led(cx: &mut TestAppContext) -> Shown<'_> {
            let mut shown = Shown::new("same", cx);
            shown.goes(Place::Now);
            shown.goes_apart(chat("b"));
            shown.goes(Place::Now);
            shown
        }
        let goes = |id: &'static str, shown: &mut Shown| {
            let before = shown.does(|nav, _| nav.ways_back());
            shown.does(|nav, cx| {
                nav.replace(&chat(id), chat("c"), cx);
                nav.forget(|place| *place == chat(id), cx);
            });
            (before, shown.does(|nav, _| nav.ways_back()))
        };
        let behind = |shown: &mut Shown| {
            shown.does(|nav, _| {
                let behind = nav.tabs[0].behind();
                (nav.back.clone(), behind.map(|chat| chat.place))
            })
        };
        // The chat that took its place went too, for another.
        for (id, back, ahead) in [("a", "b", "e"), ("b", "e", "a")] {
            let mut shown = led(cx);
            let (before, after) = goes(id, &mut shown);
            shown.does(|nav, cx| nav.replace(&chat("c"), chat("e"), cx));
            shown.does(|nav, cx| nav.take_back(&before, &after, cx));
            assert_eq!(behind(&mut shown), (chat(back), Some(chat(ahead))), "{id}");
        }
        let mut shown = led(cx);
        for id in ["b", "a"] {
            let (before, after) = goes(id, &mut shown);
            assert_ne!(
                behind(&mut shown),
                (chat("b"), Some(chat("a"))),
                "{id} went"
            );
            shown.does(|nav, cx| nav.take_back(&before, &after, cx));
            assert_eq!(behind(&mut shown), (chat("b"), Some(chat("a"))), "{id}");
        }
        // Its reader went on to another chat from there, and back.
        let (before, after) = goes("a", &mut shown);
        shown.goes(chat("d"));
        shown.goes(Place::Now);
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(behind(&mut shown), (chat("d"), Some(chat("d"))));
        // And to the very one that took its place, which they opened themselves.
        let (before, after) = goes("d", &mut shown);
        assert_eq!(behind(&mut shown), (chat("c"), Some(chat("c"))));
        shown.goes(chat("c"));
        shown.goes(Place::Now);
        shown.does(|nav, cx| nav.take_back(&before, &after, cx));
        assert_eq!(behind(&mut shown), (chat("c"), Some(chat("c"))));
    }
}
