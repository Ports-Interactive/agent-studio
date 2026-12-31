//! Each account once, each computer as a column: where it is signed in, and a press to sign it in where it
//! is not.
use super::{
    add::AddAccount,
    computer_dialog::{AddComputer, ComputerDialog},
    letting_go, manage, short_names,
    sign_in::SignIn,
    standing::{Standing, Status, own_sign_in_blocked},
};
use crate::{
    composer,
    kit::{self, Child, El, Press, danger, dot, el, icon, item, menu, sideways_by},
    look::HasLook,
    model::{
        HasModel, Place, Provider, Start, fleet,
        settings::{Account, ComputerView},
    },
    ui::account_color,
};
use gpui_kit::{
    App, ClipboardItem, Context, IntoElement, Render, ScrollHandle, SharedString, Task, Window,
};
use serde::de::IgnoredAny;
use serde_json::json;
use std::time::Duration;

/// How often WSL is asked what runs while the page shows.
const WSL: Duration = Duration::from_secs(15);
/// The agents, in the order the page has them.
const AGENTS: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Gemini];

pub struct Matrix {
    /// Why what was asked for on the page itself failed.
    error: Option<SharedString>,
    /// How far its computers are scrolled beside the names, where not all of them have room.
    across: ScrollHandle,
    _polls: Task<()>,
}

fn shows(cx: &App) -> bool {
    let model = cx.model();
    *model.nav.read(cx).place() == Place::Settings && model.frame.read(cx).setting == "accounts"
}

/// What a cell of the matrix shows, and what a press of it does.
struct Cell {
    class: &'static str,
    mark: Child,
    /// All of how the account is there, which is its name.
    says: String,
    /// The same without the account's name, beside which it stands.
    title: String,
    off: bool,
}

impl Matrix {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe(&model.accounts, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.clis, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.sign_ins, |_, _, cx| cx.notify()).detach();
        cx.observe(&model.cli_updates, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&model.link, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&model.nav, window, |page, _, window, cx| {
            page.follow(window, cx)
        })
        .detach();
        let polls = crate::usage::while_shown(shows, WSL, Self::look, window, cx);
        cx.defer_in(window, |page, window, cx| page.follow(window, cx));
        Self {
            error: None,
            across: ScrollHandle::new(),
            _polls: polls,
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let clis = cx.model().clis.clone();
        clis.update(cx, |clis, cx| drop(clis.find_distributions(cx)));
    }

