//! Every account in one table, by agent: how much of its limits it used beside even use of them, when
//! they start again, and whether new chats may take it. A press on one tells more of it.
use super::{column_in, shows, while_shown, wide_in};
use crate::{
    composer,
    connections::{self, Standing},
    format::{self, Look, Millis},
    kit::{
        self, Child, Choice, El, Tone, dot, el, icon, meter, pick, print, slides_but_for, soft,
        tabs,
    },
    look::HasLook,
    model::{
        HasModel, Provider,
        accounts::{LimitWindow, UsageKey},
        settings::ComputerView,
    },
    settings, sidebar,
    ui::{account_color, made_of},
    usage::{
        controls::{self, Whose},
        credits,
        limits::{account_limits, percentage, reset_time},
        pace::{self, Pace, State},
        pool,
        readings::{self, Stands},
        shown::Limit,
        state,
    },
    workflows,
};
use gpui_kit::{App, Context, EntityId, IntoElement, Render, SharedString, Task, Window};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

/// How often the accounts are read while they show.
const AGAIN: Duration = Duration::from_secs(60);
/// How many of its chats an account names.
const CHATS: usize = 3;
const EVERYWHERE: &str = "all";

/// A limit the table has a column for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Week,
    Fable,
    FiveHour,
    Month,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Week => "Weekly",
            Self::Fable => "Fable weekly",
            Self::FiveHour => "5-hour",
            Self::Month => "30-day",
        }
    }

    fn of(window: &LimitWindow, provider: Provider) -> Option<Self> {
        let scope = window.model.as_deref().filter(|model| !model.is_empty());
        let minutes = window.window_minutes?;
        match scope {
            Some(model) if model.eq_ignore_ascii_case("fable") => {
                return (minutes == 10_080.).then_some(Self::Fable);
            }
            // Codex names the model every limit of its is read for.
            Some(_) if provider != Provider::Codex => return None,
            _ => {}
        }
        match minutes {
            300. => Some(Self::FiveHour),
            10_080. => Some(Self::Week),
            minutes if minutes >= 28. * 1440. => Some(Self::Month),
            _ => None,
        }
    }
}

/// What a limit is called: as its column is, or as its CLI has it.
fn named(window: &LimitWindow, provider: Provider) -> SharedString {
    let kind = Kind::of(window, provider);
    kind.map_or_else(|| window.label.clone(), |kind| kind.name().into())
}

/// An account as the table and the bars of Now have it.
pub(super) struct Row {
    account: SharedString,
    name: SharedString,
    color: gpui_kit::Hsla,
    provider: Provider,
    /// The computers it is connected on, by their short names.
    on: Vec<SharedString>,
    /// Its connections on the computers that show, the one its reading is of first.
    connections: Vec<SharedString>,
    stands: Stands,
    limits: Vec<Limit>,
}

impl Row {
    fn limit(&self, kind: Kind) -> Option<&Limit> {
        let mut own = self.limits.iter();
        own.find(|limit| Kind::of(&limit.window, self.provider) == Some(kind))
    }

    /// The limit that would stop it first.
    fn tightest(&self) -> Option<&Limit> {
        let used = |limit: &Limit| limit.used().unwrap_or(-1.);
        let own = self.limits.iter().filter(|limit| limit.used().is_some());
        own.max_by(|one, other| used(one).total_cmp(&used(other)))
    }
}

/// How a limit stands, as the bars are colored.
fn tone(pace: &Pace) -> Tone {
    match pace.tone() {
        pace::Tone::Good => Tone::Good,
        pace::Tone::Steady => Tone::Even,
        pace::Tone::Watch => Tone::Warn,
        pace::Tone::Danger => Tone::Bad,
        pace::Tone::Muted => Tone::Plain,
    }
}

/// A moment in a few letters: its time today, its weekday too within the week, else its day.
pub fn at(at: Millis, now: Millis) -> String {
    let clock = format::time(at, Look::Time24);
    let days = (format::start_of_day(at) - format::start_of_day(now)).abs() / 86_400_000;
    match days {
        0 => clock,
        1..7 => format!("{} {clock}", format::time(at, Look::ShortWeekday)),
        _ => format::time(at, Look::MonthDay),
    }
}

