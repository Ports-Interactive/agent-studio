//! Only the host's dedicated window channel can present a transfer request.
//! Keep concurrent replies independent and never overwrite an open dialog.
use super::*;
use std::collections::VecDeque;
use studio_host::{TransferDecision as Choice, TransferNotice, TransferOwner, TransferSource};

pub(super) struct Request {
    ticket: String,
    provider: String,
    chat: String,
    run: String,
    source: TransferSource,
    destination: TransferOwner,
}
#[derive(Default)]
pub(super) struct Transfers(VecDeque<Request>);

impl Workspace {
    fn transfer_current(&self, request: &Request) -> bool {
        self.store.get(&request.chat).is_some_and(|chat| {
            chat.active_run() == Some(request.run.as_str())
                && chat.settings.provider.id() == request.provider
                && chat.settings.connection_id.as_deref()
                    == Some(request.destination.connection.as_str())
        }) && self
            .transfer_account(request, &request.destination)
            .is_some()
            && match &request.source {
                TransferSource::Account(owner) => self.transfer_account(request, owner).is_some(),
                TransferSource::StudioImport | TransferSource::MissingImport => {
                    request.provider == "codex" && request.destination.terminal
                }
                TransferSource::MissingSession => {
                    request.provider == "claude" && request.destination.terminal
                }
                TransferSource::Retired => true,
            }
    }
    fn transfer_account(&self, request: &Request, owner: &TransferOwner) -> Option<String> {
        let fleet = &self.store.meta.fleet;
        let connection = fleet.connection(&owner.connection)?;
        let account = fleet.owner(&owner.connection)?;
        if connection.account_id != owner.account
            || connection.terminal_login() != owner.terminal
            || account.provider.id() != request.provider
        {
            return None;
        }
        let place = fleet.environment(&connection.environment_id)?;
        if connection.environment_id != self.environment
            && domain::providers::managed_by(fleet, &self.environment, &connection.environment_id)
                .is_none()
        {
            return None;
        }
        let kind = if owner.terminal { "Terminal" } else { "Studio" };
        Some(format!("{} · {} · {kind}", account.name, place.name))
    }
}

