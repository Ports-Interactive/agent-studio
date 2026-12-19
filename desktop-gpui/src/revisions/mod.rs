//! History dialogs shared by the desktop and viewer. The window routes host
//! requests, applies transcript revisions and owns durable save confirmation.
mod imports;
mod modal;
mod probe;

use crate::{
    appearance::*,
    controls::{self, ButtonKind, Choice, Picked, Picker, command, glyph_button, text_button},
};
use gpui_kit::{
    component::{
        Sizable as _, Size as ControlSize,
        input::{Input, InputEvent, InputState},
        tooltip::Tooltip,
    },
    prelude::FluentBuilder as _,
    *,
};
use serde_json::Value;
use std::rc::Rc;
use studio_domain::Fleet;
use studio_revisions::{
    Catalog, FileAction, FileDialog, FileTarget, Job, Listing, Prompt, Result, Source,
};

pub enum RevisionEvent {
    Read(u64),
    List(u64, Source),
    Import(u64, Job),
    Open(String),
    Rewind(u64, String, String),
    Files(u64, FileTarget, FileAction),
}

struct Import {
    fleet: Fleet,
    can_device: bool,
    device: bool,
    catalog: Catalog,
    scroll: ListState,
    day: Rc<dyn Fn(u64) -> String>,
}
struct Rewind {
    chat: String,
    selected: String,
    options: Vec<Prompt>,
    busy: bool,
    error: Option<String>,
}

enum Dialog {
    Imports(Box<Import>),
    Rewind(Rewind),
    Files(Box<FileDialog>),
}
impl Dialog {
    fn title(&self) -> &'static str {
        match self {
            Self::Imports(_) => "Import chats",
            Self::Rewind(_) => "Rewind conversation",
            Self::Files(_) => "Undo file edits",
        }
    }
    fn can_close(&self) -> bool {
        match self {
            Self::Imports(d) => !d.catalog.busy(),
            Self::Rewind(d) => !d.busy,
            Self::Files(d) => d.can_close(),
        }
    }
}

pub struct Revisions {
    dialog: Option<Dialog>,
    epoch: u64,
    picker: Entity<Picker>,
    account: Entity<Picker>,
    search: Entity<InputState>,
    paths: ListState,
    focus: FocusHandle,
    restore: Option<FocusHandle>,
    pending_focus: bool,
    marks: probe::Marks,
}
impl EventEmitter<RevisionEvent> for Revisions {}

