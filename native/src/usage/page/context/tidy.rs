//! What there is to tidy up: an agent that looks into it and proposes what to change, what those that were
//! asked came to, and below that everything that is the matter, each with what can be done about it at once.
//! Every change can be taken back for a month, which stands at the end.
use super::{
    data::{self, Agent, Begun, Flag, Gone, Item, Kind, Look, Proposal},
    rows::{Shows, list, more, shown},
    state::{Ask, Files},
    toggle,
    words::{self, ago, count_of, day, since, size, sum},
};
use crate::{
    composer, format,
    kit::{Child, Choice, El, area, el, go, ib, icon, many, opt, pick, sure},
    model::{ChatSettings, HasModel, Provider, names::reasoning_name},
    sidebar,
    ui::made_of,
    workflows::pickers,
};
use gpui_kit::{App, AppContext as _, Entity, SharedString, Window, base::input::TextareaState};
use serde_json::{Value, json};
use std::rc::Rc;

/// How many files of a finding show at first, and folders of projects that are gone.
const FEW: usize = 10;

/// The agents a computer can have look into it, each of which it keeps to its copies.
fn agents(look: &Look) -> Vec<Provider> {
    let own = look.asks.iter().map(|agent| match agent {
        Agent::Claude => Provider::Claude,
        Agent::Codex => Provider::Codex,
    });
    own.collect()
}

/// Something that is the matter with files.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding<'a> {
    pub id: &'static str,
    pub name: &'static str,
    pub says: String,
    pub items: Vec<&'a Item>,
    pub does: Vec<Does>,
}

/// What can be done about it at once.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Does {
    Names,
    TurnOff,
    List,
    Mend,
    Forget,
    Ask,
}

impl Finding<'_> {
    /// What its files take: of skills, what every start has of them.
    fn size(&self) -> u64 {
        self.items.iter().map(|item| item.size()).sum()
    }
}

/// Everything that is the matter, the dearest first.
pub fn findings(look: &Look) -> Vec<Finding<'_>> {
    let began = day(look.since, look.at);
    let of = |flags: &[Flag], kinds: &[Kind]| -> Vec<&Item> {
        let own = look
            .items
            .iter()
            .filter(|item| kinds.contains(&item.kind) && flags.iter().any(|flag| item.has(*flag)));
        let mut own: Vec<&Item> = own.collect();
        own.sort_by_key(|item| (std::cmp::Reverse(item.size()), item.name.clone()));
        own
    };
    let told = [Kind::Instructions, Kind::Rule];
    let all = [
        Finding {
            id: "unused",
            name: "Skills never used",
            says: "Every chat starts with what each is for.".into(),
            items: of(&[Flag::Unused], &[Kind::Skill]),
            does: vec![Does::Names, Does::TurnOff],
        },
        Finding {
            id: "cut",
            name: "Longer than is read",
            says: "No chat reads what is past the limit of its agent.".into(),
            items: of(&[Flag::Cut], &[Kind::Instructions, Kind::List]),
            does: vec![Does::Ask],
        },
        Finding {
            id: "near",
            name: "Near its limit",
            says: "Claude Code reads the first 200 lines or 25 KB of a list.".into(),
            items: of(&[Flag::Near], &[Kind::List]),
            does: vec![Does::Ask],
        },
        Finding {
            id: "large",
            name: "Large",
            says: "Claude Code warns of instructions from 40,000 characters.".into(),
            items: of(&[Flag::Large], &told),
            does: vec![Does::Ask],
        },
        Finding {
            id: "lost",
            name: "Not to be found",
            says: "Neither in the MEMORY.md beside them nor linked from anything in it.".into(),
            items: of(&[Flag::Lost], &[Kind::Memory]),
            does: vec![Does::List, Does::Forget],
        },
        Finding {
            id: "never",
            name: "Never read",
            says: format!("Older than two weeks, and no chat since {began} looked at them."),
            items: of(&[Flag::Never], &[Kind::Memory]),
            does: vec![Does::Ask, Does::Forget],
        },
        Finding {
            id: "rules",
            name: "Rules never loaded",
            says: format!("No chat since {began} opened a file they are for."),
            items: of(&[Flag::Never], &told),
            does: vec![Does::Ask, Does::TurnOff],
        },
        Finding {
            id: "nowhere",
            name: "Rules for no file",
            says: "The project has none of the files they are for.".into(),
            items: of(&[Flag::Nowhere], &told),
            does: vec![Does::Ask, Does::TurnOff],
        },
        Finding {
            id: "dead",
            name: "Links to nothing",
            says: "They name memories that are not there.".into(),
            items: of(&[Flag::Dead], &[Kind::Memory, Kind::List]),
            does: vec![Does::Mend, Does::Ask],
        },
        Finding {
            id: "long",
            name: "Too long to read at once",
            says: "An agent reads 25K tokens of a file at a time.".into(),
            items: of(&[Flag::Long], &[Kind::Memory]),
            does: vec![Does::Ask],
        },
        Finding {
            id: "same",
            name: "Said twice",
            says: "Another memory says the very same.".into(),
            items: of(&[Flag::Same], &[Kind::Memory]),
            does: vec![Does::Ask],
        },
    ];
    // What was switched is dealt with.
    let all = all.into_iter().map(|mut own| {
        own.items.retain(|item| item.off.is_none());
        own
    });
    all.filter(|own| !own.items.is_empty()).collect()
}

