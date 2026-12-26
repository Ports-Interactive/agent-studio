//! The models each account's CLI listed last, which this device keeps for its next start: their names and
//! levels stand from the first frame, where they were guessed until the CLIs had answered. Kept beside the
//! readings of the limits (`usage::kept`), never synced, and forgotten for accounts the workspace no longer
//! holds.
use super::{Accounts, Catalog};
use crate::model::Provider;
use gpui_kit::{Context, SharedString};
use std::collections::BTreeMap;

pub const LISTS: &str = "agent-studio.model-lists";

impl Accounts {
    /// The models of an account as its CLI listed them last, since this start or before it.
    pub fn known(&self, provider: Provider, connection: Option<&SharedString>) -> Option<&Catalog> {
        let before = || self.kept.get(&(provider, connection.cloned()));
        self.listed(provider, connection).or_else(before)
    }

    /// The accounts can be read: what this device kept of each stands until its CLI answers.
    pub(super) fn take_lists(&mut self, cx: &mut Context<Self>) {
        let kept = self
            .device
            .read(cx)
            .read::<BTreeMap<SharedString, _>>(LISTS);
        let fleet = &self.workspace.read(cx).settings().fleet;
        let of_accounts = kept.into_iter().flatten().filter_map(|(connection, list)| {
            let provider = fleet.account_of(&connection)?.provider;
            Some(((provider, Some(connection)), list))
        });
        self.kept = of_accounts.collect();
    }

    /// Keeps the lists the CLIs gave for the next start.
    pub(super) fn keep_lists(&self, cx: &mut Context<Self>) {
        let connections = self.workspace.read(cx).settings().fleet.connections.iter();
        let lists = connections.filter_map(|connection| {
            let account = self
                .workspace
                .read(cx)
                .settings()
                .fleet
                .account_of(&connection.id);
            let list = self.known(account?.provider, Some(&connection.id))?;
            (!list.is_empty()).then_some((&connection.id, list))
        });
        let lists: BTreeMap<_, _> = lists.collect();
        let Ok(text) = serde_json::to_string(&lists) else {
            return;
        };
        let device = self.device.clone();
        device.update(cx, |device, cx| device.set(LISTS, Some(text), cx));
    }
}