impl Revisions {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| {
            Picker::new("Rewind to message", w, cx)
                .field(true)
                .searchable(true)
                .heading("Find a message")
                .width(480.)
        });
        let account = cx.new(|cx| {
            Picker::new("Account", w, cx)
                .render_leading(|choice| match &choice.mark {
                    Some(provider) => provider_mark(provider, None, 20.).into_any_element(),
                    None => div().into_any_element(),
                })
                .field(true)
                .width(350.)
        });
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("Search chats"));
        cx.subscribe(&picker, |s, _, e: &Picked, cx| {
            if let Some(Dialog::Rewind(d)) = &mut s.dialog
                && !d.busy
                && d.options.iter().any(|p| p.id == e.id.as_ref())
            {
                d.selected = e.id.to_string();
                d.error = None;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&account, |s, _, e: &Picked, cx| {
            if let Some(Dialog::Imports(d)) = &mut s.dialog {
                d.catalog.filter(e.id.as_ref());
                d.scroll.reset(d.catalog.visible().len());
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&search, |s, q, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change)
                && let Some(Dialog::Imports(d)) = &mut s.dialog
            {
                d.catalog.search(q.read(cx).text().to_string());
                d.scroll.reset(d.catalog.visible().len());
                cx.notify();
            }
        })
        .detach();
        Self {
            dialog: None,
            epoch: 0,
            picker,
            account,
            search,
            paths: ListState::new(0, ListAlignment::Top, px(160.)),
            focus: cx.focus_handle(),
            restore: None,
            pending_focus: false,
            marks: Default::default(),
        }
    }
    pub fn visible(&self) -> bool {
        self.dialog.is_some()
    }
    pub fn accepts(&self, epoch: u64) -> bool {
        self.visible() && self.epoch == epoch
    }
    fn show(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        self.epoch = self.epoch.wrapping_add(1);
        self.pending_focus = true;
        self.dialog = Some(dialog);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.pending_focus = true;
        for entity in [&self.picker, &self.account] {
            entity.update(cx, |p, cx| {
                p.dismiss(cx);
                p.set_options(vec![], "", cx);
            });
        }
        cx.notify();
    }

    /// Consume Escape once for the popup before the dialog.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.visible() {
            return false;
        }
        for entity in [&self.picker, &self.account] {
            if entity.read(cx).is_open() {
                entity.update(cx, |p, cx| p.dismiss(cx));
                return true;
            }
        }
        if self.dialog.as_ref().is_some_and(Dialog::can_close) {
            self.close(cx);
        }
        true
    }
    pub fn rewind(&mut self, chat: String, options: Vec<Prompt>, cx: &mut Context<Self>) {
        if self.visible() {
            return;
        }
        let selected = options.last().map(|p| p.id.clone()).unwrap_or_default();
        self.picker.update(cx, |p, cx| {
            p.set_options(
                options
                    .iter()
                    .map(|entry| Choice::new(entry.id.clone(), entry.title.clone()))
                    .collect(),
                &selected,
                cx,
            );
            p.set_disabled(options.is_empty(), cx);
        });
        self.show(
            Dialog::Rewind(Rewind {
                chat,
                selected,
                options,
                busy: false,
                error: None,
            }),
            cx,
        );
    }
    pub fn rewind_result(&mut self, epoch: u64, result: Result<()>, cx: &mut Context<Self>) {
        if self.epoch != epoch {
            return;
        }
        let Some(Dialog::Rewind(d)) = &mut self.dialog else {
            return;
        };
        if !d.busy {
            return;
        }
        if let Err(error) = result {
            d.error = Some(error);
            d.busy = false;
            self.picker.update(cx, |p, cx| p.set_disabled(false, cx));
            cx.notify();
        } else {
            self.close(cx);
        }
    }
    pub fn files(&mut self, target: FileTarget, cx: &mut Context<Self>) {
        if self.visible() {
            return;
        }
        self.paths.reset(0);
        self.show(Dialog::Files(Box::new(FileDialog::new(target.clone()))), cx);
        cx.emit(RevisionEvent::Files(self.epoch, target, FileAction::Check));
    }
    pub fn pending_files(&self, epoch: u64, target: &FileTarget, action: FileAction) -> bool {
        self.epoch == epoch
            && matches!(self.dialog.as_ref(),Some(Dialog::Files(d)) if d.target==*target && d.pending==Some(action))
    }
    pub fn file_result(
        &mut self,
        epoch: u64,
        target: &FileTarget,
        action: FileAction,
        result: Result<Value>,
        cx: &mut Context<Self>,
    ) {
        if !self.pending_files(epoch, target, action) {
            return;
        }
        let Some(Dialog::Files(d)) = &mut self.dialog else {
            return;
        };
        match action {
            FileAction::Save => match result.and_then(|_| d.saved()) {
                Ok(()) => self.close(cx),
                Err(error) => d.failed(error),
            },
            _ => match result.and_then(|value| d.preview(value)) {
                Ok(undone) => {
                    self.paths.reset(d.files.len());
                    if undone {
                        cx.emit(RevisionEvent::Files(
                            epoch,
                            target.clone(),
                            FileAction::Save,
                        ));
                    }
                }
                Err(error) => d.failed(error),
            },
        }
        cx.notify();
    }
    fn confirm(&mut self, cx: &mut Context<Self>) {
        match &mut self.dialog {
            Some(Dialog::Rewind(d)) if !d.busy && !d.selected.is_empty() => {
                d.busy = true;
                d.error = None;
                self.picker.update(cx, |p, cx| p.set_disabled(true, cx));
                cx.emit(RevisionEvent::Rewind(
                    self.epoch,
                    d.chat.clone(),
                    d.selected.clone(),
                ));
            }
            Some(Dialog::Files(d)) => {
                if let Some(action) = d.begin() {
                    cx.emit(RevisionEvent::Files(self.epoch, d.target.clone(), action));
                }
            }
            Some(Dialog::Imports(d)) => {
                if let Some(job) = d.catalog.start() {
                    cx.emit(RevisionEvent::Import(self.epoch, job));
                }
            }
            _ => return,
        }
        cx.notify();
    }
    #[cfg(not(target_family = "wasm"))]
    pub fn device(&self) -> bool {
        matches!(&self.dialog,Some(Dialog::Imports(d)) if d.device && d.can_device)
    }

    pub fn imports(
        &mut self,
        fleet: Fleet,
        can_device: bool,
        day: impl Fn(u64) -> String + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.visible() {
            return;
        }
        self.search
            .update(cx, |s, cx| s.set_value(String::new(), w, cx));
        self.show(
            Dialog::Imports(Box::new(Import {
                fleet,
                can_device,
                device: false,
                catalog: Default::default(),
                scroll: ListState::new(0, ListAlignment::Top, px(200.)),
                day: Rc::new(day),
            })),
            cx,
        );
        self.reload(cx);
    }
    fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Imports(d)) = &mut self.dialog else {
            return;
        };
        if d.catalog.begin_read() {
            self.epoch = self.epoch.wrapping_add(1);
            d.scroll.reset(0);
            self.sync_accounts(cx);
            cx.emit(RevisionEvent::Read(self.epoch));
            cx.notify();
        }
    }

    pub fn sources(&mut self, epoch: u64, result: Result<Vec<Source>>, cx: &mut Context<Self>) {
        if self.epoch != epoch {
            return;
        }
        let Some(Dialog::Imports(d)) = &mut self.dialog else {
            return;
        };
        for source in d.catalog.sources(result) {
            cx.emit(RevisionEvent::List(epoch, source));
        }
        self.sync_accounts(cx);
        cx.notify();
    }

    pub fn listed(
        &mut self,
        epoch: u64,
        source: &Source,
        result: Result<Listing>,
        cx: &mut Context<Self>,
    ) {
        if self.epoch != epoch {
            return;
        }
        let Some(Dialog::Imports(d)) = &mut self.dialog else {
            return;
        };
        if d.catalog.listed(source, result, &d.fleet) {
            d.scroll.reset(d.catalog.visible().len());
            self.sync_accounts(cx);
            cx.notify();
        }
    }

    pub fn imported(
        &mut self,
        epoch: u64,
        job: &Job,
        result: Result<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.epoch != epoch {
            return;
        }
        let Some(Dialog::Imports(d)) = &mut self.dialog else {
            return;
        };
        let next = d.catalog.finished(job, result);
        if d.scroll.item_count() != d.catalog.visible().len() {
            d.scroll.reset(d.catalog.visible().len());
        }
        if let Some(next) = next {
            cx.emit(RevisionEvent::Import(epoch, next));
        } else {
            self.sync_accounts(cx);
        }
        cx.notify();
    }
}

fn disabled(d: Stateful<Div>) -> Stateful<Div> {
    d.tab_stop(false)
        .cursor_default()
        .opacity(0.45)
        .aria_description("Unavailable")
}