/// How many things there are to tidy up.
pub fn count(look: &Look) -> usize {
    findings(look).len() + usize::from(!look.gone.is_empty())
}

fn heading(name: &'static str) -> El {
    el("h4").child(name)
}

pub fn draw(files: &Entity<Files>, look: &Look, window: &mut Window, cx: &mut App) -> Vec<El> {
    let mut all = vec![ask(files, look, window, cx)];
    let begun = look.proposals.iter().map(|own| begun(files, own, cx));
    all.extend(begun.collect::<Vec<_>>());
    if !look.gone.is_empty() {
        all.push(gone(files, look, cx));
    }
    let findings = findings(look);
    if findings.is_empty() && look.gone.is_empty() {
        all.push(el("p.none").child("Nothing to tidy up."));
    }
    for own in &findings {
        all.push(finding(files, look, own, cx));
    }
    if !look.undo.is_empty() {
        all.push(heading("Changed"));
        all.extend(changed(files, look, cx));
    }
    vec![el("div.cx-tidy").children(all)]
}

/// The head of a section that unfolds: what it is called with how many, why, and what it takes.
fn head(
    files: &Entity<Files>,
    (id, name, says): (&str, &str, String),
    count: usize,
    takes: u64,
    open: bool,
) -> El {
    let (own, key) = (files.clone(), format!("tidy/{id}"));
    let count = format::count(count as i64);
    el("button")
        .key(SharedString::from(format!("context/{key}")))
        .expanded(open)
        .says(format!("{name}, {count}. {says} {}", words::tokens(takes)))
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .child(
            el("span.name")
                .child(
                    el("span")
                        .child(name.to_owned())
                        .child(el("b").child(count)),
                )
                .child(el("small").child(says)),
        )
        .child(el("strong").child(size(takes)))
        .press(move |_, _, cx| toggle(&own, &key, cx))
}

/// Which files a button is for, as a part of what tells it from others: with others by now it is another
/// button, which a press on this one never means.
fn set_of<'a>(files: impl Iterator<Item = (&'a SharedString, &'a SharedString)>) -> String {
    format!("{:x}", made_of(files.collect::<Vec<_>>()))
}

fn act(files: &Entity<Files>, id: String, name: impl Into<SharedString>, cx: &App) -> El {
    el("button.soft.small")
        .key(SharedString::from(format!("context/does/{id}")))
        .disabled(files.read(cx).is_busy(cx))
        .child(name.into())
}

/// Files as a change names them, each by the version its reader saw.
fn seen(items: &[&Item]) -> Value {
    items
        .iter()
        .map(|item| json!({ "path": item.path, "was": item.version }))
        .collect()
}

