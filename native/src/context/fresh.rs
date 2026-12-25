//! What the agent of a new chat will be given: it has no side panel until it begins, so its lists open
//! in a dialog.
use super::{List, Reads, lists};
use crate::{
    kit::{dialog, shut_dialog},
    model::HasModel,
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, Window};

const NAME: &str = "model-context";

struct Fresh {
    reads: Entity<Reads>,
    list: Option<List>,
}

/// Shows them, where it is known whose agent the next message goes to.
pub fn show(cx: &mut App) {
    let Some(reads) = Reads::new(cx) else {
        return;
    };
    let view = cx.new(|cx| {
        cx.observe(&reads, |_, _, cx| cx.notify()).detach();
        Fresh { reads, list: None }
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

impl Render for Fresh {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.list.map_or("What the model reads", List::name);
        let own = cx.entity();
        let turn = move |list: Option<List>, cx: &mut App| {
            own.update(cx, |own, cx| {
                own.list = list;
                cx.notify();
            });
        };
        let whole = dialog(NAME, title).on_close(|_, cx| shut_dialog(NAME, cx));
        match self.list {
            None => {
                let opens = move |list, cx: &mut App| turn(Some(list), cx);
                whole
                    .child(lists(Some(&self.reads), opens, cx))
                    .draw(window, cx)
            }
            Some(list) => {
                let holds = self
                    .reads
                    .update(cx, |reads, cx| reads.draw(list, window, cx));
                whole
                    .back(move |_, cx| turn(None, cx))
                    .children(holds)
                    .draw(window, cx)
            }
        }
    }
}
