//! Connections (docs/MIGRATION-2.0.md, ticket 13): the computers, their CLIs and accounts, signing in to
//! each, and the relay that joins them.
//!
//! The page shows what the model holds: `model.clis` the CLIs and what Windows says of WSL,
//! `model.sign_ins` the sign-ins under way, `model.accounts` how each account stands and
//! `model.link` the relay. Those go on whatever the window shows, so another part of it can start a
//! sign-in or an install here and leave.
mod account;
mod add;
mod agent;
mod computer;
mod computer_dialog;
mod forms;
mod manage;
mod marks;
mod page;
mod pair;
mod palette;
mod relay;
mod standing;
#[cfg(test)]
mod tests;

use crate::model::{HasModel, Provider};
use gpui_kit::{AnyView, App, AppContext as _, SharedString, Window};

/// The page, as the window goes to it. It brings the connection `Nav::highlighted` names into view,
/// marked until it is connected, with the keyboard on its sign-in.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| page::ConnectionsPage::new(window, cx)).into()
}

/// Opens the sign-in of `connection`, on the computer that runs it: its CLI signs in hidden, and its
/// page opens in the user's browser. The notice atop the window asks to finish it, or says why it
/// could not open, and leaves once the account is connected. For a chat whose account is signed
/// out, and `/login`.
pub fn sign_in(connection: &SharedString, cx: &mut App) {
    let model = cx.model().clone();
    let fleet = &model.workspace.read(cx).settings().fleet;
    let Some(account) = fleet.account_of(connection) else {
        return;
    };
    let (provider, connection) = (account.provider, Some(connection.clone()));
    model
        .sign_ins
        .update(cx, |all, cx| all.open(provider, connection, cx).detach());
}

/// Installs the CLI of `provider` on `computer`, a WSL distribution of this computer as the pickers
/// name it, with its provider's own installer. Nothing waits for it: the accounts of this computer join
/// it there once it is done, and Connections shows how it goes. Another computer installs its own.
pub fn install(provider: Provider, computer: &SharedString, cx: &mut App) {
    let clis = cx.model().clis.clone();
    clis.update(cx, |clis, cx| clis.install(computer, provider, cx));
}