fn finding(files: &Entity<Files>, look: &Look, own: &Finding, cx: &mut App) -> El {
    let open = files
        .read(cx)
        .open
        .contains(format!("tidy/{}", own.id).as_str());
    let told = (own.id, own.name, own.says.clone());
    let does = own
        .does
        .iter()
        .filter_map(|does| button(files, own, *does, cx));
    let does: Vec<El> = does.collect();
    let shows = Shows {
        project: true,
        about: own.id == "unused",
        ..Shows::default()
    };
    let rows = open.then(|| {
        list(
            files,
            look,
            &format!("tidy/{}", own.id),
            (&own.items, FEW),
            shows,
            cx,
        )
    });
    el("section.cx-find")
        .key(SharedString::from(format!("context/finding/{}", own.id)))
        .child(head(files, told, own.items.len(), own.size(), open))
        .children((!does.is_empty()).then(|| el("div.acts").children(does)))
        .children(rows.map(|rows| el("div.cx-in").children(rows)))
}

/// What does `does` about all of a finding, where it can be done to any of them.
fn button(files: &Entity<Files>, own: &Finding, does: Does, cx: &App) -> Option<El> {
    let reaches = |item: &&&Item| match does {
        Does::Names => item.kind == Kind::Skill && item.agent == Agent::Claude,
        Does::TurnOff => item.can_switch(),
        Does::Forget => item.can_delete(),
        Does::List | Does::Mend => item.is_yours(),
        // What Codex keeps by itself is its own to change, and what an account keeps to itself no agent gets.
        Does::Ask => {
            let codex = item.agent == Agent::Codex && item.kind == Kind::Memory;
            item.is_yours() && !codex && item.account.is_none()
        }
    };
    let items: Vec<&Item> = own.items.iter().filter(reaches).copied().collect();
    if items.is_empty() {
        return None;
    }
    let paths: Vec<SharedString> = items.iter().map(|item| item.path.clone()).collect();
    let count = items.len();
    // What a chat begins with of them, and no longer does without.
    let takes = data::one_start(&items);
    let set = set_of(items.iter().map(|item| (&item.path, &item.version)));
    let (id, name) = (format!("{}/{does:?}/{set}", own.id), own.name);
    let switch = |to: &str| json!({ "op": "switch", "files": data::shown(&items), "to": to });
    let changes = |request: Value, says: Rc<dyn Fn(usize) -> String>| {
        let files = files.clone();
        move |_: &mut Window, cx: &mut App| {
            let (request, says) = (request.clone(), says.clone());
            files
                .update(cx, |files, cx| {
                    files.changes(request, move |count| says(count), cx)
                })
                .detach();
        }
    };
    Some(match does {
        Does::Names => {
            let says = Rc::new(move |_| "Listed by their names alone.".to_owned());
            let does = changes(switch("name"), says);
            act(files, id, "Names only", cx).press(move |_, window, cx| does(window, cx))
        }
        Does::TurnOff => {
            // What they take is told of all of them, and nobody knows it of those that were switched.
            let says = Rc::new(move |reached| match takes {
                1.. if reached == count => format!(
                    "Off from the next chat on, {} less at every start.",
                    size(takes)
                ),
                _ => "Off from the next chat on.".into(),
            });
            let does = changes(switch("off"), says);
            act(files, id, "Turn off", cx).press(move |_, window, cx| does(window, cx))
        }
        Does::List => {
            let says = Rc::new(|count| {
                format!(
                    "{} now.",
                    many(count, "is in its list", "are in their lists")
                )
            });
            let does = changes(json!({ "op": "list", "files": seen(&items) }), says);
            act(files, id, "Add to the list", cx).press(move |_, window, cx| does(window, cx))
        }
        Does::Mend => {
            let says = Rc::new(|count| format!("{} mended.", many(count, "file", "files")));
            let does = changes(json!({ "op": "mend", "files": seen(&items) }), says);
            act(files, id, "Take the links out", cx).press(move |_, window, cx| does(window, cx))
        }
        Does::Forget => {
            let says = Rc::new(|count| format!("{} forgotten.", format::count(count as i64)));
            let request = json!({ "op": "delete", "files": seen(&items) });
            let does = Rc::new(changes(request, says));
            let (title, text) = (
                format!("Forget {}?", count_of(&items)),
                away(sum(&items), 0),
            );
            act(files, id, "Forget all", cx).press(move |_, window, cx| {
                let does = does.clone();
                let yes = move |window: &mut Window, cx: &mut App| does(window, cx);
                sure(title.clone(), "Forget")
                    .text(text.clone())
                    .danger()
                    .ask(yes, window, cx);
            })
        }
        Does::Ask => {
            let own = files.clone();
            let paths = Rc::new(paths);
            let called = format!("{name}, {}", many(count, "file", "files"));
            act(files, id, "Ask an agent", cx).press(move |_, _, cx| {
                let paths = paths.clone();
                let named = SharedString::from(called.clone());
                own.update(cx, |files, cx| {
                    let Some(environment) = files.at(cx) else {
                        return;
                    };
                    let ask = files.ask_mut(&environment);
                    (ask.open, ask.files) = (true, Some((named, paths)));
                    files.goes_up = true;
                    cx.notify();
                });
            })
        }
    })
}