/// The accounts connected on the computer `on`, or on any, in the workspace's order.
pub(super) fn rows(on: Option<&ComputerView>, cx: &mut App) -> Vec<Row> {
    let now = state::now(cx);
    let look = cx.look();
    let standing = Standing::of(cx);
    let computers = standing.computers();
    let short = connections::short_names(&computers);
    let settings = cx.model().workspace.read(cx).settings();
    let fleet = &settings.fleet;
    let row = |account: &crate::model::settings::Account| {
        let all: Vec<_> = fleet.connections_of(&account.id).collect();
        let shown = all
            .iter()
            .filter(|own| on.is_none_or(|on| fleet.is_on(&own.environment_id, &on.id)));
        // Its newest reading that can be had.
        let mut read: Vec<(SharedString, Stands)> = shown
            .map(|own| {
                (
                    own.id.clone(),
                    readings::reading(account.provider, &own.id, cx),
                )
            })
            .collect();
        read.sort_by(|(_, one), (_, other)| {
            let of = |stands: &Stands| {
                let snapshot = stands.reading.snapshot.as_ref();
                (
                    !stands.reading.failed,
                    snapshot.map_or(0., |own| own.checked_at),
                )
            };
            let ((one, at), (other, before)) = (of(one), of(other));
            other.cmp(&one).then(before.total_cmp(&at))
        });
        let stands = read.first()?.1.clone();
        let there = computers.iter().zip(&short).filter(|(computer, _)| {
            all.iter()
                .any(|own| fleet.is_on(&own.environment_id, &computer.id))
        });
        let snapshot = stands.reading.snapshot.as_ref();
        let paces = pace::Standing {
            failed: stands.reading.failed,
            renewing: !stands.reading.failed,
        };
        let windows = account_limits(snapshot, account.provider, false).into_iter();
        let limits = windows
            .map(|window| Limit::new(window, snapshot, now, paces))
            .collect();
        Some(Row {
            account: account.id.clone(),
            name: account.name.clone(),
            color: account_color(settings.account_color(&account.id), &look),
            provider: account.provider,
            on: there.map(|(_, name)| name.clone()).collect(),
            connections: read.iter().map(|(id, _)| id.clone()).collect(),
            limits,
            stands,
        })
    };
    fleet.accounts.iter().filter_map(row).collect()
}

/// The agents, in the order the design has them.
pub(super) const AGENTS: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Gemini];

/// Every account as one small bar, by agent: how high the limit stands that would stop it first.
pub fn purses(cx: &mut App) -> Option<El> {
    let rows = rows(None, cx);
    let mut all = String::from("Limits of every account");
    let groups = AGENTS.into_iter().filter_map(|agent| {
        let own = rows.iter().filter(|row| row.provider == agent);
        if rows.iter().any(|row| row.provider == agent) {
            all.push_str(&format!(", {}", agent.name()));
        }
        let bars: Vec<El> = own
            .map(|row| {
                let first = row.tightest();
                let used = first.and_then(Limit::used);
                let says = match (first, used) {
                    (Some(limit), Some(used)) => {
                        format!("{}: {} {}%", row.name, limit.window.label, used.round())
                    }
                    _ => row.name.to_string(),
                };
                all.push_str(&format!(", {says}"));
                let shown = first.map_or(Tone::Plain, |limit| tone(&limit.pace));
                el("i")
                    .attr("data-tone", shown.word())
                    .title(says)
                    .own("--v", format!("{}%", used.unwrap_or(0.).clamp(6., 100.)))
            })
            .collect();
        let named = el("small").child(agent.name());
        (!bars.is_empty()).then(|| {
            el("span")
                .child(named)
                .child(el("span.mini").children(bars))
        })
    });
    let groups: Vec<El> = groups.collect();
    (!groups.is_empty()).then(|| {
        el("button.purses")
            .key("purses")
            .title("Limits of every account")
            .says(all)
            .children(groups)
            .press(|_, _, cx| crate::frame::go_usage("limits", cx))
    })
}

