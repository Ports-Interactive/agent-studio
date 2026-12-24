//! Where the window is: the chat or page it shows, and what lies over it. Any screen goes elsewhere
//! through it, so none needs to know which other shows what.
use gpui_kit::{AnyView, App, AppContext as _, Context, Entity, EventEmitter, SharedString};

/// What the window's main part shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Place {
    /// A chat, or a new one that has no message yet.
    #[default]
    NewChat,
    Chat(SharedString),
    Connections,
    Settings,
    Costs,
    /// A workflow or a run of one, by the store's id.
    Workflow(SharedString),
    /// A screen, on the computer that keeps it.
    Screen {
        environment: SharedString,
        id: SharedString,
    },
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
    place: Place,
    /// What can be seen: until what the place shows was read, the one before it (`shell/shown.rs`).
    on_screen: Place,
    /// Where a page's own button leads back to.
    back: Place,
    over: Vec<Over>,
    /// What the window tells the user atop its main part, until they put it away.
    notice: Option<SharedString>,
    /// The connection Connections brings into view.
    pub highlighted: Option<SharedString>,
    /// How often it went somewhere, and what the place it went to last still waits for.
    went: u64,
    awaited: usize,
}

/// Something the place that is gone to asked for and shows from the first (`Nav::awaits_first`).
pub struct Awaited(u64);

impl Nav {
    pub fn new(place: Place, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            on_screen: place.clone(),
            place,
            ..Self::default()
        })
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
        matches!(self.place, Place::NewChat | Place::Chat(_))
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
        if place == self.place {
            return;
        }
        let chat = |place: &Place| matches!(place, Place::NewChat | Place::Chat(_));
        if chat(&self.place) {
            self.back = self.place.clone();
        }
        self.place = place;
        self.went += 1;
        self.awaited = 0;
        cx.notify();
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
        let page = !matches!(self.place, Place::NewChat | Place::Chat(_));
        self.place == *place || (page && self.back == *place)
    }

    /// `gone` is there no more, as a deleted chat: `by` is shown wherever it would be.
    pub fn replace(&mut self, gone: &Place, by: Place, cx: &mut Context<Self>) {
        if self.back == *gone {
            self.back = by.clone();
        }
        if self.place == *gone {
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
    fn a_page_leads_back_to_the_chat(cx: &mut TestAppContext) {
        let nav = cx.update(|cx| Nav::new(Place::Chat("a".into()), cx));
        let place = |cx: &mut TestAppContext| nav.read_with(cx, |nav, _| nav.place().clone());
        nav.update(cx, |nav, cx| nav.toggle(Place::Settings, cx));
        nav.update(cx, |nav, cx| nav.toggle(Place::Costs, cx));
        assert_eq!(place(cx), Place::Costs);
        nav.update(cx, |nav, cx| nav.toggle(Place::Costs, cx));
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