/// What goes, with how many files beside, and that it can be had back.
fn away(tokens: u64, others: usize) -> String {
    let others = match others {
        0 => String::new(),
        others => format!(", with {}", many(others, "other file", "other files")),
    };
    let tokens = words::tokens(tokens);
    format!("{tokens} go{others}. They can be taken back for a month.")
}

// ── Projects that are gone ──────────────────────────────────────────────

fn gone(files: &Entity<Files>, look: &Look, cx: &mut App) -> El {
    let open = files.read(cx).open.contains("tidy/gone");
    let count: usize = look.gone.iter().map(|own| own.files).sum();
    let same: usize = look.gone.iter().map(|own| own.same).sum();
    let tokens: u64 = look.gone.iter().map(|own| own.tokens).sum();
    let folders = many(
        look.gone.len(),
        "folder of a project that is",
        "folders of projects that are",
    );
    let twins = match same {
        0 => String::new(),
        same => format!(
            " {} say the same as one that is still there.",
            format::count(same as i64)
        ),
    };
    let told = (
        "gone",
        "Memories of projects that are gone",
        format!("{folders} not there any more.{twins}"),
    );
    let all: Vec<&Gone> = look.gone.iter().collect();
    let forget = drops(files, "all", "Forget all", &all, cx);
    let now = cx.now() / 1000;
    let rows = open.then(|| {
        let id = "tidy/gone/all";
        let few = shown(files.read(cx), id, FEW);
        let rows = look
            .gone
            .iter()
            .take(few)
            .map(|own| folder(files, own, now, cx));
        let rows: Vec<El> = rows.collect();
        let all = look.gone.len();
        let more = more(files, id, (few.min(all), all), 50, "");
        el("div.cx-in")
            .child(el("div.cx-list").children(rows))
            .children(more)
    });
    el("section.cx-find")
        .key("context/finding/gone")
        .child(head(files, told, count, tokens, open))
        .child(el("div.acts").child(forget))
        .children(rows)
}

fn folder(files: &Entity<Files>, own: &Gone, now: i64, cx: &App) -> El {
    let forget = drops(files, &own.path, "Forget", &[own], cx);
    let told = format!(
        "{}, last written {}",
        many(own.files, "memory", "memories"),
        since(own.changed, now)
    );
    el("div.cx-row")
        .title(own.path.clone())
        .child(icon("folder", 15.))
        .child(
            el("span.name")
                .child(el("span").child(own.of.clone()))
                .child(el("small").child(told)),
        )
        .child(forget)
        .child(el("span.cx-size").child(size(own.tokens)))
}

