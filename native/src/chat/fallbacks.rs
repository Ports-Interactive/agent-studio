//! Who answers a Claude chat while its model is busy: one model after another, each chosen of its
//! account's, as the dialog of a new chat and the side panel of any other have them.
use crate::{
    kit::{Child, Choice, opt, pick},
    model::{ChatSettings, HasModel, names},
};
use gpui_kit::{App, SharedString};
use std::rc::Rc;

/// The models `saved` names, in the order they are asked: the CLI takes them as one list with commas.
fn listed(saved: &str) -> Vec<SharedString> {
    let models = saved.split(',').map(str::trim);
    let models = models.filter(|model| !model.is_empty());
    models.map(|model| model.to_owned().into()).collect()
}

/// The list once `model` is the one at `at`, which none is when it is empty: nobody is asked after that.
fn with(list: &[SharedString], at: usize, model: &str) -> String {
    let mut all: Vec<&str> = list.iter().take(at).map(|own| &**own).collect();
    if !model.is_empty() {
        all.push(model);
        let after = list.iter().skip(at + 1).map(|own| &**own);
        all.extend(after.filter(|own| *own != model));
    }
    all.join(",")
}

/// The rows that choose them for a chat with `settings`, each after the one before it: `choose` is told
/// the whole list, which is empty while the chat waits.
pub fn fallbacks(
    settings: &ChatSettings,
    saved: &str,
    off: bool,
    choose: impl Fn(SharedString, &mut App) + 'static,
    cx: &mut App,
) -> Vec<Child> {
    let accounts = cx.model().accounts.clone();
    let offered = accounts.update(cx, |accounts, cx| {
        accounts.models(settings.provider, settings.connection_id.as_ref(), cx)
    });
    let list = Rc::new(listed(saved));
    let choose = Rc::new(choose);
    let row = |at: usize| {
        let now = list.get(at).cloned().unwrap_or_default();
        let taken = |id: &SharedString| *id != now && list.contains(id);
        let others = offered.iter().filter(|model| !model.id.is_empty());
        let others = others.filter(|model| model.id != settings.model && !taken(&model.id));
        let mut choices = vec![Choice::new(SharedString::default(), "Wait")];
        choices.extend(others.map(|model| {
            let name = names::selected_model_name(&model.id, &offered);
            Choice::new(model.id.clone(), name)
        }));
        // Nobody is left to ask.
        if now.is_empty() && at > 0 && choices.len() == 1 {
            return None;
        }
        let label = if at == 0 {
            "If the model is busy"
        } else {
            "Then"
        };
        let (list, choose) = (list.clone(), choose.clone());
        let pick = pick(label, now.clone(), choices, move |model, _, cx| {
            choose(with(&list, at, &model).into(), cx);
        });
        let pick = pick.unknown(now).off(off).draw();
        let pick = pick.key(SharedString::from(format!("fallback/{at}")));
        Some(opt(label, None, vec![pick.into()]).into())
    };
    (0..=list.len()).filter_map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_model_is_asked_after_another() {
        let list = listed("sonnet, haiku,,opus");
        assert_eq!(list, ["sonnet", "haiku", "opus"]);
        assert_eq!(with(&[], 0, "sonnet"), "sonnet");
        assert_eq!(with(&list, 3, "fable"), "sonnet,haiku,opus,fable");
        assert_eq!(with(&list, 1, "fable"), "sonnet,fable,opus");
        // None is asked twice, and none after the chat waits.
        assert_eq!(with(&list, 0, "opus"), "opus,haiku");
        assert_eq!(with(&list, 1, ""), "sonnet");
        assert_eq!(with(&list, 0, ""), "");
    }
}
