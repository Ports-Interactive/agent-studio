//! Where the window is: the chat or page it shows, the tabs that are open above it, and what lies over
//! it. Any screen goes elsewhere through it, so none needs to know which other shows what.
use crate::look::{self, arranged::Row};
use gpui_kit::{AnyView, App, AppContext as _, Context, Entity, EventEmitter, SharedString};
use serde_json::{Value, json};
use std::time::Duration;

/// What the window's main part shows.
#[derive(Clone, Debug, Default, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: u64,
    pub place: Place,
    /// Its reader has it stay as another place is gone to.
    pub kept: bool,
    /// It was more than looked into: something was done there, or it was opened in a tab of its own.
    pub used: bool,
    /// The chat whose room the page that shows in it took, which has it back as that closes.
    behind: Option<Place>,
}

impl Tab {
    fn new(id: u64, place: Place) -> Self {
        Self {
            id,
            behind: place.leads(),
            place,
            kept: false,
            used: false,
        }
    }

    /// Whether it stays as another place is gone to, or gives its room to that. Where places are looked
    /// into in passing, one that was used stays by itself.
    pub fn stays(&self, row: Row) -> bool {
        self.kept || self.used && row != Row::Same
    }
}

/// How a place is gone to.
#[derive(Clone, Copy, Debug, Default)]
pub struct How {
    /// In a tab of its own, beside the one that is open.
    pub apart: bool,
}

