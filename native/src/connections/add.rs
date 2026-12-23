//! Add account: another account of an agent on one computer, a profile of its own that signs in as
//! soon as it is saved. An account that is connected elsewhere already keeps its name.
use super::{
    forms::{close_dialog, form, labelled, open_dialog, text_row, text_state},
    standing::Standing,
};
use crate::{
    look::HasLook,
    model::{HasModel, Provider, accounts::ProviderStatus, fleet, new_id},
    ui::{
        Button, Choice, Kind, TextStyles, dialog, dialog_actions, dialog_error, dialog_text, icon,
        measured, picker, provider_color, provider_glyph, spinner,
    },
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Role, SharedString,
    Styled, Window, base::input::InputState, div, prelude::*, px,
};
use serde_json::json;
use std::rc::Rc;

pub struct AddAccount {
    provider: Provider,
    /// The computer it is added on, as the page names one, and which of its environments takes it.
    view: SharedString,
    environment: Option<SharedString>,
    /// An account the user has already, which gets a connection there.
    linked: Option<SharedString>,
    name: Entity<InputState>,
    /// The connection that was saved: a sign-in that did not open is tried again for the same one.
    created: Option<SharedString>,
    /// What it is at, while it works.
    stage: Option<&'static str>,
    error: Option<SharedString>,
}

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