/// How the account of `connection` stands in a few words: the limit that would stop it first.
pub fn stands(provider: Provider, connection: &str, cx: &mut App) -> Option<SharedString> {
    let rows = rows(None, cx);
    let own = |row: &&Row| {
        row.provider == provider && row.connections.iter().any(|own| own.as_ref() == connection)
    };
    let limit = rows.iter().find(own)?.tightest()?;
    let used = limit.used()?.round();
    Some(format!("{} {used}%", named(&limit.window, provider)).into())
}

/// The limits of an account by the best reading there is of it, a card each.
pub fn limit_cards(account: &str, cx: &mut App) -> Vec<El> {
    let now = state::now(cx);
    let rows = rows(None, cx);
    let Some(row) = rows.iter().find(|row| row.account == *account) else {
        return Vec::new();
    };
    let shown = row
        .limits
        .iter()
        .filter_map(|limit| Some((limit, limit.used()?)));
    let cards = shown.map(|(limit, used)| {
        let stands = tone(&limit.pace);
        let resets = reset_time(&limit.window.resets_at).map(|then| at(then, now));
        let resets = resets.map(|then| match limit.pace.state {
            State::Exhausted => format!("Back {then}"),
            _ => format!("Resets {then}"),
        });
        el("div.limit")
            .attr("data-tone", stands.word())
            .child(
                el("span")
                    .child(el("b").child(named(&limit.window, row.provider)))
                    .children(resets.map(|says| el("small").child(says))),
            )
            .child(meter(used, limit.pace.recommended(), stands))
            .child(el("span").child(el("b").child(format!("{}%", used.round()))))
    });
    cards.collect()
}

/// Reads the usage of every account that can be asked, past what its computer keeps with `force`.
pub fn read_all(force: bool, cx: &mut App) {
    let accounts = cx.model().accounts.clone();
    let keys: Vec<UsageKey> = {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let known = accounts.read(cx);
        let own = fleet.connections.iter().filter_map(|own| {
            let provider = fleet.account(&own.account_id)?.provider;
            known
                .can_ask(provider, Some(&own.id), cx)
                .then(|| UsageKey {
                    provider,
                    connection: Some(own.id.clone()),
                    ..UsageKey::default()
                })
        });
        own.collect()
    };
    for key in keys {
        accounts.update(cx, |accounts, cx| accounts.read_usage(&key, force, cx));
    }
}

pub struct LimitsView {
    /// The computer whose accounts show, or everywhere.
    on: SharedString,
    least_first: bool,
    /// The accounts that tell more.
    open: HashSet<SharedString>,
    /// What each agent's accounts used together, by the agent.
    held: HashMap<&'static str, pool::Held>,
    /// Which accounts could be asked as they were read last.
    ready: usize,
    _rounds: Task<()>,
}

