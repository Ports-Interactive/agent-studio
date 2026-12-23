//! A computer of the page: how it stands, what can be done with it, and the CLIs and accounts on it
//! (`.fleet-computer`).
use super::{
    add::AddAccount,
    marks::{actions, dot_in_line, hint, state, titled, warning},
    page::{ConnectionsPage, Frame},
    standing::Standing,
};
use crate::{
    look::HasLook,
    model::{HasModel, Provider, fleet, settings::ComputerView},
    ui::{Button, Kind, TextStyles, icon, measured},
};
use gpui_kit::{
    AnyElement, Context, ElementId, IntoElement, ParentElement, Role, SharedString, Styled, div,
    prelude::*, px,
};

/// The id of `name` on the computer `view`.
pub fn of(view: &SharedString, name: &'static str) -> ElementId {
    (ElementId::from(view.clone()), name).into()
}

impl ConnectionsPage {
    pub(super) fn computer(
        &self,
        frame: &Frame,
        computer: &ComputerView,
        at: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = cx.look();
        let standing = &frame.standing;
        let own = standing.own_computer() == Some(&computer.id);
        let mut troubles: Vec<String> = Vec::new();
        if let Some(trouble) = standing.clis.trouble.as_ref().filter(|_| own) {
            troubles.push(trouble.to_string());
        }
        for place in &computer.environments {
            let inventory = standing.clis.inventory(&place.id);
            let error = inventory.and_then(|inventory| inventory.error.as_ref());
            if let Some(error) = error.filter(|_| standing.is_here(&place.id)) {
                troubles.push(format!("{}: {error}", place.name));
            }
        }
        let content = if computer.environments.is_empty() {
            self.nothing_there(computer, cx).into_any_element()
        } else {
            let agents = Provider::ALL.into_iter();
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .mt(px(16.))
                .children(agents.map(|provider| self.agent(frame, computer, provider, at, cx)))
                .into_any_element()
        };
        let whole = div()
            .min_w(px(0.))
            .when(at > 0, |this| {
                this.pt(px(28.)).border_t_1().border_color(look.border)
            })
            .child(self.computer_heading(standing, computer, own, at, cx))
            .children(troubles.into_iter().map(|trouble| warning(trouble, cx)))
            .child(content)
            .id(of(&computer.id, "computer"))
            .role(Role::Article)
            .aria_label(format!("{} computer", computer.name));
        measured(format!("computer {at}"), whole).into_any_element()
    }

    fn computer_heading(
        &self,
        standing: &Standing,
        computer: &ComputerView,
        own: bool,
        at: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let mut places = computer.environments.iter();
        let here = places.any(|place| standing.is_here(&place.id));
        let mut places = computer.environments.iter();
        let takes = !computer.wsl && places.any(|place| standing.takes_sign_ins(&place.id, true));
        let sign = match computer.wsl || standing.is_server(computer) {
            true => "server",
            false => "monitor",
        };
        let sign = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(38.))
            .rounded(look.radius_lg)
            .border_1()
            .border_color(look.border_strong)
            .bg(look.surface_2)
            .child(icon(sign, 21.).color(look.text_secondary));
        let (says, good) = standing.state(computer);
        let name = div()
            .sized(look.text_lg, &look)
            .weight(600.)
            .letter_spacing(look.tracking_tight, &look)
            .mb(px(2.))
            .child(titled(computer.name.clone(), 3));
        let identity = div()
            .flex_1()
            .min_w(px(0.))
            .child(measured(format!("computer {at} name"), name))
            .child(dot_in_line(
                6.,
                measured(format!("computer {at} state"), state(says, good, cx)),
                &look,
            ));
        let buttons = (here || takes).then(|| {
            let view = computer.id.clone();
            let can_add = !standing.addable(&view).is_empty() && standing.here.is_some();
            let add = Button::new(of(&view, "add"), "Add account")
                .compact()
                .leading(icon("plus", 14.))
                .disabled(self.busy || !can_add)
                .on_click(cx.listener(move |_, _, window, cx| {
                    AddAccount::open(Provider::Claude, &view, None, window, cx);
                }));
            let manage = own.then(|| {
                let sign = icon("settings-2", 17.);
                Button::icon(of(&computer.id, "manage"), sign, "Manage computer")
                    .says(format!("Manage computer {}", computer.name))
                    .disabled(self.busy)
                    .on_click(cx.listener(|page, _, window, cx| page.open_computer(window, cx)))
            });
            actions().child(add).children(manage)
        });
        measured(
            format!("computer {at} heading"),
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .mb(px(14.))
                .child(sign)
                .child(identity)
                .children(buttons),
        )
    }

    /// A computer with nothing on it that runs a CLI, which can go.
    fn nothing_there(
        &self,
        computer: &ComputerView,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = computer.id.clone();
        let remove = cx.listener(move |page: &mut Self, _: &gpui_kit::ClickEvent, _, cx| {
            let id = id.clone();
            let workspace = cx.model().workspace.read(cx);
            let kept = workspace.keep_settings(move |raw| {
                let computers = fleet::entries(fleet::registry(raw), "computers");
                computers.retain(|known| known["id"] != *id);
            });
            page.act(kept, cx);
        });
        div()
            .child(hint("No environments connected to this computer.", cx))
            .child(
                div().flex().child(
                    Button::new(of(&computer.id, "remove"), "Remove empty computer")
                        .kind(Kind::Text)
                        .disabled(self.busy)
                        .on_click(remove),
                ),
            )
    }
}
