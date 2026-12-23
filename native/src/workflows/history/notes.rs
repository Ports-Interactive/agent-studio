//! The notes of a run (`.notes`): what its orchestrator keeps, and what the user writes for it.
use super::{History, prose, refused};
use crate::{
    look::HasLook,
    model::HasModel,
    motion::{EASE, moving},
    ui::{Button, Held, Kind, TextStyles, Touchable, icon, ringed, selectable, spoken},
    workflows::{
        changes::Written,
        form::{area, line},
        words::run_time,
    },
};
use agent_studio_core::workflows::model::{Author, Note, Run};
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

/// The note being written.
#[derive(Clone, Debug, Default)]
pub struct Editing {
    /// The one it changes, or a new one.
    id: Option<String>,
    title: SharedString,
    text: SharedString,
    error: Option<SharedString>,
}

impl History {
    fn edit(&mut self, editing: Option<Editing>, cx: &mut Context<Self>) {
        self.editing = editing;
        self.change(cx);
    }

    fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        editing.error = None;
        let note = Written {
            id: editing.id.clone(),
            title: editing.title.trim().to_owned(),
            text: editing.text.to_string(),
            deleted: false,
        };
        self.write(note, true, cx);
    }

    fn write(&mut self, note: Written, closes: bool, cx: &mut Context<Self>) {
        let flows = cx.model().flows.clone();
        let written = flows.update(cx, |flows, cx| flows.write_note(&self.id, note, cx));
        cx.spawn(async move |history, cx| {
            let written = written.await;
            let _ = history.update(cx, |history, cx| {
                match written {
                    Ok(()) if closes => history.editing = None,
                    Ok(()) => {}
                    Err(error) => {
                        if let Some(editing) = &mut history.editing {
                            editing.error = Some(error.into());
                        }
                    }
                }
                history.change(cx);
            });
        })
        .detach();
    }
}

fn form(history: &Entity<History>, editing: &Editing, cx: &App) -> AnyElement {
    let (titles, texts, sends) = (history.clone(), history.clone(), history.clone());
    let title = line("note/title", "Title", editing.title.clone())
        .placeholder("Title")
        .on_type(move |typed, _, cx| {
            titles.update(cx, |history, _| {
                if let Some(editing) = &mut history.editing {
                    editing.title = typed.clone();
                }
            });
        })
        .on_enter(move |_, cx| sends.update(cx, |history, cx| history.save_note(cx)));
    let text = area("note/text", "Note", editing.text.clone())
        .rows(5)
        .on_type(move |typed, _, cx| {
            texts.update(cx, |history, _| {
                if let Some(editing) = &mut history.editing {
                    editing.text = typed.clone();
                }
            });
        });
    let (cancels, saves) = (history.clone(), history.clone());
    let error = editing.error.clone();
    let error = error.map(|error| refused("note/error", error, cx));
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(title)
        .child(text)
        .children(error)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(
                    Button::new("note/cancel", "Cancel").on_click(move |_, _, cx| {
                        cancels.update(cx, |history, cx| history.edit(None, cx));
                    }),
                )
                .child(
                    Button::new("note/save", "Save note")
                        .kind(Kind::Primary)
                        .on_click(move |_, _, cx| {
                            saves.update(cx, |history, cx| history.save_note(cx));
                        }),
                ),
        )
        .into_any_element()
}