/// A button that lets go of these folders, each with all it held as this page tells it.
fn drops(files: &Entity<Files>, id: &str, name: &'static str, gone: &[&Gone], cx: &App) -> El {
    let set = set_of(gone.iter().map(|own| (&own.path, &own.version)));
    let folders = gone.iter();
    let folders = folders.map(|own| json!({ "path": own.path, "was": own.version }));
    let folders: Value = folders.collect();
    let count: usize = gone.iter().map(|own| own.files).sum();
    let tokens: u64 = gone.iter().map(|own| own.tokens).sum();
    let others: usize = gone.iter().map(|own| own.others).sum();
    let own = files.clone();
    act(files, format!("gone/{id}/{set}"), name, cx).press(move |_, window, cx| {
        let (own, folders) = (own.clone(), folders.clone());
        let yes = move |_: &mut Window, cx: &mut App| {
            let request = json!({ "op": "drop", "folders": folders });
            let says = |count: usize| {
                let projects = many(count, "project", "projects");
                format!("The memories of {projects} are forgotten.")
            };
            own.update(cx, |files, cx| files.changes(request, says, cx))
                .detach();
        };
        let title = format!("Forget {}?", many(count, "memory", "memories"));
        sure(title, "Forget")
            .text(away(tokens, others))
            .danger()
            .ask(yes, window, cx);
    })
}

// ── What was changed ────────────────────────────────────────────────────

fn changed(files: &Entity<Files>, look: &Look, cx: &mut App) -> Vec<El> {
    let now = cx.now() / 1000;
    let id = "tidy/undo";
    let few = shown(files.read(cx), id, 5);
    let environment = files.read(cx).at(cx).unwrap_or_default();
    let rows = look.undo.iter().take(few).map(|own| {
        let (files, environment, change) = (files.clone(), environment.clone(), own.id.clone());
        let undo = act(&files, format!("undo/{}", own.id), "Undo", cx).press(move |_, _, cx| {
            files.update(cx, |files, cx| files.undoes(&environment, &change, cx));
        });
        el("div.cx-row")
            .child(icon("rotate-ccw-clock", 15.))
            .child(el("span.name").child(el("span").child(own.says.clone())))
            .child(el("span.cx-used.one").child(el("small").child(ago(own.at, now))))
            .child(undo)
    });
    let rows: Vec<El> = rows.collect();
    let all = look.undo.len();
    let more = more(files, id, (few.min(all), all), 20, "");
    [Some(el("div.cx-list").children(rows)), more]
        .into_iter()
        .flatten()
        .collect()
}

// ── An agent that looks into it ─────────────────────────────────────────

/// The chat of a proposal, whether it works now, and when it was written in last.
#[derive(Clone, Debug)]
pub struct Chat {
    pub id: SharedString,
    pub works: bool,
    pub updated: SharedString,
}

/// The same, where it is still there.
pub fn chat_of(chat: Option<&SharedString>, cx: &App) -> Option<Chat> {
    let workspace = cx.model().workspace.read(cx);
    let row = workspace.row(chat?)?;
    Some(Chat {
        id: row.id.clone(),
        works: row.running().is_some(),
        updated: row.updated_at.clone(),
    })
}

/// How far an agent came with it, in a few words.
pub fn came_to(own: Option<&Proposal>, works: bool) -> String {
    let left = own.map(|own| own.changes.iter().filter(|change| !change.done).count());
    let any = own.is_some_and(|own| !own.changes.is_empty());
    match (works, left) {
        (true, _) => "Looking into it".into(),
        (false, None) => String::new(),
        (false, Some(0)) if any => "Done".into(),
        (false, Some(0)) => "Proposes nothing".into(),
        (false, Some(count)) => format!("Proposes {}", many(count, "change", "changes")),
    }
}

fn begun(files: &Entity<Files>, own: &Begun, cx: &mut App) -> El {
    let environment = files.read(cx).at(cx).unwrap_or_default();
    let now = cx.now() / 1000;
    let key = (environment, own.id.clone());
    let (known, read) = (files.read(cx), files.read(cx).proposal_of(&key));
    let failed = read.and_then(|own| own.as_ref().err());
    // Of an agent that ended it is asked again soon, where that failed.
    let failed = failed.filter(|_| !known.is_working(&key, cx));
    let works = failed.is_none() && !known.is_settled(&key, cx);
    let says = match failed {
        Some(error) => error.to_string(),
        None => came_to(read.and_then(|own| own.as_deref().ok()), works),
    };
    let title = words::capital(&own.about);
    let mark = match works {
        true => sidebar::working(),
        false => icon("sparkles", 16.),
    };
    let (own_, id) = (files.clone(), own.id.clone());
    el("button.cx-begun")
        .key(SharedString::from(format!("context/begun/{}", own.id)))
        .says(format!("{title}. {says}"))
        .child(mark)
        .child(
            el("span.name")
                .child(el("span").child(title))
                .child(match says.is_empty() {
                    // What it came to is read, and has its room meanwhile.
                    true => el("small").style("visibility:hidden").child("Reads"),
                    false => el("small")
                        .may_be_forgotten("What it came to is known once it was looked at")
                        .child(says),
                }),
        )
        .child(el("time").child(ago(own.at, now)))
        .press(move |_, _, cx| {
            own_.update(cx, |files, cx| {
                files.shows(Some(id.clone()), cx);
            });
        })
}

