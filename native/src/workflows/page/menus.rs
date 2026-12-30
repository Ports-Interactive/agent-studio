//! The menus of a workflow's graph: the steps one can add, and what can be done with a step or a line.
use super::{Editor, Place};
use crate::{
    kit::{Child, El, MenuAt, close_menu, el, icon, item, menu_here, scrolled, tell_with},
    model::HasModel,
    workflows::{
        beside::{Side, can_try, finder},
        going,
        graph::Family,
        steps::{KINDS, Kind},
    },
};
use gpui_kit::{
    App, AppContext as _, Entity, Focusable as _, SharedString, Window, base::input::InputState,
};
use std::rc::Rc;

/// Adds a step of a kind.
type Adds = Rc<dyn Fn(&'static Kind, &mut Window, &mut App)>;

/// The kinds of steps of a family that are called by what is sought.
fn found(family: Family, sought: &str) -> Vec<&'static Kind> {
    let kinds = KINDS
        .iter()
        .filter(|kind| kind.listed && kind.family == family);
    kinds
        .filter(|kind| kind.label.to_lowercase().contains(sought))
        .collect()
}

/// Opens the steps one can add at `place`, by their families.
pub fn steps(editor: &Entity<Editor>, place: Place, at: MenuAt, window: &mut Window, cx: &mut App) {
    let finds = cx.new(|cx| InputState::new(window, cx).placeholder("Add a step"));
    let begins = finds.focus_handle(cx);
    let editor = editor.clone();
    let adds: Adds = {
        let place = place.clone();
        Rc::new(move |kind, window, cx| {
            let id = editor.read(cx).id().clone();
            editor.update(cx, |editor, cx| editor.add_step(kind, &place, cx));
            going::show_tab(&id, crate::workflows::Tab::Step, cx);
            going::show_beside(true, window, cx);
        })
    };
    // Nothing leads to a start.
    let on_line = place.line.is_some() || place.from.is_some();
    let families = Family::ALL
        .into_iter()
        .filter(move |own| *own != Family::Start || !on_line);
    let families: Vec<Family> = families.collect();
    let holds = move |window: &mut Window, cx: &mut App| -> Vec<Child> {
        let sought = finds.read(cx).value().trim().to_lowercase();
        let mut first = None;
        let mut sections: Vec<El> = Vec::new();
        for family in &families {
            let kinds = found(*family, &sought);
            if kinds.is_empty() {
                continue;
            }
            first = first.or(kinds.first().copied());
            let entries = kinds.into_iter().map(|kind| {
                let adds = adds.clone();
                let mark = el("span.w-ic").child(icon(kind.icon, 14.));
                item(kind.label)
                    .class("w-kind")
                    .before(mark)
                    .press(move |window, cx| adds(kind, window, cx))
            });
            let entries: Vec<Child> = entries.map(Into::into).collect();
            let section = el("section").key(family.name()).class(family.class());
            let heading = el("h5").child(family.name());
            sections.push(section.child(heading).child(el("div").children(entries)));
        }
        let none = sections
            .is_empty()
            .then(|| el("p.none").child("Nothing found."));
        let list = el("div.menu-list.w-kinds")
            .children(sections)
            .children(none);
        let adds = adds.clone();
        let find = finder(&finds, "Find a step", move |window, cx| {
            if let Some(kind) = first {
                close_menu(window, cx);
                adds(kind, window, cx);
            }
        });
        vec![find.into(), scrolled("steps", list, window, cx).into()]
    };

    at.label("Add a step")
        .first(&begins)
        .open(holds, window, cx);
}

/// Deletes steps, and says so with a way back.
pub fn remove(editor: &Entity<Editor>, steps: &[SharedString], cx: &mut App) {
    let gone = editor.update(cx, |editor, cx| editor.remove(steps, cx));
    let says = match gone.as_slice() {
        [] => return,
        [one] => format!("“{one}” is gone."),
        all => format!("{} steps are gone.", all.len()),
    };
    let editor = editor.downgrade();
    tell_with(
        says,
        "Undo",
        move |_, cx| {
            let _ = editor.update(cx, |editor, cx| editor.step_back(true, cx));
        },
        cx,
    );
}

