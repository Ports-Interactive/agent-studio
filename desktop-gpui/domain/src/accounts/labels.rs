//! An account can outlive its last connection. Its label and color stay usable
//! until the user removes them, even when the original computer is offline.
use super::*;

impl AccountEdit {
    pub fn unassigned(meta: &Meta, id: &str) -> Result<Self, String> {
        let account = meta
            .fleet
            .account(id)
            .ok_or("Account unavailable.")?
            .clone();
        if meta.fleet.account_connections(id).next().is_some() {
            return Err("This account is connected to a computer.".into());
        }
        let original_color = color_for(meta, id).cloned();
        Ok(Self {
            connection: String::new(),
            here: vec![],
            named: vec![],
            elsewhere: vec![],
            links: vec![],
            color: shown_color(
                original_color
                    .as_ref()
                    .and_then(|v| v["color"].as_str())
                    .unwrap_or(""),
            ),
            original_color,
            account,
        })
    }
    fn refreshed(&self, meta: &Meta) -> Result<Self, String> {
        if self.here.is_empty() {
            Self::unassigned(meta, &self.account.id)
        } else {
            Self::new(meta, &self.connection)
        }
    }
    pub fn check(&self, meta: &Meta) -> Result<(), String> {
        if self.refreshed(meta)? != *self {
            return Err("This account changed. Reopen Manage account.".into());
        }
        Ok(())
    }

    /// Compare only known, authenticated identities in memory. A failed login
    /// check, missing address, or offline computer cannot imply a different user.
    pub fn rename_together<'a>(&self, status: impl Fn(&str) -> &'a Value) -> bool {
        let mut own = HashSet::new();
        let mut elsewhere = HashSet::new();
        for connection in &self.links {
            let value = status(&connection.id);
            let Some(login) = crate::providers::login(Some(value)) else {
                continue;
            };
            if self.named.contains(&connection.id) {
                own.insert(login);
            } else {
                elsewhere.insert(login);
            }
        }
        own.is_empty() || elsewhere.is_empty() || !own.is_disjoint(&elsewhere)
    }

    pub fn remove_label(&self, meta: &mut Meta) -> Result<Change, String> {
        self.check(meta)?;
        if !self.here.is_empty() || !self.links.is_empty() {
            return Err("Disconnect this account on each computer first.".into());
        }
        let index = meta
            .fleet
            .accounts
            .iter()
            .position(|a| a == &self.account)
            .ok_or("Account unavailable.")?;
        let mut removal = Removal {
            index,
            account: meta.fleet.accounts.remove(index),
            color: self.original_color.clone(),
            lists: vec![],
        };
        let id = &self.account.id;
        if self.original_color.is_some() {
            set_color(meta, id, None);
        }
        let mut forget = |distribution: Option<&String>, ids: &mut Value| {
            if let Some(items) = ids.as_array_mut()
                && items.iter().any(|v| v == id)
            {
                let before = items.clone();
                items.retain(|v| v != id);
                removal.lists.push((distribution.cloned(), before));
            }
        };
        if let Some(ids) = meta.preferences.get_mut("balanceExcluded") {
            forget(None, ids)
        }
        if let Some(groups) = meta
            .preferences
            .get_mut("distributionAccounts")
            .and_then(Value::as_object_mut)
        {
            for (key, ids) in groups {
                forget(Some(key), ids);
            }
        }
        Ok(Change {
            label: Some(Box::new(removal)),
            ..Default::default()
        })
    }
}

#[derive(Debug)]
pub(super) struct Removal {
    index: usize,
    account: Account,
    color: Option<Value>,
    lists: Vec<(Option<String>, Vec<Value>)>,
}

impl Removal {
    pub(super) fn restore(self, meta: &mut Meta) {
        let id = self.account.id.clone();
        if meta.fleet.account(&id).is_some() {
            return;
        }
        meta.fleet
            .accounts
            .insert(self.index.min(meta.fleet.accounts.len()), self.account);
        if self.color.is_some() && color_for(meta, &id).is_none() {
            set_color(meta, &id, self.color);
        }
        for (key, before) in self.lists {
            let list = if let Some(key) = key {
                meta.preferences
                    .get_mut("distributionAccounts")
                    .and_then(|all| all.get_mut(key))
            } else {
                meta.preferences.get_mut("balanceExcluded")
            };
            if let Some(current) = list.and_then(Value::as_array_mut)
                && before.iter().filter(|v| **v != id).eq(current.iter())
            {
                *current = before;
            }
        }
    }
}
