//! What the sidebar shows and remembers while the app runs: which list, and what is folded. A window built
//! again finds it as it was, and any screen moves it along by where it goes (`Nav`).
use super::{board::Board, groups::folder_id};
use crate::{
    format::{self, Millis},
    look::{
        self, HasLook as _,
        arranged::{List, Subs},
    },
    model::{HasModel, Model, Place, Row, WentToNew},
    workflows,
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

/// How many of the last sessions of History stand open by themselves.
const LATEST: usize = 2;
/// How long what the user does to a chat may take to show, as a reply they stop, whose agent has twenty
/// seconds to end: what becomes of its line later is not for that.
const ACTS: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The chats, and the screens.
    #[default]
    Agent,
    Workflow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scope {
    #[default]
    Active,
    History,
    Screens,
}

impl Scope {
    pub fn id(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::History => "history",
            Self::Screens => "screens",
        }
    }
}

#[derive(Default)]
pub struct Lists {
    mode: Mode,
    scope: Scope,
    /// The groups folded away, by tab, section and folder (`active/pc/…`), and the older sessions of
    /// History that were opened.
    folded: HashSet<SharedString>,
    opened: HashSet<SharedString>,
    /// The chat shown last, whose place in the lists was shown with it, and whether it was in
    /// History when last looked at. A sub-agent of it that showed on its page.
    shown: Option<SharedString>,
    shown_away: bool,
    shown_agent: Option<SharedString>,
    /// The next chat opens with the lists left as they are.
    keeps: bool,
    /// What the user did something to and when, until it left its place for that: a chat, a draft or a run
    /// by its id, and what works under a chat's row by the key that is folded by (`under_key`). The list
    /// closes up after it, where what leaves by itself leaves its room (list/keeping.rs).
    acted_on: HashMap<SharedString, Instant>,
    /// What they folded or unfolded since the list was last laid out, by the key it is folded by.
    folds: HashSet<SharedString>,
    board: Rc<RefCell<Board>>,
    /// The board was looked at since anything it is of changed: for which day, and whether the chats
    /// agents started lie under theirs. It is of every chat, and most frames draw another part of
    /// the window.
    looked: Option<(Millis, bool)>,
}

struct Shared(Entity<Lists>);

impl Global for Shared {}

/// The sidebar's lists, whichever window shows them.
pub fn lists(cx: &mut App) -> Entity<Lists> {
    if let Some(Shared(lists)) = cx.try_global::<Shared>() {
        return lists.clone();
    }
    let lists = cx.new(|cx| {
        let Model {
            nav,
            next,
            workspace,
            ..
        } = cx.model().clone();
        cx.observe(&nav, |lists: &mut Lists, _, cx| lists.follow(cx))
            .detach();
        cx.subscribe(&next, |lists: &mut Lists, _, went: &WentToNew, cx| {
            lists.follow_new(went, cx);
        })
        .detach();
        cx.observe(&next, |lists: &mut Lists, _, cx| lists.follow_draft(cx))
            .detach();
        cx.observe(&workspace, |lists: &mut Lists, _, cx| lists.follow_back(cx))
            .detach();
        let Model {
            clock,
            flows,
            reservations,
            ..
        } = cx.model().clone();
        looks_with(&workspace, cx);
        looks_with(&next, cx);
        looks_with(&clock, cx);
        looks_with(&flows, cx);
        looks_with(&reservations, cx);
        let mut lists = Lists::default();
        lists.follow(cx);
        lists
    });
    cx.set_global(Shared(lists.clone()));
    lists
}

/// What the lists hold, for what is drawn now.
pub(super) fn board(cx: &mut App) -> Rc<RefCell<Board>> {
    lists(cx).update(cx, |lists, cx| lists.drawn(cx))
}

/// Has the board looked at anew once `of` changes.
fn looks_with<T: 'static>(of: &Entity<T>, cx: &mut Context<Lists>) {
    cx.observe(of, |lists, _, _| lists.look_again()).detach();
}

/// The key a section of a tab is folded by, and a folder of it.
pub fn section_key(scope: Scope, section: &str) -> SharedString {
    format!("{}/{section}", scope.id()).into()
}

pub fn folder_key(section: &str, folder: &str) -> SharedString {
    format!("{section}/{folder}").into()
}

/// The key that what lies under the row of the chat `id` is folded by.
pub fn under_key(id: &str) -> SharedString {
    format!("under/{id}").into()
}

impl Lists {
    /// What the lists hold now, whatever changed a moment ago: for what is done, not for what is drawn.
    pub fn board(&mut self, cx: &App) -> Rc<RefCell<Board>> {
        self.board.borrow_mut().look(cx);
        self.board.clone()
    }

    /// What is drawn next looks at the board anew, in the same frame too.
    pub fn look_again(&mut self) {
        self.looked = None;
    }