/// What an agent of the environment starts with: with what was `chosen` for the last one, else as new chats do,
/// by the account they would begin with.
pub fn begins_with(
    provider: Option<Provider>,
    chosen: Option<ChatSettings>,
    look: &Look,
    environment: &SharedString,
    cx: &App,
) -> Option<ChatSettings> {
    let index = cx.model().workspace.read(cx).settings();
    let accounts = |provider: Provider| pickers::accounts(provider, environment, cx);
    let last = provider.or(chosen.as_ref().map(|own| own.provider));
    let last = last.unwrap_or(index.preferences.last_provider);
    let mut order = agents(look);
    order.sort_by_key(|own| *own != last);
    let provider = order.into_iter().find(|own| !accounts(*own).is_empty())?;
    let chosen = chosen.filter(|own| own.provider == provider);
    let mut own = chosen.unwrap_or_else(|| {
        crate::model::next::settings_for(&index.preferences, provider, &index.auto_compact_defaults)
    });
    let known = accounts(provider);
    let kept = own
        .connection_id
        .take()
        .filter(|id| known.iter().any(|one| one.id == *id));
    own.connection_id = kept.or_else(|| Some(known.first()?.id.clone()));
    if pickers::balances(cx) {
        let location = super::state::location(environment, "", cx)?;
        own.connection_id = composer::least_used(&own, &location, cx).or(own.connection_id);
    }
    // It is to look into it and answer, whatever new chats do.
    own.plan_mode = None;
    own.persistent = None;
    Some(own)
}

fn ask(files: &Entity<Files>, look: &Look, window: &mut Window, cx: &mut App) -> El {
    let toggles = files.clone();
    let environment = files.read(cx).at(cx).unwrap_or_default();
    let ask = files.read(cx).ask(&environment);
    let (open, here) = (ask.open, environment.clone());
    let head = el("button")
        .key("context/ask")
        .expanded(open)
        .child(icon("sparkles", 16.))
        .child(
            el("span.name")
                .child(el("span").child("Have an agent look into it"))
                .child(el("small").child("It proposes what to change, and you say yes or no.")),
        )
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .press(move |_, _, cx| {
            toggles.update(cx, |files, cx| {
                files.ask_mut(&here).open = !open;
                cx.notify();
            });
        });
    let own = el("section.cx-find").key("context/asks").child(head);
    if !open {
        return own;
    }
    // What it begins with stays while its reader looks at it, as long as there is that account.
    let settled = ask.settings.clone().filter(|own| {
        let known = pickers::accounts(own.provider, &environment, cx);
        known
            .iter()
            .any(|one| Some(&one.id) == own.connection_id.as_ref())
    });
    let settings = settled.or_else(|| {
        let own = begins_with(None, ask.settings.clone(), look, &environment, cx);
        files.update(cx, |files, _| {
            files.ask_mut(&environment).settings = own.clone()
        });
        own
    });
    let Some(settings) = settings else {
        return own.child(
            el("div.cx-ask").child(el("p.none").child("No agent is signed in on this computer.")),
        );
    };
    let words = ask.words.clone().unwrap_or_else(|| {
        let area =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("Anything it should know"));
        files.update(cx, |files, _| {
            files.ask_mut(&environment).words = Some(area.clone());
        });
        area
    });
    let starts = ask.starts;
    let begins = {
        let files = files.clone();
        go(if starts { "Starting\u{2026}" } else { "Start" })
            .key("context/ask/start")
            .disabled(starts)
            .press(move |_, _, cx| files.update(cx, |files, cx| files.begins(cx)))
    };
    own.child(
        el("div.cx-ask")
            .child(opt(
                "What",
                None,
                vec![what(files, look, &environment, cx).into()],
            ))
            .child(opt(
                "Who",
                None,
                who(files, look, &settings, &environment, cx),
            ))
            .child(area(&words, "Anything it should know", 2).key("context/ask/words"))
            .child(el("div.acts").child(begins)),
    )
}

