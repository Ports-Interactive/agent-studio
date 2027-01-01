//! A screen as the window shows it (`ScreenPage` of the design's page): read from the computer that
//! keeps it, its page under its head. It loads anew for each revision a chat saves, and as its reader
//! asks. bridge.rs answers what its page asks for, head.rs draws it.
use super::{
    calls::{self, Detail, Job, JobState, Listed},
    shelves::{Shelves, computer_of, host_of, is_online},
};
use crate::{
    model::{Awaited, HasModel, Place},
    web::{Content, Named, Source, WebPage},
};
use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, Global, SharedString, Subscription, Window,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

/// The screens this window opened. Each stays open, shown or not, so its page keeps what it showed and
/// goes on with what it does while a chat, another screen or a page is shown.
#[derive(Default)]
struct Open(HashMap<(SharedString, SharedString), Entity<ScreenPage>>);

impl Global for Open {}

/// The screen `id` of `environment`, as it was left if it was open before.
pub fn page(environment: SharedString, id: SharedString, _: &mut Window, cx: &mut App) -> AnyView {
    let shelves = Shelves::of(cx);
    // One a card names may be of a computer whose list was never read.
    if shelves.read(cx).listed(&id).is_none()
        && let Some(host) = host_of(&environment, cx)
    {
        shelves.update(cx, |shelves, cx| shelves.refresh(&[host], false, cx));
    }
    let key = (environment.clone(), id.clone());
    if let Some(open) = cx.default_global::<Open>().0.get(&key) {
        return open.clone().into();
    }
    let page = ScreenPage::new(environment, id, cx);
    // The place before stands until it is read, for a moment at most.
    let nav = cx.model().nav.clone();
    page.update(cx, |page, cx| {
        page.awaited = page
            .loading
            .then(|| nav.update(cx, |nav, _| nav.awaits_first()));
    });
    let open = cx.default_global::<Open>();
    open.0.insert(key, page.clone());
    page.into()
}

/// The screen `id` as it was last told of: by its computer's list, or as it was opened where that has
/// not told yet.
pub(super) fn listed(id: &str, cx: &App) -> Option<Listed> {
    let known = Shelves::get(cx).and_then(|shelves| shelves.read(cx).listed(id).cloned());
    known.or_else(|| {
        let mut open = cx.try_global::<Open>()?.0.iter();
        let (_, page) = open.find(|((_, own), _)| own == id)?;
        let detail = page.read(cx).detail.as_ref()?;
        Some(detail.listed.clone())
    })
}

/// Closes the screen `id`, which is deleted, and shows Now in its place.
pub(super) fn close(environment: &SharedString, id: &SharedString, cx: &mut App) {
    let key = (environment.clone(), id.clone());
    if let Some(page) = cx.default_global::<Open>().0.remove(&key) {
        page.update(cx, |page, cx| page.shut(cx));
    }
    let gone = Place::Screen {
        environment: environment.clone(),
        id: id.clone(),
    };
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.replace(&gone, Place::Now, cx));
}

/// Closes every screen, as another workspace takes this one's place.
pub(super) fn close_all(cx: &mut App) {
    cx.default_global::<Open>().0.clear();
    let nav = cx.model().nav.clone();
    let shown = nav.read(cx).place().clone();
    if matches!(shown, Place::Screen { .. }) {
        nav.update(cx, |nav, cx| nav.replace(&shown, Place::NewChat, cx));
    }
}

/// What a screen keeps with `studio.save`.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Values {
    pub values: Map<String, Value>,
}

pub struct ScreenPage {
    pub(super) environment: SharedString,
    pub(super) id: SharedString,
    /// The screen as its computer last answered it.
    pub(super) detail: Option<Rc<Detail>>,
    values: Map<String, Value>,
    pub(super) loading: bool,
    /// The window goes to it once it is read.
    awaited: Option<Awaited>,
    pub(super) error: Option<SharedString>,
    /// Its page: another one for each revision, and each time it is loaded again.
    pub(super) web: Option<Entity<WebPage>>,
    hears: Option<Subscription>,
    /// What the calls of its page wait for now, each by a number of its own.
    pub(super) waits: Vec<(u64, SharedString)>,
    pub(super) calls: u64,
    /// The jobs its page and their menu know of.
    jobs: BTreeMap<SharedString, JobState>,
    /// They are being listed.
    asks_jobs: bool,
    /// Whether its computer could be reached, and the revision listed there, as it last looked.
    seen: (bool, u64),
}

