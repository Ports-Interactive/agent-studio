//! WorkflowDraft.svelte: a workflow about to be made, beside the chat that describes it: the graph it
//! starts with, a static one's manual trigger or a dynamic one's orchestrator, until its first message
//! makes it.
use super::header::{header, line, mark, page, title};
use crate::{
    format,
    look::HasLook,
    model::HasModel,
    workflows::{
        begin::runs_on,
        canvas::{Canvas, Shows},
        cards::{Cards, definition_cards, orchestrator_card},
        changes::user,
        live::{Live, account_name, computer_name},
        steps::new_definition,
        words::dotted,
    },
};
use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div, prelude::*, px,
};
use std::rc::Rc;

const NAME: &str = "New workflow";

#[derive(Default)]
pub struct Draft {
    dynamic: bool,
    graph: Rc<Cards>,
    canvas: Option<Entity<Canvas>>,
}

/// Where a new dynamic workflow's orchestrator will run, and on which account.
fn orchestrator(cx: &App) -> String {
    let computer = computer_name(&runs_on(cx).preferred, cx);
    let settings = cx.model().next.read(cx).settings(cx);
    let account = settings.connection_id.and_then(|id| account_name(&id, cx));
    dotted([
        computer.map_or_else(|| "A computer".into(), String::from),
        account.map(String::from).unwrap_or_default(),
    ])
}

impl Draft {
    /// Shows a workflow of this kind, before it is drawn.
    pub fn show(&mut self, dynamic: bool, window: &mut Window, cx: &mut Context<Self>) {
        let graph = match dynamic {
            true => Cards {
                cards: vec![orchestrator_card(orchestrator(cx))],
                links: Vec::new(),
            },
            // It keeps the graph it was given first, whose step has an id of its own.
            false if !self.dynamic && !self.graph.cards.is_empty() => (*self.graph).clone(),
            false => {
                let now = format::iso(cx.model().clock.read(cx).now());
                let definition = new_definition(NAME, user(cx), &now);
                definition_cards(&definition, &[], &Live(cx))
            }
        };
        let known = self.canvas.is_some() && self.dynamic == dynamic;
        if *self.graph != graph {
            self.graph = Rc::new(graph);
        }
        self.dynamic = dynamic;
        let shows = Shows {
            graph: self.graph.clone(),
            editable: false,
            selected: None,
            fit: 0,
        };
        match self.canvas.clone().filter(|_| known) {
            Some(canvas) => canvas.update(cx, |canvas, _| canvas.show(shows)),
            None => self.canvas = Some(Canvas::new(NAME, shows, window, cx)),
        }
    }
}

impl Render for Draft {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let (glyph, kind) = match self.dynamic {
            true => ("target", "Dynamic"),
            false => ("workflow", "Static"),
        };
        // A saved workflow's name is a field: the draft's takes its height, so the graph stays where
        // it is when the workflow is made.
        let name = title(NAME, &look).when(!self.dynamic, |name| {
            name.py(px(3.)).line_height(gpui_kit::relative(1.45))
        });
        let line = line(kind, &look).child(kind).into_any_element();
        let top = header(mark(glyph, &look), name, Some(line), Vec::new(), &look);
        page(NAME, true).child(top.min_h(px(32.))).child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h(px(0.))
                .children(self.canvas.clone()),
        )
    }
}