    /// As `board`, for what is drawn: it is looked at anew only once something it is of changed.
    pub fn drawn(&mut self, cx: &mut Context<Self>) -> Rc<RefCell<Board>> {
        let today = format::start_of_day(cx.now());
        let looks = (today, look::settings(cx).subchats != "off");
        if self.looked.replace(looks) != Some(looks) {
            self.board.borrow_mut().look(cx);
        }
        self.board.clone()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn show(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            cx.notify();
        }
    }

    pub fn is_folded(&self, key: &str) -> bool {
        self.folded.contains(key)
    }

    /// Whether the session or day `key` of History is folded away, which stands `at` there: those before
    /// the last ones are until their reader opens them.
    pub fn is_away(&self, key: &str, at: usize) -> bool {
        match at < LATEST {
            true => self.folded.contains(key),
            false => !self.opened.contains(key),
        }
    }

    /// Folds what `is_away` tells of, or opens it.
    pub fn fold_day(
        &mut self,
        key: &SharedString,
        at: usize,
        folded: bool,
        cx: &mut Context<Self>,
    ) {
        if folded {
            self.opened.remove(key);
        } else {
            self.opened.insert(key.clone());
        }
        if at < LATEST {
            return self.fold(key, folded, cx);
        }
        self.folds.insert(key.clone());
        cx.notify();
    }

    /// The list that stands at the side, as the window's row of lists names it.
    pub fn list(&self) -> List {
        match (self.mode, self.scope) {
            (Mode::Workflow, _) => List::Flows,
            (_, Scope::Active) => List::Chats,
            (_, Scope::History) => List::History,
            (_, Scope::Screens) => List::Screens,
        }
    }

    /// Shows another list, wherever the window is.
    pub fn show_list(&mut self, list: List, cx: &mut Context<Self>) {
        let (mode, scope) = match list {
            List::Flows => (Mode::Workflow, self.scope),
            List::Chats => (Mode::Agent, Scope::Active),
            List::History => (Mode::Agent, Scope::History),
            List::Screens => (Mode::Agent, Scope::Screens),
        };
        if (self.mode, self.scope) != (mode, scope) {
            (self.mode, self.scope) = (mode, scope);
            cx.notify();
        }
    }

    pub fn fold(&mut self, key: &SharedString, folded: bool, cx: &mut Context<Self>) {
        let changed = if folded {
            self.folded.insert(key.clone())
        } else {
            self.folded.remove(key)
        };
        if changed {
            self.folds.insert(key.clone());
            cx.notify();
        }
    }

    /// What was folded or unfolded since this was last asked.
    pub fn take_folds(&mut self) -> HashSet<SharedString> {
        std::mem::take(&mut self.folds)
    }

    /// The user does something to these at `now`, for which they leave their places.
    fn acts_on(&mut self, ids: &[SharedString], now: Instant) {
        self.acted_on.retain(|_, at| now - *at < ACTS);
        let acts = ids.iter().map(|id| (id.clone(), now));
        self.acted_on.extend(acts);
    }

    /// Whether they did a moment ago to `id`, which is still in its place.
    pub fn is_acted_on(&self, id: &str, now: Instant) -> bool {
        let acted = self.acted_on.get(id);
        acted.is_some_and(|at| now - *at < ACTS)
    }

    /// What they did to `id` shows.
    pub fn act_shows(&mut self, id: &str) {
        self.acted_on.remove(id);
    }

    /// The next chat to open leaves the lists as they are, as one opened from a card atop Active or
    /// from a workflow does.
    pub fn keep(&mut self) {
        self.keeps = true;
    }

    /// The chat shown comes back to Active as a message is sent there, and its place shows then.
    fn follow_back(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.shown.clone() else {
            return;
        };
        let away = is_away(&chat, cx);
        if std::mem::replace(&mut self.shown_away, away) && !away && !workflows::owns(&chat, cx) {
            self.reveal(&chat, cx);
        }
    }

    /// Another new chat may take the place of the one shown, a workflow's that of an agent's, while the
    /// window stays at a new chat.
    fn follow_draft(&mut self, cx: &mut Context<Self>) {
        if *cx.model().nav.read(cx).place() == Place::NewChat {
            self.follow(cx);
        }
    }