/// Opens what can be done with the step `id`.
pub fn of_step(
    side: &Entity<Side>,
    id: &SharedString,
    at: MenuAt,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(editor) = side.read(cx).editor().cloned() else {
        return;
    };
    let (side, id) = (side.clone(), id.clone());
    let holds = move |_: &mut Window, cx: &mut App| -> Vec<Child> {
        let own = editor.read(cx);
        let Some(node) = own.node(&id).cloned() else {
            return Vec::new();
        };
        let (keeps, flow) = (!own.can_remove(&id), own.id().clone());
        let trying = side.read(cx).tries(&id, cx);
        let (opens, chosen) = (editor.clone(), id.clone());
        let (tries, tried) = (side.clone(), id.clone());
        let (copies, copied) = (editor.clone(), id.clone());
        let (deletes, gone) = (editor.clone(), id.clone());
        let of = flow.clone();
        let settings = item("Settings")
            .icon("sliders-horizontal")
            .press(move |window, cx| {
                opens.update(cx, |editor, cx| editor.select(Some(chosen.clone()), cx));
                going::show_tab(&of, crate::workflows::Tab::Step, cx);
                going::show_beside(true, window, cx);
            });
        let tries = can_try(&node).then(|| {
            item("Try it")
                .icon("play")
                .off(trying)
                .press(move |window, cx| {
                    let editor = tries.read(cx).editor().cloned();
                    if let Some(editor) = editor {
                        editor.update(cx, |editor, cx| editor.select(Some(tried.clone()), cx));
                    }
                    going::show_tab(&flow, crate::workflows::Tab::Step, cx);
                    going::show_beside(true, window, cx);
                    tries
                        .update(cx, |side, cx| side.try_step(&tried, cx))
                        .detach();
                })
        });
        let copy = item("Duplicate").icon("copy").press(move |_, cx| {
            copies.update(cx, |editor, cx| editor.duplicate(&copied, cx));
        });
        let delete = item("Delete")
            .icon("trash")
            .danger()
            .off(keeps)
            .press(move |_, cx| {
                remove(&deletes, std::slice::from_ref(&gone), cx);
            });
        let mut all: Vec<Child> = vec![settings.into()];
        all.extend(tries.map(Into::into));
        all.extend([copy.into(), el("hr").into(), delete.into()]);
        all
    };
    at.label("Step").open(holds, window, cx);
}

/// Opens what can be done with the line `id`.
pub fn of_line(
    editor: &Entity<Editor>,
    id: &SharedString,
    at: gpui_kit::Point<gpui_kit::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let (editor, id) = (editor.clone(), id.clone());
    let holds = move |_: &mut Window, _: &mut App| -> Vec<Child> {
        let (adds, line) = (editor.clone(), id.clone());
        let (cuts, own) = (editor.clone(), id.clone());
        vec![
            item("Add a step here")
                .icon("plus")
                .press(move |window, cx| {
                    let place = Place {
                        line: Some(line.clone()),
                        from: None,
                    };
                    steps(&adds, place, menu_here("steps", at), window, cx);
                })
                .into(),
            item("Delete this line")
                .icon("trash")
                .danger()
                .press(move |_, cx| {
                    cuts.update(cx, |editor, cx| editor.disconnect(&own, cx));
                })
                .into(),
        ]
    };
    menu_here("flowline", at)
        .label("Line")
        .open(holds, window, cx);
}

/// Opens where the card `card` of the run `run` leads.
pub fn of_card(
    side: &Entity<Side>,
    card: &SharedString,
    opens: Option<crate::workflows::graph::Opens>,
    at: gpui_kit::Point<gpui_kit::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    use crate::workflows::graph::Opens;
    let (side, card) = (side.clone(), card.clone());
    let holds = move |_: &mut Window, cx: &mut App| -> Vec<Child> {
        let (shows, own) = (side.clone(), card.clone());
        let of = side.read(cx).id().clone();
        let mut all: Vec<Child> = vec![
            item("What it did")
                .icon("list")
                .press(move |window, cx| {
                    shows.update(cx, |side, cx| side.choose(Some(own.clone()), cx));
                    going::show_tab(&of, crate::workflows::Tab::Step, cx);
                    going::show_beside(true, window, cx);
                })
                .into(),
        ];
        all.extend(opens.clone().map(|opens| {
            match opens {
                Opens::Chat(chat) => item("Its chat")
                    .icon("message-circle")
                    .off(cx.model().workspace.read(cx).row(&chat).is_none())
                    .press(move |_, cx| going::open_chat(&chat, cx))
                    .into(),
                Opens::Run(run) => item("Its run")
                    .icon("workflow")
                    .press(move |_, cx| going::open(&run, cx))
                    .into(),
            }
        }));
        all
    };
    menu_here("flownode", at)
        .label("Step")
        .open(holds, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_found_by_its_name_in_its_family() {
        let named = |family, sought: &str| -> Vec<&str> {
            found(family, sought)
                .into_iter()
                .map(|kind| kind.label)
                .collect()
        };
        assert_eq!(
            named(Family::Agents, ""),
            ["Agent", "Message", "Read a chat"]
        );
        assert_eq!(named(Family::Order, "wait"), ["Wait for all", "Wait"]);
        // What a screen's step can be is chosen in it, not here.
        assert_eq!(named(Family::Computer, "screen"), ["Screen"]);
        assert!(named(Family::You, "agent").is_empty());
    }
}
