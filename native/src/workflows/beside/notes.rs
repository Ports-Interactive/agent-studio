//! The notes of a run: what its orchestrator keeps, and what the user writes for it.
use super::{
    Side,
    parts::{adds, sect_with},
};
use crate::{
    kit::{El, area, cancel, danger, el, field, go, ib_of},
    model::HasModel,
    text::selectable,
    workflows::{changes::Written, words::run_time},
};
use agent_studio_core::workflows::model::{Author, Mode, Note, Run};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, KeyDownEvent, SharedString,
    Window,
    base::input::{InputState, TextareaState},
};

/// The note being written.
pub struct Editing {
    /// The one it changes, or a new one.
    id: Option<String>,
    title: Entity<InputState>,
    text: Entity<TextareaState>,
    busy: bool,
    error: Option<SharedString>,
}

impl Side {
    fn edit_note(&mut self, note: Option<&Note>, window: &mut Window, cx: &mut Context<Self>) {
        let title = SharedString::from(note.map(|note| note.title.clone()).unwrap_or_default());
        let text = SharedString::from(note.map(|note| note.text.clone()).unwrap_or_default());
        let title = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Title");
            state.set_value(title, window, cx);
            state
        });
        let text = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(text, window, cx);
            state
        });
        self.editing = Some(Editing {
            id: note.map(|note| note.id.clone()),
            title,
            text,
            busy: false,
            error: None,
        });
        cx.notify();
    }

    fn save_note(&mut self, run: &SharedString, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        if editing.busy {
            return;
        }
        editing.busy = true;
        editing.error = None;
        let note = Written {
            id: editing.id.clone(),
            title: editing.title.read(cx).value().trim().to_owned(),
            text: editing.text.read(cx).value().to_string(),
            deleted: false,
        };
        self.write_note(run, note, cx);
    }

    fn write_note(&mut self, run: &SharedString, note: Written, cx: &mut Context<Self>) {
        let flows = cx.model().flows.clone();
        let deleted = note.deleted;
        let written = flows.update(cx, |flows, cx| flows.write_note(run, note, cx));
        cx.spawn(async move |side, cx| {
            let written = written.await;
            let _ = side.update(cx, |side, cx| {
                match (written, &mut side.editing) {
                    (Ok(()), _) if !deleted => side.editing = None,
                    (Ok(()), _) => {}
                    (Err(error), Some(editing)) => {
                        editing.busy = false;
                        editing.error = Some(error.into());
                    }
                    (Err(error), None) => crate::kit::tell(error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn form(side: &Entity<Side>, run: &SharedString, editing: &Editing) -> El {
    let (saves, enters, away) = (side.clone(), side.clone(), side.clone());
    let (own, to) = (run.clone(), run.clone());
    let title = field(&editing.title, "Title")
        .key("note/title")
        .on_key_down(move |event: &KeyDownEvent, _, cx: &mut App| {
            if event.keystroke.key == "enter" {
                cx.stop_propagation();
                enters.update(cx, |side, cx| side.save_note(&to, cx));
            }
        });
    let shut = move |_: &mut Window, cx: &mut App| {
        away.update(cx, |side, cx| {
            side.editing = None;
            cx.notify();
        });
    };
    let acts = el("div.acts")
        .child(
            go("Save")
                .key("save")
                .disabled(editing.busy)
                .press(move |_, _, cx| {
                    saves.update(cx, |side, cx| side.save_note(&own, cx));
                }),
        )
        .child(cancel("Cancel", shut).key("cancel"));
    el("div.w-note-form")
        .key("note-form")
        .child(title)
        .child(area(&editing.text, "Note", 4).key("note/text"))
        .children(editing.error.clone().map(danger))
        .child(acts)
}

fn card(side: &Entity<Side>, run: &SharedString, note: &Note, cx: &App) -> El {
    let now = cx.now();
    let name = if note.title.is_empty() {
        "Note"
    } else {
        &note.title
    };
    let author = match note.author {
        Author::User => "You",
        Author::Orchestrator => "Its lead",
        Author::Workflow => "The workflow",
    };
    let (edits, deletes, own, gone) = (side.clone(), side.clone(), note.clone(), note.clone());
    let of = run.clone();
    let id = SharedString::from(format!("note/{}", note.id));
    let key = |does: &str| SharedString::from(format!("{id}/{does}"));
    let edit = ib_of("pencil", 13., format!("Edit {name}"))
        .key(key("edit"))
        .press(move |_, window, cx| {
            edits.update(cx, |side, cx| side.edit_note(Some(&own), window, cx));
        });
    let delete = ib_of("trash", 13., format!("Delete {name}"))
        .key(key("delete"))
        .press(move |_, _, cx| {
            let gone = Written {
                id: Some(gone.id.clone()),
                title: gone.title.clone(),
                text: gone.text.clone(),
                deleted: true,
            };
            deletes.update(cx, |side, cx| side.write_note(&of, gone, cx));
        });
    let by = format!("{author}, {}", run_time(Some(&note.updated_at), now));
    let head = el("div.w-note-head")
        .child(el("b").child(name.to_owned()))
        .child(el("small").child(by))
        .child(el("span.gap"))
        .child(edit)
        .child(delete);
    let text = selectable(SharedString::from(format!("{id}/text")), note.text.clone());
    el("div.w-note").key(id).child(head).put(text)
}

/// The notes of the run `id`, where it has any or its orchestrator would read one.
pub fn notes(side: &Entity<Side>, id: &SharedString, run: &Run, cx: &App) -> Option<El> {
    let kept: Vec<&Note> = run.notes.iter().filter(|note| note.kept()).collect();
    if kept.is_empty() && run.mode != Mode::Dynamic {
        return None;
    }
    let count = (!kept.is_empty()).then(|| el("small").child(kept.len().to_string()).into());
    let whole = sect_with("Notes", count);
    if let Some(editing) = &side.read(cx).editing {
        return Some(whole.child(form(side, id, editing)));
    }
    let cards: Vec<El> = kept
        .into_iter()
        .map(|note| card(side, id, note, cx))
        .collect();
    let adds_ = side.clone();
    Some(whole.children(cards).child(adds("Note", move |window, cx| {
        adds_.update(cx, |side, cx| side.edit_note(None, window, cx));
    })))
}