    /// The page was opened for an account: its sign-in opens, or what can be done about it.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nav = cx.model().nav.clone();
        if !shows(cx) || nav.read(cx).highlighted.is_none() {
            return;
        }
        let Some(connection) = nav.update(cx, |nav, _| nav.highlighted.take()) else {
            return;
        };
        let standing = Standing::of(cx);
        let Some(own) = standing.fleet.connection(&connection) else {
            return;
        };
        let Some(account) = standing.fleet.account(&own.account_id) else {
            return;
        };
        let signs_in = standing.signs_in(own, account.provider)
            && matches!(standing.status(own), Status::SignInNeeded | Status::Unsure);
        let account = account.id.clone();
        match signs_in {
            true => SignIn::of(&connection, window, cx),
            false => manage(&account, None, window, cx),
        }
    }

    /// Looks at every computer's CLIs and accounts again.
    fn refresh(cx: &mut App) {
        let clis = cx.model().clis.clone();
        let looked = clis.update(cx, |clis, cx| clis.refreshed(cx));
        cx.spawn(async move |cx| {
            looked.await;
            cx.update(|cx| {
                crate::usage::read_all(true, cx);
                kit::tell("Looked at every computer again.", cx);
            });
        })
        .detach();
    }

    /// Lets go of a computer with nothing on it.
    fn forget(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let id = id.clone();
        let workspace = cx.model().workspace.read(cx);
        let kept = workspace.keep_settings(move |raw| {
            let computers = fleet::entries(fleet::registry(raw), "computers");
            computers.retain(|known| known["id"] != *id);
        });
        cx.spawn(async move |page, cx| {
            let kept = kept.await;
            let _ = page.update(cx, |page, cx| {
                page.error = kept.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
    }

    /// What can be done with a computer, at its name.
    fn computer_menu(
        page: &gpui_kit::WeakEntity<Self>,
        view: &ComputerView,
        cx: &App,
    ) -> Vec<Child> {
        let standing = Standing::of(cx);
        let own = standing.own_computer() == Some(&view.id);
        let mut entries: Vec<Child> = Vec::new();
        if own {
            let renames = item("Rename").icon("pencil");
            entries.push(renames.press(ComputerDialog::open).into());
        }
        let adds = !standing.addable(&view.id).is_empty();
        let on = view.id.clone();
        entries.push(
            item("New account here")
                .icon("plus")
                .off(!adds)
                .press(move |window, cx| AddAccount::open(Some(&on), window, cx))
                .into(),
        );
        entries.push(
            item("Look for its agents again")
                .icon("refresh-cw")
                .press(|_, cx| Self::refresh(cx))
                .into(),
        );
        if let Some(power) = Self::power(&standing, view) {
            entries.push(power);
        }
        let clis = Self::clis(&standing, view);
        if !clis.is_empty() {
            entries.push(el("hr").into());
            entries.extend(clis);
        }
        if view.environments.is_empty() {
            let (page, id) = (page.clone(), view.id.clone());
            entries.push(el("hr").into());
            entries.push(
                item("Forget it")
                    .icon("trash")
                    .danger()
                    .press(move |_, cx| {
                        let _ = page.update(cx, |page, cx| page.forget(&id, cx));
                    })
                    .into(),
            );
        }
        entries
    }

    /// Where the CLI of each agent is on this computer or in its distribution, which a press copies.
    fn clis(standing: &Standing, view: &ComputerView) -> Vec<Child> {
        let here = view
            .environments
            .iter()
            .filter(|place| standing.is_here(&place.id));
        let known = here.filter_map(|place| standing.clis.inventory(&place.id));
        let paths = known.flat_map(|known| {
            AGENTS.into_iter().filter_map(|agent| {
                let path = known.entry(agent)?.path.clone()?;
                let entry = item(agent.name())
                    .icon("terminal")
                    .note(path.clone())
                    .title(path.clone());
                let entry = entry.press(move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.to_string()));
                    kit::tell("Copied.", cx);
                });
                Some(entry.into())
            })
        });
        paths.collect()
    }

    /// What starts a WSL distribution or ends it, where Windows says which it does.
    fn power(standing: &Standing, view: &ComputerView) -> Option<Child> {
        let place = view.environments.first().filter(|_| view.wsl)?;
        let runs = match standing.state(view).0 {
            "WSL running" => true,
            "WSL stopped" => false,
            _ => return None,
        };
        let name = place
            .distribution
            .clone()
            .unwrap_or_else(|| view.name.clone());
        let does = if runs { "Stop" } else { "Start" };
        let id = place.id.clone();
        let entry = item(format!("{does} {name}")).icon("power");
        let entry = entry.press(move |window, cx| match runs {
            true => Self::stop_distribution(&id, &name, window, cx),
            false => Self::set_running(&id, &name, true, cx),
        });
        Some(entry.into())
    }

    /// Asks before all that runs in the distribution `name` ends.
    fn stop_distribution(
        id: &SharedString,
        name: &SharedString,
        window: &mut Window,
        cx: &mut App,
    ) {
        let rows = cx.model().workspace.read(cx).rows();
        let there = rows.filter(|row| {
            let on = row.location.as_ref().map(|location| location.execution());
            on == Some(id) && row.running().is_some()
        });
        let there: Vec<SharedString> = there.map(|row| row.id.clone()).collect();
        let text = match there.len() {
            0 => "It starts again with the next message.".to_owned(),
            1 => "A reply stops with it.".to_owned(),
            count => format!("{count} replies stop with it."),
        };
        let (id, stops) = (id.clone(), name.clone());
        kit::sure(format!("Stop {name}?"), "Stop")
            .danger()
            .text(text)
            .ask(
                move |_, cx| {
                    let replies = cx.model().replies.clone();
                    for chat in &there {
                        replies
                            .update(cx, |replies, cx| replies.stop(chat, cx))
                            .detach();
                    }
                    Self::set_running(&id, &stops, false, cx);
                },
                window,
                cx,
            );
    }

    /// Has Windows start the distribution `name`, or end it.
    fn set_running(id: &SharedString, name: &SharedString, running: bool, cx: &mut App) {
        let model = cx.model().clone();
        let asked = json!({ "environmentId": id, "running": running });
        let asked = model.client.call::<IgnoredAny>("set_wsl_running", asked);
        let says = match running {
            true => format!("{name} runs."),
            false => format!("{name} has stopped."),
        };
        cx.spawn(async move |cx| {
            let did = asked.await;
            // How it stands now is Windows' to say, whatever came of it.
            let looked = cx.update(|cx| model.clis.update(cx, |clis, cx| clis.refreshed(cx)));
            looked.await;
            cx.update(|cx| kit::tell(did.err().unwrap_or(says), cx));
        })
        .detach();
    }

    fn head(computers: &[ComputerView], cx: &Context<Self>) -> El {
        let standing = Standing::of(cx);
        let names = short_names(computers).into_iter();
        let columns = computers.iter().zip(names).map(|(view, name)| {
            let (state, up) = standing.state(view);
            let system = view.name.split(" · ").nth(1).map(ToOwned::to_owned);
            let system = system.or_else(|| {
                let place = view.environments.first()?;
                Some(match place.platform.as_ref() {
                    "windows" => "Windows".into(),
                    "macos" => "macOS".into(),
                    "linux" => "Linux".into(),
                    "wsl" => "WSL".into(),
                    other => other.to_owned(),
                })
            });
            let quiet = ["This computer", "Online", "WSL running", ""].contains(&state);
            let says = match (up && quiet, system) {
                // As its makers write it.
                (true, Some(system)) => system,
                (_, _) => first_large(state.trim_start_matches("WSL ")),
            };
            let (page, own) = (cx.weak_entity(), view.clone());
            el("button")
                .key(SharedString::from(format!("computer/{}", view.id)))
                .says(match says == first_large(state) {
                    true => format!("{}, {state}", view.name),
                    false => format!("{}, {state}, {says}", view.name),
                })
                .title(format!("{}, {state}", view.name))
                .child(icon(standing.icon(view), 15.))
                .child(el("b").child(name))
                .child(el("small").child(says))
                .press(move |press, window, cx| {
                    let (page, own) = (page.clone(), own.clone());
                    menu("computer", press).ends().label("Computer").open(
                        move |_, cx| Self::computer_menu(&page, &own, cx),
                        window,
                        cx,
                    );
                })
        });
        let columns: Vec<El> = columns.collect();
        el("div.mx-row.mx-head").children(columns)
    }

    /// How many accounts of `agent` a computer has, or how it comes by its CLI.
    fn on_computer(agent: Provider, view: &ComputerView, cx: &App) -> El {
        let standing = Standing::of(cx);
        let count = standing.accounts_on(&view.id, agent).len();
        let here = view
            .environments
            .iter()
            .find(|place| standing.is_here(&place.id));
        let key = |what: &str| SharedString::from(format!("{what}/{}/{}", agent.id(), view.id));
        if let Some(place) = here.filter(|_| view.wsl && agent != Provider::Gemini) {
            let installing = standing.clis.is_installing(&place.id, agent);
            let failed = standing.clis.install_error(&place.id, agent).cloned();
            if installing {
                let says = format!("Installs {} on {}…", agent.name(), view.name);
                return el("span.mx").title(says).child(el("i.light.work"));
            }
            if standing.clis.lacks(&place.id, agent) {
                let says = format!("Install {} on {}", agent.name(), view.name);
                let hint = failed.map_or(says.clone(), |error| format!("{says}. {error}"));
                let id = place.id.clone();
                return el("button.mx")
                    .key(key("install"))
                    .says(says)
                    .title(hint)
                    .child(icon("download", 14.))
                    .press(move |_, _, cx| super::install(agent, &id, cx));
            }
        }
        // The CLI's own login, which becomes an account once the CLI is found.
        if count == 0 && !view.wsl && here.is_some() {
            let status = standing.own_login(agent);
            let blocked = own_sign_in_blocked(status, agent);
            let sign_ins = cx.model().sign_ins.read(cx);
            let waits = sign_ins.waits(agent.id());
            let ready = status.is_some_and(|status| status.auth == "ready");
            let says = blocked
                .clone()
                .unwrap_or_else(|| format!("Sign in to {}", agent.name()));
            let mark: Child = match waits {
                true => el("i.light.work").into(),
                false => icon("plus", 14.).into(),
            };
            let on = view.id.clone();
            if !ready {
                return el("button.mx")
                    .key(key("own-login"))
                    .says(says.clone())
                    .title(says)
                    .disabled(blocked.is_some())
                    .child(mark)
                    .press(move |_, window, cx| SignIn::open(agent, None, &on, window, cx));
            }
        }
        el("small").child(if count > 0 {
            count.to_string()
        } else {
            String::new()
        })
    }

    /// The agent's version on this computer.
    fn version(agent: Provider, cx: &App) -> Option<SharedString> {
        let here = cx.model().workspace.read(cx).installation()?.id.clone();
        let updates = cx.model().cli_updates.read(cx).updates()?;
        let mut statuses = updates.statuses.iter();
        let own = statuses.find(|own| own.provider == agent && own.environment_id == here)?;
        own.version.clone()
    }

    fn cell(account: &Account, view: &ComputerView, cx: &App) -> El {
        let standing = Standing::of(cx);
        let own = standing
            .connections_on(&account.id, Some(&view.id))
            .first()
            .copied();
        let named = |says: &str| {
            let says = format!("on {}: {says}", view.name);
            (format!("{} {says}", account.name), first_large(&says))
        };
        let plus = || -> Child { icon("plus", 14.).into() };
        let sign_ins = cx.model().sign_ins.read(cx);
        let cell = match own {
            None => {
                // Antigravity keeps no accounts apart but on Windows.
                let never = account.provider == Provider::Gemini
                    && !view
                        .environments
                        .iter()
                        .any(|place| place.platform == "windows");
                if never {
                    return el("span.mx");
                }
                let connectable = standing.connectable(account);
                let off = !connectable.iter().any(|own| own.id == view.id);
                let why = match standing.state(view) {
                    _ if !off => String::new(),
                    (state, false) => format!(": {}", first_small(state)),
                    // Its CLI is not known there, or that computer signs in by itself.
                    _ => format!(": only on {} itself", view.name),
                };
                Cell {
                    class: "",
                    mark: plus(),
                    says: format!("Sign {} in on {}{why}", account.name, view.name),
                    title: format!("Sign in on {}{why}", view.name),
                    off,
                }
            }
            Some(own) if sign_ins.waits(&own.id) => {
                let (says, title) = named("finish signing in in your browser");
                Cell {
                    class: "busy",
                    mark: el("i.light.work").into(),
                    says,
                    title,
                    off: false,
                }
            }
            Some(own) => {
                let status = standing.status(own);
                let check = || -> Child { icon("check", 14.).into() };
                let warns = || -> Child { icon("circle-alert", 14.).into() };
                let (class, mark) = match status {
                    Status::Connected => ("on", check()),
                    Status::Checking => ("off", check()),
                    Status::Offline => ("off", check()),
                    Status::NoCli => ("off", icon("download", 14.).into()),
                    _ => ("warn", warns()),
                };
                // What its CLI said of it, where that is no more than signed in.
                let known = standing
                    .status_of(&own.id)
                    .filter(|_| standing.is_here(&own.environment_id));
                let why = known
                    .map(|known| known.detail.as_ref())
                    .filter(|why| !why.is_empty());
                let (says, title) = match (status, why) {
                    (Status::Connected, _) => {
                        (named("Signed in").0, format!("Signed in on {}", view.name))
                    }
                    (Status::CheckFailed | Status::NoCli | Status::Unsure, Some(why)) => {
                        named(&format!("{}. {why}", status.text()))
                    }
                    _ => named(status.text()),
                };
                Cell {
                    class,
                    mark,
                    says,
                    title,
                    off: false,
                }
            }
        };
        let connection = own.map(|own| own.id.clone());
        let status = own.map(|own| standing.status(own));
        let signs = own.is_none_or(|own| standing.signs_in(own, account.provider));
        let opens = match status {
            None => true,
            Some(Status::SignInNeeded | Status::Unsure | Status::CheckFailed) => signs,
            Some(_) => own.is_some_and(|own| sign_ins.waits(&own.id)),
        };
        let (provider, id, view, name) = (
            account.provider,
            account.id.clone(),
            view.clone(),
            account.name.clone(),
        );
        let button = el("button.mx")
            .key(SharedString::from(format!("cell/{id}/{}", view.id)))
            .says(cell.says)
            .title(cell.title)
            .disabled(cell.off)
            .child(cell.mark);
        let button = match cell.class {
            "" => button,
            class => button.class(class),
        };
        button.press(move |press, window, cx| match (&connection, opens) {
            (Some(connection), false) => {
                Self::signed_menu(press, &id, &name, connection, &view, provider, window, cx);
            }
            _ => SignIn::open(provider, Some(id.clone()), &view.id, window, cx),
        })
    }

    /// What can be done where an account is signed in.
    #[allow(clippy::too_many_arguments, reason = "all of what the menu names")]
    fn signed_menu(
        press: &Press,
        account: &SharedString,
        name: &SharedString,
        connection: &SharedString,
        view: &ComputerView,
        provider: Provider,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (account, name, connection, view) = (
            account.clone(),
            name.clone(),
            connection.clone(),
            view.clone(),
        );
        menu("signed", press).label(name.clone()).open(
            move |_, cx| {
                let look = cx.look();
                let settings = cx.model().workspace.read(cx).settings();
                let color = account_color(settings.account_color(&account), &look);
                let may = letting_go::may_let_go(&connection, cx);
                let start = Start {
                    provider: Some(provider),
                    connection: Some(connection.clone()),
                    ..Start::default()
                };
                let (managed, on) = (account.clone(), view.id.clone());
                let (leaves, named) = (connection.clone(), view.name.clone());
                let again = connection.clone();
                let says = format!(" {name}, {}", view.name);
                vec![
                    el("div.menu-note")
                        .child(dot(color, None))
                        .child(says)
                        .into(),
                    item("New chat here")
                        .icon("plus")
                        .press(move |_, cx| composer::new_chat(start.clone(), cx))
                        .into(),
                    item("Manage")
                        .icon("settings")
                        .press(move |window, cx| {
                            manage(&managed, Some(on.clone()), window, cx);
                        })
                        .into(),
                    item("Sign in again")
                        .icon("external-link")
                        .off(!Self::signs_in(&connection, cx))
                        .press(move |window, cx| SignIn::of(&again, window, cx))
                        .into(),
                    el("hr").into(),
                    item("Sign out here")
                        .icon("log-out")
                        .danger()
                        .off(!may)
                        .press(move |window, cx| letting_go::sign_out(&leaves, &named, window, cx))
                        .into(),
                ]
            },
            window,
            cx,
        );
    }

    fn signs_in(connection: &str, cx: &App) -> bool {
        let standing = Standing::of(cx);
        let own = standing.fleet.connection(connection);
        own.zip(standing.fleet.account_of(connection))
            .is_some_and(|(own, account)| standing.signs_in(own, account.provider))
    }

    /// The name of an account, and how it is on each computer.
    fn account(account: &Account, computers: &[ComputerView], cx: &Context<Self>) -> [El; 2] {
        let look = cx.look();
        let settings = cx.model().workspace.read(cx).settings();
        let color = account_color(settings.account_color(&account.id), &look);
        let out = settings.fleet.connections_of(&account.id).next().is_none();
        let id = account.id.clone();
        let name = el("button.mx-name")
            .key(SharedString::from(format!("account/{id}")))
            .child(dot(color, Some(10.)))
            .child(el("span.name").child(el("span").child(account.name.clone())))
            .press(move |_, window, cx| manage(&id, None, window, cx));
        let row = || el("div.mx-row").class_if(out, "is-out");
        let cells = computers.iter().map(|view| Self::cell(account, view, cx));
        [row().child(name), row().children(cells)]
    }

    /// What went wrong as the computers were looked at.
    fn troubles(&self, computers: &[ComputerView], cx: &App) -> Vec<SharedString> {
        let standing = Standing::of(cx);
        let mut troubles: Vec<SharedString> = self.error.iter().cloned().collect();
        troubles.extend(standing.clis.trouble.clone());
        for place in computers.iter().flat_map(|view| &view.environments) {
            let known = standing.clis.inventory(&place.id);
            if let Some(error) = known.and_then(|known| known.error.as_ref())
                && standing.is_here(&place.id)
            {
                troubles.push(format!("{}: {error}", place.name).into());
            }
        }
        for view in computers {
            for agent in AGENTS {
                let place = view
                    .environments
                    .iter()
                    .find(|place| standing.is_here(&place.id));
                let failed = place.and_then(|place| standing.clis.install_error(&place.id, agent));
                troubles.extend(failed.cloned());
            }
        }
        troubles
    }
}

