//! Workspace administration models only a verified session. Rows, dialogs and
//! single-use keys are deliberately absent from every persistence structure.
use studio_relay::administration::IssuedKey;
pub(crate) use studio_relay::administration::{
    Answer, Failure, Request, Role, Workspace, valid_name,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Dialog {
    #[default]
    Closed,
    Create,
    Manage,
    Transfer,
    Rotate,
    Disable,
    Key,
}
impl Dialog {
    pub fn heading(self) -> &'static str {
        match self {
            Self::Closed => "Workspace administration",
            Self::Create => "Create workspace",
            Self::Manage => "Manage workspace",
            Self::Transfer => "Transfer administration",
            Self::Rotate => "Rotate workspace key",
            Self::Disable => "Disable workspace",
            Self::Key => "Workspace key",
        }
    }
    pub fn submit(self) -> &'static str {
        match self {
            Self::Closed | Self::Key => "Done",
            Self::Create => "Create workspace",
            Self::Manage => "Save changes",
            Self::Transfer => "Transfer administration",
            Self::Rotate => "Rotate key",
            Self::Disable => "Disable workspace",
        }
    }
    pub fn editing(self) -> bool {
        matches!(self, Self::Create | Self::Manage)
    }
    pub fn confirming(self) -> bool {
        matches!(self, Self::Rotate | Self::Transfer | Self::Disable)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Ticket(u64);

#[derive(Default)]
pub(crate) struct Administration {
    current: Option<String>,
    serial: u64,
    request: Option<Ticket>,
    pub rows: Vec<Workspace>,
    pub dialog: Dialog,
    selected: String,
    secret: Option<IssuedKey>,
    pub name: String,
    pub role: Option<Role>,
    pub verified: bool,
    pub refreshing: bool,
    pub busy: bool,
    pub error: String,
    pub feedback: &'static str,
    pub copied: bool,
    pub unavailable: bool,
    dialog_serial: u64,
}
pub(crate) type Submission = (Ticket, Request);
impl Administration {
    pub fn bind(&mut self, workspace: Option<&str>) -> bool {
        if self.current.as_deref() == workspace {
            return false;
        }
        self.reset();
        self.current = workspace.map(str::to_owned);
        true
    }
    pub fn reset(&mut self) {
        let serial = self.serial.wrapping_add(1);
        let dialog_serial = self.dialog_serial.wrapping_add(1);
        *self = Self {
            serial,
            dialog_serial,
            ..Self::default()
        };
    }
    pub fn has_access(&self) -> bool {
        self.current.is_some() && !self.rows.is_empty()
    }
    pub fn me(&self, id: &str) -> bool {
        self.current.as_deref() == Some(id)
    }
    pub fn protected(&self) -> bool {
        self.selected == "owner" || self.me(&self.selected)
    }
    pub fn selected(&self) -> Option<&Workspace> {
        self.rows.iter().find(|v| v.id == self.selected)
    }
    pub fn key(&self) -> Option<&str> {
        if self.has_access() && self.dialog == Dialog::Key {
            self.secret.as_ref().map(IssuedKey::expose)
        } else {
            None
        }
    }
    pub fn can_edit(&self) -> bool {
        self.has_access() && self.verified && !self.busy
    }
    pub fn can_transfer(&self) -> bool {
        self.can_edit()
            && self
                .selected()
                .is_some_and(|v| v.enabled && !self.me(&v.id))
    }
    fn invalidate(&mut self) {
        let workspace = self.current.take();
        self.reset();
        self.current = workspace;
    }
    fn clear_dialog(&mut self) {
        self.dialog_serial = self.dialog_serial.wrapping_add(1);
        self.dialog = Dialog::Closed;
        self.selected.clear();
        self.name.clear();
        self.role = None;
        self.error.clear();
        self.secret = None;
        self.copied = false;
    }
    pub fn close(&mut self) {
        if self.busy {
            return;
        }
        if self.dialog.confirming() {
            self.dialog = Dialog::Manage;
            self.error.clear();
        } else {
            self.clear_dialog();
        }
    }
    pub fn dialog_serial(&self) -> u64 {
        self.dialog_serial
    }
    pub fn copied(&mut self, serial: u64, ok: bool) {
        if serial != self.dialog_serial || self.key().is_none() {
            return;
        }
        self.copied = ok;
        self.error = if ok {
            String::new()
        } else {
            "Could not copy the key. Select it and copy manually.".into()
        };
    }
    pub fn open(&mut self, id: Option<&str>) {
        if !self.can_edit() || self.dialog != Dialog::Closed {
            return;
        }
        self.clear_dialog();
        self.feedback = "";
        if let Some(id) = id {
            let Some(row) = self.rows.iter().find(|v| v.id == id) else {
                return;
            };
            self.selected = id.to_owned();
            self.name = row.name.clone();
            self.role = Some(row.role);
            self.dialog = Dialog::Manage;
        } else {
            self.dialog = Dialog::Create;
        }
    }
    pub fn choose(&mut self, role: Role) {
        if self.dialog == Dialog::Manage && self.can_transfer() {
            self.role = Some(role);
        }
    }
    pub fn confirm(&mut self, dialog: Dialog) {
        if self.dialog != Dialog::Manage || !self.can_edit() || self.protected() {
            return;
        }
        if dialog == Dialog::Rotate
            || dialog == Dialog::Disable && self.selected().is_some_and(|r| r.enabled)
        {
            self.error.clear();
            self.dialog = dialog;
        }
    }
    pub fn enabled(&self) -> bool {
        if !self.can_edit() {
            return false;
        }
        match self.dialog {
            Dialog::Closed | Dialog::Key => false,
            Dialog::Create => valid_name(&self.name),
            Dialog::Manage => valid_name(&self.name) && self.selected().is_some(),
            Dialog::Transfer => {
                valid_name(&self.name) && self.can_transfer() && self.role == Some(Role::Admin)
            }
            Dialog::Rotate => !self.protected() && self.selected().is_some(),
            Dialog::Disable => !self.protected() && self.selected().is_some_and(|v| v.enabled),
        }
    }
    pub fn save(&mut self) -> Option<Submission> {
        if !self.enabled() {
            return None;
        }
        self.error.clear();
        self.feedback = "";
        let name = self.name.trim().to_owned();
        let id = self.selected.clone();
        let request = match self.dialog {
            Dialog::Create => Request::Create { name },
            Dialog::Manage if self.role != Some(self.selected()?.role) => {
                if self.role == Some(Role::Admin) && self.can_transfer() {
                    self.dialog = Dialog::Transfer;
                }
                return None;
            }
            Dialog::Manage | Dialog::Transfer => Request::Update {
                id,
                name,
                role: self.role?,
            },
            Dialog::Rotate => Request::Rotate { id },
            Dialog::Disable => Request::Disable { id },
            Dialog::Closed | Dialog::Key => return None,
        };
        Some(self.issue(request))
    }
    pub fn read(&mut self) -> Option<Submission> {
        if self.current.is_none() || self.busy || self.refreshing {
            return None;
        }
        Some(self.issue(Request::Read))
    }
    fn issue(&mut self, request: Request) -> Submission {
        self.serial = self.serial.wrapping_add(1);
        let ticket = Ticket(self.serial);
        self.request = Some(ticket);
        self.refreshing = matches!(request, Request::Read);
        self.busy = !self.refreshing;
        (ticket, request)
    }

    /// Ignore stale replies, including old inventories arriving after a write.
    /// A successful write triggers a fresh inventory read by its caller.
    pub fn complete(&mut self, ticket: Ticket, answer: Result<Answer, Failure>) -> bool {
        if self.current.is_none() || self.request != Some(ticket) {
            return false;
        }
        self.request = None;
        let reading = std::mem::take(&mut self.refreshing);
        self.busy = false;
        match answer {
            Ok(Answer::Hidden) => self.invalidate(),
            Err(failure) if failure.access_lost() => self.invalidate(),
            Err(_) if reading => {
                self.verified = false;
                self.unavailable = true;
            }
            Err(failure) => self.error = failure.to_string(),
            Ok(Answer::List(rows)) if reading => {
                if !rows
                    .iter()
                    .any(|v| self.me(&v.id) && v.enabled && v.role == Role::Admin)
                {
                    self.invalidate();
                    return false;
                }
                self.verified = true;
                self.unavailable = false;
                let stale = self
                    .selected()
                    .is_some_and(|old| rows.iter().find(|r| r.id == old.id) != Some(old));
                if stale {
                    self.clear_dialog();
                    self.feedback = "Workspace changed. Review the current settings.";
                }
                self.rows = rows;
            }
            Ok(Answer::Changed { workspace, key }) if !reading => {
                if workspace.role == Role::Admin && !self.me(&workspace.id) {
                    self.invalidate();
                    self.feedback = "Administration transferred. This workspace is now a member.";
                    return false;
                }
                if self.me(&workspace.id) && workspace.role != Role::Admin {
                    self.invalidate();
                    return false;
                }
                self.rows.retain(|r| r.id != workspace.id);
                self.clear_dialog();
                if let Some(issued) = key {
                    self.selected = workspace.id.clone();
                    self.name = workspace.name.clone();
                    self.secret = Some(issued);
                    self.dialog = Dialog::Key;
                } else {
                    self.feedback = "Workspace updated.";
                }
                self.rows.push(workspace);
                self.rows.sort_by_cached_key(|r| r.name.to_lowercase());
                return true;
            }
            _ => self.invalidate(),
        }
        false
    }
}

#[cfg(test)]
mod tests;
