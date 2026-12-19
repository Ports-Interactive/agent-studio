//! GPUI branch choice, worktree management and multi-run comparisons.
//! The window hosts a single entity for the dialogs and places the composer's
//! controls and the comparison columns in their own layout slots.
mod comparison;
mod composer;
mod dialog;
mod metrics;
mod probe;
pub use comparison::ComparisonView;
pub use composer::RunLabel;
pub use studio_repositories::{self as model, Event as RepositoryEvent, Scope, Start};

use crate::{
    appearance::*,
    controls::{self, ButtonKind, command, glyph_button, text_button},
};
use gpui_kit::{component::tooltip::Tooltip, prelude::FluentBuilder as _, *};
use serde_json::Value;
use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc, time::Duration};
use studio_domain::{Chat, Fleet, Meta, Properties, Settings};
use studio_repositories::{
    Action as Decision, ChatWorktree, Comparison, Controller, DialogKind, Plan, Repository, Runs,
    Ticket,
};

impl EventEmitter<RepositoryEvent> for Repositories {}

pub struct Repositories {
    controller: Controller,
    scope: Option<Scope>,
    picker: Entity<controls::Picker>,
    compact_size: Option<Size<Pixels>>,
    showing: Option<Arc<Repository>>,
    trigger: Rc<Cell<(bool, bool)>>,
    notes: composer::Notes,
    labels: HashMap<composer::LabelKey, RunLabel>,
    modal_focus: FocusHandle,
    restore: Option<FocusHandle>,
    pending_focus: bool,
    dialog: bool,
    overlay: bool,
    grid: comparison::Grid,
    marks: probe::Marks,
}

impl Repositories {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let trigger = Rc::new(Cell::new((false, false)));
        let notes = composer::Notes::default();
        let picker = composer::picker(trigger.clone(), notes.clone(), w, cx);
        Self {
            controller: Controller::default(),
            scope: None,
            picker,
            compact_size: None,
            showing: None,
            trigger,
            notes,
            labels: HashMap::new(),
            modal_focus: cx.focus_handle(),
            restore: None,
            pending_focus: false,
            dialog: false,
            overlay: false,
            grid: comparison::Grid::default(),
            marks: probe::Marks::default(),
        }
    }

    pub fn scope(&self) -> Option<&Scope> {
        self.scope.as_ref()
    }

    pub fn configure(&mut self, scope: Option<Scope>, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        let before = self.scope.as_ref().and_then(Scope::start_folder);
        let after = scope.as_ref().and_then(Scope::start_folder);
        let changed = before != after;
        if changed || self.scope.as_ref().map(|s| &s.draft) != scope.as_ref().map(|s| &s.draft) {
            self.picker.update(cx, |p, cx| p.dismiss(cx));
        }
        self.scope = scope;
        if changed {
            self.refresh(cx);
        } else {
            self.drain(cx);
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = self.scope.as_ref().and_then(Scope::start_folder) {
            self.controller.refresh(folder);
        }
        self.drain(cx);
    }

    pub fn prepare(&mut self, start: Start, cx: &mut Context<Self>) -> model::Result<()> {
        self.controller.prepare(start)?;
        self.drain(cx);
        Ok(())
    }

    pub fn preparing(&self, draft: &str) -> Option<&Start> {
        self.controller.preparing(draft)
    }

    pub fn unbound(&mut self, plan: &Plan, cx: &mut Context<Self>) {
        self.controller.unbound(plan);
        self.drain(cx);
    }

    pub fn cancel(&mut self, draft: &str, cx: &mut Context<Self>) -> bool {
        let active = self.controller.cancel(draft);
        if active {
            self.drain(cx)
        }
        active
    }

    pub fn inspect<'a>(
        &mut self,
        chat: &Chat,
        all: impl IntoIterator<Item = &'a Chat>,
        delete: bool,
        cx: &mut Context<Self>,
    ) -> model::Result<bool> {
        let shown = self.controller.inspect(chat, all, delete)?;
        if shown {
            self.drain(cx);
        }
        Ok(shown)
    }

    pub fn drop_deleted<'a>(
        &mut self,
        chat: &Chat,
        remaining: impl IntoIterator<Item = &'a Chat>,
        fleet: &Fleet,
        installation: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.controller
            .drop_deleted(chat, remaining, fleet, installation);
        self.drain(cx);
    }

    pub fn forget_comparison(
        &mut self,
        comparison: &Comparison,
        fleet: &Fleet,
        installation: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.controller
            .forget_comparison(comparison, fleet, installation);
        self.drain(cx);
    }

    pub fn complete(
        &mut self,
        ticket: Ticket,
        answer: model::Result<Value>,
        cx: &mut Context<Self>,
    ) -> bool {
        let accepted = self.controller.complete(ticket, answer);
        if accepted {
            self.drain(cx)
        }
        accepted
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.controller.clear();
        self.scope = None;
        self.labels.clear();
        self.grid = comparison::Grid::default();
        self.picker.update(cx, |p, cx| p.dismiss(cx));
        self.restore = None;
        self.drain(cx);
    }

    pub fn dialog_visible(&self) -> bool {
        self.controller.dialog().is_some()
    }
    /// The workspace revalidates this identity after releasing parked
    /// processes and before permitting a disk operation.
    pub fn current_dialog(&self) -> Option<&model::DialogKind> {
        self.controller.dialog().map(|dialog| &dialog.kind)
    }
    pub fn overlay_visible(&self) -> bool {
        self.overlay
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if self.dialog_visible() {
            if self.controller.dismiss() {
                self.drain(cx)
            }
            return true;
        }
        if self.picker.read(cx).is_open() {
            self.picker.update(cx, |p, cx| p.dismiss(cx));
            self.overlay_changed(cx);
            return true;
        }
        false
    }

    fn overlay_changed(&mut self, cx: &mut Context<Self>) {
        let visible = self.dialog_visible() || self.picker.read(cx).is_open();
        if self.overlay != visible {
            self.overlay = visible;
            cx.emit(RepositoryEvent::Overlay(visible));
            cx.notify();
        }
    }

    fn drain(&mut self, cx: &mut Context<Self>) {
        for event in self.controller.drain() {
            cx.emit(event);
        }
        self.sync_picker(cx);
        let visible = self.dialog_visible();
        if self.dialog != visible {
            self.pending_focus = true;
            self.dialog = visible;
        }
        self.overlay_changed(cx);
        cx.notify();
    }
}

impl Render for Repositories {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.pending_focus) {
            if self.dialog {
                self.restore = w.focused(cx);
                self.modal_focus.focus(w, cx);
            } else if let Some(handle) = self.restore.take() {
                handle.focus(w, cx);
            }
        }
        div().absolute().w_0().h_0().children(self.modal(w, cx))
    }
}

// Lucide 1.43 geometry, same license and stroke as assets/icons.
fn glyph(path: &'static [u8], size: f32, color: u32) -> Svg {
    svg()
        .data(path)
        .size(control_px(size))
        .flex_none()
        .text_color(rgb(color))
}

fn worktree_glyph(size: f32, color: u32) -> Svg {
    glyph(include_bytes!("icons/folder-git-2.svg"), size, color)
}

fn compare_glyph(size: f32, color: u32) -> Svg {
    glyph(include_bytes!("icons/columns-3.svg"), size, color)
}

fn disabled(d: Stateful<Div>) -> Stateful<Div> {
    d.tab_stop(false)
        .cursor_default()
        .opacity(0.45)
        .aria_description("Unavailable")
}