/// What it is to look into: all of it, a project, or the files of a finding.
fn what(files: &Entity<Files>, look: &Look, environment: &SharedString, cx: &App) -> El {
    let Ask {
        files: chosen,
        project,
        ..
    } = files.read(cx).ask(environment);
    let (own, here) = (files.clone(), environment.clone());
    if let Some((name, _)) = chosen {
        let all = ib("x", "All of it")
            .key("context/ask/all")
            .press(move |_, _, cx| {
                own.update(cx, |files, cx| {
                    let ask = files.ask_mut(&here);
                    (ask.files, ask.project) = (None, None);
                    cx.notify();
                });
            });
        return el("span.cx-chosen")
            .child(el("span").child(name))
            .child(all);
    }
    let mut list = vec![Choice::new(None, "All of it")];
    let own_files = look.named(false).into_iter();
    list.extend(own_files.map(|(_, own)| Choice::new(Some(own.path.clone()), own.name.clone())));
    let sets = move |project: Option<SharedString>, _: &mut Window, cx: &mut App| {
        own.update(cx, |files, cx| {
            files.ask_mut(&here).project = project;
            cx.notify();
        });
    };
    pick("What", project, list, sets)
        .draw()
        .key("context/ask/what")
}

/// Has an agent start with `own` on the computer that shows.
fn starts_with(files: &Entity<Files>, own: ChatSettings, cx: &mut App) {
    files.update(cx, |files, cx| {
        if let Some(environment) = files.at(cx) {
            files.ask_mut(&environment).settings = Some(own);
            cx.notify();
        }
    });
}

/// Which agent, by which account, with which model and how much reasoning.
fn who(
    files: &Entity<Files>,
    look: &Look,
    settings: &ChatSettings,
    environment: &SharedString,
    cx: &mut App,
) -> Vec<Child> {
    let provider = settings.provider;
    let mut all: Vec<Child> = Vec::new();
    let agents = agents(look)
        .into_iter()
        .filter(|own| !pickers::accounts(*own, environment, cx).is_empty());
    let agents: Vec<_> = agents.map(|own| Choice::new(own, own.name())).collect();
    if agents.len() > 1 {
        let (files, here) = (files.clone(), environment.clone());
        let sets = move |provider: Provider, _: &mut Window, cx: &mut App| {
            let look = files.read(cx).look(cx);
            let own = look.and_then(|look| begins_with(Some(provider), None, &look, &here, cx));
            if let Some(own) = own {
                starts_with(&files, own, cx);
            }
        };
        all.push(
            pick("Agent", provider, agents, sets)
                .draw()
                .key("context/ask/agent")
                .into(),
        );
    }
    let accounts = pickers::accounts(provider, environment, cx).into_iter();
    let accounts: Vec<_> = accounts.map(|own| Choice::new(own.id, own.name)).collect();
    let account = settings.connection_id.clone().unwrap_or_default();
    let models = pickers::models(provider, &account, cx);
    if accounts.len() > 1 {
        let (files, settings) = (files.clone(), settings.clone());
        let here = environment.clone();
        let sets = move |id: SharedString, _: &mut Window, cx: &mut App| {
            files.update(cx, |files, _| files.ask_mut(&here).accounts += 1);
            starts_with(
                &files,
                ChatSettings {
                    connection_id: Some(id),
                    ..settings.clone()
                },
                cx,
            );
        };
        all.push(
            pick("Account", account, accounts, sets)
                .draw()
                .key("context/ask/account")
                .into(),
        );
    }
    let chosen = models.iter().find(|own| own.id == settings.model);
    let levels = chosen
        .map(|own| own.reasoning_levels.clone())
        .unwrap_or_default();
    let unknown = match settings.model.is_empty() {
        true => provider.name().into(),
        false => settings.model.clone(),
    };
    let named = models
        .iter()
        .map(|own| Choice::new(own.id.clone(), own.name.clone()))
        .collect();
    let sets = {
        let (files, settings) = (files.clone(), settings.clone());
        move |id: SharedString, _: &mut Window, cx: &mut App| {
            let levels = models
                .iter()
                .find(|own| own.id == id)
                .map(|own| &own.reasoning_levels);
            // One that has not the level that was chosen reasons as it does by itself.
            let has = levels.is_some_and(|levels| levels.contains(&settings.reasoning));
            let reasoning = if has {
                settings.reasoning.clone()
            } else {
                SharedString::default()
            };
            starts_with(
                &files,
                ChatSettings {
                    model: id,
                    reasoning,
                    ..settings.clone()
                },
                cx,
            );
        }
    };
    let model = pick("Model", settings.model.clone(), named, sets).unknown(unknown);
    all.push(model.draw().key("context/ask/model").into());
    if !levels.is_empty() {
        let mut list = vec![Choice::new(SharedString::default(), reasoning_name(""))];
        list.extend(
            levels
                .iter()
                .map(|own| Choice::new(own.clone(), reasoning_name(own))),
        );
        let (files, settings) = (files.clone(), settings.clone());
        let now = settings.reasoning.clone();
        let sets = move |level: SharedString, _: &mut Window, cx: &mut App| {
            starts_with(
                &files,
                ChatSettings {
                    reasoning: level,
                    ..settings.clone()
                },
                cx,
            );
        };
        all.push(
            pick("Reasoning", now, list, sets)
                .draw()
                .key("context/ask/level")
                .into(),
        );
    }
    all
}

