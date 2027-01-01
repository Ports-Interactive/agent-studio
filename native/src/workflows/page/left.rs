//! What the window keeps of the workflows and runs its reader went from: what is chosen and open, how far the panel is
//! scrolled, what can be undone, and what is written and not saved yet. It is data, which follows and reads nothing. The
//! page itself goes with the place it is of, and a workflow that was deleted takes what was kept of it along, but for what
//! was written of it and is saved nowhere. Where a graph stood its canvas remembers by itself (`graph/canvas.rs`).
use super::{Page, Shows, editor};
use crate::{
    chat::ChatPage,
    model::{HasModel, Place as At},
    workflows::{beside, graph::Cards},
};
use gpui_kit::{App, AppContext as _, Entity, SharedString};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// What stays of one.
#[derive(Default)]
pub(super) struct Kept {
    pub editor: Option<editor::Kept>,
    pub side: Option<beside::Kept>,
}

impl Kept {
    /// Whether it holds what was written and the store has yet to take.
    fn is_unsaved(&self) -> bool {
        let unsaved = self.editor.as_ref().and_then(editor::Kept::unsaved);
        unsaved.is_some()
    }
}

/// What stays of all of them, which the pages share.
#[derive(Clone, Default)]
pub(super) struct Behind(Rc<RefCell<HashMap<SharedString, Kept>>>);

impl Behind {
    /// What was left of `id`, unless that was deleted since and nothing of it is unsaved.
    pub fn take(&self, id: &str, cx: &App) -> Kept {
        self.prune(cx);
        self.0.borrow_mut().remove(id).unwrap_or_default()
    }

    /// Lets go of what is of workflows and runs that are no more.
    fn prune(&self, cx: &App) {
        let flows = cx.model().flows.read(cx);
        // Until then the store has yet to list some.
        if flows.settled() {
            let mut kept = self.0.borrow_mut();
            kept.retain(|id, own| flows.summary(id).is_some() || own.is_unsaved());
        }
    }

    pub fn keep(&self, id: SharedString, kept: Kept, cx: &mut App) {
        let unsaved = kept.editor.as_ref().and_then(editor::Kept::unsaved);
        let unsaved = unsaved.cloned();
        self.0.borrow_mut().insert(id.clone(), kept);
        self.prune(cx);
        // What was written is saved as its reader goes, and stays here until the store has it.
        let Some(unsaved) = unsaved else {
            return;
        };
        let flows = cx.model().flows.clone();
        let (revision, base, body) = unsaved.sends();
        let saved = flows.update(cx, |flows, cx| {
            flows.save_draft(&id, revision, base, body, cx)
        });
        let kept = self.0.clone();
        cx.spawn(async move |_| {
            if saved.await.is_ok()
                && let Some(kept) = kept.borrow_mut().get_mut(&id)
                && let Some(editor) = &mut kept.editor
            {
                editor.saved(&unsaved);
            }
        })
        .detach();
    }
}

/// The graph a workflow that is about to be made starts with, and whether it is one that sets its own steps.
pub(super) type Draft = Rc<RefCell<Option<(bool, Rc<Cards>)>>>;

/// The page that shows, with the one that is gone to while that still stands, and what was left behind.
#[derive(Default)]
pub struct Left {
    /// Each by the workflow or the run it is of: one that is about to be made has no id yet.
    pages: Vec<(Option<SharedString>, Entity<Page>)>,
    behind: Behind,
    /// The graph a workflow about to be made starts with.
    draft: Draft,
}

impl Left {
    fn at(&mut self, shows: &Shows) -> Option<usize> {
        let id = shows.id();
        let of =
            |id: Option<&SharedString>| self.pages.iter().position(|(own, _)| own.as_ref() == id);
        if let Some(at) = of(id) {
            return Some(at);
        }
        // One goes on in the page it was asked for in, as its chat makes it.
        let at = of(None).filter(|_| matches!(shows, Shows::Workflow { chat: true, .. }))?;
        self.pages[at].0 = id.cloned();
        Some(at)
    }

    pub(super) fn page(
        &mut self,
        chat: &Entity<ChatPage>,
        shows: &Shows,
        cx: &mut App,
    ) -> Entity<Page> {
        if let Some(at) = self.at(shows) {
            return self.pages[at].1.clone();
        }
        let page = cx.new(|_| Page {
            chat: chat.clone(),
            shows: shows.clone(),
            behind: self.behind.clone(),
            flow: None,
            canvas: None,
            seen: None,
            draft: self.draft.clone(),
            blank: None,
        });
        self.pages.push((shows.id().cloned(), page.clone()));
        page
    }

    /// Lets go of every page but that of `place`, which shows from now on.
    pub fn rests(&mut self, place: &At, cx: &mut App) {
        let shown = Shows::of(place, cx).and_then(|shows| self.at(&shows));
        let mut at = 0;
        let goes = self.pages.extract_if(.., |_| {
            at += 1;
            Some(at - 1) != shown
        });
        let goes: Vec<_> = goes.collect();
        for (_, page) in goes {
            page.update(cx, |page, cx| page.leaves(cx));
        }
    }
}
