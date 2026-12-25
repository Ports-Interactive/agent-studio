//! What the sidebar shows and remembers while the app runs: its mode, its tab, what is searched for,
//! what is folded, and where each mode was left. A window built again finds it as it was, and any
//! screen moves it along by where it goes (`Nav`).
use super::{board::Board, groups::folder_id};
use crate::{
    format::{self, Millis},
    look::{self, arranged::List},
    model::{HasModel, Model, Place, Row, WentToNew},
    workflows,
};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, SharedString};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

/// How many of the last sessions of History stand open by themselves.
const LATEST: usize = 2;
/// How long what the user does to a chat may take to show, as a deletion that is saved first: what
/// becomes of its line later is not for that.
const ACTS: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The chats, and the screens.
    #[default]
    Agent,
    Workflow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Active,
    History,
    Screens,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Active, Self::History, Self::Screens];

    pub fn id(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::History => "history",
            Self::Screens => "screens",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::History => "History",
            Self::Screens => "Screens",
        }
    }
}

/// Where a mode was left.
#[derive(Clone, Debug, PartialEq)]
enum Left {
    Chat(SharedString),
    Draft(SharedString),
    Workflow(SharedString),
}

/// The mode follows what is shown, so the keyboard may have to follow it to its tab.
pub struct ModeChanged;

impl EventEmitter<ModeChanged> for Lists {}

#[derive(Default)]
pub struct Lists {
    mode: Mode,
    scope: Scope,
    search: SharedString,
    /// The groups folded away, by tab, section and folder (`active/pc/…`), and the older sessions of
    /// History that were opened.
    folded: HashSet<SharedString>,
    opened: HashSet<SharedString>,
    /// Rows whose sub-chats are folded away, by `chat:`, `run:` or `workflow:` and the row's id.
    under: HashSet<SharedString>,
    agent: Option<Left>,
    workflow: Option<Left>,
    /// The chat shown last, whose place in the lists was shown with it, and whether it was in
    /// History when last looked at.
    shown: Option<SharedString>,
    shown_away: bool,
    /// The next chat opens with the lists left as they are.
    keeps: bool,
    /// What the user did something to, by its chat's or its draft's id, and when, until it left its place
    /// for that: the list closes up after it, where what leaves by itself leaves its room
    /// (list/keeping.rs).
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

impl Lists {
    /// What the lists hold now.
    pub fn board(&mut self, cx: &App) -> Rc<RefCell<Board>> {
        self.board.borrow_mut().look(&self.search, cx);
        self.board.clone()
    }

    /// What is drawn next looks at the board anew, in the same frame too.
    pub fn look_again(&mut self) {
        self.looked = None;
    }

    /// As `board`, for what is drawn: it is looked at anew only once something it is of changed.
    pub fn drawn(&mut self, cx: &mut Context<Self>) -> Rc<RefCell<Board>> {
        let today = format::start_of_day(cx.model().clock.read(cx).now());
        let looks = (today, look::settings(cx).subchats != "off");
        if self.looked.replace(looks) != Some(looks) {
            self.board.borrow_mut().look(&self.search, cx);
        }
        self.board.clone()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn search(&self) -> &SharedString {
        &self.search
    }

    pub fn searches(&self) -> bool {
        !self.search.is_empty()
    }

    pub fn show(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            cx.notify();
        }
    }

    pub fn search_for(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if self.search != text {
            self.search = text;
            self.look_again();
            cx.notify();
        }
    }

    pub fn is_folded(&self, key: &str) -> bool {
        self.folded.contains(key)
    }

    /// Whether the session or day `key` of History is folded away, which stands `at` there: those before
    /// the last ones are until their reader opens them, but for what a search finds in them.
    pub fn is_away(&self, key: &str, at: usize) -> bool {
        match at < LATEST || self.searches() {
            true => self.folded.contains(key),
            false => !self.opened.contains(key),
        }
    }

