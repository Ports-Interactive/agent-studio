//! Where the window is: the chat or page it shows, the tabs that are open above it, and what lies over
//! it. Any screen goes elsewhere through it, so none needs to know which other shows what.
use crate::look;
use gpui_kit::{AnyView, App, AppContext as _, Context, Entity, EventEmitter, SharedString};
use serde_json::{Value, json};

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
}

impl Place {
    /// Whether it shows a chat, saved or new, rather than a page.
    pub fn is_chat(&self) -> bool {
        matches!(self, Self::NewChat | Self::Chat(_))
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
            _ => return None,
        })
    }
}

/// A place that is open above the window's page.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: u64,
    pub place: Place,
    /// Whether it stays as another place is gone to. One that does not is looked into in passing: the
    /// next takes its place, until something is done there.
    pub keeps: bool,
}

/// How a place is gone to.
#[derive(Clone, Copy, Debug, Default)]
pub struct How {
    /// In a tab of its own, beside the one that is open.
    pub apart: bool,
    /// Its tab stays.
    pub keep: bool,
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

#[derive(Default)]
pub struct Nav {
    /// The places that are open, in their order, the one of them that shows, and how many there ever
    /// were.
    tabs: Vec<Tab>,
    tab: u64,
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
            nav.show_in_tab(&place, How::default());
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

    /// Shows `place` in its tab: the one it is open in, else the one that is looked into in passing,
    /// else one of its own after the one that shows.
    fn show_in_tab(&mut self, place: &Place, how: How) {
        let known = self.tabs.iter().position(|tab| tab.place == *place);
        let at = known.unwrap_or_else(|| {
            let now = self.tabs.iter().position(|tab| tab.id == self.tab);
            let passing = |at: &usize| !self.tabs[*at].keeps;
            let passes = now
                .filter(passing)
                .or_else(|| (0..self.tabs.len()).find(passing));
            match passes.filter(|_| !how.apart) {
                Some(at) => {
                    self.tabs[at].place = place.clone();
                    at
                }
                None => {
                    let at = now.map_or(self.tabs.len(), |at| at + 1);
                    self.made += 1;
                    let tab = Tab {
                        id: self.made,
                        place: place.clone(),
                        keeps: how.apart,
                    };
                    self.tabs.insert(at, tab);
                    at
                }
            }
        });
        self.tabs[at].keeps |= how.keep;
        self.tab = self.tabs[at].id;
    }

    /// Something was done in the place that shows, or it was asked to stay: its tab does.
    pub fn keep(&mut self, cx: &mut Context<Self>) {
        self.keep_tab(self.tab, cx);
    }

    /// The same in `place`, which its reader may have left meanwhile.
    pub fn keep_place(&mut self, place: &Place, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter().find(|tab| tab.place == *place) {
            self.keep_tab(tab.id, cx);
        }
    }