/// Where what is open leads back to: a page by its button, and each tab as its page closes. And how often the
/// window went somewhere by then.
#[derive(Clone, Debug)]
pub struct Ways {
    back: Place,
    behind: Vec<(u64, Option<Place>)>,
    went: u64,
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
    /// Where a page's own button leads back to.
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
                place: place.clone(),
                ..Self::default()
            };
            nav.show_in_tab(&place, How::default(), Row::Same);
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

    /// Shows `place` in its tab: the one it is open in, else the one that shows, whose room it takes.
    /// Where that one stays it takes the room of the one that showed before it, or of any other that does
    /// not, and where all stay it has a tab of its own after the one that shows. Answers whether the tabs
    /// are others now.
    fn show_in_tab(&mut self, place: &Place, how: How, row: Row) -> bool {
        let at = |id: u64| self.tabs.iter().position(|tab| tab.id == id);
        let (now, last) = (at(self.tab), at(self.last));
        let known = self.tabs.iter().position(|tab| tab.place == *place);
        let gives = |at: &usize| !how.apart && !self.tabs[*at].stays(row);
        let mut rooms = now.into_iter().chain(last).chain(0..self.tabs.len());
        let at = known.or_else(|| rooms.find(gives)).unwrap_or_else(|| {
            let at = now.map_or(self.tabs.len(), |at| at + 1);
            self.made += 1;
            let tab = Tab {
                used: how.apart,
                ..Tab::new(self.made, place.clone())
            };
            self.tabs.insert(at, tab);
            at
        });
        let id = self.tabs[at].id;
        if self.tabs[at].place != *place {
            let mut tab = Tab::new(id, place.clone());
            std::mem::swap(&mut tab, &mut self.tabs[at]);
            if !place.is_chat() && self.tabs[at].behind.is_none() {
                let chat = Some(tab.place).filter(Place::is_chat);
                self.tabs[at].behind = chat.or(tab.behind);
            }
        }
        if id != self.tab {
            self.last = std::mem::replace(&mut self.tab, id);
            return true;
        }
        known.is_none()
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

    /// Closes a tab. The chat whose room its page took shows again, else the one beside it where it did,
    /// and Now once none is open.
    pub fn close_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(at) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let closed = self.tabs.remove(at);
        cx.notify();
        if self.tab != id {
            return;
        }
        let next = match closed.behind {
            Some(chat) => {
                if self.tabs.iter().all(|tab| tab.place != chat) {
                    self.tabs.insert(at, Tab::new(id, chat.clone()));
                }
                chat
            }
            None => {
                let next = self.tabs.get(at.min(self.tabs.len().saturating_sub(1)));
                next.map_or(Place::Now, |tab| tab.place.clone())
            }
        };
        self.go(next, cx);
    }

    /// Closes every tab but this one.
    pub fn close_others(&mut self, id: u64, cx: &mut Context<Self>) {
        self.tabs.retain(|tab| tab.id == id);
        if let Some(tab) = self.tabs.first() {
            let place = tab.place.clone();
            self.go(place, cx);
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

    /// The place that shows has turned another face, as a workflow does with the chat that makes it: its
    /// tab goes on as it is.
    pub fn turns(&mut self, place: Place, cx: &mut Context<Self>) {
        self.tabs
            .retain(|tab| tab.id == self.tab || tab.place != place);
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == self.tab) {
            tab.place = place.clone();
        }
        self.go(place, cx);
    }

    /// Closes the tabs of what is there no more, but the one that shows.
    pub fn forget(&mut self, gone: impl Fn(&Place) -> bool, cx: &mut Context<Self>) {
        let (before, shows) = (self.tabs.len(), self.tab);
        self.tabs.retain(|tab| tab.id == shows || !gone(&tab.place));
        for tab in &mut self.tabs {
            tab.behind = tab.behind.take().filter(|chat| !gone(chat));
        }
        if self.tabs.len() != before {
            cx.notify();
        }
    }

    /// What this device keeps of the tabs, for the next start.
    pub fn write_tabs(&self) -> String {
        let tabs = self.tabs.iter().map(|tab| {
            let shows = tab.id == self.tab;
            json!({"place": tab.place.write(), "keeps": tab.kept, "used": tab.used, "shows": shows})
        });
        json!({"version": 2, "tabs": tabs.collect::<Vec<_>>()}).to_string()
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
            let Some(place) = Place::read(&own["place"]).filter(|place| there(place)) else {
                continue;
            };
            self.made += 1;
            if own["shows"] == true {
                shown = Some((self.made, place.clone()));
            }
            let keeps = own["keeps"] == true;
            tabs.push(Tab {
                kept: keeps && told_apart,
                used: own["used"] == true || keeps && !told_apart,
                ..Tab::new(self.made, place)
            });
        }
        let first = tabs.first()?.id;
        self.tab = shown.as_ref().map_or(first, |(id, _)| *id);
        self.tabs = tabs;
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
        self.go_as(place, How::default(), cx);
    }

    /// Goes to a place for something that is to show in it, which moves nothing for whoever is there.
    pub fn go_for(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.place != place {
            self.go(place, cx);
        }
    }

    pub fn go_as(&mut self, place: Place, how: How, cx: &mut Context<Self>) {
        cx.emit(Went);
        let row = look::acts(cx).row;
        let apart = how.apart || row == Row::Own && place != Place::NewChat;
        let are_others = self.show_in_tab(&place, How { apart }, row);
        if place == self.place {
            if are_others {
                cx.notify();
            }
            return;
        }
        match place.leads() {
            Some(chat) => self.back = chat,
            None if self.place.is_chat() => self.back = self.place.clone(),
            // What a sub-agent's page led back to is where one went to it from.
            None => {}
        }
        self.place = place;
        self.went += 1;
        self.awaited = 0;
        cx.notify();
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

    /// Goes to a page, or back to the chat from it: what its button in the sidebar does.
    pub fn toggle(&mut self, page: Place, cx: &mut Context<Self>) {
        let next = if self.place == page {
            self.back.clone()
        } else {
            page
        };
        self.go(next, cx);
    }

    /// Whether the window shows `place`, or goes back to it from the page it shows.
    pub fn leads_to(&self, place: &Place) -> bool {
        self.place == *place || (!self.place.is_chat() && self.back == *place)
    }

    pub fn ways_back(&self) -> Ways {
        let behind = self.tabs.iter().map(|tab| (tab.id, tab.behind.clone()));
        Ways {
            back: self.back.clone(),
            behind: behind.collect(),
            went: self.went,
        }
    }

    /// Something that led from `before` to `after`, as a chat that went, is taken back: all of it leads back to
    /// where it did then, but for what went another way since. Whoever went anywhere since chose their way.
    pub fn take_back(&mut self, before: &Ways, after: &Ways) {
        if self.went != after.went {
            return;
        }
        if self.back == after.back {
            self.back = before.back.clone();
        }
        for tab in &mut self.tabs {
            let of = |ways: &Ways| ways.behind.iter().find(|own| own.0 == tab.id).cloned();
            if let (Some((_, before)), Some((_, after))) = (of(before), of(after))
                && tab.behind == after
            {
                tab.behind = before;
            }
        }
    }

    /// `gone` is there no more, as a deleted chat, whose sub-agents go with it: `by` is shown wherever it
    /// would be.
    pub fn replace(&mut self, gone: &Place, by: Place, cx: &mut Context<Self>) {
        let is_gone = |place: &Place| place == gone || place.leads().as_ref() == Some(gone);
        if self.back == *gone {
            self.back = by.clone();
        }
        for tab in &mut self.tabs {
            if tab.behind.as_ref() == Some(gone) {
                tab.behind = Some(by.clone());
            }
        }
        self.forget(is_gone, cx);
        if is_gone(&self.place) {
            // It is looked into, whatever was done in the one that is gone and whoever kept that.
            if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == self.tab) {
                (tab.kept, tab.used) = (false, false);
            }
            self.show_in_tab(&by, How::default(), look::acts(cx).row);
            // Its tab goes where the other is open in one of its own.
            self.tabs.retain(|tab| !is_gone(&tab.place));
            self.place = by;
            cx.notify();
        }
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

    fn chat(id: &str) -> Place {
        Place::Chat(id.to_owned().into())
    }

    /// The tabs of a window that shows the chat `a`, which opens places as `row` has it.
    struct Shown<'a> {
        nav: Entity<Nav>,
        cx: &'a mut TestAppContext,
    }

    impl<'a> Shown<'a> {
        fn new(row: &str, cx: &'a mut TestAppContext) -> Self {
            let nav = cx.update(|cx| {
                look::init(&Default::default(), None, cx);
                look::set("do.row", row, cx);
                Nav::new(chat("a"), cx)
            });
            Self { nav, cx }
        }

        fn does<T>(&mut self, what: impl FnOnce(&mut Nav, &mut Context<Nav>) -> T) -> T {
            self.nav.update(self.cx, what)
        }

        fn goes(&mut self, to: Place) {
            self.does(|nav, cx| nav.go(to, cx));
        }

        fn goes_apart(&mut self, to: Place) {
            self.does(|nav, cx| nav.go_as(to, How { apart: true }, cx));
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
        shown.closes(chat("a"));
        assert_eq!(shown.tabs(), (vec![Place::Now], 0));
        shown.closes(Place::Now);
        assert_eq!(shown.tabs(), (vec![Place::Now], 0));
        // The chat is open in another by then.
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
        // One nothing takes the place of is not gone back to.
        shown.goes(Place::Settings);
        shown.does(|nav, cx| nav.forget(|place| *place == chat("e"), cx));
        shown.closes(Place::Settings);
        assert_eq!(shown.tabs(), (vec![Place::Now], 0));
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
        let kept = shown.does(|nav, _| nav.write_tabs());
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
    }

    #[gpui_kit::test]
    fn a_page_leads_back_to_the_chat(cx: &mut TestAppContext) {
        let nav = cx.update(|cx| Nav::new(Place::Chat("a".into()), cx));
        let place = |cx: &mut TestAppContext| nav.read_with(cx, |nav, _| nav.place().clone());
        nav.update(cx, |nav, cx| nav.toggle(Place::Settings, cx));
        nav.update(cx, |nav, cx| nav.toggle(Place::Usage, cx));
        assert_eq!(place(cx), Place::Usage);
        nav.update(cx, |nav, cx| nav.toggle(Place::Usage, cx));
        assert_eq!(place(cx), Place::Chat("a".into()));
        assert_eq!(
            nav.read_with(cx, |nav, _| nav.chat().cloned()),
            Some("a".into())
        );
        // A chat that is gone is replaced where a page leads back to it.
        nav.update(cx, |nav, cx| nav.toggle(Place::Settings, cx));
        let gone = Place::Chat("a".into());
        assert!(nav.read_with(cx, |nav, _| nav.leads_to(&gone)));
        nav.update(cx, |nav, cx| nav.replace(&gone, Place::NewChat, cx));
        assert_eq!(place(cx), Place::Settings);
        nav.update(cx, |nav, cx| nav.toggle(Place::Settings, cx));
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
            shown.does(|nav, _| nav.take_back(&before, &after));
            assert_eq!(shown.does(|nav, _| nav.place().clone()), Place::Settings);
            match closes {
                true => shown.closes(Place::Settings),
                false => shown.does(|nav, cx| nav.toggle(Place::Settings, cx)),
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
        let behind =
            |shown: &mut Shown| shown.does(|nav, _| (nav.back.clone(), nav.tabs[0].behind.clone()));
        // The chat that took its place went too, for another.
        for (id, back, ahead) in [("a", "b", "e"), ("b", "e", "a")] {
            let mut shown = led(cx);
            let (before, after) = goes(id, &mut shown);
            shown.does(|nav, cx| nav.replace(&chat("c"), chat("e"), cx));
            shown.does(|nav, _| nav.take_back(&before, &after));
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
            shown.does(|nav, _| nav.take_back(&before, &after));
            assert_eq!(behind(&mut shown), (chat("b"), Some(chat("a"))), "{id}");
        }
        // Its reader went on to another chat from there, and back.
        let (before, after) = goes("a", &mut shown);
        shown.goes(chat("d"));
        shown.goes(Place::Now);
        shown.does(|nav, _| nav.take_back(&before, &after));
        assert_eq!(behind(&mut shown), (chat("d"), Some(chat("d"))));
        // And to the very one that took its place, which they opened themselves.
        let (before, after) = goes("d", &mut shown);
        assert_eq!(behind(&mut shown), (chat("c"), Some(chat("c"))));
        shown.goes(chat("c"));
        shown.goes(Place::Now);
        shown.does(|nav, _| nav.take_back(&before, &after));
        assert_eq!(behind(&mut shown), (chat("c"), Some(chat("c"))));
    }
}
