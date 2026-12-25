//! What the composer offers as its user types: commands and skills after `/`, files after `@` and
//! Codex's apps after `$` (ComposerCommands.svelte), and what a message comes to as it is sent
//! (submission.rs). It says what the text becomes; the composer writes it.
mod submission;

pub use submission::{Carried, Submission};

use super::{
    commands::{self, Command, Kind},
    mentions,
    offers::Offer,
    standing::Standing,
};
use crate::{
    format::{self, Millis},
    model::{
        HasModel, Mention, Provider,
        read::each,
        settings::InputTemplate,
        sources::{Changed, Inventory, Selection},
    },
    ui::Offered,
};
use futures::{FutureExt, future::Shared};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use serde::Deserialize;
use serde_json::json;
use std::{sync::Arc, time::Duration};

/// How long typing pauses before what is typed is looked for.
const PAUSE: Duration = Duration::from_millis(250);
/// How long the list of an account's apps counts as fresh.
const APPS_KEPT: Millis = 60_000;

/// What the composer holds and where it stands, as the lists go by it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Seen {
    text: SharedString,
    caret: usize,
    /// Whose commands are offered: another account, model, folder or chat has others.
    asks: Selection,
    /// Where mentions are chosen (`mentions::scope`).
    scope: SharedString,
    available: bool,
    persistent: bool,
    busy: bool,
    templates: Vec<InputTemplate>,
}

/// What a search for a mention found.
#[derive(Clone, Debug, Default, Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "each")]
    entries: Vec<Mention>,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    notice: SharedString,
}

/// What is looked for: where, which kind, and what of it is written. Apps are asked for whole.
type Search = (SharedString, mentions::Kind, String);

type Pending = Shared<Task<()>>;

pub struct Assist {
    seen: Seen,
    open: bool,
    pub offered: Offered,
    /// What its agent is given, whose commands and skills are offered.
    given: Option<Arc<Inventory>>,
    /// Whose commands were read for a message that begins with `/`.
    asked: Option<Selection>,
    pending: Option<Pending>,
    /// Counts the readings, so that an answer that comes late changes nothing.
    reading: u64,
    /// Why the commands could not be read.
    trouble: Option<SharedString>,
    chosen: Option<Command>,
    error: Option<SharedString>,
    searched: Option<Search>,
    search: Option<Task<()>>,
    found: Option<Found>,
    /// Why the search failed.
    lost: Option<SharedString>,
    apps: Option<(SharedString, Found, Millis)>,
}

/// What the field holds after a choice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub text: String,
    pub caret: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Chosen {
    Writes(Written),
    /// A mention, which Codex takes by what it names.
    Names(Written, Mention),
    /// The app does this command, and the rest stays in the field.
    Does(SharedString, String),
    /// The template of this id is filled in, and the rest stays in the field.
    Fills(SharedString, String),
}

/// What the list says, whichever of the two it is.
pub struct Listed {
    pub label: &'static str,
    /// It names files or apps, rather than commands.
    pub names: bool,
    pub options: Vec<Offer>,
    /// What it says while it offers nothing.
    pub empty: SharedString,
}

fn supports(provider: Provider, kind: mentions::Kind) -> bool {
    match provider {
        Provider::Codex => true,
        Provider::Claude => kind == mentions::Kind::File,
        Provider::Gemini => false,
    }
}

