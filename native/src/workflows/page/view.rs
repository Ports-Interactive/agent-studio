//! A workflow or a run, by its id (`WorkflowView.svelte`): a workflow's graph to edit, or a run of it in
//! its place until the user goes back, or a run on its own.
use super::{
    Lies,
    editor_view::EditorView,
    header::{Room, chat_tool, header, mark, page, title},
    run_view::RunView,
    trouble::trouble,
};
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{TextStyles, within},
    workflows::flows::{Body, Following},
};
use agent_studio_core::workflows::model::{DocKind, Mode};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, Role, SharedString, Size, StatefulInteractiveElement, Styled,
    Subscription, Window, div, px,
};

/// A run as its page shows it.
struct Run {
    id: SharedString,
    /// It is in the place of the workflow it is a run of.
    back: bool,
    view: Entity<RunView>,
}

pub struct View {
    id: SharedString,
    lies: Lies,
    _following: Following,
    editor: Option<Entity<EditorView>>,
    run: Option<Run>,
    _hears: Subscription,
}

impl View {
    pub fn new(id: &SharedString, cx: &mut Context<Self>) -> Self {
        let flows = cx.model().flows.clone();
        let following = flows.update(cx, |flows, cx| flows.follow(id, cx));
        Self {
            id: id.clone(),
            lies: Lies::default(),
            _following: following,
            editor: None,
            run: None,
            _hears: cx.observe(&flows, |_, _, cx| cx.notify()),
        }
    }

    pub fn id(&self) -> &SharedString {
        &self.id
    }

    pub fn lie(&mut self, lies: Lies, cx: &mut Context<Self>) {
        if self.lies != lies {
            self.lies = lies;
            cx.notify();
        }
    }

    /// Whether it is a workflow or a run, as it was read or as the store lists it.
    fn kind(&self, cx: &App) -> Option<DocKind> {
        let flows = cx.model().flows.read(cx);
        let read = flows.doc(&self.id).and_then(|doc| match doc.body {
            Body::Definition(_) => Some(DocKind::Definition),
            Body::Run(_) => Some(DocKind::Run),
            Body::Unread => None,
        });
        read.or_else(|| flows.summary(&self.id).map(|summary| summary.kind))
    }

    /// The run `id` as it shows, in the place of its workflow where it goes `back` to that.
    fn run(&mut self, id: SharedString, back: bool, cx: &mut Context<Self>) -> Entity<RunView> {
        if let Some(run) = &self.run
            && (&run.id, run.back) == (&id, back)
        {
            return run.view.clone();
        }
        let workflow = back.then(|| self.id.clone());
        let view = cx.new(|cx| RunView::new(&id, workflow, cx));
        self.run = Some(Run {
            id,
            back,
            view: view.clone(),
        });
        view
    }

    /// What stands while there is nothing to show of it: it is read, or it is gone.
    fn nothing(&self, size: Size<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let room = Room::of(size.width, self.lies.open, &look);
        let flows = cx.model().flows.read(cx);
        let summary = flows.summary(&self.id);
        let is_run = self.kind(cx) == Some(DocKind::Run);
        let name = match summary {
            Some(summary) => summary.title.clone(),
            None if self.kind(cx) == Some(DocKind::Definition) => "Workflow".into(),
            None => "Run".into(),
        };
        let opens = summary.is_some() || flows.is_loading();
        let words = match opens {
            true => "Opening…",
            false => "This workflow is no longer saved.",
        };
        let glyph =
            match summary.is_some_and(|summary| is_run && summary.mode == Some(Mode::Dynamic)) {
                true => "target",
                false => "workflow",
            };
        let chat = chat_tool(&self.id, self.lies, &room);
        let said = flows.trouble().cloned();
        page(name.clone(), self.lies.open)
            .child(header(
                mark(glyph, &look),
                title(name, &look),
                None,
                chat.into_iter().collect(),
                &look,
            ))
            .children(said.map(|said| trouble(said, cx)))
            .child(
                div()
                    .id("workflow-status")
                    .role(Role::Status)
                    .aria_label(words)
                    .px(px(24.))
                    .py(px(20.))
                    .text_color(look.text_muted)
                    .lined(look.text_sm, look.leading_normal, &look)
                    .child(words),
            )
            .into_any_element()
    }
}

impl Render for View {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (read, shown) = {
            let flows = cx.model().flows.read(cx);
            let read = flows.doc(&self.id);
            let read = read.is_some_and(|doc| !matches!(doc.body, Body::Unread));
            (read, flows.runs.get(&self.id).cloned())
        };
        let lies = self.lies;
        // What is typed may not read as a workflow yet, as a step's key that is no key: it is edited on.
        let edits = self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.read(cx).edits(cx));
        match self.kind(cx) {
            Some(DocKind::Definition) if shown.is_some() => {
                let run = self.run(shown.unwrap_or_default(), true, cx);
                run.update(cx, |run, cx| run.lie(lies, cx));
                run.into_any_element()
            }
            Some(DocKind::Definition) if read || edits => {
                self.run = None;
                let id = self.id.clone();
                let editor = self
                    .editor
                    .get_or_insert_with(|| cx.new(|cx| EditorView::new(&id, cx)))
                    .clone();
                editor.update(cx, |editor, cx| editor.lie(lies, cx));
                editor.into_any_element()
            }
            Some(DocKind::Run) if read => {
                let run = self.run(self.id.clone(), false, cx);
                run.update(cx, |run, cx| run.lie(lies, cx));
                run.into_any_element()
            }
            _ => {
                let this = cx.entity();
                let nothing =
                    within(move |size, _, cx| this.update(cx, |view, cx| view.nothing(size, cx)));
                nothing.into_any_element()
            }
        }
    }
}
