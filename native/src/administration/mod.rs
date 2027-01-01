//! The private workspaces of a relay (WorkspaceAdministration.svelte):
//! its one administrator adds a workspace for each person, names it, hands the administration over,
//! replaces its key and closes it. What the relay said holds for the connection it was asked over
//! alone: another one, or an answer that this workspace is no administrator's, forgets all of it.
mod card;
mod dialogs;
mod relay;
#[cfg(test)]
mod tests;

use crate::{
    format, kit,
    model::{Awaited, HasModel, Place},
    settings::shows,
    usage::while_shown,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, SharedString, Task, Window, base::input::InputState,
};
use relay::{Access, Change, Changed, Failure, Role, Workspace};
use std::time::Duration;

/// The page of Settings it stands on.
const PAGE: &str = "data";
/// How often the relay is asked again while that shows.
const EVERY: Duration = Duration::from_secs(15);
/// The dialog's name among what lies over the window.
const NAME: &str = "workspace-administration";
/// The workspace a relay begins with, whose key its own configuration holds.
const OWNER: &str = "owner";

/// The card of the relay's private workspaces for the settings page, which holds it and shows it only where it `shows`:
/// this computer's workspace is its administrator's. A new key is forgotten as the dialog that shows it closes.
pub fn card(window: &mut Window, cx: &mut App) -> Entity<Administration> {
    cx.new(|cx| Administration::new(window, cx))
}

/// Where the administrator is in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Create,
    Manage,
    Transfer,
    Rotate,
    Disable,
    /// A new key, which is shown this once.
    Key,
}

/// A key as the relay made it: held here alone, for as long as it shows.
struct Issued {
    workspace: SharedString,
    key: SharedString,
}

pub struct Administration {
    access: Option<Access>,
    /// What the page waits for before it shows.
    first: Option<Awaited>,
    /// The relay confirmed the access with its last answer.
    verified: bool,
    refreshing: bool,
    /// Why the access is not confirmed.
    warning: Option<SharedString>,
    feedback: Option<SharedString>,
    step: Option<Step>,
    selected: SharedString,
    role: Role,
    name: Option<Entity<InputState>>,
    /// The name the field begins with once it is made or shown again.
    begins: Option<SharedString>,
    issued: Option<Issued>,
    copied: bool,
    busy: bool,
    error: Option<SharedString>,
    /// Counts how often everything was forgotten, and the answers that hold: one asked for before
    /// either changed says nothing.
    lifetime: u64,
    revision: u64,
    session: u64,
    paired: bool,
    _refreshes: Task<()>,
}