impl Assist {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let offered = Offered::new(cx);
        let sources = cx.model().sources.clone();
        cx.new(|cx: &mut Context<Self>| {
            // An account's skills, plugins or servers changed.
            cx.subscribe(&sources, |assist, _, _: &Changed, cx| {
                assist.apps = None;
                assist.chosen = None;
                assist.asked = None;
                assist.searched = None;
                assist.follow(cx);
            })
            .detach();
            Self {
                seen: Seen::default(),
                open: false,
                offered,
                given: None,
                asked: None,
                pending: None,
                reading: 0,
                trouble: None,
                chosen: None,
                error: None,
                searched: None,
                search: None,
                found: None,
                lost: None,
                apps: None,
            }
        })
    }

    /// Looks at the field again. `typed`: its user wrote in it or moved its caret, which opens the
    /// list where there is something to complete; a draft that comes back opens none.
    pub fn see(
        &mut self,
        standing: &Standing,
        text: SharedString,
        caret: usize,
        persistent: bool,
        typed: bool,
        cx: &mut Context<Self>,
    ) {
        let seen = Seen {
            caret,
            asks: {
                let model = cx.model();
                let workspace = model.workspace.read(cx);
                Selection::next(workspace, model.next.read(cx), cx).unwrap_or_default()
            },
            scope: standing.scope.clone(),
            available: standing.available,
            persistent,
            busy: standing.running.is_some(),
            templates: match text.starts_with('/') {
                true => cx
                    .model()
                    .workspace
                    .read(cx)
                    .settings()
                    .input_templates
                    .clone(),
                false => Vec::new(),
            },
            text,
        };
        if seen == self.seen && !typed {
            return;
        }
        let before = std::mem::replace(&mut self.seen, seen);
        let another = before.scope != self.seen.scope;
        if another || before.asks != self.seen.asks {
            (self.chosen, self.error) = (None, None);
            self.open = false;
        }
        if another {
            self.apps = None;
        }
        if typed {
            let query = commands::query(&self.seen.text, self.seen.caret);
            self.open = query.is_some() || self.mention().is_some();
            self.error = None;
        }
        let written = before.text != self.seen.text;
        // A draft that came back leaves nothing of what was chosen for another.
        if written && !self.seen.text.starts_with('/') {
            (self.chosen, self.error) = (None, None);
        }
        if self.seen.text.is_empty() {
            self.open = false;
        }
        if written || before.caret != self.seen.caret {
            let offered = self.offered.clone();
            cx.defer(move |cx| offered.restart(cx));
        }
        self.follow(cx);
    }

    /// Whether the field holds something else than it did as it was last looked at.
    pub fn differs(&self, text: &str, caret: usize) -> bool {
        self.seen.text != text || self.seen.caret != caret
    }

    /// The mention being written, where its agent takes one.
    fn mention(&self) -> Option<mentions::Query> {
        let query = mentions::query(&self.seen.text, self.seen.caret)?;
        supports(self.seen.asks.provider, query.kind).then_some(query)
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        self.read(cx);
        self.look(cx);
        cx.notify();
    }

    /// Reads the commands as a message begins with `/`, or its place moves.
    fn read(&mut self, cx: &mut Context<Self>) {
        let asks = self.seen.asks.clone();
        let needs = self.seen.available
            && asks.provider != Provider::Gemini
            && self.seen.text.starts_with('/');
        let wanted = needs.then(|| asks.clone());
        if wanted == self.asked {
            return;
        }
        self.asked = wanted;
        self.reading += 1;
        (self.trouble, self.pending, self.given) = (None, None, None);
        if !needs {
            return;
        }
        // What was read before shows while it is read again.
        let sources = cx.model().sources.clone();
        self.given = sources.read(cx).known(&asks);
        let asked = sources.update(cx, |sources, cx| sources.read(&asks, cx));
        let reading = self.reading;
        let pending = cx.spawn(async move |assist, cx| {
            let read = asked.await;
            let _ = assist.update(cx, |assist, cx| {
                if reading != assist.reading {
                    return;
                }
                assist.pending = None;
                match read {
                    Ok(given) => {
                        if given.commands.is_none() {
                            let old = "Update Agent Studio on the selected computer to use \
                                       commands and skills.";
                            assist.trouble = Some(old.into());
                        }
                        assist.given = Some(given);
                    }
                    Err(_) => {
                        let again = "Could not refresh commands. Reopen / to retry.";
                        assist.trouble = Some(again.into());
                    }
                }
                cx.notify();
            });
        });
        self.pending = Some(pending.shared());
    }

    /// Looks for what the mention being written names.
    fn look(&mut self, cx: &mut Context<Self>) {
        let wanted = self.mention().filter(|_| self.open && self.seen.available);
        let wanted: Option<Search> = wanted.map(|query| {
            let term = match query.kind {
                // Their names filter one list here: typing asks for no other.
                mentions::Kind::App => String::new(),
                mentions::Kind::File => query.written,
            };
            (self.seen.scope.clone(), query.kind, term)
        });
        if wanted == self.searched {
            return;
        }
        self.searched = wanted.clone();
        (self.found, self.lost, self.search) = (None, None, None);
        let Some((scope, kind, term)) = wanted else {
            return;
        };
        if let (mentions::Kind::App, Some((at, found, read))) = (kind, &self.apps)
            && *at == scope
            && format::now() - read < APPS_KEPT
        {
            self.found = Some(found.clone());
            return;
        }
        let asks = &self.seen.asks;
        let arguments = json!({
            "provider": asks.provider.id(), "connectionId": asks.connection,
            "conversationId": asks.chat, "location": asks.location, "kind": kind.id(),
            "query": term,
        });
        let host = cx.model().workspace.read(cx);
        let host = host.host_of(asks.connection.as_deref());
        self.search = Some(cx.spawn(async move |assist, cx| {
            cx.background_executor().timer(PAUSE).await;
            let asked = cx.update(|cx| {
                let client = &cx.model().client;
                client.at::<Found>(&host, "search_mentions", arguments)
            });
            let found = asked.await;
            let _ = assist.update(cx, |assist, cx| {
                assist.search = None;
                match found {
                    Ok(found) => {
                        if kind == mentions::Kind::App {
                            assist.apps = Some((scope, found.clone(), format::now()));
                        }
                        assist.found = Some(found);
                    }
                    Err(error) => assist.lost = Some(error.into()),
                }
                cx.notify();
            });
        }));
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            self.look(cx);
            cx.notify();
        }
    }

    /// Whether `text` begins with a command that is offered.
    pub fn names_command(&self, text: &str) -> bool {
        let token = commands::token(text);
        token.is_some_and(|token| {
            self.commands()
                .iter()
                .any(|own| own.name.strip_prefix('/') == Some(token))
        })
    }

    fn commands(&self) -> Vec<Command> {
        let seen = &self.seen;
        let given = self.given.as_deref().filter(|_| seen.available);
        let mut all = commands::choices(seen.asks.provider, given, seen.persistent);
        all.retain(|command| !seen.busy || command.name != "/instructions");
        all.extend(commands::of_templates(&seen.templates));
        all
    }

    fn mentioned(&self, query: &mentions::Query) -> Vec<Mention> {
        let entries = self.found.iter().flat_map(|found| &found.entries);
        let term = query.written.to_lowercase();
        let named = entries.filter(|mention| {
            let names = format!("{} {}", mention.name, mention.token).to_lowercase();
            query.kind == mentions::Kind::File || names.contains(&term)
        });
        named.cloned().collect()
    }

    /// What the open list shows.
    pub fn listed(&self) -> Option<Listed> {
        if !self.open {
            return None;
        }
        let seen = &self.seen;
        let Some(query) = self.mention() else {
            let written = commands::query(&seen.text, seen.caret).unwrap_or_default();
            let loading = self.pending.is_some();
            return Some(Listed {
                label: "Commands and skills",
                names: false,
                options: commands::listed(&commands::filtered(&self.commands(), written)),
                empty: match &self.trouble {
                    _ if loading => "Looks for commands and skills…".into(),
                    Some(trouble) => trouble.clone(),
                    None => "Nothing by that name.".into(),
                },
            });
        };
        let apps = query.kind == mentions::Kind::App;
        let (label, icon, none) = match apps {
            true => ("Apps", "shapes", "No app by that name."),
            false => ("Files", "file-text", "No file by that name."),
        };
        let choice = |mention: Mention| {
            let (name, note) = match apps {
                true => (mention.token, Some(mention.name)),
                false => (mention.name, None),
            };
            Offer {
                id: mention.path.clone(),
                group: label.into(),
                title: Some(mention.path),
                icon,
                name,
                note,
            }
        };
        let searching = self.search.is_some();
        Some(Listed {
            label,
            names: true,
            options: self.mentioned(&query).into_iter().map(choice).collect(),
            empty: match &self.lost {
                _ if !seen.available => "Connect the selected agent to search mentions.".into(),
                _ if searching => "Looks…".into(),
                Some(lost) => lost.clone(),
                None => none.into(),
            },
        })
    }

    /// What stands under the field: why the message stays, and what the open list leaves out.
    pub fn notice(&self) -> Option<(SharedString, bool)> {
        if let Some(error) = &self.error {
            return Some((error.clone(), true));
        }
        if !self.open {
            return None;
        }
        let Some(query) = self.mention() else {
            return self.trouble.clone().map(|trouble| (trouble, false));
        };
        let found = self.found.as_ref()?;
        let cut = match (found.truncated, query.kind) {
            (false, _) => "",
            (_, mentions::Kind::App) => "Catalog is limited; some apps may not appear.",
            _ => "Showing limited results. Narrow your search.",
        };
        let said = format!("{} {cut}", found.notice);
        let said = said.trim().to_owned();
        (!said.is_empty()).then(|| (said.into(), false))
    }

    /// What choosing the option `id` makes of the field.
    pub fn choose(&mut self, id: &str, cx: &mut Context<Self>) -> Option<Chosen> {
        let chosen = match self.mention() {
            Some(query) => self.choose_mention(id, &query),
            None => self.choose_command(id),
        }?;
        self.open = false;
        self.look(cx);
        cx.notify();
        Some(chosen)
    }

    fn choose_mention(&self, id: &str, query: &mentions::Query) -> Option<Chosen> {
        if !self.seen.available {
            return None;
        }
        let mut entries = self.found.iter().flat_map(|found| &found.entries);
        let mention = entries.find(|mention| mention.path == id)?.clone();
        let (before, after) = (&self.seen.text[..query.start], &self.seen.text[query.end..]);
        let space = match after.starts_with(char::is_whitespace) {
            true => "",
            false => " ",
        };
        let written = Written {
            caret: before.len() + mention.token.len() + 1,
            text: format!("{before}{}{space}{after}", mention.token),
        };
        Some(Chosen::Names(written, mention))
    }

    fn choose_command(&mut self, id: &str) -> Option<Chosen> {
        let all = self.commands();
        let command = all.into_iter().find(|command| command.id == id)?;
        let text = self.seen.text.clone();
        let end = commands::token(&text).map_or(self.seen.caret, |token| token.len() + 1);
        let rest = text[end..].trim_start();
        if command.kind == Kind::Template {
            let id = SharedString::from(id.trim_start_matches("template:").to_owned());
            return Some(Chosen::Fills(id, rest.to_owned()));
        }
        if command.kind == Kind::App {
            let name = SharedString::from(command.name[1..].to_owned());
            return Some(match &*name {
                "help" => Chosen::Writes(Written {
                    text: match rest.is_empty() {
                        true => "/".into(),
                        false => format!("/ {rest}"),
                    },
                    caret: 1,
                }),
                _ => Chosen::Does(name, rest.to_owned()),
            });
        }
        let written = Written {
            text: format!("{} {rest}", command.name),
            caret: command.name.len() + 1,
        };
        self.chosen = Some(command);
        Some(Chosen::Writes(written))
    }
}
