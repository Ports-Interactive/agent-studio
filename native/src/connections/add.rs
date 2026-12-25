//! Another account of an agent on one computer, a profile of its own that signs in as soon as it is
//! saved. An account that is connected elsewhere already keeps its name.
use super::{
    forms::{named, open_dialog, text_state, trouble},
    sign_in::SignIn,
    standing::Standing,
    swatches::Swatches,
};
use crate::{
    format,
    kit::{self, Choice, cancel, dialog, el, go, opt, pick, tabs},
    model::{HasModel, Provider, account_colors::PALETTE, accounts::ProviderStatus, fleet, new_id},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, Render, SharedString, Task,
    Window, base::input::InputState,
};
use serde_json::json;

const NAME: &str = "add-account";
/// The agents, in the order the page has them.
const AGENTS: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Gemini];

/// How an account stands until it signs in, which its CLI would say too.
pub fn signed_out(provider: Provider) -> ProviderStatus {
    ProviderStatus {
        id: provider.id().into(),
        installed: true,
        auth: "login".into(),
        detail: "Sign in to connect this account.".into(),
        ..ProviderStatus::default()
    }
}

/// Whose a connection is that is made.
pub enum Whose {
    /// An account the user has already.
    Known(SharedString),
    New {
        id: SharedString,
        name: String,
        color: SharedString,
    },
}

/// Makes a connection for an account of `provider` in `environment`, with the account where that is new,
/// and answers the connection once it was saved.
pub fn connect(
    provider: Provider,
    whose: Whose,
    environment: &SharedString,
    cx: &mut App,
) -> Task<Result<SharedString, String>> {
    let standing = Standing::of(cx);
    if let Whose::Known(account) = &whose
        && let mut connections = standing.fleet.connections_of(account)
        && let Some(own) = connections.find(|own| own.environment_id == *environment)
    {
        return Task::ready(Ok(own.id.clone()));
    }
    if !standing.has_cli(environment, provider) {
        let name = provider.name();
        return Task::ready(Err(format!(
            "Install the {name} CLI on that computer first."
        )));
    }
    let here = standing.is_here(environment);
    let connection = new_id();
    let (account, added, color) = match whose {
        Whose::Known(account) => (account, None, None),
        Whose::New { id, name, color } => {
            let added = json!({
                "id": id, "name": name, "provider": provider.id(), "purpose": "personal",
            });
            (id, Some(added), Some(color))
        }
    };
    let connected = json!({
        "id": connection, "environmentId": environment, "accountId": account,
        "profile": "isolated",
    });
    // It waits for its sign-in, rather than for a check that would find just that.
    if here {
        let accounts = cx.model().accounts.clone();
        accounts.update(cx, |accounts, cx| {
            accounts.learn(&connection, signed_out(provider), cx);
        });
    }
    let at = format::iso(format::now());
    let saved = cx.model().workspace.read(cx).keep_settings(move |raw| {
        let own = fleet::registry(raw);
        fleet::entries(own, "accounts").extend(added.clone());
        fleet::entries(own, "connections").push(connected.clone());
        if let Some(color) = &color {
            fleet::choose_color(raw, &account, color, &at);
        }
    });
    cx.spawn(async move |cx| {
        let saved = saved.await;
        cx.update(|cx| {
            let model = cx.model().clone();
            if let Err(error) = saved {
                model
                    .accounts
                    .update(cx, |accounts, cx| accounts.forget(&connection, cx));
                return Err(error);
            }
            let fleet = &model.workspace.read(cx).settings().fleet;
            let own = fleet.connection(&connection);
            // One that borrows its account's Windows login has nothing to sign in to.
            if own.is_some_and(|own| fleet.lending(own).is_some()) {
                model
                    .accounts
                    .update(cx, |accounts, cx| accounts.check(&connection, cx));
                model.clis.update(cx, |clis, cx| clis.refresh(cx));
            }
            Ok(connection)
        })
    })
}

pub struct AddAccount {
    provider: Provider,
    /// The computer it signs in on, as the page names one.
    view: SharedString,
    name: Entity<InputState>,
    color: SharedString,
    colors: Swatches,
    busy: bool,
    error: Option<SharedString>,
}