impl Studio {
    pub(in crate::workspace) fn transfer_notice(
        &mut self,
        notice: TransferNotice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match notice {
            TransferNotice::Open {
                ticket,
                provider,
                chat,
                run,
                source,
                destination,
            } => {
                let queue = &mut self.ws_mut().accounts.transfers.0;
                if !queue.iter().any(|ask| ask.ticket == ticket) {
                    queue.push_back(Request {
                        ticket,
                        provider,
                        chat,
                        run,
                        source,
                        destination,
                    });
                }
            }
            TransferNotice::Closed { ticket } => self.remove_transfer(&ticket, w, cx),
        }
        cx.notify()
    }
    pub(in crate::workspace) fn clear_transfers(&mut self) {
        self.ws_mut().accounts.transfers.0.clear();
        if matches!(self.ws().panel, Some(Panel::Transfer)) {
            self.ws_mut().panel = None;
        }
    }
    fn pending_transfer(&self) -> bool {
        !self.ws().accounts.transfers.0.is_empty()
    }
    pub(in crate::workspace) fn show_transfer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if ws.ready
            && ws.panel.is_none()
            && !ws.sync.closing
            && ws.error.is_none()
            && self.pending_transfer()
        {
            self.show_panel(Panel::Transfer, w, cx);
        }
    }
    fn remove_transfer(&mut self, ticket: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let queue = &mut ws.accounts.transfers.0;
        let visible = queue.front().is_some_and(|ask| ask.ticket == ticket)
            && ws.panel == Some(Panel::Transfer);
        queue.retain(|ask| ask.ticket != ticket);
        if visible {
            ws.panel = None;
            self.dismiss_panel(w, cx)
        }
    }
    pub(in crate::workspace) fn decline_transfer(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ask) = self.ws().accounts.transfers.0.front() {
            self.decide_transfer(&ask.ticket.clone(), Choice::Cancel, w, cx)
        }
    }
    fn decide_transfer(
        &mut self,
        ticket: &str,
        choice: Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(request) = ws
            .accounts
            .transfers
            .0
            .front()
            .filter(|ask| ask.ticket == ticket)
        else {
            return;
        };
        if ws.panel != Some(Panel::Transfer) {
            return;
        }
        if choice != Choice::Cancel
            && (!ws.transfer_current(request)
                || choice == Choice::AllowOnce && !request.source.can_copy())
        {
            self.warn("The account changed. Check the selected connection.", cx);
            return;
        }
        let client = ws.native.as_ref().map(|native| native.client.clone());
        self.remove_transfer(ticket, w, cx);
        let Some(client) = client else { return };
        let ticket = ticket.to_owned();
        cx.spawn_in(w, async move |weak, app| {
            let reply = app
                .background_executor()
                .spawn(async move { client.decide_transfer(ticket, choice) })
                .await;
            if let Err(error) = reply {
                let _ = weak.update_in(app, |s, _, cx| s.warn(error, cx));
            }
        })
        .detach();
    }
    pub(in crate::workspace) fn transfer_title(&self) -> &'static str {
        if self
            .ws()
            .accounts
            .transfers
            .0
            .front()
            .is_some_and(|r| !r.source.can_copy())
        {
            "Start a new session?"
        } else {
            "Copy session history?"
        }
    }
    pub(in crate::workspace) fn transfer_view(&self, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let mut body = col().w_full().gap(zoom_px(10.));
        let Some(request) = ws.accounts.transfers.0.front() else {
            return body;
        };
        let chat = ws.store.get(&request.chat);
        let verified = ws.transfer_current(request);
        let source = match &request.source {
            TransferSource::Account(owner) => ws.transfer_account(request, owner),
            TransferSource::StudioImport => Some("Imported chat · Studio".to_owned()),
            TransferSource::MissingImport => Some("Imported session unavailable".to_owned()),
            TransferSource::MissingSession => Some("Earlier Claude session unavailable".to_owned()),
            TransferSource::Retired => Some("Previous terminal login unavailable".to_owned()),
        };
        let destination = ws.transfer_account(request, &request.destination);
        let agent = if request.provider == "codex" {
            "Codex"
        } else {
            "Claude Code"
        };
        let heading = chat
            .map(|c| c.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Conversation");
        body = body.child(title(format!("{agent} · {heading}"), 14., p.txt));
        if verified && let (Some(from), Some(to)) = (source, destination) {
            for (name, value) in [("From", from), ("To", to)] {
                body = body.child(
                    col()
                        .w_full()
                        .child(label(name, 12., p.muted))
                        .child(label(value, 13., p.txt)),
                );
            }
            let warning = if request.source.can_copy() {
                "The transcript includes tool results and compacted context. Saved messages leave those out."
            } else {
                "Start a new session from saved messages. Earlier tool results and compacted context will be left out."
            };
            body = body.child(label(warning, 13., p.sub));
        } else {
            body = body.child(label(
                "The account changed. Check Connections.",
                13.,
                p.alert,
            ));
        }
        let button = |id: &'static str, name: &'static str, choice: Choice, strong: bool| {
            let ticket = request.ticket.clone();
            self.pill(id, name, strong, cx, move |s, w, cx| {
                s.decide_transfer(&ticket, choice, w, cx)
            })
        };
        body.child(
            row()
                .w_full()
                .justify_end()
                .flex_wrap()
                .gap(zoom_px(6.))
                .mt(zoom_px(6.))
                .child(button("transfer-cancel", "Cancel", Choice::Cancel, false))
                .when(verified, |d| {
                    d.child(button(
                        "transfer-saved",
                        "Use saved messages",
                        Choice::SavedMessages,
                        !request.source.can_copy(),
                    ))
                })
                .when(verified && request.source.can_copy(), |d| {
                    d.child(button(
                        "transfer-once",
                        "Allow once",
                        Choice::AllowOnce,
                        true,
                    ))
                }),
        )
    }
}