impl LimitsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        let shown = |cx: &App| shows("limits", cx);
        let rounds = while_shown(shown, AGAIN, |_, cx| read_all(false, cx), window, cx);
        // Accounts that became ready, here or elsewhere, are read at once.
        cx.observe(&model.accounts, |view: &mut Self, _, cx| view.read_new(cx))
            .detach();
        read_all(false, cx);
        let mut view = Self {
            on: EVERYWHERE.into(),
            least_first: false,
            open: HashSet::new(),
            held: HashMap::new(),
            ready: 0,
            _rounds: rounds,
        };
        view.ready = Self::can_be_read(cx);
        view
    }

    fn can_be_read(cx: &App) -> usize {
        let model = cx.model();
        let accounts = model.accounts.read(cx);
        let fleet = &model.workspace.read(cx).settings().fleet;
        let own = fleet.connections.iter().filter(|own| {
            let account = fleet.account(&own.account_id);
            account.is_some_and(|account| accounts.can_ask(account.provider, Some(&own.id), cx))
        });
        own.count()
    }

    fn read_new(&mut self, cx: &mut Context<Self>) {
        let ready = Self::can_be_read(cx);
        if ready != std::mem::replace(&mut self.ready, ready) && shows("limits", cx) {
            read_all(false, cx);
        }
    }

    fn cell(limit: Option<&Limit>, now: Millis) -> El {
        let Some((limit, used)) = limit.and_then(|limit| Some((limit, limit.used()?))) else {
            return el("span.lt-v.none").child("–");
        };
        let shown = tone(&limit.pace);
        let cell = el("span.lt-v")
            .attr("data-tone", shown.word())
            .says(format!("{} {}", limit.window.label, limit.bar_value(now)))
            .child(meter(used, limit.pace.recommended(), shown))
            .child(el("b").child(format!("{}%", used.round())));
        match limit.title(now) {
            Some(title) => cell.title(title),
            None => cell,
        }
    }

    /// When its limits start again: of the one that is used up, else of its longest.
    fn resets(row: &Row, now: Millis) -> El {
        let small = el("small.lt-reset");
        let of = |limit: &Limit| reset_time(&limit.window.resets_at).map(|then| at(then, now));
        if let Some(full) = row
            .limits
            .iter()
            .find(|limit| limit.pace.state == State::Exhausted)
        {
            let back = of(full).map_or("Used up".into(), |then| format!("Back {then}"));
            return small.child(el("b").child(back));
        }
        let main = [Kind::Week, Kind::Month, Kind::FiveHour];
        let main = main.into_iter().find_map(|kind| row.limit(kind));
        match (main.and_then(of), &row.stands) {
            (Some(then), _) => small.child(then),
            (None, stands) if stands.reading.loading => small.child("Checking…"),
            (None, _) => small,
        }
    }

    /// What is left of one limit, in words.
    fn left(limit: &Limit, now: Millis) -> String {
        let until = reset_time(&limit.window.resets_at).map(|then| at(then, now));
        let until = until.unwrap_or_else(|| "its reset".into());
        let used = limit.used().unwrap_or(0.);
        let past = limit.pace.recommended().map(|even| used - even);
        match (limit.pace.state, limit.pace.budget, past) {
            (State::Exhausted, ..) => format!("Used up, back {until}"),
            (State::Ahead, _, Some(past)) => {
                format!("Ahead of even use by {}%", past.round().max(1.))
            }
            (_, Some(budget), _) => {
                format!(
                    "{} {} lasts until {until}",
                    percentage(budget.share),
                    per(budget.unit)
                )
            }
            _ => format!("{}% used", used.round()),
        }
    }

    fn more(&self, row: &Row, now: Millis, window: &mut Window, cx: &mut Context<Self>) -> El {
        let mut lines: Vec<El> = Vec::new();
        for limit in &row.limits {
            let says = Self::left(limit, now);
            let name = named(&limit.window, row.provider);
            lines.push(
                el("p")
                    .child(el("b").child(name))
                    .child(el("span").child(says)),
            );
        }
        let snapshot = row.stands.reading.snapshot.as_ref();
        let credits = credits::reading(row.provider, snapshot);
        if let Some(own) = credits.filter(|own| own.value != credits::NOT_REPORTED) {
            let rows = own
                .rows
                .iter()
                .map(|(name, value)| format!("{name} {value}"));
            let says: Vec<String> = [own.value.to_string()].into_iter().chain(rows).collect();
            lines.push(
                el("p")
                    .child(el("b").child("Credits"))
                    .child(el("span").child(says.join(", "))),
            );
        }
        let connection = row.connections.first().cloned();
        let trouble = connection
            .as_ref()
            .and_then(|own| connections::trouble(own, cx));
        let trouble = trouble.map(|says| {
            el("p")
                .child(el("b").child("Now"))
                .child(el("span").child(says))
        });
        let workspace = cx.model().workspace.read(cx);
        let mut chats: Vec<_> = workspace
            .rows()
            .filter(|chat| {
                let own = chat.settings.connection_id.as_ref();
                own.is_some_and(|own| row.connections.contains(own))
                    && !chat.archived
                    && !workflows::owns(&chat.id, cx)
            })
            .cloned()
            .collect();
        chats.sort_by(|one, other| other.updated_at.cmp(&one.updated_at));
        let chats: Vec<El> = chats
            .into_iter()
            .take(CHATS)
            .map(|chat| {
                let used = sidebar::used(&chat, &chat, cx);
                let id = chat.id.clone();
                el("button.soft.small")
                    .key(SharedString::from(format!("limits/chat/{id}")))
                    .child(print(&used.mark, 14., None))
                    .child(cut(&chat.title, 28))
                    .press(move |_, _, cx| sidebar::open(&id, cx))
            })
            .collect();
        let start = connection.clone().map(|connection| {
            let provider = row.provider;
            el("button.soft.small")
                .key(SharedString::from(format!("limits/new/{}", row.account)))
                .child(icon("plus", 13.))
                .child("New chat")
                .press(move |_, _, cx| {
                    let start = crate::model::Start {
                        provider: Some(provider),
                        connection: Some(connection.clone()),
                        ..Default::default()
                    };
                    composer::new_chat(start, cx);
                })
        });
        let account = row.account.clone();
        let manage = soft("Manage")
            .class("small")
            .key(SharedString::from(format!("limits/manage/{account}")))
            .press(move |_, window, cx| connections::manage(&account, None, window, cx));
        let (said, resets) = match connection {
            None => (Vec::new(), None),
            Some(connection) => {
                let whose = Whose {
                    provider: row.provider,
                    connection,
                    name: row.name.clone(),
                    disabled: row.stands.reading.failed,
                };
                controls::lines(whose, snapshot, window, cx)
            }
        };
        let said = said.into_iter();
        let said = said.map(|(name, says)| {
            el("p")
                .child(el("b").child(name))
                .child(el("span").child(says))
        });
        let acts = el("div.acts")
            .children(chats)
            .children(start)
            .children(resets);
        el("div.lt-more")
            .children(lines)
            .children(said)
            .children(trouble)
            .child(acts.child(manage))
    }

    fn account(
        &self,
        row: &Row,
        columns: &[Option<Kind>],
        now: Millis,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let open = self.open.contains(&row.account);
        let account = row.account.clone();
        let toggles = cx.listener(move |view: &mut Self, _: &(), _, cx| {
            if !view.open.remove(&account) {
                view.open.insert(account.clone());
            }
            cx.notify();
        });
        let name = el("button.lt-name")
            .key(SharedString::from(format!("limits/{}", row.account)))
            .expanded(open)
            .child(dot(row.color, Some(10.)))
            .child(
                el("span.name")
                    .child(el("span").child(row.name.clone()))
                    .child(el("small").child(row.on.join(", "))),
            )
            .press(move |_, window, cx| toggles(&(), window, cx));
        let cells = columns.iter().map(|kind| match kind {
            Some(kind) => Self::cell(row.limit(*kind), now),
            None => el("span"),
        });
        let takes = settings::takes_new_chats(&row.connections, cx);
        let (own, says) = (
            row.connections.clone(),
            format!("New chats may start on {}", row.name),
        );
        let pool = el("input")
            .attr("type", "checkbox")
            .key(SharedString::from(format!("limits/pool/{}", row.account)))
            .role("checkbox")
            .checked(takes)
            .aria(takes)
            .says(says)
            .press(move |_, _, cx| settings::include(&own, !takes, cx));
        let line = el("div.lt-row")
            .role("row")
            .child(name)
            .children(cells)
            .child(Self::resets(row, now))
            .child(el("span.lt-pool").child(pool));
        el("div.lt-acc")
            .class_if(open, "open")
            .child(line)
            .children(open.then(|| self.more(row, now, window, cx)))
    }

    /// What the accounts of an agent used together: those new chats may take, each the same.
    /// What the accounts new chats may take used together, once there are several of them.
    fn overall(
        &mut self,
        agent: Provider,
        rows: &[Row],
        columns: &[Option<Kind>],
        cx: &App,
    ) -> Option<El> {
        let taking = rows
            .iter()
            .filter(|row| settings::takes_new_chats(&row.connections, cx));
        let taking: Vec<&Row> = taking.collect();
        if taking.len() < 2 {
            return None;
        }
        let used = |kind: Kind| {
            let limits = taking.iter().filter_map(move |row| row.limit(kind));
            pool::together(limits.filter_map(|limit| limit.used().zip(limit.pace.guide)))
        };
        let accounts = taking.iter().map(|row| row.account.clone()).collect();
        let due = taking.iter().any(|row| row.stands.reading.pending);
        let held = self.held.entry(agent.id()).or_default();
        let limits = held.show(accounts, due, || {
            let limits = columns.iter().map(|kind| kind.and_then(used));
            limits.collect()
        });
        // Nothing is said of what nothing tells enough of.
        if limits.iter().all(Option::is_none) {
            return None;
        }
        let cells: Vec<El> = limits
            .iter()
            .map(|limit| {
                let Some(limit) = limit else {
                    return el("span");
                };
                let shown = tone(&limit.pace);
                let of = kit::many(limit.counted, "account", "accounts");
                let even = limit.pace.recommended().map(percentage).unwrap_or_default();
                el("span.lt-v")
                    .attr("data-tone", shown.word())
                    .title(format!(
                        "Average of {of}: {} used, {even} would be even",
                        percentage(limit.used),
                    ))
                    .child(meter(limit.used, None, shown))
                    .child(el("b").child(format!("{}%", limit.used.round())))
            })
            .collect();
        Some(
            el("div.lt-row.lt-all")
                .role("row")
                .child(el("b").child("Overall"))
                .children(cells)
                .child(el("small"))
                .child(el("span.lt-pool")),
        )
    }

    /// The accounts of `agent`, in a table of their own.
    fn agent(&mut self, agent: Provider, window: &mut Window, cx: &mut Context<Self>) -> El {
        let now = state::now(cx);
        let mut rows = self.rows(cx);
        rows.retain(|row| row.provider == agent);
        if self.least_first {
            let used = |row: &Row| row.tightest().and_then(Limit::used).unwrap_or(0.);
            rows.sort_by(|one, other| used(one).total_cmp(&used(other)));
        }
        let any = |kind| rows.iter().any(|row| row.limit(kind).is_some());
        let columns = match agent {
            Provider::Claude => [Some(Kind::Week), Some(Kind::Fable), Some(Kind::FiveHour)],
            _ => {
                let (short, long) = (any(Kind::FiveHour), any(Kind::Month));
                let last = if long { Kind::Month } else { Kind::FiveHour };
                [
                    Some(Kind::Week),
                    (short && long).then_some(Kind::FiveHour),
                    (short || long).then_some(last),
                ]
            }
        };
        let names = columns.map(|kind| {
            el("small")
                .role("columnheader")
                .child(kind.map_or("", Kind::name))
        });
        let head = el("div.lt-row.lt-head")
            .role("row")
            .child(
                el("b")
                    .child(agent.name())
                    .child(el("small").child(rows.len().to_string())),
            )
            .children(names)
            .child(el("small").child("Resets"))
            .child(el("small.lt-pool").child("New chats"));
        let drawn: Vec<El> = rows
            .iter()
            .map(|row| self.account(row, &columns, now, window, cx))
            .collect();
        el("section")
            .key(SharedString::from(format!("limits/{}", agent.id())))
            .own("--n", columns.len())
            .child(head)
            .children(drawn)
            .children(self.overall(agent, &rows, &columns, cx))
    }

    fn rows(&self, cx: &mut App) -> Vec<Row> {
        let computers = Standing::of(cx).computers();
        let on = computers.iter().find(|computer| computer.id == self.on);
        rows(on, cx)
    }
}