impl ScreenPage {
    fn new(environment: SharedString, id: SharedString, cx: &mut App) -> Entity<Self> {
        let shelves = Shelves::of(cx);
        let model = cx.model().clone();
        cx.new(|cx: &mut Context<Self>| {
            cx.observe(&shelves, |page, _, cx| page.look_again(cx))
                .detach();
            cx.observe(&model.accounts, |page, _, cx| page.look_again(cx))
                .detach();
            let mut page = Self {
                environment,
                id,
                detail: None,
                values: Map::new(),
                loading: false,
                awaited: None,
                error: None,
                web: None,
                hears: None,
                waits: Vec::new(),
                calls: 0,
                jobs: BTreeMap::new(),
                asks_jobs: false,
                seen: (false, 0),
            };
            page.look_again(cx);
            page
        })
    }

    pub(super) fn is_online(&self, cx: &App) -> bool {
        is_online(&self.environment, cx)
    }

    /// Whether the window shows it now.
    pub(super) fn is_shown(&self, cx: &App) -> bool {
        let place = cx.model().nav.read(cx).place();
        matches!(place, Place::Screen { environment, id }
            if *environment == self.environment && *id == self.id)
    }

    /// The screen as it was last told of: by its computer's list, or by its own answer where that has
    /// not told.
    pub(super) fn listed(&self, cx: &App) -> Option<Listed> {
        let known = Shelves::get(cx).and_then(|own| own.read(cx).listed(&self.id).cloned());
        known.or_else(|| self.detail.as_ref().map(|detail| detail.listed.clone()))
    }

    pub(super) fn title(&self, cx: &App) -> SharedString {
        let listed = self.listed(cx);
        listed.map_or("Screen".into(), |listed| listed.title)
    }

    /// The name of the computer that keeps it.
    pub(super) fn computer(&self, cx: &App) -> SharedString {
        let computer = computer_of(&self.environment, cx);
        computer.map_or("Its computer".into(), |computer| computer.name)
    }

    pub(super) fn running(&self) -> usize {
        let jobs = self.jobs.values();
        jobs.filter(|state| **state == JobState::Running).count()
    }

    /// How many jobs its computer keeps for it.
    pub(super) fn kept_jobs(&self) -> usize {
        self.jobs.len()
    }