impl Administration {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe(&model.link, |this, link, cx| {
            let (session, paired) = (link.read(cx).session(), link.read(cx).is_paired());
            if (session, paired) != (this.session, this.paired) {
                (this.session, this.paired) = (session, paired);
                this.forget(cx);
                // As its page shows again it is asked anew by itself.
                if shows(PAGE, cx) {
                    this.refresh(cx);
                }
            }
        })
        .detach();
        cx.observe(&model.nav, |this, nav, cx| {
            if *nav.read(cx).place() != Place::Settings && this.step.is_some() {
                this.leave(cx);
            }
        })
        .detach();
        let refreshes = while_shown(|cx| shows(PAGE, cx), EVERY, Self::refresh, window, cx);
        let link = model.link.read(cx);
        let mut this = Self {
            access: None,
            first: None,
            verified: false,
            refreshing: false,
            warning: None,
            feedback: None,
            step: None,
            selected: SharedString::default(),
            role: Role::Member,
            name: None,
            begins: None,
            issued: None,
            copied: false,
            busy: false,
            error: None,
            lifetime: 0,
            revision: 0,
            session: link.session(),
            paired: link.is_paired(),
            _refreshes: refreshes,
        };
        this.refresh(cx);
        if this.refreshing {
            this.first = Some(model.nav.update(cx, |nav, _| nav.awaits_first()));
        }
        this
    }

    fn is_admin(&self) -> bool {
        let access = self.access.as_ref();
        access.is_some_and(|access| access.role == Role::Admin)
    }

    /// Whether there is anything to show.
    pub fn shows(&self) -> bool {
        self.paired && (self.is_admin() || self.feedback.is_some())
    }

    fn workspaces(&self) -> &[Workspace] {
        let access = self.access.as_ref();
        let workspaces = access.and_then(|access| access.workspaces.as_deref());
        workspaces.unwrap_or_default()
    }

    fn own(&self) -> &str {
        let access = self.access.as_ref();
        access.map_or("", |access| &access.workspace_id)
    }

    fn chosen(&self) -> Option<&Workspace> {
        let mut workspaces = self.workspaces().iter();
        workspaces.find(|workspace| workspace.id == self.selected)
    }

    /// Whether the chosen workspace keeps its key: the relay's own, or this computer's.
    fn keeps_its_key(&self) -> bool {
        self.selected == OWNER || self.selected == self.own()
    }

    /// Whether something can be changed now.
    fn can_change(&self) -> bool {
        self.is_admin() && self.verified && !self.busy
    }

    /// Closes the dialog, and lets go of what it held.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.step = None;
        self.selected = SharedString::default();
        self.role = Role::Member;
        self.begins = None;
        self.name = None;
        self.issued = None;
        self.copied = false;
        self.error = None;
        let nav = cx.model().nav.clone();
        // Not while the window is changing what lies over it.
        cx.defer(move |cx| nav.update(cx, |nav, cx| nav.close(NAME, cx)));
        cx.notify();
    }

    /// Forgets all the relay said, as when this workspace is no administrator's any more.
    fn forget(&mut self, cx: &mut Context<Self>) {
        self.lifetime += 1;
        self.revision += 1;
        self.access = None;
        self.verified = false;
        self.warning = None;
        self.refreshing = false;
        self.busy = false;
        self.feedback = None;
        self.leave(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.paired || self.refreshing {
            return;
        }
        self.refreshing = true;
        self.revision += 1;
        let asked = (self.lifetime, self.revision);
        let access = relay::access(&cx.model().client);
        cx.spawn(async move |this, cx| {
            let access = access.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(first) = this.first.take() {
                    let nav = cx.model().nav.clone();
                    nav.update(cx, |nav, cx| nav.arrived(first, cx));
                }
                if asked == (this.lifetime, this.revision) {
                    this.refreshing = false;
                    this.take(access, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn take(&mut self, access: Result<Option<Access>, Failure>, cx: &mut Context<Self>) {
        match access {
            Ok(Some(access)) if access.role == Role::Admin && access.workspaces.is_some() => {
                self.access = Some(access);
                self.verified = true;
                self.warning = None;
                if !self.selected.is_empty() && self.chosen().is_none() {
                    self.leave(cx);
                }
            }
            Ok(_) | Err(Failure::Denied) => self.forget(cx),
            Err(Failure::Said(_)) => {
                self.verified = false;
                let why = "Could not verify administrator access. Refresh before making changes.";
                self.warning = Some(why.into());
            }
        }
        cx.notify();
    }

    /// Opens the dialog at `step`, of the workspace `of` or of a new one.
    fn begin(
        &mut self,
        step: Step,
        of: Option<&Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_change() {
            return;
        }
        self.feedback = None;
        self.error = None;
        self.name = None;
        self.issued = None;
        self.copied = false;
        self.selected = of.map(|of| of.id.clone()).unwrap_or_default();
        self.role = of.map(|of| of.role).unwrap_or_default();
        self.begins = Some(of.map(|of| of.name.clone()).unwrap_or_default());
        self.step = Some(step);
        let of = cx.entity();
        let dialog = cx.new(|cx| dialogs::Dialogs::new(of, cx));
        kit::open_dialog(NAME, dialog, window, cx);
        cx.notify();
    }

    /// Goes to another step of the same workspace.
    fn go(&mut self, step: Step, cx: &mut Context<Self>) {
        self.error = None;
        self.step = Some(step);
        cx.notify();
    }

    fn written(&self, cx: &App) -> SharedString {
        let name = self.name.as_ref().map(|name| name.read(cx).value());
        name.unwrap_or_default().trim().to_owned().into()
    }

    /// Does what the form says, once a change of administrator was confirmed.
    fn save(&mut self, cx: &mut Context<Self>) {
        let name = self.written(cx);
        if name.is_empty() || !self.can_change() {
            return;
        }
        let was = self.chosen().map(|workspace| workspace.role);
        match self.step {
            Some(Step::Create) => self.change(Change::Create(name), cx),
            Some(Step::Manage) if was.is_some_and(|was| was != self.role) => {
                self.go(Step::Transfer, cx);
            }
            Some(Step::Manage | Step::Transfer) if was.is_some() => {
                let (id, role) = (self.selected.clone(), self.role);
                self.change(Change::Update { id, name, role }, cx);
            }
            _ => {}
        }
    }

    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        if !self.can_change() {
            return;
        }
        // An answer of how things were before says nothing any more.
        self.revision += 1;
        self.refreshing = false;
        self.busy = true;
        self.error = None;
        self.feedback = None;
        let lifetime = self.lifetime;
        let changed = relay::change(&cx.model().client, &change);
        cx.spawn(async move |this, cx| {
            let changed = changed.await;
            let _ = this.update(cx, |this, cx| {
                if lifetime == this.lifetime {
                    this.busy = false;
                    this.changed(changed, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn changed(&mut self, changed: Result<Option<Changed>, Failure>, cx: &mut Context<Self>) {
        let (workspace, key) = match changed {
            Ok(Some(Changed {
                workspace: Some(workspace),
                token,
            })) => (workspace, token),
            Ok(_) => {
                let why = "The server did not confirm this workspace change.";
                self.error = Some(why.into());
                return cx.notify();
            }
            Err(Failure::Denied) => return self.forget(cx),
            Err(Failure::Said(why)) => {
                self.error = Some(why);
                return cx.notify();
            }
        };
        let own = workspace.id == self.own();
        if let Some(workspaces) = self.access.as_mut().and_then(|it| it.workspaces.as_mut()) {
            workspaces.retain(|known| known.id != workspace.id);
            workspaces.push(workspace.clone());
            workspaces.sort_by_cached_key(|known| format::name_order(&known.name));
        }
        match (workspace.role, own) {
            (Role::Admin, false) => {
                self.forget(cx);
                let says = "Administration transferred. This workspace is now a member.";
                self.feedback = Some(says.into());
                return cx.notify();
            }
            (Role::Member, true) => return self.forget(cx),
            _ => {}
        }
        match key {
            Some(key) => {
                self.issued = Some(Issued {
                    workspace: workspace.name.clone(),
                    key,
                });
                self.selected = workspace.id;
                self.copied = false;
                self.go(Step::Key, cx);
            }
            None => {
                self.leave(cx);
                kit::tell("Saved.", cx);
            }
        }
        self.refresh(cx);
    }
}
