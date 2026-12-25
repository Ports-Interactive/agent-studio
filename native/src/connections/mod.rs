//! Accounts and computers, a page of Settings: each account once with a column for each computer, signing
//! in to one, and the relay that joins the computers.
//!
//! The page shows what the model holds: `model.clis` the CLIs and what Windows says of WSL,
//! `model.sign_ins` the sign-ins under way, `model.accounts` how each account stands and
//! `model.link` the relay. Those go on whatever the window shows, so another part of it can start a
//! sign-in or an install here and leave.
mod add;
mod computer_dialog;
pub mod devices;
mod forms;
mod letting_go;
mod manage;
mod matrix;
mod pair;
mod sign_in;
mod standing;
mod swatches;
mod sync;
#[cfg(test)]
mod tests;

pub use standing::{Standing, Status};

use crate::model::{HasModel, Provider, settings::ComputerView};
use gpui_kit::{AnyView, App, AppContext as _, SharedString, Window};

/// The page of the accounts and the computers. It opens the sign-in of the connection
/// `Nav::highlighted` names, or that account where it is connected.
pub fn accounts(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| matrix::Matrix::new(window, cx)).into()
}

/// How the relay that joins the computers stands.
pub fn sync(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| sync::Sync::new(window, cx)).into()
}

/// Opens what can be done about the account `account`, as seen on the computer `view`.
pub fn manage(
    account: &SharedString,
    view: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    manage::ManageAccount::open(account.clone(), view, window, cx);
}

/// The names of `computers` where there is little room: without the system one runs, unless two would
/// be called the same.
pub fn short_names(computers: &[ComputerView]) -> Vec<SharedString> {
    let short = |name: &str| name.split(" · ").next().unwrap_or(name).to_owned();
    let all: Vec<String> = computers.iter().map(|own| short(&own.name)).collect();
    let names = computers.iter().zip(&all).map(|(own, name)| {
        match all.iter().filter(|other| *other == name).count() {
            1 => name.clone().into(),
            _ => own.name.clone(),
        }
    });
    names.collect()
}

/// Why nothing new can be read of `connection`, in a few words; none while it can.
pub fn trouble(connection: &str, cx: &App) -> Option<SharedString> {
    let standing = Standing::of(cx);
    let own = standing.fleet.connection(connection)?;
    let status = standing.status(own);
    (!matches!(status, Status::Connected | Status::Checking)).then(|| status.text().into())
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
/// it there once it is done, and the page shows how it goes. Another computer installs its own.
pub fn install(provider: Provider, computer: &SharedString, cx: &mut App) {
    let clis = cx.model().clis.clone();
    clis.update(cx, |clis, cx| clis.install(computer, provider, cx));
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn a_computer_is_named_as_shortly_as_it_can_be_told() {
        let of = |names: &[&str]| {
            let views = names.iter().map(|name| ComputerView {
                id: SharedString::default(),
                computer_id: SharedString::default(),
                name: (*name).to_owned().into(),
                environments: Vec::new(),
                wsl: false,
                host_name: SharedString::default(),
            });
            short_names(&views.collect::<Vec<_>>())
        };
        assert_eq!(
            of(&["Desktop", "WSL · Ubuntu", "VPS"]),
            ["Desktop", "WSL", "VPS"]
        );
        let two = ["WSL · Ubuntu", "WSL · Debian"];
        assert_eq!(of(&two), two);
    }
}