    pub fn keep_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id && !tab.keeps) {
            tab.keeps = true;
            cx.notify();
        }
    }

    /// Closes a tab. The one beside it shows where it did, and Now once none is open.
    pub fn close_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(at) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        self.tabs.remove(at);
        cx.notify();
        if self.tab != id {
            return;
        }
        let next = self.tabs.get(at.min(self.tabs.len().saturating_sub(1)));
        let next = next.map_or(Place::Now, |tab| tab.place.clone());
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
    /// one's, and stays.
    pub fn becomes(&mut self, place: Place, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == self.tab) {
            tab.keeps = true;
        }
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
        if self.tabs.len() != before {
            cx.notify();
        }
    }

    /// What this device keeps of the tabs, for the next start.
    pub fn write_tabs(&self) -> String {
        let tabs = self.tabs.iter().map(|tab| {
            json!({"place": tab.place.write(), "keeps": tab.keeps, "shows": tab.id == self.tab})
        });
        json!({"version": 1, "tabs": tabs.collect::<Vec<_>>()}).to_string()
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
        let mut shown = None;
        let mut tabs = Vec::new();
        for own in saved["tabs"].as_array()? {
            let Some(place) = Place::read(&own["place"]).filter(|place| there(place)) else {
                continue;
            };
            if own["shows"] == true {
                shown = Some(place.clone());
            }
            self.made += 1;
            tabs.push(Tab {
                id: self.made,
                place,
                keeps: own["keeps"] == true,
            });
        }
        if tabs.is_empty() {
            return None;
        }
        self.tab = tabs[0].id;
        self.tabs = tabs;
        cx.notify();
        shown
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    /// What can be seen of the window: the place, or the one before it that stands until then. What a
    /// place on screen shows is let go of by `Came`, and not as the window goes elsewhere.
    pub fn on_screen(&self) -> &Place {
        &self.on_screen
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

    pub fn go_as(&mut self, place: Place, how: How, cx: &mut Context<Self>) {
        let own = look::acts(cx).row == look::arranged::Row::Own && place != Place::NewChat;
        let how = How {
            apart: how.apart || own,
            ..how
        };
        let before = (
            self.tab,
            self.tabs.len(),
            self.tabs.iter().filter(|tab| tab.keeps).count(),
        );
        self.show_in_tab(&place, how);
        let now = (
            self.tab,
            self.tabs.len(),
            self.tabs.iter().filter(|tab| tab.keeps).count(),
        );
        if place == self.place {
            if before != now {
                cx.notify();
            }
            return;
        }
        if self.place.is_chat() {
            self.back = self.place.clone();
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

    /// Goes back to the last chat.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.go(self.back.clone(), cx);
    }

    /// Whether the window shows `place`, or goes back to it from the page it shows.
    pub fn leads_to(&self, place: &Place) -> bool {
        self.place == *place || (!self.place.is_chat() && self.back == *place)
    }

    /// `gone` is there no more, as a deleted chat: `by` is shown wherever it would be.
    pub fn replace(&mut self, gone: &Place, by: Place, cx: &mut Context<Self>) {
        if self.back == *gone {
            self.back = by.clone();
        }
        self.forget(|place| place == gone, cx);
        if self.place == *gone {
            // It is looked into, whatever was done in the one that is gone.
            if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == self.tab) {
                tab.keeps = false;
            }
            self.show_in_tab(&by, How::default());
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

    #[gpui_kit::test]
    fn a_place_is_looked_into_in_one_tab_until_something_is_done_in_it(cx: &mut TestAppContext) {
        let chat = |id: &str| Place::Chat(id.to_owned().into());
        let nav = cx.update(|cx| Nav::new(chat("a"), cx));
        let tabs = |cx: &mut TestAppContext| -> Vec<Place> {
            nav.read_with(cx, |nav, _| {
                nav.tabs().iter().map(|tab| tab.place.clone()).collect()
            })
        };
        nav.update(cx, |nav, cx| nav.go(chat("b"), cx));
        assert_eq!(tabs(cx), [chat("b")]);
        nav.update(cx, |nav, cx| nav.keep(cx));
        nav.update(cx, |nav, cx| nav.go(chat("c"), cx));
        nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
        assert_eq!(tabs(cx), [chat("b"), Place::Settings]);
        // One in a tab of its own stands beside the one that shows.
        nav.update(cx, |nav, cx| nav.go(chat("b"), cx));
        let apart = How {
            apart: true,
            ..How::default()
        };
        nav.update(cx, |nav, cx| nav.go_as(Place::NewChat, apart, cx));
        assert_eq!(tabs(cx), [chat("b"), Place::NewChat, Place::Settings]);
        // A new chat becomes the one its first message makes.
        nav.update(cx, |nav, cx| nav.becomes(chat("d"), cx));
        assert_eq!(tabs(cx), [chat("b"), chat("d"), Place::Settings]);
        let kept = nav.read_with(cx, |nav, _| nav.write_tabs());
        let ids: Vec<u64> =
            nav.read_with(cx, |nav, _| nav.tabs().iter().map(|tab| tab.id).collect());
        nav.update(cx, |nav, cx| nav.move_tab(ids[0], ids[1], cx));
        assert_eq!(tabs(cx), [chat("d"), chat("b"), Place::Settings]);
        // The one beside a tab that closes shows where it did, and Now once none is open.
        nav.update(cx, |nav, cx| nav.close_tab(ids[1], cx));
        assert_eq!(nav.read_with(cx, |nav, _| nav.place().clone()), chat("b"));
        for id in [ids[0], ids[2]] {
            nav.update(cx, |nav, cx| nav.close_tab(id, cx));
        }
        assert_eq!(tabs(cx), [Place::Now]);
        // The next start opens them again, but for those whose chat is gone.
        let next = cx.update(|cx| Nav::new(Place::NewChat, cx));
        let there = |place: &Place| *place != Place::Chat("b".into());
        let shown = next.update(cx, |nav, cx| nav.read_tabs(&kept, there, cx));
        assert_eq!(shown, Some(chat("d")));
        assert_eq!(next.read_with(cx, |nav, _| nav.tabs().len()), 2);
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
        nav.update(cx, |nav, cx| nav.back(cx));
        assert_eq!(place(cx), Place::NewChat);
    }
}
