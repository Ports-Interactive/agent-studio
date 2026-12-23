//! NewChatSettings.svelte: whether new chats start on the account of their agent that used the least,
//! and between which accounts on each computer (src/lib/account-balance.ts).
use super::parts::{alert, checkbox_line, heading, keep, then};
use crate::{
    look::{HasLook, mix},
    model::{
        HasModel, Provider,
        accounts::UsageKey,
        balance::{self, Group},
    },
    ui::{
        TextStyles, account_color, account_dot, auto_fill, card, checkbox, icon, provider_color,
        provider_glyph,
    },
    usage,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Task, Window,
    div, prelude::*, px,
};
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};

/// How often the accounts are read while the card shows what they used.
const AGAIN: Duration = Duration::from_secs(60);
const UNSAVED: &str = "The setting could not be saved.";

pub(super) struct NewChats {
    busy: bool,
    error: Option<SharedString>,
    /// The accounts read last, so that one that comes to take part is read at once.
    read: Vec<UsageKey>,
    _rounds: Task<()>,
}

/// An account as the card lists it on a computer.
struct Row {
    connection: SharedString,
    name: SharedString,
    color: Option<SharedString>,
    included: bool,
    signs_in: bool,
}

impl NewChats {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let model = cx.model().clone();
        cx.new(|cx| {
            cx.observe(&model.workspace, |card: &mut Self, _, cx| card.changed(cx))
                .detach();
            cx.observe(&model.accounts, |card: &mut Self, _, cx| card.changed(cx))
                .detach();
            cx.observe_window_activation(window, |card: &mut Self, window, cx| {
                if window.is_window_active() {
                    card.read_usage(cx);
                }
            })
            .detach();
            let rounds = cx.spawn(async move |card, cx| {
                while card
                    .update(cx, |card: &mut Self, cx| card.read_usage(cx))
                    .is_ok()
                {
                    cx.background_executor().timer(AGAIN).await;
                }
            });
            Self {
                busy: false,
                error: None,
                read: Vec::new(),
                _rounds: rounds,
            }
        })
    }

    /// Whether new chats are balanced between accounts.
    fn balances(cx: &App) -> bool {
        let workspace = cx.model().workspace.read(cx);
        workspace.settings().preferences.balance_accounts == Some(true)
    }

    fn excluded(cx: &App) -> HashSet<SharedString> {
        let settings = cx.model().workspace.read(cx).settings();
        balance::excluded(&settings.preferences, &settings.fleet)
    }

    fn groups(cx: &App) -> Vec<Group> {
        balance::groups(&cx.model().workspace.read(cx).settings().fleet)
    }

    /// The accounts whose limits the card adds up, and that can be read now.
    fn wanted(cx: &App) -> Vec<UsageKey> {
        if !Self::balances(cx) {
            return Vec::new();
        }
        let excluded = Self::excluded(cx);
        let accounts = cx.model().accounts.read(cx);
        let mut wanted = Vec::new();
        for group in Self::groups(cx) {
            for connection in group.connections {
                if balance::takes_part(&connection, &excluded, cx)
                    && accounts.can_ask(group.provider, Some(&connection), cx)
                {
                    wanted.push(UsageKey {
                        provider: group.provider,
                        connection: Some(connection),
                        model: SharedString::default(),
                    });
                }
            }
        }
        wanted
    }

    /// Reads those accounts' limits, as Connections reads its accounts': as the card opens, each
    /// minute, and as the window comes back.
    fn read_usage(&mut self, cx: &mut Context<Self>) {
        self.read = Self::wanted(cx);
        let accounts = cx.model().accounts.clone();
        for key in &self.read {
            accounts.update(cx, |accounts, cx| accounts.read_usage(key, false, cx));
        }
    }

    /// The settings or the accounts changed.
    fn changed(&mut self, cx: &mut Context<Self>) {
        if Self::wanted(cx) != self.read {
            self.read_usage(cx);
        }
        cx.notify();
    }

    fn save(&mut self, settings: Vec<super::parts::Kept>, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        let saved = keep(settings, cx);
        then(cx, saved, |card, saved, _| {
            card.busy = false;
            card.error = saved.err().map(|()| UNSAVED.into());
        });
        cx.notify();
    }

    fn balance(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let value = enabled.then(|| Value::from(true));
        self.save(vec![(&["preferences", "balanceAccounts"], value)], cx);
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.follow_balance(enabled, cx));
    }

    /// Has balancing choose the account `connection` or leave it out, on its computer alone.
    fn include(&mut self, connection: &str, included: bool, cx: &mut Context<Self>) {
        let settings = cx.model().workspace.read(cx).settings();
        let (preferences, fleet) = (&settings.preferences, &settings.fleet);
        let excluded = balance::excluded_with(preferences, fleet, connection, included);
        let excluded = (!excluded.is_empty()).then(|| json!(excluded));
        let settings: Vec<super::parts::Kept> = vec![
            (&["preferences", "balanceExcludedConnections"], excluded),
            (&["preferences", "balanceExcluded"], None),
        ];
        self.save(settings, cx);
    }

    fn rows(group: &Group, excluded: &HashSet<SharedString>, cx: &App) -> Vec<Row> {
        let settings = cx.model().workspace.read(cx).settings();
        let accounts = cx.model().accounts.read(cx);
        let row = |connection: &SharedString| {
            let account = settings.fleet.account_of(connection);
            let id = account.map(|account| &account.id);
            let mut colors = settings.account_colors.iter();
            let color = colors.find(|color| Some(&color.account_id) == id);
            Row {
                connection: connection.clone(),
                name: account
                    .map(|account| account.name.clone())
                    .unwrap_or_default(),
                color: color.map(|color| color.color.clone()),
                included: !excluded.contains(connection),
                signs_in: accounts.needs_sign_in(connection, cx),
            }
        };
        group.connections.iter().map(row).collect()
    }

    /// A computer's card: what its accounts used together, over a checkbox for each.
    fn computer(
        &self,
        group: &Group,
        excluded: &HashSet<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let settings = cx.model().workspace.read(cx).settings();
        let views = settings.fleet.computer_views();
        let view = views.iter().find(|view| {
            view.environments
                .iter()
                .any(|place| place.id == group.environment)
        });
        let accounts = cx.model().accounts.read(cx);
        let serves =
            view.is_some_and(|view| view.wsl) || accounts.is_server(&group.environment, cx);
        let name = view.map_or("Unknown computer".into(), |view| view.name.clone());
        let glyph = if serves { "server" } else { "monitor" };
        let taking: Vec<SharedString> = group
            .connections
            .iter()
            .filter(|connection| balance::takes_part(connection, excluded, cx))
            .cloned()
            .collect();
        let rows = Self::rows(group, excluded, cx).into_iter().map(|row| {
            let color = account_color(row.color.as_deref(), &look);
            let label = div()
                .flex()
                .flex_wrap()
                .items_center()
                .min_w(px(0.))
                .gap_x(px(8.))
                .child(div().mr(px(-2.)).child(account_dot(color)))
                .child(div().min_w(px(0.)).child(row.name.clone()))
                .when(row.signs_in, |this| {
                    this.child(
                        div()
                            .sized(look.text_xs, &look)
                            .text_color(look.warning)
                            .child("Sign-in needed"),
                    )
                });
            let connection = row.connection.clone();
            let include = cx.processor(move |card: &mut Self, included, _, cx| {
                card.include(&connection, included, cx);
            });
            let says = match row.signs_in {
                true => format!("{} Sign-in needed", row.name).into(),
                false => row.name,
            };
            checkbox(row.connection.clone(), says, row.included)
                .drawn(label)
                .disabled(self.busy)
                .on_change(include)
        });
        let rows: Vec<_> = rows.collect();
        let used = usage::together(group.provider, &taking, window, cx);
        div()
            .id(SharedString::from(format!(
                "computer-{}",
                group.environment
            )))
            .role(Role::Group)
            .aria_label(name.clone())
            .flex()
            .flex_col()
            .items_start()
            .gap(px(9.))
            .min_w(px(0.))
            .pt(px(11.))
            .px(px(12.))
            .pb(px(13.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_lg)
            .bg(look.surface_2)
            .child(heading(
                4,
                name.clone(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .min_w(px(0.))
                    .mb(px(1.))
                    .sized(look.text_sm, &look)
                    .letter_spacing(look.tracking_tight, &look)
                    .weight(500.)
                    .text_color(look.text_secondary)
                    .child(icon(glyph, 14.).color(look.text_muted))
                    .child(div().min_w(px(0.)).child(name)),
            ))
            .children(used.map(|used| div().w_full().child(used)))
            .children(rows)
    }

    /// An agent's part: its name over a card for each computer it has several accounts on.
    fn agent(
        &self,
        provider: Provider,
        groups: &[Group],
        excluded: &HashSet<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let color = provider_color(provider);
        let mark = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded(look.radius_sm)
            .border_1()
            .border_color(color.opacity(0.2))
            .bg(color.opacity(0.11))
            .text_color(mix(look.text, color, look.provider_ink_mix / 100.))
            .font(look.brand.font(FontWeight(400.)))
            .text_size(px(13.))
            .leading(1.)
            .child(provider_glyph(provider));
        let computers: Vec<_> = groups
            .iter()
            .filter(|group| group.provider == provider)
            .map(|group| self.computer(group, excluded, window, cx))
            .collect();
        let columns = auto_fill(
            SharedString::from(format!("computers-{}", provider.id())),
            look.text_px(220.),
            [px(10.), px(10.)],
        );
        div()
            .id(SharedString::from(format!("accounts-{}", provider.id())))
            .role(Role::Group)
            .aria_label(provider.name())
            .child(heading(
                3,
                provider.name(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mb(px(10.))
                    .sized(look.text_base, &look)
                    .letter_spacing(look.tracking_tight, &look)
                    .weight(600.)
                    .child(mark)
                    .child(provider.name()),
            ))
            .child(columns.children(computers))
    }
}

impl Render for NewChats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let balances = Self::balances(cx);
        let switch = checkbox("balance", "Start on the least used account", balances)
            .disabled(self.busy)
            .on_change(cx.processor(|card: &mut Self, on, _, cx| card.balance(on, cx)));
        let groups = if balances {
            Self::groups(cx)
        } else {
            Vec::new()
        };
        let excluded = Self::excluded(cx);
        let agents: Vec<_> = Provider::ALL
            .into_iter()
            .filter(|provider| groups.iter().any(|group| group.provider == *provider))
            .map(|provider| self.agent(provider, &groups, &excluded, window, cx))
            .collect();
        let accounts = (!agents.is_empty()).then(|| {
            div()
                .id("accounts")
                .role(Role::Group)
                .aria_label("Accounts new chats start on")
                .flex()
                .flex_col()
                .gap(px(18.))
                .mt(px(16.))
                .mb(px(2.))
                .ml(px(10.) + look.control_px(18.))
                .children(agents)
        });
        card("scale", "New chats")
            .child(checkbox_line(switch))
            .children(accounts)
            .children(self.error.clone().map(|error| alert(error, cx)))
    }
}
