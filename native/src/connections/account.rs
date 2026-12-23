//! An account on a computer: its name in its color, how each of its connections stands with what can
//! be done about it, and what it used (`accountCard` in FleetManager.svelte).
use super::{
    marks::{actions, attention, beside_first_line, hint, in_line, read, titled, told, warning},
    page::{ConnectionsPage, Frame},
    standing::Status,
};
use crate::{
    composer,
    look::HasLook,
    model::{
        HasModel, Provider,
        next::Start,
        settings::{Account, Connection},
        sign_ins::{Phase, SignIn},
    },
    ui::{Button, Kind, TextStyles, account_color, field, icon, measured, shows_focus, spinner},
    usage,
};
use gpui_kit::{
    AnyElement, App, BoxShadow, ClipboardItem, Context, Div, ElementId, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Role, SharedString, Styled, div, point,
    prelude::*, px,
};

/// The room at the sides of an account's card.
const EDGE: f32 = 16.;

/// Opens a page of the web in the user's browser.
fn open_page(url: &SharedString, cx: &App) {
    // A sign-in names no other kind of address.
    if url.starts_with("https://") || url.starts_with("http://") {
        cx.open_url(url);
    }
}

impl ConnectionsPage {
    pub(super) fn account(
        &self,
        frame: &Frame,
        account: &Account,
        view: Option<&SharedString>,
        last: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let standing = &frame.standing;
        let index = cx.model().workspace.read(cx).settings();
        let color = account_color(index.account_color(&account.id), &look);
        let connections = standing.connections_on(&account.id, view.map(|view| view.as_ref()));
        let marked = connections.iter().any(|own| {
            Some(&own.id) == frame.highlighted.as_ref() && standing.status(own) != Status::Connected
        });
        let is_target = connections
            .iter()
            .any(|own| Some(&own.id) == frame.highlighted.as_ref());
        let name = div()
            .flex()
            .items_center()
            .sized(look.text_base, &look)
            .weight(600.)
            .letter_spacing(look.tracking_tight, &look)
            .child(
                div()
                    .flex_none()
                    .size(px(10.))
                    .mr(px(8.))
                    .rounded_full()
                    .bg(color),
            )
            .child(titled(account.name.clone(), 4));
        let agent = view.is_none().then(|| {
            let agent = div()
                .text_color(look.text_muted)
                .child(read(account.provider.name()));
            in_line(look.text_xs, agent, &look)
        });
        let id: ElementId = match view {
            Some(view) => (ElementId::from(view.clone()), account.id.clone()).into(),
            None => account.id.clone().into(),
        };
        let (of, on) = (account.id.clone(), view.cloned());
        let manage = Button::icon(
            (id.clone(), "manage"),
            icon("settings-2", 16.),
            "Manage account",
        )
        .side(look.control_sm)
        .on_click(cx.listener(move |page, _, window, cx| {
            page.manage(&of, on.as_ref(), window, cx);
        }));
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(9.))
            .child(div().flex_1().min_w(px(0.)).child(name).children(agent))
            .child(div().flex_none().child(manage));
        let rows: Vec<_> = connections
            .iter()
            .map(|own| self.connection(frame, account, own, cx))
            .collect();
        let none = rows
            .is_empty()
            .then(|| hint("No computers connected yet.", cx));
        // The last card of an agent ends in the corners of what holds it.
        let corner = match last {
            true => look.radius_xl - px(1.),
            false => px(0.),
        };
        let edge = BoxShadow {
            color: look.warning,
            offset: point(px(3.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        };
        let edge = marked.then(|| {
            div()
                .absolute()
                .inset_0()
                .rounded_b(corner)
                .shadow(vec![edge])
        });
        let ring = (is_target && frame.rings).then(|| {
            div()
                .absolute()
                .inset_0()
                .border_2()
                .border_color(look.focus_ring)
        });
        let card = div()
            .id(id)
            .relative()
            .border_t_1()
            .border_color(look.border)
            .px(px(EDGE))
            .pt(px(14.))
            .pb(px(16.))
            .when(marked, |this| this.bg(look.warning_soft).rounded_b(corner))
            .when(is_target, |this| this.track_focus(&self.card))
            .children(edge)
            .child(heading)
            .children(rows)
            .children(none)
            .children(ring)
            .children(is_target.then(|| self.bring_into_view(cx)).flatten());
        let name = match view {
            Some(view) => format!("account {} {view}", account.id),
            None => format!("account {}", account.id),
        };
        measured(name, card).into_any_element()
    }

    /// A connection of an account: what can be done about it beside what it used, or above that in
    /// a narrow window.
    fn connection(
        &self,
        frame: &Frame,
        account: &Account,
        connection: &Connection,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let standing = &frame.standing;
        let status = standing.status(connection);
        let own = standing
            .status_of(&connection.id)
            .filter(|_| standing.is_here(&connection.environment_id));
        let provider = account.provider;
        let sign_ins = cx.model().sign_ins.read(cx);
        let waits = sign_ins.waits(&connection.id);
        let opening = sign_ins.is_opening(&connection.id);
        let says = (status != Status::Connected).then(|| {
            let text = status.text();
            match status.needs_attention() {
                true => attention(text, cx),
                false => hint(text, cx),
            }
        });
        let id = connection.id.clone();
        let chat = Button::new((ElementId::from(id.clone()), "chat"), "Chat")
            .compact()
            .trailing(icon("arrow-up-right", 13.))
            .on_click(cx.listener(move |_, _, _, cx| {
                let start = Start {
                    provider: Some(provider),
                    connection: Some(id.clone()),
                    ..Start::default()
                };
                composer::new_chat(start, cx);
            }));
        let opens = (standing.signs_in(connection, provider) && !waits).then(|| {
            let target = frame.highlighted.as_ref() == Some(&connection.id);
            let blocked = standing.sign_in_blocked(connection, provider);
            let id = Some(connection.id.clone());
            let button = self.opens_sign_in(provider, id, opening, blocked, target, cx);
            match status.needs_attention() {
                true => button.compact(),
                false => button.kind(Kind::Text),
            }
        });
        let connected = status == Status::Connected;
        let detail = own
            .filter(|own| own.auth != "ready" && !own.detail.is_empty() && !waits)
            .map(|own| hint(own.detail.clone(), cx));
        // Which login to sign in with inside a distribution, where the account is one on Windows.
        let same = own
            .filter(|own| own.auth == "login")
            .and_then(|_| standing.login_on_windows(connection))
            .map(|login| hint(format!("Sign in as {login}."), cx));
        let sharing = own.and_then(|own| Some((own.sharing.clone()?, own.sharing_permission)));
        let sharing = sharing.map(|(says, asks)| self.sharing(frame, says, asks, cx));
        let controls = div()
            .min_w(px(0.))
            .children(says)
            .child(actions().child(chat).children(opens))
            .children(self.progress(&connection.id, provider, connected, cx))
            .children(detail)
            .children(same)
            .children(sharing);
        let unread = status.unread().map(SharedString::from);
        // Beside what can be done, which has the lesser part.
        let (row, gap, parts) = (frame.width - px(EDGE * 2.), px(24.), [0.7, 2.]);
        let share = parts[1] / (parts[0] + parts[1]);
        let about = if frame.narrow {
            row
        } else {
            (row - gap) * share
        };
        let used = usage::account(connection.id.clone(), unread).about(about);
        let row = match frame.narrow {
            true => div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(controls)
                .child(used),
            false => div()
                .flex()
                .items_start()
                .gap(gap)
                .child(
                    controls
                        .flex_basis(px(0.))
                        .flex_grow(parts[0])
                        .min_w(px(160.)),
                )
                .child(
                    div()
                        .flex_basis(px(0.))
                        .flex_grow(parts[1])
                        .min_w(px(0.))
                        .child(used),
                ),
        };
        let place = standing.place_name(&connection.environment_id);
        let row = row
            .id((ElementId::from(connection.id.clone()), "actions"))
            .role(Role::Group)
            .aria_label(format!("Account actions in {place}"))
            .mt(px(12.));
        measured(connection.id.clone(), row)
    }

    /// The button that opens a sign-in, or says that it does. `target` has the keyboard as the page
    /// was opened for it.
    pub(super) fn opens_sign_in(
        &self,
        provider: Provider,
        connection: Option<SharedString>,
        opening: bool,
        blocked: Option<String>,
        target: bool,
        cx: &Context<Self>,
    ) -> Button {
        let of = connection.clone().unwrap_or_else(|| provider.id().into());
        let id = (ElementId::from(of), "sign-in");
        let button = match opening {
            true => {
                Button::new(id, "Opening sign-in…").leading(icon("loader-circle", 13.).spins(true))
            }
            false => Button::new(id, "Open sign-in"),
        };
        let button = button
            .disabled(opening || blocked.is_some())
            .because(blocked)
            .on_click(cx.listener(move |page, _, _, cx| {
                page.sign_in(provider, connection.clone(), cx);
            }));
        match target {
            true => button.track_focus(&self.opens),
            false => button,
        }
    }

    /// Which files the account shares with this computer's own CLI, and where Windows has to allow
    /// it first (the core's linking.rs).
    fn sharing(
        &self,
        frame: &Frame,
        says: SharedString,
        asks: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let clis = frame.standing.clis;
        let allow = asks.then(|| {
            let button = match clis.allowing {
                true => Button::new("allow-sharing", "Waiting for Windows…")
                    .leading(icon("loader-circle", 13.).spins(true)),
                false => Button::new("allow-sharing", "Allow"),
            };
            let button = button
                .kind(Kind::Text)
                .disabled(clis.allowing)
                .on_click(cx.listener(|_, _, _, cx| {
                    let clis = cx.model().clis.clone();
                    clis.update(cx, |clis, cx| clis.allow_sharing(cx));
                }));
            actions().child(button)
        });
        let error = clis.allow_error.clone().filter(|_| asks);
        let warning = cx.look().warning;
        let error = error.map(|error| {
            let says = hint(error.clone(), cx).weight(500.).text_color(warning);
            told(says, "allow-error", Role::Alert, &error)
        });
        div().child(hint(says, cx)).children(allow).children(error)
    }

    /// A sign-in that waits for the browser, with its page to open again, Claude's code and Cancel, or
    /// why it ended while its account is still not connected (`signInProgress`).
    pub(super) fn progress(
        &self,
        key: &str,
        provider: Provider,
        connected: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let sign_in = cx.model().sign_ins.read(cx).of(key)?;
        if sign_in.phase == Phase::Waiting {
            return Some(self.waiting(sign_in, provider, cx).into_any_element());
        }
        if connected {
            return None;
        }
        let look = cx.look();
        let down = beside_first_line(&look);
        let says = div()
            .flex()
            .items_start()
            .gap(px(6.))
            .mt(px(10.))
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .weight(500.)
            .text_color(look.warning)
            .child(
                div()
                    .flex_none()
                    .mt(down)
                    .child(icon("circle-alert", 14.).color(look.warning)),
            )
            .child(div().min_w(px(0.)).child(sign_in.message.clone()));
        let says = told(says, "sign-in-ended", Role::Alert, &sign_in.message);
        Some(measured(format!("ended {key}"), says).into_any_element())
    }

    fn waiting(
        &self,
        sign_in: &SignIn,
        provider: Provider,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let id = sign_in.id.clone();
        let of = |name: &'static str| -> ElementId { (ElementId::from(id.clone()), name).into() };
        let asks: SharedString = match sign_in.message.is_empty() {
            true => format!("Finish signing in to {} in your browser.", provider.name()).into(),
            false => sign_in.message.clone(),
        };
        let says = div()
            .flex()
            .items_start()
            .gap(px(6.))
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .child(
                div()
                    .flex_none()
                    .mt(beside_first_line(&look))
                    .child(spinner(13., look.text_muted, cx)),
            )
            .child(div().min_w(px(0.)).child(asks.clone()));
        let says = told(says, "sign-in-status", Role::Status, &asks);
        let user_code = sign_in.user_code.clone().map(|code| {
            let copied = code.clone();
            let copy = Button::new(of("copy"), "Copy")
                .kind(Kind::Text)
                .lines(look.leading_normal)
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                });
            let shown = div()
                .font(look.code.font(FontWeight(400.)))
                .font_features(look.code.spaced(0.06))
                .text_size(look.text_md)
                .child(read(code));
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .leading(look.leading_normal)
                .text_color(look.text_secondary)
                .child(read("Code"))
                .child(shown)
                .child(copy)
        });
        // Claude's page, opened from here, ends with a code to paste.
        let pastes = sign_in.code && (sign_in.code_expected || self.codes.contains_key(&id));
        let page = sign_in.url.clone().map(|url| {
            let (takes_code, id) = (sign_in.code, id.clone());
            Button::new(of("page"), "Open sign-in page")
                .kind(Kind::Text)
                .trailing(icon("arrow-up-right", 13.))
                .on_click(cx.listener(move |page, _, window, cx| {
                    if takes_code {
                        page.show_code(&id, false, window, cx);
                    }
                    open_page(&url, cx);
                }))
        });
        let cancelled = id.clone();
        let cancel = Button::new(of("cancel"), "Cancel")
            .kind(Kind::Text)
            .on_click(cx.listener(move |page, _, _, cx| page.cancel_sign_in(&cancelled, cx)));
        let asked = id.clone();
        let asks_code = (sign_in.code && !pastes).then(|| {
            Button::new(of("has-code"), "Page shows a code?")
                .kind(Kind::Text)
                .on_click(cx.listener(move |page, _, window, cx| {
                    page.show_code(&asked, true, window, cx);
                }))
        });
        let progress = div()
            .id(of("progress"))
            .role(Role::Group)
            .aria_label(format!("{} sign-in", provider.name()))
            .flex()
            .flex_col()
            .gap(px(8.))
            .mt(px(10.))
            .child(says)
            .children(user_code)
            .child(actions().children(page).child(cancel).children(asks_code))
            .children(pastes.then(|| self.code_form(&id, cx)));
        measured(format!("waiting {id}"), progress)
    }

    /// Where the code the page ends with is pasted.
    fn code_form(&self, id: &SharedString, cx: &Context<Self>) -> Div {
        let look = cx.look();
        let Some(code) = self.codes.get(id) else {
            return div();
        };
        let typed = !code.field.read(cx).value().trim().is_empty();
        let sent = id.clone();
        let submit = Button::new((ElementId::from(id.clone()), "submit"), "Submit code")
            .compact()
            .disabled(!typed || code.sending)
            .on_click(cx.listener(move |page, _, window, cx| page.send_code(&sent, window, cx)));
        let name = "Code from the sign-in page";
        let field = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(0.))
            .gap(px(7.))
            .sized(look.text_sm, &look)
            .weight(500.)
            .text_color(look.text_secondary)
            .child(name)
            .child(field((ElementId::from(id.clone()), "code"), name, &code.field).labelled());
        let form = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(8.))
            .child(field)
            .child(submit);
        let error = code.error.clone().map(|error| warning(error, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(form)
            .children(error)
    }
}

/// Whether the card of the account the page was opened for shows that it has the keyboard.
pub fn rings(page: &ConnectionsPage, window: &gpui_kit::Window) -> bool {
    shows_focus(&page.card, window)
}
