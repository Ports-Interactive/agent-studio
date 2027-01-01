//! How the reading of an account stands (`usageReading` in src/routes/+page.svelte): whether it can
//! be read now, whether a newer reading is under way or due, and until its first one where its bars
//! wait. An account that cannot be read has only what it last reported.
use super::{pace::Standing, pool, state};
use crate::{
    client::Host,
    model::{ChatSettings, HasModel, Pairing, Provider, accounts::UsageKey},
};
use gpui_kit::App;

/// Whether the connection `id` is one of this computer's whose first check has not answered yet.
fn awaits_check(id: &str, cx: &App) -> bool {
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    let known = workspace.settings().fleet.connection(id).is_some();
    known
        && workspace.host_of(Some(id)) == Host::Here
        && model.accounts.read(cx).status(id, cx).is_none()
}

/// Whether the window does not know yet if it can read the connection `id`: one of this computer's
/// before its first check answers, or another computer's before the relay told of the computers.
fn awaits(id: &str, cx: &App) -> bool {
    if awaits_check(id, cx) {
        return true;
    }
    let model = cx.model();
    let workspace = model.workspace.read(cx);
    if workspace.settings().fleet.connection(id).is_none()
        || workspace.host_of(Some(id)) == Host::Here
    {
        return false;
    }
    let link = model.link.read(cx);
    let joins = link.is_paired() || *link.pairing() == Pairing::Restoring;
    joins && link.error.is_none() && !model.accounts.read(cx).heard
}

/// The latest reading of an account, and how it stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stands {
    pub reading: pool::Reading,
    /// It can be read now.
    pub ready: bool,
    /// Whether it can is not known yet, so that it is read once it can be.
    pub awaiting: bool,
}

impl Stands {
    /// How much is known of its limits, beside what they say.
    pub fn standing(&self) -> Standing {
        Standing {
            failed: self.reading.failed,
            renewing: !self.reading.failed,
        }
    }

    /// The first reading of all its limits is under way or due.
    pub fn is_checking(&self) -> bool {
        let own = &self.reading;
        let whole = own.snapshot.as_ref().is_some_and(|own| !own.partial);
        own.loading && !own.failed && !whole
    }
}

/// The reading of the account `settings` go with, or of its agent's own sign-in where they name none.
pub fn of(settings: &ChatSettings, cx: &App) -> Stands {
    if let Some(connection) = &settings.connection_id {
        return reading(settings.provider, connection, cx);
    }
    let accounts = cx.model().accounts.read(cx);
    let held = accounts.usage(&UsageKey::of(settings));
    let ready = accounts.can_ask(settings.provider, None, cx);
    let awaiting = !accounts.knows_clis();
    Stands {
        reading: pool::Reading {
            snapshot: held.value,
            loading: held.loading,
            failed: held.error.is_some() || (!ready && !awaiting),
            ..Default::default()
        },
        ready,
        awaiting,
    }
}

pub fn reading(provider: Provider, connection: &str, cx: &App) -> Stands {
    let connection = gpui_kit::SharedString::from(connection.to_owned());
    let key = UsageKey {
        provider,
        connection: Some(connection.clone()),
        ..UsageKey::default()
    };
    let accounts = cx.model().accounts.read(cx);
    let held = accounts.usage(&key);
    let ready = accounts.can_ask(provider, Some(&connection), cx);
    let awaiting = !ready && awaits(&connection, cx);
    let first = (ready || awaiting) && held.value.is_none() && held.error.is_none();
    let loading = held.loading || first;
    let failed = held.error.is_some() || (!ready && !awaiting);
    let kept = held.value.as_ref().is_some_and(|reading| reading.kept);
    let expected = state::expected(provider, &connection, cx);
    Stands {
        reading: pool::Reading {
            connection,
            snapshot: held.value,
            loading,
            failed,
            pending: !failed && (loading || awaiting || kept),
            expected,
        },
        ready,
        awaiting,
    }
}