impl AddAccount {
    /// Opens it for the computer `view`, or for the first that takes one.
    pub fn open(view: Option<&SharedString>, window: &mut Window, cx: &mut App) {
        let standing = Standing::of(cx);
        let computers = standing.computers();
        let takes = |id: &SharedString| !standing.addable(id).is_empty();
        let view = view.cloned().filter(|id| takes(id));
        let view = view.or_else(|| {
            let mut ids = computers.iter().map(|own| own.id.clone());
            ids.find(takes)
        });
        let view = view.or_else(|| computers.first().map(|own| own.id.clone()));
        let Some(view) = view else { return };
        let offered = standing.addable(&view);
        let provider = AGENTS.into_iter().find(|agent| offered.contains(agent));
        // One no account has yet, as far as there is one.
        let settings = cx.model().workspace.read(cx).settings();
        let taken: Vec<&str> = settings
            .fleet
            .accounts
            .iter()
            .filter_map(|account| settings.account_color(&account.id))
            .collect();
        let count = |color: &str| taken.iter().filter(|own| **own == color).count();
        let color = PALETTE
            .into_iter()
            .min_by_key(|color| count(color))
            .unwrap_or("gray");
        let dialog = cx.new(|cx| Self {
            provider: provider.unwrap_or(Provider::Claude),
            view,
            name: text_state("", "Work", Self::add, window, cx),
            color: color.into(),
            colors: Swatches::new(cx),
            busy: false,
            error: None,
        });
        open_dialog(NAME, dialog, window, cx);
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    /// The computers an account of its agent can be added on.
    fn computers(&self, cx: &App) -> Vec<Choice<SharedString>> {
        let standing = Standing::of(cx);
        let computers = standing.computers().into_iter();
        let takes = computers.filter(|own| standing.addable(&own.id).contains(&self.provider));
        takes.map(|own| Choice::new(own.id, own.name)).collect()
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        let standing = Standing::of(cx);
        let place = standing
            .environment_for(&self.view)
            .map(|place| place.id.clone());
        let Some(environment) = place.filter(|_| !self.busy && !name.is_empty()) else {
            return;
        };
        (self.busy, self.error) = (true, None);
        let (provider, view, id) = (self.provider, self.view.clone(), new_id());
        let whose = Whose::New {
            id: id.clone(),
            name,
            color: self.color.clone(),
        };
        let made = connect(provider, whose, &environment, cx);
        cx.spawn_in(window, async move |own, cx| {
            let made = made.await;
            let _ = own.update_in(cx, |own, window, cx| {
                own.busy = false;
                match made {
                    // It goes on with its sign-in.
                    Ok(_) => {
                        kit::shut_dialog(NAME, cx);
                        SignIn::open(provider, Some(id), &view, window, cx);
                    }
                    Err(error) => own.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for AddAccount {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| kit::shut_dialog(NAME, cx);
        let computers = self.computers(cx);
        if !computers.iter().any(|own| own.own == self.view)
            && let Some(first) = computers.first()
        {
            self.view = first.own.clone();
        }
        let agents = AGENTS.map(|agent| (agent, SharedString::from(agent.name()), None));
        let choose = cx.processor(|own: &mut Self, provider, _, cx| {
            own.provider = provider;
            cx.notify();
        });
        let colors = cx.processor(|own: &mut Self, color: &'static str, _, cx| {
            own.color = color.into();
            cx.notify();
        });
        let on = cx.processor(|own: &mut Self, view, _, cx| {
            own.view = view;
            cx.notify();
        });
        let none = computers.is_empty().then(|| {
            let name = self.provider.name();
            el("p.error").child(format!(
                "Install the {name} CLI on one of your computers first."
            ))
        });
        let blocked = self.busy || self.typed(cx).is_empty() || computers.is_empty();
        let own = cx.weak_entity();
        let next = go(if self.busy { "Adds…" } else { "Next" })
            .key("add-account/submit")
            .disabled(blocked)
            .press(move |_, window, cx| {
                let _ = own.update(cx, |own, cx| own.add(window, cx));
            });
        let places = pick("Computer", self.view.clone(), computers, on)
            .off(self.busy)
            .draw();
        dialog(NAME, "New account")
            .size("small")
            .busy(self.busy)
            .on_close(close)
            .first(&self.name.focus_handle(cx))
            .child(tabs("Agent", &self.provider, agents.into(), choose).class("evenly"))
            .child(named("Name", "account-name", &self.name))
            .child(
                el("div.f")
                    .child(el("span").child("Color"))
                    .child(self.colors.draw(&self.color, self.busy, colors, cx)),
            )
            .child(opt(
                "Sign in on",
                None,
                vec![places.key("account-computer").into()],
            ))
            .children(none)
            .children(self.error.as_ref().map(trouble))
            .foot(cancel("Cancel", close).disabled(self.busy))
            .foot(next)
            .draw(window, cx)
    }
}
