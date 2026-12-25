//! An account: its name, on this computer alone or wherever it is connected, its color, its limits, the
//! computers it is signed in on, whose instructions, skills and servers each of its profiles here shares,
//! and letting go of it.
use super::{
    add::signed_out,
    forms::{listed, named, open_dialog, text_state, trouble},
    letting_go,
    sign_in::SignIn,
    standing::{Standing, Status},
    swatches::Swatches,
};
use crate::{
    format,
    kit::{self, Choice, El, dialog, el, go, icon, opt, pick, soft, switch},
    model::{
        HasModel, Provider, account_colors,
        fleet::{self, ALONE},
        new_id,
        settings::{Account, Connection},
        workspace::Told,
    },
    settings, usage,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, Render, SharedString,
    Window, base::input::InputState,
};
use std::collections::HashMap;

const NAME: &str = "manage-account";

fn close(cx: &mut App) {
    kit::shut_dialog(NAME, cx);
}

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
    colors: Swatches,
    /// Whose files each connection shares, as it is chosen and as it was when the dialog opened.
    sources: HashMap<SharedString, SharedString>,
    before: HashMap<SharedString, SharedString>,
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
                    close(cx);
                }
            })
            .detach();
            Self {
                account,
                view,
                name: text_state(name, "Name", Self::save, window, cx),
                elsewhere,
                everywhere,
                color,
                colors: Swatches::new(cx),
                before: sources.clone(),
                sources,
                busy: false,
                error: None,
            }
        });
        open_dialog(NAME, dialog, window, cx);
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
        if self.busy || self.typed(cx).is_empty() {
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
        let named = self
            .account(cx)
            .is_some_and(|account| account.name == changed.name);
        let moved = changed
            .sources
            .iter()
            .any(|(id, source)| self.before.get(id) != Some(source));
        if named && !moved && changed.color.is_none() && changed.apart.is_none() {
            return close(cx);
        }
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
                        close(cx);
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

    /// Whose instructions, memories, skills and MCP servers a connection shares, on the computer named
    /// where there is more than one.
    fn shares(
        &self,
        connection: &Connection,
        computer: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Vec<El> {
        let standing = Standing::of(cx);
        let chosen = self.sources.get(&connection.id).cloned();
        let chosen = chosen.unwrap_or_else(|| ALONE.into());
        let offered = standing.shareable(connection).into_iter();
        let choices: Vec<Choice<SharedString>> =
            offered.map(|(id, name)| Choice::new(id, name)).collect();
        let running = standing.running;
        let own = standing
            .status_of(&connection.id)
            .filter(|_| standing.is_here(&connection.environment_id));
        let says = own.and_then(|own| own.sharing.clone());
        let asks = own.is_some_and(|own| own.sharing_permission);
        let (allowing, refused) = (standing.clis.allowing, standing.clis.allow_error.clone());
        let id = connection.id.clone();
        let choose = cx.processor(move |form: &mut Self, source: SharedString, _, cx| {
            form.sources.insert(id.clone(), source);
            cx.notify();
        });
        let label = "Instructions, skills and servers from";
        let picks = pick("Context", chosen.clone(), choices, choose)
            .unknown("Its source is gone")
            .off(self.busy || running)
            .draw()
            .key(SharedString::from(format!("source/{}", connection.id)));
        let splits = connection.is_terminal_login() && chosen == ALONE;
        let note = match splits {
            true => Some("It gets a profile of its own and signs in again".into()),
            false => says,
        };
        let allow = asks.then(|| {
            soft(if allowing {
                "Waits for Windows…"
            } else {
                "Allow"
            })
            .key("allow-sharing")
            .disabled(allowing)
            .press(|_, _, cx| {
                let clis = cx.model().clis.clone();
                clis.update(cx, |clis, cx| clis.allow_sharing(cx));
            })
        });
        // Which computer's it is, where the account is on several.
        let note = match (computer, note) {
            (Some(computer), Some(note)) => Some(format!("On {computer}. {note}").into()),
            (Some(computer), None) => Some(format!("On {computer}").into()),
            (None, note) => note,
        };
        let line = opt(label, note, vec![picks.into()]);
        let allow = allow.map(|allow| el("div.acts").child(allow));
        let refused = refused.filter(|_| asks).map(|error| trouble(&error));
        [line].into_iter().chain(allow).chain(refused).collect()
    }

    /// The computers, each with whether the account is signed in there.
    fn places(&self, account: &Account, cx: &mut Context<Self>) -> Vec<El> {
        let standing = Standing::of(cx);
        let connectable: Vec<SharedString> = standing
            .connectable(account)
            .into_iter()
            .map(|own| own.id)
            .collect();
        let computers = standing.computers().into_iter();
        let lines = computers.map(|computer| {
            let glyph = standing.icon(&computer);
            let own = standing.connections_on(&account.id, Some(&computer.id));
            let first = own.first().copied();
            let status = first.map(|own| standing.status(own));
            let says = status.filter(|status| !matches!(status, Status::Connected));
            let does = match first {
                Some(own)
                    if status == Some(Status::Connected)
                        || !standing.signs_in(own, account.provider) =>
                {
                    let (id, named) = (own.id.clone(), computer.name.clone());
                    let may = letting_go::may_let_go(&own.id, cx);
                    let leaves = soft("Sign out")
                        .class("small")
                        .key(SharedString::from(format!("sign-out/{}", computer.id)))
                        .disabled(self.busy || !may)
                        .press(move |_, window, cx| letting_go::sign_out(&id, &named, window, cx));
                    match may {
                        true => leaves,
                        false => leaves.title("Only on its own computer"),
                    }
                }
                own => {
                    let (provider, id) = (account.provider, account.id.clone());
                    let view = computer.id.clone();
                    let may = own.is_some() || connectable.contains(&computer.id);
                    soft("Sign in")
                        .class("small")
                        .key(SharedString::from(format!("sign-in/{}", computer.id)))
                        .disabled(self.busy || !may)
                        .press(move |_, window, cx| {
                            SignIn::open(provider, Some(id.clone()), &view, window, cx);
                        })
                }
            };
            let name = el("span.name").child(el("span").child(computer.name.clone()));
            let name = name.children(says.map(|status| el("small").child(status.text())));
            el("div.line")
                .child(icon(glyph, 16.))
                .child(name)
                .child(does)
        });
        lines.collect()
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let account = Standing::of(cx).fleet.account(&self.account).cloned();
        let Some(account) = account else {
            return dialog(NAME, "Account")
                .on_close(|_, cx| close(cx))
                .draw(window, cx);
        };
        let limits = usage::limit_cards(&account.id, cx);
        let standing = Standing::of(cx);
        let elsewhere = self.elsewhere.iter();
        let elsewhere = elsewhere.filter_map(|id| Some(standing.computer(id)?.name));
        let elsewhere = listed(&elsewhere.collect::<Vec<_>>());
        let renamed = self.typed(cx) != account.name.as_ref();
        let connections = standing.connections_on(&account.id, self.view.as_deref());
        let connections: Vec<Connection> = connections.into_iter().cloned().collect();
        let several = connections.len() > 1;
        let on = |own: &Connection| {
            let place = standing.fleet.environment(&own.environment_id)?;
            Some(standing.computer(place.view_id())?.name)
        };
        let shared: Vec<(Connection, Option<SharedString>)> = connections
            .iter()
            .filter(|_| account.provider != Provider::Gemini)
            .map(|own| (own.clone(), on(own).filter(|_| several)))
            .collect();
        let ids: Vec<SharedString> = connections.iter().map(|own| own.id.clone()).collect();
        let removable = standing
            .connections_on(&account.id, None)
            .iter()
            .all(|own| letting_go::may_let_go(&own.id, cx));
        let everywhere = (!elsewhere.is_empty() && renamed).then(|| {
            let change = cx.processor(|form: &mut Self, everywhere, _, cx| {
                form.everywhere = everywhere;
                cx.notify();
            });
            let name = format!("Also rename on {elsewhere}");
            switch(name, None, self.everywhere, !self.busy, change).key("rename-elsewhere")
        });
        let choose = cx.processor(|form: &mut Self, color: &'static str, _, cx| {
            form.color = color.into();
            cx.notify();
        });
        let colors = self.colors.draw(&self.color, self.busy, choose, cx);
        let shares: Vec<El> = shared
            .iter()
            .flat_map(|(own, computer)| self.shares(own, computer.clone(), cx))
            .collect();
        let places = self.places(&account, cx);
        let takes = settings::takes_new_chats(&ids, cx);
        let pool = (!ids.is_empty()).then(|| {
            switch(
                "New chats may start on it",
                None,
                takes,
                true,
                move |on, _, cx| {
                    settings::include(&ids, on, cx);
                },
            )
            .key("takes-new-chats")
        });
        let removed = account.id.clone();
        let remove = el("button.soft.danger")
            .key("remove-account")
            .disabled(self.busy || !removable)
            .child("Remove")
            .press(move |_, window, cx| letting_go::remove(&removed, close, window, cx));
        let remove = match removable {
            true => remove,
            false => remove.title("Sign it out on its other computers first"),
        };
        let own = cx.weak_entity();
        let done = go(if self.busy { "Saves…" } else { "Done" })
            .key("manage-account/save")
            .disabled(self.busy || self.typed(cx).is_empty())
            .press(move |_, window, cx| {
                let _ = own.update(cx, |form, cx| form.save(window, cx));
            });
        let head = (!limits.is_empty()).then(|| el("h4").child("Limits"));
        dialog(NAME, account.name.clone())
            .busy(self.busy)
            .on_close(|_, cx| close(cx))
            .first(&self.name.focus_handle(cx))
            .child(named("Name", "edit-account-name", &self.name))
            .children(everywhere)
            .child(el("div.f").child(el("span").child("Color")).child(colors))
            .children(head)
            .children(limits)
            .child(el("h4").child("Signed in on"))
            .children(places)
            .children(shares)
            .children(pool)
            .children(self.error.as_ref().map(trouble))
            .foot(remove)
            .foot(el("span.gap"))
            .foot(done)
            .draw(window, cx)
    }
}
