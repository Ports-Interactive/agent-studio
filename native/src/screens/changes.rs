//! What a user changes of a screen beside how it is grouped by hand: its name, a new group for it, and
//! that it goes, each asked of the computer that keeps it.
use super::{
    calls::{self, Listed, Regroup},
    page,
    shelves::{self, Shelves, computer_of},
};
use crate::{kit, model::HasModel};
use gpui_kit::{App, SharedString, Task, Window};
use serde_json::{Value, json};

type Answer = Task<Result<(), SharedString>>;

/// Asks for another name of the screen `id`. Its page goes on as it is.
pub fn rename(id: &SharedString, window: &mut Window, cx: &mut App) {
    let Some(screen) = page::listed(id, cx) else {
        return;
    };
    let (id, before) = (id.clone(), screen.title.clone());
    let environment = screen.environment_id;
    let asks = move |name: SharedString, _: &mut Window, cx: &mut App| -> Answer {
        if name == before {
            return Task::ready(Ok(()));
        }
        let request = json!({ "op": "rename", "id": id, "title": name });
        let asked = calls::ask::<Listed>(&environment, request, cx);
        cx.spawn(async move |cx| match asked.await {
            Ok(renamed) => {
                cx.update(|cx| {
                    let shelves = Shelves::of(cx);
                    shelves.update(cx, |shelves, cx| shelves.note(renamed, cx));
                });
                Ok(())
            }
            Err(error) => Err(shelves::told(error, "rename")),
        })
    };
    kit::name("Name of the screen", "Rename")
        .value(screen.title)
        .ask(asks, window, cx);
}

/// Asks for the name of a group in the group `parent`, or in none, that the screen `id` goes into.
pub fn new_group(
    id: &SharedString,
    environment: &SharedString,
    parent: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let (id, environment) = (id.clone(), environment.clone());
    let regroup = |environment: &str, change: &Regroup, cx: &mut App| {
        let shelves = Shelves::of(cx);
        shelves.update(cx, |shelves, cx| shelves.regroup(environment, change, cx))
    };
    let asks = move |name: SharedString, _: &mut Window, cx: &mut App| -> Answer {
        let create = Regroup::Create {
            environment: environment.clone(),
            name,
            parent: parent.clone(),
        };
        let made = regroup(&environment, &create, cx);
        let (id, environment) = (id.clone(), environment.clone());
        cx.spawn(async move |cx| {
            let Some(made) = made.await?.group else {
                return Ok(());
            };
            let filed = Regroup::MoveScreen {
                id,
                group: Some(made.id),
            };
            let filed = cx.update(|cx| regroup(&environment, &filed, cx));
            filed.await.map(|_| ())
        })
    };
    kit::name("New group", "Create").ask(asks, window, cx);
}

/// Asks whether to delete the screen `id`, which goes from the computer that keeps it with all it holds
/// there.
pub fn ask_to_delete(id: &SharedString, window: &mut Window, cx: &mut App) {
    let Some(screen) = page::listed(id, cx) else {
        return;
    };
    let computer = computer_of(&screen.environment_id, cx);
    let computer = computer.map_or("its computer".into(), |computer| computer.name);
    let (id, environment) = (id.clone(), screen.environment_id);
    kit::sure(format!("Delete “{}”?", screen.title), "Delete")
        .danger()
        .text(format!("It goes from {computer}, with its jobs."))
        .ask(move |_, cx| delete(&id, &environment, cx), window, cx);
}

fn delete(id: &SharedString, environment: &SharedString, cx: &mut App) {
    let request = json!({ "op": "delete", "id": id });
    let asked = calls::ask::<Value>(environment, request, cx);
    let (id, environment) = (id.clone(), environment.clone());
    cx.spawn(async move |cx| {
        let answer = asked.await;
        cx.update(|cx| match answer {
            Ok(_) => {
                let shelves = Shelves::of(cx);
                shelves.update(cx, |shelves, cx| shelves.removed(&id, cx));
                page::close(&environment, &id, cx);
            }
            Err(error) => {
                let nav = cx.model().nav.clone();
                nav.update(cx, |nav, cx| nav.tell(error, cx));
            }
        });
    })
    .detach();
}
