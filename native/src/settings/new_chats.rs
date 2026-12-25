//! What new chats begin with: the agent and the model, and the account: the one of its agent that used the
//! least, between those Usage has checked (src/lib/account-balance.ts), the one used last, or one alone.
use super::parts::{Kept, alert, follow_settings, keep, section, then};
use crate::{
    frame,
    kit::{Choice, opt, pick, soft, tell},
    model::{HasModel, Provider, accounts::model_choices, balance, names::selected_model_name},
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window};
use serde_json::{Value, json};
use std::collections::HashSet;

const UNSAVED: &str = "The setting could not be saved.";
/// The order the agents stand in.
const AGENTS: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Gemini];

/// What new chats begin with: an agent and its model.
type Begins = (Provider, SharedString);

/// The account they begin on.
#[derive(Clone, Debug, PartialEq)]
enum On {
    LeastUsed,
    LastUsed,
    /// Whichever was used last, by its connection on this computer.
    Named(SharedString),
}

pub(super) struct NewChats {
    busy: bool,
    error: Option<SharedString>,
}

fn left_out(cx: &App) -> HashSet<SharedString> {
    let settings = cx.model().workspace.read(cx).settings();
    balance::excluded(&settings.preferences, &settings.fleet)
}

/// Whether new chats may start on every one of `connections` as they are balanced.
pub fn takes_new_chats(connections: &[SharedString], cx: &App) -> bool {
    let left_out = left_out(cx);
    !connections
        .iter()
        .any(|connection| left_out.contains(connection))
}

/// Has balancing choose the accounts of `connections` or leave them out, on their computers alone.
pub fn include(connections: &[SharedString], included: bool, cx: &mut App) {
    let settings = cx.model().workspace.read(cx).settings();
    let mut preferences = settings.preferences.clone();
    for connection in connections {
        let excluded = balance::excluded_with(&preferences, &settings.fleet, connection, included);
        preferences.balance_excluded_connections = Some(excluded);
    }
    let excluded = preferences.balance_excluded_connections.unwrap_or_default();
    let excluded = (!excluded.is_empty()).then(|| json!(excluded));
    let settings: Vec<Kept> = vec![
        (&["preferences", "balanceExcludedConnections"], excluded),
        (&["preferences", "balanceExcluded"], None),
    ];
    let saved = keep(settings, cx);
    cx.spawn(async move |cx| {
        if saved.await.is_err() {
            cx.update(|cx| tell(UNSAVED, cx));
        }
    })
    .detach();
}

/// Whether new chats are balanced between accounts.
fn balances(cx: &App) -> bool {
    let workspace = cx.model().workspace.read(cx);
    workspace.settings().preferences.balance_accounts == Some(true)
}

