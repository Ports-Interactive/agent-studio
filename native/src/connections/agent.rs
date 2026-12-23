//! An agent on a computer: its CLI there, how that stands and is kept up to date, and the accounts
//! connected to it (`.provider-group`).
use super::{
    add::AddAccount,
    computer::of,
    marks::{actions, agent_icon, hint, in_line, read, titled, warning},
    page::{ConnectionsPage, Frame, Listed, OnComputer},
    standing::own_sign_in_blocked,
};
use crate::{
    composer,
    look::HasLook,
    model::{
        HasModel, Provider,
        cli_updates::{CliUpdate, Phase},
        next::Start,
        settings::{ComputerView, Environment},
    },
    ui::{Button, Hinted, Kind, TextStyles, hairline, icon, measured},
    usage,
};
use gpui_kit::{
    AnyElement, Context, Div, ElementId, IntoElement, ParentElement, Pixels, Role, SharedString,
    Styled, Window, div, prelude::*, px,
};

/// How a CLI is kept up to date, in the few words its card has room for.
fn update_label(update: &CliUpdate) -> String {
    match update.phase {
        Phase::Updated => match &update.previous {
            Some(previous) => format!("Updated from {previous}"),
            None => "Updated".into(),
        },
        Phase::Checking => "Checking for updates…".into(),
        Phase::Current => "Up to date".into(),
        Phase::Waiting => "Update waiting".into(),
        Phase::Failed => "Update failed".into(),
        Phase::Busy | Phase::Managed | Phase::Blocked => "Not updated automatically".into(),
    }
}