fn card(history: &Entity<History>, note: &Note, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let now = cx.model().clock.read(cx).now();
    let name = if note.title.is_empty() {
        "Note"
    } else {
        &note.title
    };
    let said = if note.title.is_empty() {
        "note"
    } else {
        &note.title
    };
    let author = match note.author {
        Author::User => "You",
        Author::Orchestrator => "Orchestrator",
        Author::Workflow => "Workflow",
    };
    let id = |part: &str| SharedString::from(format!("note/{}/{part}", note.id));
    let (edits, deletes) = (history.clone(), history.clone());
    let own = Editing {
        id: Some(note.id.clone()),
        title: note.title.clone().into(),
        text: note.text.clone().into(),
        error: None,
    };
    let gone = Written {
        id: Some(note.id.clone()),
        title: note.title.clone(),
        text: note.text.clone(),
        deleted: true,
    };
    let edit = Button::icon(id("edit"), icon("pencil", 13.), format!("Edit {said}"))
        .hint("Edit")
        .on_click(move |_, _, cx| {
            edits.update(cx, |history, cx| history.edit(Some(own.clone()), cx));
        });
    let delete = Button::icon(id("delete"), icon("trash", 13.), format!("Delete {said}"))
        .hint("Delete")
        .on_click(move |_, _, cx| {
            deletes.update(cx, |history, cx| history.write(gone.clone(), false, cx));
        });
    let by = format!("{author} · {}", run_time(Some(&note.updated_at), now));
    let head = spoken(id("head"), format!("{name}, {by}"))
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w(px(0.))
        .child(
            div()
                .min_w(px(0.))
                .weight(700.)
                .child(SharedString::from(name.to_owned())),
        )
        .child(
            div()
                .flex_none()
                .sized(look.text_xs, &look)
                .text_color(look.text_muted)
                .child(by),
        )
        .child(div().flex_1())
        .child(edit)
        .child(delete);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(10.))
        .py(px(8.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .child(head)
        .child(prose(&look).child(selectable(id("text"), note.text.clone())))
        .into_any_element()
}

/// The notes, under their heading, which opens and closes them.
pub fn notes(
    history: &Entity<History>,
    run: &Run,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let kept: Vec<&Note> = run.notes.iter().filter(|note| note.kept()).collect();
    let (open, editing) = {
        let history = history.read(cx);
        (history.notes, history.editing.clone())
    };
    let held = Held::new("notes", None, true, window, cx);
    let turned = if open { 0.25 } else { 0. };
    let turned = moving(
        &held.id,
        "chevron",
        turned,
        look.duration_fast,
        EASE,
        window,
        cx,
    );
    let color = if held.hovered() {
        look.text
    } else {
        look.text_secondary
    };
    let toggles = history.clone();
    let named = match kept.len() {
        0 => "Notes".to_owned(),
        count => format!("Notes {count}"),
    };
    let count = (!kept.is_empty()).then(|| {
        div()
            .text_color(look.text_faint)
            .font_features(look.interface.with(&[("tnum", 1)]))
            .child(kept.len().to_string())
    });
    let toggle = div()
        .id(held.id.clone())
        .touches(&held.touch)
        .track_focus(&held.focus)
        .role(Role::Button)
        .aria_label(named)
        .aria_expanded(open)
        .flex()
        .items_center()
        .gap(px(6.))
        .py(px(2.))
        .sized(look.text_sm, &look)
        .weight(500.)
        .text_color(color)
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            toggles.update(cx, |history, cx| {
                history.notes = !open;
                history.change(cx);
            });
        })
        .child(icon("chevron-right", 13.).color(color).turned(turned))
        .child("Notes")
        .children(count);
    let toggle = div().flex().child(ringed(toggle, &held, look.radius_xs));
    let mut parts = vec![toggle.into_any_element()];
    if open {
        parts.push(match &editing {
            Some(editing) => form(history, editing, cx),
            None => {
                let adds = history.clone();
                let add = Button::new("add-note", "Add note")
                    .kind(Kind::Text)
                    .leading(icon("plus", 14.))
                    .on_click(move |_, _, cx| {
                        let new = Editing::default();
                        adds.update(cx, |history, cx| history.edit(Some(new.clone()), cx));
                    });
                div().flex().child(add).into_any_element()
            }
        });
        let cards: Vec<AnyElement> = kept.iter().map(|note| card(history, note, cx)).collect();
        if !cards.is_empty() {
            parts.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(cards)
                    .into_any_element(),
            );
        }
    }
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(parts)
        .into_any_element()
}