#[cfg(test)]
mod tests {
    use super::{super::data::Off, *};

    fn item(name: &'static str, kind: Kind, flags: &[Flag]) -> Item {
        Item {
            path: name.into(),
            name: name.into(),
            kind,
            flags: flags.into(),
            tokens: 100,
            ..Item::default()
        }
    }

    #[test]
    fn each_thing_that_is_the_matter_is_told_once_with_all_it_is_of() {
        let look = Look {
            items: vec![
                item("a", Kind::Memory, &[Flag::Never, Flag::Dead]),
                item("b", Kind::Memory, &[Flag::Dead]),
                Item {
                    listed: Some(30),
                    ..item("c", Kind::Skill, &[Flag::Unused])
                },
                Item {
                    listed: Some(40),
                    off: Some(Off::Off),
                    ..item("d", Kind::Skill, &[Flag::Unused])
                },
                item("e", Kind::Rule, &[Flag::Never]),
                item("f", Kind::Rule, &[]),
            ],
            ..Look::default()
        };
        let own = findings(&look);
        let told: Vec<_> = own
            .iter()
            .map(|own| (own.id, own.items.len(), own.size()))
            .collect();
        assert_eq!(
            told,
            [
                ("unused", 1, 30),
                ("never", 1, 100),
                ("rules", 1, 100),
                ("dead", 2, 200)
            ]
        );
        assert_eq!(count(&look), 4);
        let gone = Look {
            gone: vec![Gone::default()],
            ..Look::default()
        };
        assert_eq!(count(&gone), 1);
    }

    #[test]
    fn what_an_agent_came_to_is_told_in_a_few_words() {
        use super::super::data::Proposed;
        let of = |done: &[bool]| Proposal {
            changes: done
                .iter()
                .map(|done| Proposed {
                    done: *done,
                    ..Proposed::default()
                })
                .collect(),
            ..Proposal::default()
        };
        let says = |own: Option<&Proposal>, works| came_to(own, works);
        assert_eq!(says(None, true), "Looking into it");
        assert_eq!(says(None, false), "");
        assert_eq!(says(Some(&of(&[])), false), "Proposes nothing");
        assert_eq!(
            says(Some(&of(&[false, true, false])), false),
            "Proposes 2 changes"
        );
        assert_eq!(says(Some(&of(&[true])), false), "Done");
    }
}