impl NewChats {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            follow_settings(cx, |_, cx| cx.notify());
            Self {
                busy: false,
                error: None,
            }
        })
    }

    fn save(&mut self, settings: Vec<Kept>, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        let saved = keep(settings, cx);
        then(cx, saved, |card, saved, _| {
            card.busy = false;
            card.error = saved.err().map(|()| UNSAVED.into());
        });
        cx.notify();
    }

    /// Has new chats of `provider` begin `on` an account.
    fn begin_on(&mut self, provider: Provider, on: On, cx: &mut Context<Self>) {
        let path: &'static [&'static str] = match provider {
            Provider::Claude => &["preferences", "startByProvider", "claude"],
            Provider::Codex => &["preferences", "startByProvider", "codex"],
            Provider::Gemini => &["preferences", "startByProvider", "gemini"],
        };
        let least = on == On::LeastUsed;
        let named = match &on {
            On::Named(connection) => Some(Value::from(connection.to_string())),
            _ => None,
        };
        let is_named = named.is_some();
        let settings: Vec<Kept> = vec![
            (
                &["preferences", "balanceAccounts"],
                least.then(|| Value::from(true)),
            ),
            (path, named),
        ];
        self.save(settings, cx);
        let next = cx.model().next.clone();
        // The one that is open keeps the account balancing gave it once that is turned off.
        next.update(cx, |next, cx| match is_named {
            true => next.follow_account(cx),
            false => next.follow_balance(least, cx),
        });
    }

    /// The accounts chats of `provider` can begin on, and where they do now.
    fn accounts(provider: Provider, cx: &App) -> (Vec<Choice<On>>, On) {
        let workspace = cx.model().workspace.read(cx);
        let settings = workspace.settings();
        let here = workspace.installation().map(|own| own.id.clone());
        let own = settings.fleet.connections.iter().filter_map(|connection| {
            let account = settings.fleet.account(&connection.account_id)?;
            let is_here = Some(&connection.environment_id) == here.as_ref();
            (is_here && account.provider == provider).then(|| {
                Choice::new(On::Named(connection.id.clone()), account.name.clone())
                    .note(provider.name())
            })
        });
        let mut own: Vec<_> = own.collect();
        // The only one there is, is the one used last.
        if own.len() < 2 {
            own.clear();
        }
        let named = settings.preferences.start_by_provider.get(provider.id());
        let named = named.map(|named| On::Named(named.clone()));
        // One that is gone names nothing any more.
        let named = named.filter(|named| own.iter().any(|choice| choice.own == *named));
        let now = match balances(cx) {
            true => On::LeastUsed,
            false => named.unwrap_or(On::LastUsed),
        };
        let all = [
            Choice::new(On::LeastUsed, "The least used account"),
            Choice::new(On::LastUsed, "The account used last"),
        ];
        (all.into_iter().chain(own).collect(), now)
    }

    /// Has new chats begin with `model` of `provider`, as one that was used last.
    fn begin_with(&mut self, provider: Provider, model: SharedString, cx: &mut Context<Self>) {
        let path: &'static [&'static str] = match provider {
            Provider::Claude => &["preferences", "modelByProvider", "claude"],
            Provider::Codex => &["preferences", "modelByProvider", "codex"],
            Provider::Gemini => &["preferences", "modelByProvider", "gemini"],
        };
        let settings: Vec<Kept> = vec![
            (&["preferences", "lastProvider"], Some(provider.id().into())),
            (path, Some(model.to_string().into())),
        ];
        self.save(settings, cx);
    }

    /// The models to begin with, each with its agent, and the one that is chosen.
    fn models(cx: &mut Context<Self>) -> (Vec<Choice<Begins>>, Begins) {
        let settings = cx.model().workspace.read(cx).settings();
        let preferences = settings.preferences.clone();
        let of = |provider: Provider| {
            let model = preferences.model_by_provider.get(provider.id());
            model.cloned().unwrap_or_default()
        };
        let known: HashSet<Provider> = {
            let accounts = &settings.fleet.accounts;
            accounts.iter().map(|account| account.provider).collect()
        };
        let now = (preferences.last_provider, of(preferences.last_provider));
        let accounts = cx.model().accounts.clone();
        let mut choices = Vec::new();
        for provider in AGENTS {
            if !known.contains(&provider) && provider != now.0 {
                continue;
            }
            let connection = preferences.connection_by_provider.get(provider.id());
            let catalog =
                accounts.update(cx, |accounts, cx| accounts.models(provider, connection, cx));
            let current = of(provider);
            for model in model_choices(&catalog, &current) {
                let name = match model.id.is_empty() {
                    true => "Its usual model".into(),
                    false => selected_model_name(&model.id, &catalog),
                };
                choices.push(Choice::new((provider, model.id), name).note(provider.name()));
            }
        }
        (choices, now)
    }
}

impl Render for NewChats {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (models, now) = Self::models(cx);
        let provider = now.0;
        let begin = cx.processor(|card: &mut Self, (provider, model), _, cx| {
            card.begin_with(provider, model, cx);
        });
        let models = pick("Model", now, models, begin)
            .off(self.busy)
            .draw()
            .key("begins-with");
        let least = balances(cx);
        let choose =
            cx.processor(move |card: &mut Self, on, _, cx| card.begin_on(provider, on, cx));
        let (accounts, on) = Self::accounts(provider, cx);
        let account = pick("Account", on, accounts, choose).off(self.busy).draw();
        let from = least.then(|| {
            let left_out = left_out(cx);
            let fleet = &cx.model().workspace.read(cx).settings().fleet;
            let groups = balance::groups(fleet);
            let of = |own: &&SharedString| fleet.connection(own).map(|own| own.account_id.clone());
            let all = groups.iter().flat_map(|group| &group.connections);
            // An account counts once, and may be taken on some of its computers alone.
            let taken: HashSet<_> = all
                .clone()
                .filter(|own| !left_out.contains(*own))
                .filter_map(|own| of(&own))
                .collect();
            let all: HashSet<_> = all.filter_map(|own| of(&own)).collect();
            (!all.is_empty()).then(|| {
                let leads = soft(format!("{} of {}", taken.len(), all.len()))
                    .key("balanced")
                    .press(|_, _, cx| frame::go_usage("limits", cx));
                opt("Accounts to choose from", None, vec![leads.into()])
            })
        });
        section("new-chats")
            .child(opt("New chats begin with", None, vec![models.into()]))
            .child(opt("And on", None, vec![account.key("balance").into()]))
            .children(from.flatten())
            .children(self.error.clone().map(alert))
    }
}