impl AddAccount {
    /// Opens it for the computer `view`, with `provider` chosen where that computer takes one of
    /// it, or for the account `linked`.
    pub fn open(
        provider: Provider,
        view: &SharedString,
        linked: Option<SharedString>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let standing = Standing::of(cx);
        let offered = standing.addable(view);
        let first = offered.first().copied().unwrap_or(provider);
        let account = linked.as_ref().and_then(|id| standing.fleet.account(id));
        let provider = match offered.contains(&provider) {
            true => provider,
            false => first,
        };
        let provider = account.map_or(provider, |account| account.provider);
        let named = account.map(|account| account.name.clone());
        let environment = standing.environment_for(view);
        let environment = environment.map(|environment| environment.id.clone());
        let view = view.clone();
        let dialog = cx.new(|cx| Self {
            provider,
            view,
            environment,
            linked,
            name: text_state(named.unwrap_or_default(), Self::add, window, cx),
            created: None,
            stage: None,
            error: None,
        });
        open_dialog(dialog, cx);
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    /// Whether it can be added now.
    fn is_ready(&self, cx: &App) -> bool {
        let standing = Standing::of(cx);
        let takes = |environment: &SharedString| standing.has_cli(environment, self.provider);
        self.stage.is_none()
            && standing.here.is_some()
            && self.environment.as_ref().is_some_and(takes)
            && !self.typed(cx).is_empty()
    }

    fn add(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        self.error = None;
        if let Some(created) = self.created.clone() {
            return self.sign_in(created, cx);
        }
        let Some(environment) = self.environment.clone() else {
            return;
        };
        let standing = Standing::of(cx);
        let already = self.linked.as_ref().is_some_and(|linked| {
            let mut connections = standing.fleet.connections_of(linked);
            connections.any(|own| own.environment_id == environment)
        });
        if already {
            self.error = Some("This account is already connected on this computer.".into());
            return cx.notify();
        }
        let here = standing.is_here(&environment);
        self.stage = Some("Creating account…");
        let connection = new_id();
        let account = self.linked.clone().unwrap_or_else(new_id);
        let provider = self.provider;
        let added = self.linked.is_none().then(|| {
            json!({
                "id": account, "name": self.typed(cx), "provider": provider.id(),
                "purpose": "personal",
            })
        });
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
        let saved = cx.model().workspace.read(cx).keep_settings(move |raw| {
            let fleet = fleet::registry(raw);
            fleet::entries(fleet, "accounts").extend(added.clone());
            fleet::entries(fleet, "connections").push(connected.clone());
        });
        cx.spawn(async move |form, cx| {
            let saved = saved.await;
            let _ = form.update(cx, |form, cx| {
                form.stage = None;
                if let Err(error) = saved {
                    let accounts = cx.model().accounts.clone();
                    accounts.update(cx, |accounts, cx| accounts.forget(&connection, cx));
                    form.error = Some(error.into());
                    return cx.notify();
                }
                form.created = Some(connection.clone());
                let fleet = &cx.model().workspace.read(cx).settings().fleet;
                let own = fleet.connection(&connection);
                // One that borrows its account's Windows login has nothing to sign in to.
                if own.is_some_and(|own| fleet.lending(own).is_some()) {
                    let model = cx.model().clone();
                    model
                        .accounts
                        .update(cx, |accounts, cx| accounts.check(&connection, cx));
                    model.clis.update(cx, |clis, cx| clis.refresh(cx));
                    return close_dialog(cx);
                }
                form.sign_in(connection, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens the sign-in of the account that was added, and closes once its page is open.
    fn sign_in(&mut self, connection: SharedString, cx: &mut Context<Self>) {
        self.stage = Some("Opening sign-in…");
        let sign_ins = cx.model().sign_ins.clone();
        let provider = self.provider;
        let opened = sign_ins.update(cx, |all, cx| all.open(provider, Some(connection), cx));
        cx.spawn(async move |form, cx| {
            let opened = opened.await;
            let _ = form.update(cx, |form, cx| {
                form.stage = None;
                match opened {
                    Ok(()) => close_dialog(cx),
                    Err(error) => form.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for AddAccount {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let standing = Standing::of(cx);
        let busy = self.stage.is_some();
        let computer = standing.computer(&self.view);
        let computer = computer.map_or("this computer".into(), |computer| computer.name);
        let fixed = busy || self.created.is_some();
        let about = format!("Add an account on {computer}.");
        let about = dialog_text(cx)
            .id("about")
            .role(Role::Label)
            .aria_value(about);
        let says = about.flex().flex_wrap().child(
            div()
                .flex()
                .whitespace_nowrap()
                .child("Add an account on\u{a0}")
                .child(div().weight(600.).text_color(look.text).child(computer))
                .child("."),
        );
        let agents = self.linked.is_none().then(|| {
            let offered = standing.addable(&self.view).into_iter();
            let choices = offered.map(|provider| {
                Choice::new(provider.id(), provider.name())
                    .mark(provider_glyph(provider), provider_color(provider))
            });
            let choose = cx.processor(|form: &mut Self, id: SharedString, _, cx| {
                form.provider = Provider::of(&id).unwrap_or(form.provider);
                cx.notify();
            });
            let picker = picker(
                "account-provider",
                "Account provider",
                Rc::new(choices.collect()),
                self.provider.id(),
            )
            .field()
            .disabled(fixed)
            .on_change(move |id, window, cx| choose(id.clone(), window, cx));
            labelled("Provider", picker, cx).flex_1()
        });
        let name = "Account name";
        let fixed = fixed || self.linked.is_some();
        let named = text_row("account-name", name, name, &self.name, fixed, cx);
        // An account that has its agent leaves the other half of the row empty.
        let rest = agents.is_none().then(|| div().flex_1());
        let fields = div()
            .flex()
            .gap(px(16.))
            .children(agents)
            .child(named.flex_1())
            .children(rest);
        let stage = self.stage.map(|stage| {
            dialog_text(cx)
                .id("account-progress")
                .role(Role::Status)
                .aria_label(stage)
                .flex()
                .items_center()
                .gap(px(8.))
                .child(spinner(15., look.text_muted, cx))
                .child(stage)
        });
        let submit = match (self.stage, &self.created) {
            (Some(stage), _) => Button::new("add-account/submit", stage)
                .leading(icon("loader-circle", 15.).spins(true)),
            (None, Some(_)) => Button::new("add-account/submit", "Retry sign-in"),
            (None, None) => {
                Button::new("add-account/submit", "Add account").trailing(icon("plus", 15.))
            }
        };
        let submit = submit
            .kind(Kind::Primary)
            .disabled(!self.is_ready(cx))
            .on_click(cx.listener(|form, _, window, cx| form.add(window, cx)));
        let cancel = Button::new("add-account/cancel", "Cancel")
            .disabled(busy)
            .on_click(|_, _, cx| close_dialog(cx));
        let rows = form()
            .child(says)
            .child(fields)
            .children(stage)
            .child(dialog_actions(cx).child(cancel).child(submit));
        dialog("add-account", "Add account")
            .busy(busy)
            .on_close(|_, cx| close_dialog(cx))
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(measured("add-account/form", rows))
    }
}
