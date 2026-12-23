//! Manage account: its name, on this computer alone or wherever it is connected, its color, whose
//! files each of its profiles here shares, and letting go of its connections.
use super::{
    add::{AddAccount, signed_out},
    forms::{close_dialog, form, labelled, listed, open_dialog, text_row, text_state},
    marks::{read, titled},
    palette::palette,
    standing::Standing,
};
use crate::{
    format,
    look::HasLook,
    model::{
        HasModel, Provider, account_colors,
        fleet::{self, ALONE},
        new_id,
        settings::{Account, Connection},
        workspace::Told,
    },
    ui::{
        Button, Choice, Kind, TextStyles, checkbox, dialog, dialog_actions, dialog_error,
        dialog_text, measured, picker,
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, IntoElement, ParentElement,
    Render, Role, SharedString, Styled, Window, base::input::InputState, div, prelude::*, px,
};
use std::{collections::HashMap, rc::Rc};

pub struct ManageAccount {
    account: SharedString,
    /// The computer it was opened on; none for an account that is on no computer.
    view: Option<SharedString>,
    name: Entity<InputState>,
    /// The other computers that show the account's name, as the dialog opened, and whether a new name
    /// goes to them too: one account has one name, wherever it is connected.
    elsewhere: Vec<SharedString>,
    everywhere: bool,
    color: SharedString,
    /// Whose files each connection shares, as it is chosen and as it was when the dialog opened.
    sources: HashMap<SharedString, SharedString>,
    before: HashMap<SharedString, SharedString>,
    /// The connection the user is asked about before it goes.
    removing: Option<SharedString>,
    busy: bool,
    error: Option<SharedString>,
}

/// What Save changes, found sound.
struct Changed {
    /// The connections whose files are shared as chosen.
    sources: Vec<(SharedString, SharedString)>,
    /// The connections that take an account of their own, with the name, and that account's id.
    apart: Option<(Vec<SharedString>, SharedString)>,
    name: String,
    /// The color, where the user chose another.
    color: Option<SharedString>,
    /// The first terminal login that becomes a profile of its own, which then signs in.
    separated: Vec<SharedString>,
}

impl ManageAccount {
    pub fn open(
        account: SharedString,
        view: Option<SharedString>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let standing = Standing::of(cx);
        let Some(own) = standing.fleet.account(&account) else {
            return;
        };
        let name = own.name.clone();
        let (here, others) = standing.split_by_name(&account, view.as_deref());
        let named = |computer: &str| {
            let on = |own: &&Connection| standing.fleet.is_on(&own.environment_id, computer);
            others.iter().copied().any(|own| on(&own))
        };
        let computers = standing.computers().into_iter();
        let elsewhere = computers.map(|computer| computer.id);
        let elsewhere = elsewhere.filter(|id| named(id)).collect();
        let logins = |connections: &[&Connection]| {
            let logins = connections.iter().map(|own| standing.login_of(own));
            logins.collect::<Vec<_>>()
        };
        let everywhere = !fleet::another_login(&logins(&here), &logins(&others));
        let index = cx.model().workspace.read(cx).settings();
        let connections = index.fleet.connections.iter();
        let sources = connections.map(|own| (own.id.clone(), own.shares()));
        let sources: HashMap<_, _> = sources.collect();
        let color = shown_color(&account, cx);
        let dialog = cx.new(|cx| {
            let workspace = cx.model().workspace.clone();
            cx.subscribe(&workspace, |form: &mut Self, workspace, told, cx| {
                // Another device let go of it.
                let fleet = &workspace.read(cx).settings().fleet;
                if *told == Told::Settings && fleet.account(&form.account).is_none() {
                    close_dialog(cx);
                }
            })
            .detach();
            Self {
                account,
                view,
                name: text_state(name, Self::save, window, cx),
                elsewhere,
                everywhere,
                color,
                before: sources.clone(),
                sources,
                removing: None,
                busy: false,
                error: None,
            }
        });
        open_dialog(dialog, cx);
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    /// What Save would change, or why it cannot.
    fn changed(&self, cx: &App) -> Result<Changed, String> {
        let standing = Standing::of(cx);
        let fleet = standing.fleet;
        let account = fleet.account(&self.account).ok_or("Choose an account.")?;
        let own = standing.connections_on(&account.id, self.view.as_deref());
        let source = |connection: &Connection| {
            let source = self.sources.get(&connection.id).cloned();
            source.unwrap_or_else(|| ALONE.into())
        };
        let separated: Vec<&Connection> = own
            .iter()
            .copied()
            .filter(|own| own.is_terminal_login() && source(own) == ALONE)
            .collect();
        for connection in &separated {
            if !standing.is_here(&connection.environment_id) {
                return Err("Separate this login on its own computer.".into());
            }
            if !standing
                .clis
                .has(&connection.environment_id, account.provider)
            {
                return Err(
                    "Install this CLI on the selected computer, then refresh Connections.".into(),
                );
            }
            if account.provider == Provider::Gemini {
                return Err("Separate profiles are supported for Claude and Codex.".into());
            }
        }
        let moved = fleet.connections.iter().any(|own| {
            let before = self.before.get(&own.id).map(|before| before.as_ref());
            own.shares() != before.unwrap_or(ALONE)
        });
        if moved {
            return Err(
                "Shared context changed elsewhere. Reopen Manage account before saving.".into(),
            );
        }
        for connection in &own {
            let chosen = source(connection);
            if chosen != connection.shares() && standing.running {
                return Err("Wait for the running reply before changing shared context.".into());
            }
            let offered = standing.shareable(connection);
            if chosen != ALONE && !offered.iter().any(|(id, _)| *id == chosen) {
                return Err(
                    "The shared context source changed. Reopen Manage account and choose it again."
                        .into(),
                );
            }
        }
        // A name for this computer alone is an account of its own, in the color shown here.
        let name = self.typed(cx);
        let (here, others) = standing.split_by_name(&account.id, self.view.as_deref());
        let apart = !self.everywhere && !others.is_empty() && name != account.name;
        let apart = apart.then(|| {
            let here = here.iter().map(|own| own.id.clone());
            (here.collect(), new_id())
        });
        let recolored = apart.is_some() || self.color != shown_color(&account.id, cx);
        Ok(Changed {
            sources: own
                .iter()
                .map(|own| (own.id.clone(), source(own)))
                .collect(),
            apart,
            name,
            color: recolored.then(|| self.color.clone()),
            separated: separated.iter().map(|own| own.id.clone()).collect(),
        })
    }

    fn save(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.removing.is_some() || self.typed(cx).is_empty() {
            return;
        }
        self.error = None;
        let changed = match self.changed(cx) {
            Ok(changed) => changed,
            Err(error) => {
                self.error = Some(error.into());
                return cx.notify();
            }
        };
        let (separated, account) = (changed.separated.clone(), self.account.clone());
        let at = format::iso(format::now());
        let saved = cx.model().workspace.read(cx).keep_settings(move |raw| {
            let fleet = fleet::registry(raw);
            for connection in fleet::entries(fleet, "connections") {
                let mut sources = changed.sources.iter();
                if let Some((_, source)) = sources.find(|(id, _)| connection["id"] == **id) {
                    fleet::choose_shared(connection, source);
                }
            }
            let mut accounts = fleet::entries(fleet, "accounts").iter_mut();
            let Some(own) = accounts.find(|known| known["id"] == *account) else {
                return;
            };
            let named = match &changed.apart {
                Some((connections, id)) => {
                    let mut apart = own.clone();
                    apart["id"] = json_text(id);
                    apart["name"] = changed.name.clone().into();
                    fleet::separate_account(raw, connections, apart);
                    id
                }
                None => {
                    own["name"] = changed.name.clone().into();
                    &account
                }
            };
            if let Some(color) = &changed.color {
                fleet::choose_color(raw, named, color, &at);
            }
        });
        let provider = self.account(cx).map(|account| account.provider);
        self.finish(saved, cx, move |cx| {
            let model = cx.model().clone();
            let Some(provider) = provider else { return };
            for connection in &separated {
                model.accounts.update(cx, |accounts, cx| {
                    accounts.learn(connection, signed_out(provider), cx);
                });
            }
            if let Some(first) = separated.first() {
                super::sign_in(first, cx);
            }
        });
    }

    fn account<'a>(&self, cx: &'a App) -> Option<&'a Account> {
        let workspace = cx.model().workspace.read(cx);
        workspace.settings().fleet.account(&self.account)
    }

    /// Waits for what was asked to be saved, then closes and does `then`, or says why it failed and
    /// keeps what was entered.
    fn finish(
        &mut self,
        saved: impl Future<Output = Result<(), String>> + 'static,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut App) + 'static,
    ) {
        self.busy = true;
        self.error = None;
        cx.spawn(async move |form, cx| {
            let saved = saved.await;
            let _ = form.update(cx, |form, cx| {
                form.busy = false;
                match saved {
                    Ok(()) => {
                        close_dialog(cx);
                        then(cx);
                    }
                    Err(error) => form.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Lets go of a connection. Its chats and login files stay.
    fn remove(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (gone, id) = (id.clone(), id.clone());
        let saved = cx.model().workspace.read(cx).keep_settings(move |raw| {
            let connections = fleet::entries(fleet::registry(raw), "connections");
            connections.retain(|connection| connection["id"] != *id);
        });
        self.finish(saved, cx, move |cx| {
            let accounts = cx.model().accounts.clone();
            accounts.update(cx, |accounts, cx| accounts.forget(&gone, cx));
        });
    }

    /// Lets go of an account that is connected nowhere.
    fn remove_label(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let id = self.account.clone();
        let saved = cx.model().workspace.read(cx).keep_settings(move |raw| {
            let accounts = fleet::entries(fleet::registry(raw), "accounts");
            accounts.retain(|account| account["id"] != *id);
        });
        self.finish(saved, cx, |_| ());
    }

    /// One of its connections: what it is, whose files it shares, and letting it go.
    fn connection(
        &self,
        standing: &Standing,
        account: &Account,
        connection: &Connection,
        alone: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let kind = match connection.is_terminal_login() {
            true => "Existing CLI login",
            false => "Separate CLI profile",
        };
        let heading = div()
            .sized(look.text_base, &look)
            .weight(600.)
            .letter_spacing(look.tracking_tight, &look)
            .mb(px(6.))
            .child(titled(kind, 3));
        let shares =
            (account.provider != Provider::Gemini).then(|| self.shares(standing, connection, cx));
        let id = connection.id.clone();
        let of = |name: &'static str| -> ElementId { (ElementId::from(id.clone()), name).into() };
        let environment = &connection.environment_id;
        let mine = standing.is_here(environment) || standing.takes_sign_ins(environment, false);
        let leave = if !mine {
            dialog_text(cx)
                .child(read("Manage this connection on its computer."))
                .into_any_element()
        } else if self.removing.as_ref() == Some(&id) {
            let removed = id.clone();
            let remove = Button::new(of("remove"), "Remove connection")
                .compact()
                .disabled(self.busy)
                .on_click(cx.listener(move |form, _, _, cx| form.remove(&removed, cx)));
            let keep = Button::new(of("keep"), "Keep connection")
                .kind(Kind::Text)
                .disabled(self.busy)
                .on_click(cx.listener(|form, _, _, cx| {
                    form.removing = None;
                    cx.notify();
                }));
            let asks = div()
                .id(of("confirm"))
                .role(Role::Group)
                .aria_label("Confirm disconnection")
                .mt(px(12.))
                .px(px(14.))
                .py(px(12.))
                .border_1()
                .border_color(look.danger_border)
                .rounded(look.radius_lg)
                .bg(look.danger_soft)
                .child(dialog_text(cx).child(read(
                    "Remove this connection? Chats and login files are kept.",
                )))
                .child(
                    super::marks::actions()
                        .mt(px(12.))
                        .child(remove)
                        .child(keep),
                );
            measured("manage-account/confirm", asks).into_any_element()
        } else {
            let name = match alone {
                true => "Disconnect account".to_owned(),
                false => format!("Disconnect {}", standing.place_name(environment)),
            };
            let asked = id.clone();
            let button = Button::new(of("disconnect"), name)
                .kind(Kind::Removes)
                .disabled(self.busy)
                .on_click(cx.listener(move |form, _, _, cx| {
                    form.removing = Some(asked.clone());
                    cx.notify();
                }));
            div().flex().mt(px(12.)).child(button).into_any_element()
        };
        let whole = div()
            .id(of("managed"))
            .role(Role::Group)
            .aria_label(format!(
                "Connection in {}",
                standing.place_name(environment)
            ))
            .border_t_1()
            .border_color(look.border)
            .pt(px(16.))
            .child(heading)
            .children(shares)
            .child(leave);
        measured(format!("managed {id}"), whole).into_any_element()
    }

    /// Whose instructions, memories, skills and MCP servers a connection shares.
    fn shares(
        &self,
        standing: &Standing,
        connection: &Connection,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let chosen = self.sources.get(&connection.id).cloned();
        let chosen = chosen.unwrap_or_else(|| ALONE.into());
        let offered = standing.shareable(connection).into_iter();
        let choices = offered.map(|(id, name)| Choice::new(id, name)).collect();
        let id = connection.id.clone();
        let choose = cx.processor(move |form: &mut Self, source: SharedString, _, cx| {
            form.sources.insert(id.clone(), source);
            cx.notify();
        });
        let picker = picker(
            (ElementId::from(connection.id.clone()), "source"),
            "Shared context source",
            Rc::new(choices),
            chosen.clone(),
        )
        .field()
        .placeholder("Source unavailable")
        .disabled(self.busy || standing.running)
        .on_change(move |id, window, cx| choose(id.clone(), window, cx));
        let splits = connection.is_terminal_login() && chosen == ALONE;
        let splits = splits.then(|| {
            dialog_text(cx).child(read(
                "Saving creates a separate profile and opens its sign-in.",
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .mt(px(12.))
            .child(
                div()
                    .sized(look.text_sm, &look)
                    .weight(600.)
                    .text_color(look.text)
                    .child("Shared context source"),
            )
            .child(picker)
            .children(splits)
    }

    /// The computers the account could be connected on too.
    fn connects(
        &self,
        standing: &Standing,
        account: &Account,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let computers = standing.connectable(account);
        if computers.is_empty() {
            return None;
        }
        let look = cx.look();
        let provider = account.provider;
        let own = standing.own_computer();
        let here = standing
            .here
            .map(|here| here.id.clone())
            .unwrap_or_default();
        let buttons = computers.into_iter().map(|computer| {
            let lacks = Some(&computer.id) == own && !standing.clis.has(&here, provider);
            let id = (ElementId::from(computer.id.clone()), "connect");
            let account = self.account.clone();
            Button::new(id, format!("Connect on {}", computer.name))
                .kind(Kind::Text)
                .disabled(self.busy || lacks)
                .on_click(move |_, window, cx| {
                    let account = Some(account.clone());
                    AddAccount::open(provider, &computer.id, account, window, cx);
                })
        });
        let row = div()
            .flex()
            .flex_wrap()
            .gap_x(px(16.))
            .gap_y(px(4.))
            .pt(px(16.))
            .border_t_1()
            .border_color(look.border)
            .children(buttons);
        Some(row)
    }
}

fn json_text(text: &SharedString) -> serde_json::Value {
    text.to_string().into()
}

/// The color the account is shown in, which a later release's own name for one is not.
fn shown_color(account: &str, cx: &App) -> SharedString {
    let index = cx.model().workspace.read(cx).settings();
    let color = index.account_color(account);
    let known = color.filter(|color| account_colors::PALETTE.contains(color));
    known.unwrap_or("gray").to_owned().into()
}

impl Render for ManageAccount {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let standing = Standing::of(cx);
        let shell = dialog("manage-account", "Manage account")
            .busy(self.busy)
            .on_close(|_, cx| close_dialog(cx));
        let Some(account) = standing.fleet.account(&self.account) else {
            return shell;
        };
        let look = cx.look();
        let computer = self.view.as_ref().map(|view| {
            let computer = standing.computer(view);
            computer.map_or("Unavailable computer".into(), |computer| computer.name)
        });
        let about = match computer {
            Some(computer) => format!("{} · {computer}", account.provider.name()),
            None => account.provider.name().to_owned(),
        };
        let named = text_row(
            "edit-account-name",
            "Account name",
            "Edit account name",
            &self.name,
            false,
            cx,
        );
        let elsewhere = self.elsewhere.iter();
        let elsewhere = elsewhere.filter_map(|id| Some(standing.computer(id)?.name));
        let elsewhere = listed(&elsewhere.collect::<Vec<_>>());
        let everywhere = (!elsewhere.is_empty()).then(|| {
            let change = cx.processor(|form: &mut Self, everywhere, _, cx| {
                form.everywhere = everywhere;
                cx.notify();
            });
            let name = format!("Also rename on {elsewhere}");
            div().flex().child(
                checkbox("rename-elsewhere", name, self.everywhere)
                    .text(look.text_sm)
                    .apart(px(7.))
                    .disabled(self.busy)
                    .on_change(change),
            )
        });
        let choose = cx.processor(|form: &mut Self, color: &'static str, _, cx| {
            form.color = color.into();
            cx.notify();
        });
        let colors = palette("account-color", self.color.clone(), self.busy, choose);
        let connections = standing.connections_on(&account.id, self.view.as_deref());
        let alone = connections.len() == 1;
        let connections = connections
            .iter()
            .map(|own| self.connection(&standing, account, own, alone, cx));
        let connections: Vec<_> = connections.collect();
        let anywhere = standing.fleet.connections_of(&account.id).next().is_some();
        let label = (!anywhere).then(|| {
            let button = Button::new("remove-account-label", "Remove account label")
                .kind(Kind::Removes)
                .disabled(self.busy)
                .on_click(cx.listener(|form, _, _, cx| form.remove_label(cx)));
            // In the middle, as a button is that fills a row of the form.
            div().flex().justify_center().mt(px(12.)).child(button)
        });
        let cancel = Button::new("manage-account/cancel", "Cancel")
            .disabled(self.busy)
            .on_click(|_, _, cx| close_dialog(cx));
        let blocked = self.busy || self.typed(cx).is_empty() || self.removing.is_some();
        let save = Button::new("manage-account/save", "Save account")
            .kind(Kind::Primary)
            .disabled(blocked)
            .on_click(cx.listener(|form, _, window, cx| form.save(window, cx)));
        let rows = form()
            .child(dialog_text(cx).mt(px(-6.)).child(read(about)))
            .child(named)
            .children(everywhere)
            .child(labelled("Color", measured("palette", colors), cx))
            .children(connections)
            .children(self.connects(&standing, account, cx))
            .children(label)
            .child(dialog_actions(cx).child(cancel).child(save));
        shell
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(measured("manage-account/form", rows))
    }
}