fn first_small(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_lowercase);
    first.chain(letters).collect()
}

fn first_large(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

impl Render for Matrix {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("settings/accounts");
        let computers = Standing::of(cx).computers();
        let section = el("div.sections").key("accounts");
        if computers.is_empty() {
            return section.child(el("p.none").child("Looks for the accounts of this computer…"));
        }
        let accounts = cx
            .model()
            .workspace
            .read(cx)
            .settings()
            .fleet
            .accounts
            .clone();
        // The names stay in sight while the computers scroll beside them, each row in two parts.
        let mut names = Vec::new();
        let mut columns = vec![Self::head(&computers, cx)];
        for agent in AGENTS {
            let name = el("b")
                .child(agent.name())
                .children(Self::version(agent, cx).map(|version| el("small").child(version)));
            let counts = computers
                .iter()
                .map(|view| Self::on_computer(agent, view, cx));
            names.push(el("div.mx-row.mx-agent").child(name));
            columns.push(el("div.mx-row.mx-agent").children(counts));
            for account in accounts.iter().filter(|own| own.provider == agent) {
                let [name, cells] = Self::account(account, &computers, cx);
                names.push(name);
                columns.push(cells);
            }
        }
        let across = el("div.mx-across").child(el("div.mx-cols").children(columns));
        let across = sideways_by("accounts/computers", &self.across, across, window, cx);
        let matrix = el("div.matrix")
            .own("--n", computers.len())
            .child(el("div.mx-names").children(names))
            .child(across);
        let adds = |key: &'static str, sign: &'static str, name: &'static str| {
            crate::kit::el_of(sign)
                .key(key)
                .child(icon("plus", 14.))
                .child(name)
        };
        let troubles = self.troubles(&computers, cx).into_iter().map(danger);
        section.child(matrix).children(troubles).child(
            el("div.acts")
                .child(
                    adds("add-account", "button.go", "Account")
                        .press(|_, window, cx| AddAccount::open(None, window, cx)),
                )
                .child(
                    adds("add-computer", "button.soft", "Computer")
                        .press(|_, window, cx| AddComputer::open(window, cx)),
                ),
        )
    }
}