    /// Folds what `is_away` tells of, or opens it.
    pub fn fold_day(&mut self, key: &SharedString, at: usize, folded: bool, cx: &mut Context<Self>) {
        if folded {
            self.opened.remove(key);
        } else {
            self.opened.insert(key.clone());
        }
        if at < LATEST || self.searches() {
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
            self.search = SharedString::default();
            self.look_again();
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

    /// Whether the reader folded the sub-chats of a row away.
    pub fn folds_under(&self, key: &str) -> bool {
        self.under.contains(key)
    }

    pub fn fold_under(&mut self, key: &SharedString, folded: bool, cx: &mut Context<Self>) {
        if folded {
            self.under.insert(key.clone());
        } else {
            self.under.remove(key);
        }
        self.folds.insert(key.clone());
        cx.notify();
    }

    /// What was folded or unfolded since this was last asked.
    pub fn take_folds(&mut self) -> HashSet<SharedString> {
        std::mem::take(&mut self.folds)
    }

    /// The user does something to these chats or drafts at `now`, for which they leave their places.
    fn acts_on(&mut self, ids: &[SharedString], now: Instant) {
        self.acted_on.retain(|_, at| now - *at < ACTS);
        let acts = ids.iter().map(|id| (id.clone(), now));
        self.acted_on.extend(acts);
    }

    /// Whether they did a moment ago to what the line `key` is of, which is still in its place.
    pub fn is_acted_on(&self, key: &str, now: Instant) -> bool {
        let acted = key
            .split_once(':')
            .and_then(|(_, id)| self.acted_on.get(id));
        acted.is_some_and(|at| now - *at < ACTS)
    }

    /// What they did to what the line `key` is of shows.
    pub fn act_shows(&mut self, key: &str) {
        if let Some((_, id)) = key.split_once(':') {
            self.acted_on.remove(id);
        }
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
        let (mode, left) = match place {
            Place::Workflow(id) => (Mode::Workflow, Left::Workflow(id)),
            Place::Chat(id) => {
                let workflow = workflows::of_chat(&id, cx).is_some();
                let mode = if workflow {
                    Mode::Workflow
                } else {
                    Mode::Agent
                };
                (mode, Left::Chat(id))
            }
            Place::NewChat => {
                let Some(draft) = model.next.read(cx).scratch() else {
                    return;
                };
                let mode = if draft.flow.is_some() {
                    Mode::Workflow
                } else {
                    Mode::Agent
                };
                (mode, Left::Draft(draft.id.clone()))
            }
            _ => return,
        };
        let shown = match &left {
            Left::Chat(id) => Some(id.clone()),
            _ => None,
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
        match mode {
            Mode::Agent => self.agent = Some(left),
            Mode::Workflow => self.workflow = Some(left),
        }
        if self.mode != mode {
            self.mode = mode;
            cx.emit(ModeChanged);
            cx.notify();
        }
    }

    /// Shows the chat's place in the lists: its tab, with its section and folder unfolded. One listed
    /// under another's row shows there.
    pub fn reveal(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let board = self.board(cx);
        let place = board.borrow().place_of(chat, cx);
        let Some(place) = place else { return };
        if let Some(host) = &place.host {
            self.under.remove(format!("chat:{host}").as_str());
        }
        self.scope = place.scope;
        self.folded.remove(&place.section);
        self.folded.remove(&place.folder);
        cx.notify();
    }

    /// A new chat shows among the chats in use, and one begun where its user chose in that folder of
    /// theirs, whatever was searched for.
    fn follow_new(&mut self, went: &WentToNew, cx: &mut Context<Self>) {
        self.follow(cx);
        if !went.flow {
            self.scope = Scope::Active;
        }
        if let Some((computer, location)) = &went.placed {
            self.search = SharedString::default();
            let section = section_key(Scope::Active, computer);
            if let Some(location) = location {
                let folder = folder_key(&section, &folder_id(Some(location)));
                self.folded.remove(&folder);
            }
            self.folded.remove(&section);
        }
        cx.notify();
    }

    /// Where `mode` was left, while it is still there and still of that mode.
    fn left(&self, mode: Mode, cx: &App) -> Option<Left> {
        let left = match mode {
            Mode::Agent => self.agent.clone(),
            Mode::Workflow => self.workflow.clone(),
        }?;
        let model = cx.model();
        let of_workflow = mode == Mode::Workflow;
        let stands = match &left {
            Left::Workflow(id) => {
                let known = |listed: &workflows::Listed| listed.id == *id;
                workflows::listed(cx).iter().any(known) || workflows::running(cx).iter().any(known)
            }
            Left::Draft(id) => {
                let mut drafts = model.next.read(cx).scratches().iter();
                drafts.any(|draft| draft.id == *id && draft.flow.is_some() == of_workflow)
            }
            Left::Chat(id) => {
                model.workspace.read(cx).row(id).is_some()
                    && workflows::of_chat(id, cx).is_some() == of_workflow
            }
        };
        stands.then_some(left)
    }
}

#[cfg(test)]
impl Lists {
    pub fn fold_silently(&mut self, key: &str) {
        self.folded.insert(key.to_owned().into());
    }

    pub fn fold_under_silently(&mut self, key: &str) {
        self.under.insert(key.to_owned().into());
    }

    pub fn show_silently(&mut self, scope: Scope) {
        self.scope = scope;
    }

    pub fn search_silently(&mut self, text: &str) {
        self.search = text.to_owned().into();
    }
}

/// Whether the chat is in History.
fn is_away(chat: &str, cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    workspace.row(chat).is_some_and(|row| row.archived)
}

/// Goes to what `mode` showed last, else to a new chat or a new workflow's.
pub fn switch_mode(mode: Mode, cx: &mut App) {
    let model = cx.model().clone();
    let lists = lists(cx);
    let shows_chat = matches!(
        model.nav.read(cx).place(),
        Place::NewChat | Place::Chat(_) | Place::Workflow(_)
    );
    if lists.read(cx).mode == mode && shows_chat {
        return;
    }
    match lists.read(cx).left(mode, cx) {
        Some(Left::Chat(id)) => {
            let nav = model.nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Chat(id), cx));
        }
        Some(Left::Workflow(id)) => {
            let nav = model.nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Workflow(id), cx));
        }
        Some(Left::Draft(id)) => {
            let next = model.next.clone();
            next.update(cx, |next, cx| next.open(&id, cx));
        }
        None if mode == Mode::Agent => {
            crate::composer::new_chat(crate::model::Start::default(), cx);
        }
        None => workflows::new_chat(cx),
    }
    // A place of the other mode may have been left by going to a page meanwhile.
    lists.update(cx, |lists, cx| lists.follow(cx));
}

/// The user does something to these chats or drafts, for which they leave their places in the lists.
pub(super) fn acts_on(ids: &[SharedString], cx: &mut App) {
    let now = cx.background_executor().now();
    lists(cx).update(cx, |lists, _| lists.acts_on(ids, now));
}

/// Whether the window shows the chat, also as the comparison whose row it is.
pub fn is_open(chat: &Row, cx: &App) -> bool {
    let Model { nav, workspace, .. } = cx.model();
    let Some(open) = nav.read(cx).chat() else {
        return false;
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