impl ConnectionsPage {
    /// The card of an agent on the computer `computer`, `width` wide: what heads it and each of its
    /// accounts are parts of their own.
    pub(super) fn agent(
        &self,
        computer: &Listed,
        agent: &OnComputer,
        at: usize,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let (provider, view) = (agent.provider, &computer.view);
        let inner = width - hairline(&look) * 2.;
        let last = agent.accounts.len().saturating_sub(1);
        let known: Vec<_> = agent.accounts.iter().map(|(_, known)| *known).collect();
        let head = {
            let view = view.clone();
            let place = (
                "connections/agent",
                (of(&view.id, provider.id()), "head").into(),
            );
            let draw = move |page: &Self, frame: &Frame, cx: &Context<Self>| {
                page.agent_head(frame, &view, provider, cx)
            };
            self.part(place, inner, known, draw, window, cx)
        };
        let cards = agent.accounts.iter().enumerate();
        let cards = cards.map(|(place, (account, known))| {
            let on = view.id.clone();
            let named = (of(&on, "account"), account.clone()).into();
            let account = account.clone();
            let draw = move |page: &Self, frame: &Frame, cx: &Context<Self>| {
                let known = frame.standing.fleet.account(&account);
                known.map_or_else(
                    || div().into_any_element(),
                    |known| page.account(frame, known, Some(&on), place == last, cx),
                )
            };
            let place = ("connections/account", named);
            self.part(place, inner, known, draw, window, cx)
        });
        let cards: Vec<_> = cards.collect();
        let card = div()
            .min_w(px(0.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .bg(look.surface_1)
            .child(head)
            .children(cards)
            .id((of(&view.id, provider.id()), "agent"))
            .role(Role::Article)
            .aria_label(format!("{} connections", provider.name()));
        measured(format!("computer {at} {}", provider.id()), card).into_any_element()
    }

    /// What an agent's card begins with: its CLI there, what its accounts used together, and what
    /// stands in their place where there is none.
    fn agent_head(
        &self,
        frame: &Frame,
        computer: &ComputerView,
        provider: Provider,
        cx: &Context<Self>,
    ) -> AnyElement {
        let standing = &frame.standing;
        let accounts = standing.accounts_on(&computer.id, provider).len();
        let mut places = computer.environments.iter();
        let here = places.find(|place| standing.is_here(&place.id));
        let environments = computer.environments.iter();
        let environments = environments.map(|place| place.id.clone()).collect();
        let none = (accounts == 0).then(|| self.no_account(frame, computer, provider, here, cx));
        div()
            .child(self.overview(frame, computer, provider, here, accounts, cx))
            .child(usage::overall(environments, provider))
            .children(none)
            .into_any_element()
    }

    fn overview(
        &self,
        frame: &Frame,
        computer: &ComputerView,
        provider: Provider,
        here: Option<&Environment>,
        accounts: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let standing = &frame.standing;
        let beneath: SharedString = match (accounts, provider) {
            (0, Provider::Gemini) => "Google · Antigravity CLI".into(),
            (0, _) => provider.company().into(),
            (1, _) => "1 account".into(),
            (count, _) => format!("{count} accounts").into(),
        };
        let name = div()
            .sized(look.text_md, &look)
            .weight(600.)
            .letter_spacing(look.tracking_tight, &look)
            .mb(px(1.))
            .child(titled(provider.name(), 4));
        let beneath = div().text_color(look.text_muted).child(read(beneath));
        let identity =
            div()
                .flex_1()
                .min_w(px(0.))
                .child(name)
                .child(in_line(look.text_xs, beneath, &look));
        let entry = here.and_then(|here| {
            let inventory = standing.clis.inventory(&here.id)?;
            Some((inventory.entry(provider)?, inventory.error.is_none()))
        });
        let path = entry.and_then(|(entry, _)| entry.path.clone());
        let installed = here.map(|here| {
            let ready = entry.is_some_and(|(entry, sure)| entry.path.is_some() && sure);
            let (background, color) = match ready {
                true => (look.success_soft, look.success),
                false => (look.hover, look.text_muted),
            };
            div()
                .flex_none()
                .max_w(look.text_px(120.))
                .px(px(8.))
                .py(px(1.))
                .rounded(look.radius_full)
                .bg(background)
                .text_center()
                .text_size(look.text_xs)
                .leading(1.5)
                .weight(500.)
                .text_color(color)
                .child(read(standing.installation(&here.id, provider)))
        });
        let heading = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(14.))
            .child(agent_icon(provider, cx))
            .child(identity)
            .children(installed);
        let place =
            |name: &'static str| -> ElementId { (of(&computer.id, provider.id()), name).into() };
        let path = path.map(|path| {
            let whole = path.clone();
            let shown = self.code(path, cx).id(place("path")).hint(whole);
            self.detail("CLI path", shown, cx).into_any_element()
        });
        let update = here.and_then(|here| {
            let updates = cx.model().cli_updates.read(cx).updates()?;
            let mut statuses = updates.statuses.iter();
            statuses.find(|update| update.provider == provider && update.environment_id == here.id)
        });
        let update = update.map(|update| {
            let version = update.version.clone().unwrap_or_else(|| "unknown".into());
            let failed = update.phase == Phase::Failed;
            let color = if failed {
                look.warning
            } else {
                look.text_muted
            };
            let says = div()
                .one_line()
                .text_color(color)
                .child(read(update_label(update)));
            self.detail("Version", self.code(version, cx).flex_none(), cx)
                .child(says)
                .id(place("version"))
                .hint(update.summary())
        });
        let install = here
            .filter(|_| computer.wsl && provider != Provider::Gemini)
            .and_then(|here| self.install(frame, here, provider, cx));
        let about = here.map(|here| {
            let name = provider.name();
            format!("{name} installation in {}", here.name)
        });
        div()
            .id(place("installation"))
            .role(Role::Group)
            .when_some(about, |this, about| this.aria_label(about))
            .child(heading)
            .children(path)
            .children(update)
            .children(install)
    }

    /// A line about the CLI: what it says, beside its name (`.cli-location`).
    fn detail(&self, name: &'static str, says: impl IntoElement, cx: &Context<Self>) -> Div {
        let look = cx.look();
        div()
            .flex()
            .items_baseline()
            .gap(px(8.))
            .pl(px(60.))
            .pr(px(16.))
            .pb(px(14.))
            .sized(look.text_xs, &look)
            .text_color(look.text_muted)
            .child(div().flex_none().child(read(name)))
            .child(says)
    }

    fn code(&self, text: SharedString, cx: &Context<Self>) -> Div {
        let look = cx.look();
        div()
            .one_line()
            .font(look.code.font(gpui_kit::FontWeight(400.)))
            .text_size(look.text_xs)
            .line_height(look.code.line(look.text_xs, look.scale))
            .text_color(look.text_secondary)
            .child(read(text))
    }

    /// Installs the CLI a distribution lacks, only once asked to (`.cli-install`).
    fn install(
        &self,
        frame: &Frame,
        here: &Environment,
        provider: Provider,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let clis = frame.standing.clis;
        let installing = clis.is_installing(&here.id, provider);
        let error = clis.install_error(&here.id, provider).cloned();
        if !clis.lacks(&here.id, provider) && !installing && error.is_none() {
            return None;
        }
        let environment = here.id.clone();
        let id = (of(&here.id, "install"), provider.id());
        let button = match installing {
            true => Button::new(id, "Installing…").leading(icon("loader-circle", 13.).spins(true)),
            false => Button::new(id, format!("Install {}", provider.name())),
        };
        let button = button
            .disabled(installing)
            .on_click(cx.listener(move |_, _, _, cx| {
                let clis = cx.model().clis.clone();
                clis.update(cx, |clis, cx| clis.install(&environment, provider, cx));
            }));
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .pl(px(60.))
            .pr(px(16.))
            .pb(px(14.))
            .children(error.map(|error| div().min_w(px(0.)).child(warning(error, cx))))
            .child(button);
        Some(row)
    }

    /// What stands in the place of accounts where there is none: how to come by one.
    fn no_account(
        &self,
        frame: &Frame,
        computer: &ComputerView,
        provider: Provider,
        here: Option<&Environment>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let empty = |text: &'static str| {
            let text = hint(text, cx).px(px(16.)).pb(px(12.));
            text.into_any_element()
        };
        let Some(here) = here else {
            return empty("No account connected on this computer.");
        };
        let login = || div().px(px(16.)).pb(px(14.));
        if computer.wsl {
            if provider == Provider::Gemini {
                return empty("Not supported in WSL.");
            }
            if !frame.standing.clis.has(&here.id, provider) {
                return div().into_any_element();
            }
            let view = computer.id.clone();
            let add = Button::new((of(&view, "add"), provider.id()), "Add account")
                .disabled(self.busy)
                .on_click(cx.listener(move |_, _, window, cx| {
                    AddAccount::open(provider, &view, None, window, cx);
                }));
            return login().child(div().flex().child(add)).into_any_element();
        }
        // The CLI's own login, which becomes an account once the CLI is found.
        let status = frame.standing.own_login(provider);
        let ready = status.is_some_and(|status| status.auth == "ready");
        let says: Option<SharedString> = match status {
            None => Some("Checking login…".into()),
            Some(status) if !ready && status.installed => Some(match status.detail.is_empty() {
                true => "Sign in to connect your account.".into(),
                false => status.detail.clone(),
            }),
            Some(_) => None,
        };
        let says = says.map(|says| {
            hint(says, cx)
                .mt(px(4.))
                .mb(px(12.))
                .text_color(look.text_muted)
        });
        let sign_ins = cx.model().sign_ins.read(cx);
        let key = provider.id();
        let (waits, opening) = (sign_ins.waits(key), sign_ins.is_opening(key));
        let blocked = own_sign_in_blocked(status, provider);
        let opens = (!waits).then(|| {
            self.opens_sign_in(provider, None, opening, blocked, false, cx)
                .kind(Kind::Text)
        });
        let view = computer.id.clone();
        let chat = ready.then(|| {
            Button::new((of(&view, "start"), provider.id()), "Start chat")
                .compact()
                .trailing(icon("arrow-up-right", 13.))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let start = Start {
                        provider: Some(provider),
                        computer: Some(view.clone()),
                        ..Start::default()
                    };
                    composer::new_chat(start, cx);
                }))
        });
        login()
            .children(says)
            .children(self.progress(key, provider, ready, cx))
            .child(actions().justify_end().children(opens).children(chat))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_says_in_a_few_words_how_its_cli_is_kept() {
        let update = |phase: Phase, previous: Option<&str>| {
            update_label(&CliUpdate {
                phase,
                previous: previous.map(|version| version.to_owned().into()),
                ..CliUpdate::default()
            })
        };
        assert_eq!(update(Phase::Updated, Some("2.1.0")), "Updated from 2.1.0");
        assert_eq!(update(Phase::Updated, None), "Updated");
        assert_eq!(update(Phase::Current, Some("2.1.0")), "Up to date");
        assert_eq!(update(Phase::Managed, None), "Not updated automatically");
        assert_eq!(update(Phase::Failed, None), "Update failed");
    }
}