/// `day` as `a day`.
fn per(unit: &str) -> String {
    let article = if unit.starts_with('h') { "an" } else { "a" };
    format!("{article} {unit}")
}

/// `text`, its end cut off where it is longer than `most`.
pub(super) fn cut(text: &str, most: usize) -> SharedString {
    if text.chars().count() <= most {
        return text.to_owned().into();
    }
    let begin: String = text.chars().take(most - 1).collect();
    format!("{begin}…").into()
}

impl Render for LimitsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("usage/limits");
        let (wide, measures) = wide_in("usage/limits", window, cx);
        let wide = column_in(wide);
        let computers = Standing::of(cx).computers();
        if self.on != EVERYWHERE && !computers.iter().any(|own| own.id == self.on) {
            self.on = EVERYWHERE.into();
        }
        let names = connections::short_names(&computers).into_iter();
        let ids = computers.iter().map(|own| own.id.clone());
        let mut list: Vec<(SharedString, SharedString, Option<SharedString>)> =
            vec![(EVERYWHERE.into(), "All".into(), None)];
        list.extend(ids.zip(names).map(|(id, name)| (id, name, None)));
        let view = cx.weak_entity();
        let places = tabs("Computer", &self.on, list, move |on, _, cx| {
            let _ = view.update(cx, |view, cx| {
                view.on = on;
                cx.notify();
            });
        });
        let view = cx.weak_entity();
        let orders = vec![
            Choice::new(false, "As registered"),
            Choice::new(true, "Least used first"),
        ];
        let order = pick("Order", self.least_first, orders, move |least, _, cx| {
            let _ = view.update(cx, |view, cx| {
                view.least_first = least;
                cx.notify();
            });
        });
        let filters = el("div.between.filters")
            .child(places.class("small"))
            .child(order.draw().key("limits/order"));
        let rows = self.rows(cx);
        // The chats count for what an account tells alone.
        let workspace = cx.model().workspace.clone();
        let settings = workspace.read(cx).settings().number();
        let but_for: Vec<EntityId> = self
            .open
            .is_empty()
            .then(|| workspace.entity_id())
            .into_iter()
            .collect();
        let sections: Vec<Child> = AGENTS
            .into_iter()
            .filter(|agent| rows.iter().any(|row| row.provider == *agent))
            .map(|agent| {
                let id = SharedString::from(format!("limits/{}/part", agent.id()));
                let of = made_of((&self.on, self.least_first, settings));
                let draw = move |view: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    view.agent(agent, window, cx)
                };
                slides_but_for(
                    "usage/limits/agent",
                    id,
                    wide,
                    (of, &but_for),
                    draw,
                    window,
                    cx,
                )
            })
            .collect();
        let none = sections
            .is_empty()
            .then(|| el("p.none").child("No accounts here."));
        let column = el("div.narrow.wide-ish")
            .child(filters)
            .child(el("div.lt").role("table").says("Limits").children(sections))
            .children(none);
        el("div").key("limits").put(measures).child(column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::testing::limit;
    use serde_json::json;

    #[test]
    fn a_limit_has_the_column_of_its_length() {
        let of = |minutes: f64, model: Option<&str>, provider| {
            let window = limit("a", "A", Some(1.), json!(0), minutes, model);
            Kind::of(&window, provider)
        };
        assert_eq!(of(300., None, Provider::Claude), Some(Kind::FiveHour));
        assert_eq!(of(10_080., None, Provider::Claude), Some(Kind::Week));
        assert_eq!(
            of(10_080., Some("Fable"), Provider::Claude),
            Some(Kind::Fable)
        );
        // Another model's own has none, and is told with the rest once the account is opened.
        assert_eq!(of(10_080., Some("opus"), Provider::Claude), None);
        assert_eq!(of(43_200., None, Provider::Codex), Some(Kind::Month));
        assert_eq!(
            of(10_080., Some("spark"), Provider::Codex),
            Some(Kind::Week)
        );
        assert_eq!(of(60., None, Provider::Codex), None);
    }

    #[test]
    fn a_reset_is_told_as_near_as_it_is() {
        crate::format::set_locale("en-US");
        let now = crate::format::start_of_day(1_797_951_600_000) + 10 * 3_600_000;
        let hours = |count: i64| now + count * 3_600_000;
        assert_eq!(at(hours(5), now), "15:00");
        assert!(at(hours(48), now).ends_with(" 10:00"));
        assert!(!at(hours(24 * 12), now).contains(':'));
        assert_eq!(
            cut("Show the wind under the tide of tomorrow", 28),
            "Show the wind under the tid…"
        );
        assert_eq!(
            (per("day"), per("hour")),
            ("a day".into(), "an hour".into())
        );
    }
}