    /// Opens it once its computer can be reached, and again when a chat saved a newer revision.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        let shelves = Shelves::of(cx);
        let listed = shelves.read(cx).listed(&self.id);
        let revision = listed.map_or(0, |listed| listed.revision);
        let runs = listed.map(|listed| listed.running);
        let seen = (self.is_online(cx), revision);
        if seen == self.seen {
            // Something runs for it that another device began, or no longer does.
            let news = runs.is_some_and(|runs| runs != self.running());
            if news && self.detail.is_some() && !self.loading && !self.asks_jobs {
                self.list_jobs(cx);
            }
            return;
        }
        self.seen = seen;
        let own = self.detail.as_ref();
        let old = own.is_none_or(|own| own.listed.revision < revision);
        if seen.0 && old {
            self.load(false, cx);
        }
        cx.notify();
    }

    /// Reads it with what it keeps, and shows its page if that is another revision than the one shown,
    /// or `anew` as its reader asked.
    pub(super) fn load(&mut self, anew: bool, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        (self.loading, self.error) = (true, None);
        let read = json!({ "op": "read", "id": self.id });
        let load = json!({ "op": "load", "id": self.id });
        let read = calls::ask::<Detail>(&self.environment, read, cx);
        let load = calls::ask::<Values>(&self.environment, load, cx);
        cx.spawn(async move |page, cx| {
            let answer = futures::try_join!(read, load);
            let _ = page.update(cx, |page, cx| page.loaded(answer, anew, cx));
        })
        .detach();
        cx.notify();
    }

    fn loaded(
        &mut self,
        answer: Result<(Detail, Values), String>,
        anew: bool,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        let mut renewed = false;
        match answer {
            Ok((detail, kept)) => {
                let own = self.detail.as_ref();
                renewed = own.is_none_or(|own| own.listed.revision != detail.listed.revision);
                self.values = kept.values;
                let listed = detail.listed.clone();
                self.seen.1 = listed.revision;
                self.detail = Some(Rc::new(detail));
                let shelves = Shelves::of(cx);
                shelves.update(cx, |shelves, cx| shelves.note(listed, cx));
            }
            Err(error) => self.error = Some(error.into()),
        }
        if renewed || anew {
            self.open_page(cx);
        }
        if let Some(awaited) = self.awaited.take() {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.arrived(awaited, cx));
        }
        if self.error.is_none() {
            self.list_jobs(cx);
        }
        cx.notify();
    }

    /// Shows its page from the start.
    fn open_page(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = self.detail.clone() else {
            return;
        };
        let content = Content::Screen {
            source: detail.html.clone(),
            screen: Named {
                id: detail.listed.id.to_string(),
                title: detail.listed.title.to_string(),
            },
            values: self.values.clone().into(),
            shell: self.shell(cx).into(),
        };
        let web = WebPage::new(Source::App(content), cx);
        self.hears = Some(cx.subscribe(&web, Self::hear));
        self.web = Some(web);
        self.waits.clear();
    }

    /// The shell a command its page passes runs in unless it names one: bash outside Windows.
    fn shell(&self, cx: &App) -> &'static str {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let place = fleet.environment(&self.environment);
        let windows = |own: &crate::model::settings::Environment| {
            own.platform == "windows" && own.distribution.is_none()
        };
        match place.is_none_or(windows) {
            true => "powershell",
            false => "bash",
        }
    }

    /// Notes a value its page saved, which it finds where it was when it loads again by itself.
    pub(super) fn keep(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        match value {
            Value::Null => self.values.remove(key),
            value => self.values.insert(key.to_owned(), value),
        };
        if let Some(web) = &self.web {
            let values = self.values.clone();
            web.update(cx, |web, _| web.keep_values(values.into()));
        }
    }

    /// Learns of the jobs that went on while no page showed them.
    fn list_jobs(&mut self, cx: &mut Context<Self>) {
        let asked = json!({ "op": "jobs", "id": self.id });
        let asked = calls::ask::<Listing>(&self.environment, asked, cx);
        self.asks_jobs = true;
        cx.spawn(async move |page, cx| {
            let answer = asked.await;
            let _ = page.update(cx, |page, cx| {
                page.asks_jobs = false;
                if let Ok(listing) = answer {
                    page.note_jobs(&listing.jobs, true, cx);
                }
            });
        })
        .detach();
    }

    /// Notes how `jobs` stand: all there are, or some of them.
    pub(super) fn note_jobs(&mut self, jobs: &[Job], all: bool, cx: &mut Context<Self>) {
        if all {
            self.jobs.clear();
        }
        let states = jobs.iter().map(|job| (job.id.clone(), job.state));
        self.jobs.extend(states);
        self.tell_running(cx);
    }

    pub(super) fn forget_job(&mut self, id: &str, cx: &mut Context<Self>) {
        self.jobs.remove(id);
        self.tell_running(cx);
    }

    /// The sidebar's row says that something runs for it, as its bar does.
    fn tell_running(&mut self, cx: &mut Context<Self>) {
        let (id, running) = (self.id.clone(), self.running());
        let shelves = Shelves::of(cx);
        shelves.update(cx, |shelves, cx| shelves.note_running(&id, running, cx));
        cx.notify();
    }

    /// It is gone: its page ends, whatever still holds it.
    fn shut(&mut self, cx: &mut Context<Self>) {
        (self.web, self.hears) = (None, None);
        cx.notify();
    }
}

/// A screen's jobs, the newest first.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Listing {
    pub jobs: Vec<Job>,
}