    /// Takes in what the window shows now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let model = cx.model().clone();
        let place = model.nav.read(cx).place().clone();
        let mode_of = |workflow: bool| match workflow {
            true => Mode::Workflow,
            false => Mode::Agent,
        };
        let agent = match &place {
            Place::Agent { id, .. } => Some(id.clone()),
            _ => None,
        };
        let (mode, shown) = match place {
            Place::Workflow(_) => (Mode::Workflow, None),
            Place::Chat(id) | Place::Agent { chat: id, .. } => {
                (mode_of(workflows::of_chat(&id, cx).is_some()), Some(id))
            }
            Place::NewChat => match model.next.read(cx).scratch() {
                Some(draft) => (mode_of(draft.flow.is_some()), None),
                None => return,
            },
            _ => return,
        };
        let keeps = std::mem::take(&mut self.keeps);
        if self.shown != shown {
            self.shown = shown.clone();
            self.shown_away = shown.as_ref().is_some_and(|chat| is_away(chat, cx));
            match shown {
                Some(chat) if !keeps => self.reveal(&chat, cx),
                None if mode == Mode::Agent => self.show(Scope::Active, cx),
                _ => {}
            }
        }
        // A sub-agent lies under the row of its chat, which may be folded there.
        if self.shown_agent != agent {
            self.shown_agent = agent;
            let host = self.shown.as_ref().filter(|_| self.shown_agent.is_some());
            if let Some(key) = host.map(|chat| under_key(chat))
                && self.folded.remove(&key)
            {
                cx.notify();
            }
        }
        if self.mode != mode {
            self.mode = mode;
            cx.notify();
        }
    }

    /// Shows the chat's place in the lists: its tab, with what it stands under unfolded. One listed under
    /// another's row shows there.
    pub fn reveal(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let board = self.board(cx);
        let place = board.borrow().place_of(chat, cx);
        let Some(place) = place else { return };
        self.scope = place.scope;
        if let Some(host) = &place.host {
            self.folded.remove(&under_key(host));
        }
        if place.snoozed {
            // Wherever it was used last, it stands there.
            self.folded.remove("snoozed");
            return cx.notify();
        }
        // Where it is as folders are listed, as sessions are, and as everything is by state or in one list.
        let whole = folder_key("past", &place.of);
        let others = ["pinned", "all"];
        self.folded.retain(|key| {
            let own = [&place.section, &place.folder, &whole].contains(&key);
            !own && !others.contains(&key.as_ref()) && !key.starts_with("doing/")
        });
        if place.scope == Scope::History {
            self.opened.insert(place.section);
        }
        cx.notify();
    }

    /// A new chat shows among the chats in use, and one begun where its user chose in that folder of
    /// theirs.
    fn follow_new(&mut self, went: &WentToNew, cx: &mut Context<Self>) {
        self.follow(cx);
        if !went.flow {
            self.scope = Scope::Active;
        }
        if let Some((computer, location)) = &went.placed {
            let section = section_key(Scope::Active, computer);
            if let Some(location) = location {
                let folder = folder_key(&section, &folder_id(Some(location)));
                self.folded.remove(&folder);
            }
            self.folded.remove(&section);
        }
        cx.notify();
    }
}

#[cfg(test)]
impl Lists {
    /// Something the lists are of changed, whatever that is.
    pub fn changed(&mut self, cx: &mut Context<Self>) {
        self.look_again();
        cx.notify();
    }

    pub fn fold_silently(&mut self, key: &str) {
        self.folded.insert(key.to_owned().into());
    }

    pub fn show_silently(&mut self, scope: Scope) {
        self.scope = scope;
    }
}

/// Whether the sub-agents of the chat `chat` lie under its row, as its reader has the lists: not where it lies
/// under another's itself.
fn lists_agents(chat: &str, cx: &App) -> bool {
    let none = cx.try_global::<Shared>().is_some_and(|Shared(lists)| {
        let lists = lists.read(cx);
        let board = lists.board.borrow();
        let within = board.under.hosts.contains_key(chat) || board.compared.of(chat).is_some();
        lists.mode == Mode::Workflow || within || lists.is_folded(&under_key(chat))
    });
    cx.own().row.subs == Subs::All && !none
}

/// Whether the chat is in History.
fn is_away(chat: &str, cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    workspace.row(chat).is_some_and(|row| row.archived)
}

/// The user does something to these, for which they leave their places in the lists.
pub(super) fn acts_on(ids: &[SharedString], cx: &mut App) {
    let now = cx.background_executor().now();
    lists(cx).update(cx, |lists, _| lists.acts_on(ids, now));
}

/// Whether the window shows the sub-agent `id` of the chat `chat` on its page.
pub fn is_agent_open(chat: &str, id: &str, cx: &App) -> bool {
    let place = cx.model().nav.read(cx).place();
    matches!(place, Place::Agent { chat: of, id: own } if of == chat && own == id)
}

/// Whether the window shows the chat, also as the comparison whose row it is. A sub-agent of it has a row of its
/// own to be marked, unless its reader has none of them listed.
pub fn is_open(chat: &Row, cx: &App) -> bool {
    let Model { nav, workspace, .. } = cx.model();
    let open = match nav.read(cx).place() {
        Place::Chat(id) => id,
        Place::Agent { chat, .. } if !lists_agents(chat, cx) => chat,
        _ => return false,
    };
    if *open == chat.id {
        return true;
    }
    let comparisons = &workspace.read(cx).settings().comparisons;
    comparisons.iter().any(|comparison| {
        let mut runs = comparison.runs.iter();
        let leads = comparison
            .runs
            .first()
            .is_some_and(|run| run.conversation_id == chat.id);
        leads && runs.any(|run| run.conversation_id == *open)
    })
}
