//! The runs a new chat that compares will send, chosen from what its pickers hold, and what of the
//! comparisons this window alone knows: which are being prepared, and whose run shows by itself.
//! None of it is saved, as in 1.x.
use super::{grid::Grid, list, names};
use crate::{
    composer,
    model::{ChatSettings, HasModel, Location, Place, new_id, next::ScratchesChanged},
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString};
use std::collections::HashMap;

/// An agent, account, model and reasoning, run `count` times.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choice {
    pub id: SharedString,
    pub settings: ChatSettings,
    pub count: usize,
}

impl Choice {
    fn once(settings: ChatSettings) -> Self {
        Self {
            id: new_id(),
            settings,
            count: 1,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Draft {
    pub choices: Vec<Choice>,
    /// Each run starts once the one before it ends.
    pub one_at_a_time: bool,
}

/// Whether two are the same run (`sameRun`).
fn same(one: &ChatSettings, other: &ChatSettings) -> bool {
    one.provider == other.provider
        && one.connection_id == other.connection_id
        && one.model == other.model
        && one.reasoning == other.reasoning
        && one.persists() == other.persists()
        && one.fast() == other.fast()
}

impl Draft {
    /// Runs `settings` once more, beside the others or as one of them.
    fn add(&mut self, settings: ChatSettings) {
        let mut choices = self.choices.iter_mut();
        match choices.find(|choice| same(&choice.settings, &settings)) {
            Some(choice) => choice.count += 1,
            None => self.choices.push(Choice::once(settings)),
        }
    }

    /// Runs the choice `id` `count` times: at none it goes.
    fn count(&mut self, id: &str, count: usize) {
        if count == 0 {
            self.choices.retain(|choice| choice.id != id);
        } else if let Some(choice) = self.choices.iter_mut().find(|choice| choice.id == id) {
            choice.count = count;
        }
    }

    pub fn total(&self) -> usize {
        self.choices.iter().map(|choice| choice.count).sum()
    }

    /// What each run is sent with, in order.
    pub fn runs(&self) -> impl Iterator<Item = &ChatSettings> {
        let choices = self.choices.iter();
        choices.flat_map(|choice| std::iter::repeat_n(&choice.settings, choice.count))
    }
}

/// What this window holds of the comparisons.
#[derive(Default)]
pub(super) struct Comparing {
    /// By the new chat that compares.
    drafts: HashMap<SharedString, Draft>,
    /// The new chat whose runs are being prepared.
    pub preparing: Option<SharedString>,
    /// Why the task of a new chat did not go, with that chat.
    trouble: Option<(SharedString, SharedString)>,
    /// The comparison whose first run shows as a chat of its own in the comparison's place.
    alone: Option<SharedString>,
    /// The comparison on screen, with the view of it.
    pub grid: Option<(SharedString, Entity<Grid>)>,
}

struct Own(Entity<Comparing>);

impl Global for Own {}

impl Comparing {
    /// The window's own.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(own) = cx.try_global::<Own>() {
            return own.0.clone();
        }
        let own = cx.new(|cx: &mut Context<Self>| {
            let model = cx.model().clone();
            cx.subscribe(&model.next, |comparing, next, _: &ScratchesChanged, cx| {
                let scratches = next.read(cx).scratches();
                comparing
                    .drafts
                    .retain(|id, _| scratches.iter().any(|scratch| scratch.id == *id));
            })
            .detach();
            // Whoever comes back to a comparison finds it whole.
            cx.observe(&model.nav, |comparing, nav, cx| {
                let shown = nav.read(cx).chat().cloned();
                let settings = cx.model().workspace.read(cx).settings();
                let stays = shown.is_some_and(|chat| {
                    let comparison = list::of(&settings.comparisons, &chat);
                    let comparison = comparison.filter(|it| list::lead(it) == Some(&chat));
                    comparison.is_some_and(|it| Some(&it.id) == comparing.alone.as_ref())
                });
                if !stays && comparing.alone.take().is_some() {
                    cx.notify();
                }
            })
            .detach();
            Self::default()
        });
        cx.set_global(Own(own.clone()));
        own
    }

    fn known(cx: &App) -> Option<&Self> {
        Some(cx.try_global::<Own>()?.0.read(cx))
    }

    /// The new chat the window shows, unless a workflow starts from it.
    pub fn scratch(cx: &App) -> Option<SharedString> {
        let model = cx.model();
        if *model.nav.read(cx).place() != Place::NewChat {
            return None;
        }
        let scratch = model.next.read(cx).scratch()?;
        scratch.flow.is_none().then(|| scratch.id.clone())
    }

    /// The runs of the new chat shown, while it compares.
    pub fn draft(cx: &App) -> Option<&Draft> {
        Self::known(cx)?.drafts.get(&Self::scratch(cx)?)
    }

    /// Whether the runs of the new chat shown are being prepared.
    pub fn is_preparing(cx: &App) -> bool {
        let preparing = Self::known(cx).and_then(|comparing| comparing.preparing.clone());
        preparing.is_some_and(|scratch| Self::scratch(cx) == Some(scratch))
    }

    /// Why the task of the new chat shown did not go.
    pub fn trouble(cx: &App) -> Option<SharedString> {
        let (scratch, trouble) = Self::known(cx)?.trouble.as_ref()?;
        (Self::scratch(cx).as_ref() == Some(scratch)).then(|| trouble.clone())
    }

    pub fn say(&mut self, trouble: Option<(SharedString, SharedString)>, cx: &mut Context<Self>) {
        self.trouble = trouble;
        cx.notify();
    }

    /// Changes the runs of the new chat shown, unless they are being prepared.
    fn change(change: impl FnOnce(&mut Draft), cx: &mut App) {
        let Some(scratch) = Self::scratch(cx) else {
            return;
        };
        Self::of(cx).update(cx, |comparing, cx| {
            if comparing.preparing.is_none()
                && let Some(draft) = comparing.drafts.get_mut(&scratch)
            {
                change(draft);
                cx.notify();
            }
        });
    }

    /// Turns comparing on, with what the pickers hold once, or off again.
    pub fn toggle(cx: &mut App) {
        let Some(scratch) = Self::scratch(cx) else {
            return;
        };
        let settings = cx.model().next.read(cx).settings(cx);
        Self::of(cx).update(cx, |comparing, cx| {
            if comparing.preparing.is_some() {
                return;
            }
            if comparing.drafts.remove(&scratch).is_none() {
                let draft = Draft {
                    choices: vec![Choice::once(settings)],
                    one_at_a_time: false,
                };
                comparing.drafts.insert(scratch, draft);
            }
            comparing.say(None, cx);
        });
        // What reads where a new chat starts, which a comparison's runs do not.
        let next = cx.model().next.clone();
        next.update(cx, |_, cx| cx.notify());
    }

    /// Adds what the pickers hold now, or runs it once more.
    pub fn add(cx: &mut App) {
        let settings = cx.model().next.read(cx).settings(cx);
        Self::change(|draft| draft.add(settings), cx);
        Self::of(cx).update(cx, |comparing, cx| comparing.say(None, cx));
    }

    pub fn count(id: &SharedString, count: usize, cx: &mut App) {
        Self::change(|draft| draft.count(id, count), cx);
    }

    pub fn sequence(one_at_a_time: bool, cx: &mut App) {
        Self::change(|draft| draft.one_at_a_time = one_at_a_time, cx);
    }

    /// Shows the run `chat` as a chat of its own, to read it whole or go on with it.
    pub fn open_run(chat: &SharedString, cx: &mut App) {
        let model = cx.model().clone();
        let settings = model.workspace.read(cx).settings();
        let Some(comparison) = list::of(&settings.comparisons, chat).cloned() else {
            return;
        };
        if model.workspace.read(cx).row(chat).is_none() {
            return;
        }
        Self::of(cx).update(cx, |comparing, cx| {
            comparing.alone = Some(comparison.id.clone());
            cx.notify();
        });
        model
            .nav
            .update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
    }

    /// Shows the comparison `chat` is the first run of whole again, as going to it does.
    pub fn show(chat: &str, cx: &mut App) {
        let settings = cx.model().workspace.read(cx).settings();
        let comparison = list::of(&settings.comparisons, chat);
        let led = comparison.filter(|it| list::lead(it).is_some_and(|lead| lead == chat));
        let Some(id) = led.map(|comparison| comparison.id.clone()) else {
            return;
        };
        Self::of(cx).update(cx, |comparing, cx| {
            if comparing.alone.as_ref() == Some(&id) {
                comparing.alone = None;
                cx.notify();
            }
        });
    }

    /// The comparison the chat `chat` stands for in the window: the one it is the first run of,
    /// unless that run shows by itself.
    pub fn shown_for(chat: &str, cx: &App) -> Option<SharedString> {
        let settings = cx.model().workspace.read(cx).settings();
        let comparison = list::of(&settings.comparisons, chat)?;
        let alone = Self::known(cx).and_then(|comparing| comparing.alone.as_ref());
        let whole = alone != Some(&comparison.id);
        let leads = list::lead(comparison).is_some_and(|lead| lead == chat);
        (leads && whole).then(|| comparison.id.clone())
    }
}

/// Why a run of `settings` cannot be sent now, in a new chat at `location`.
pub(super) fn cannot_run(
    settings: &ChatSettings,
    location: Option<&Location>,
    cx: &mut App,
) -> Option<String> {
    if composer::answers(settings, location, false, cx) {
        return None;
    }
    let label = names::named(settings, None, cx).label;
    Some(format!("{label} cannot run on this computer now."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(model: &str, reasoning: &str) -> ChatSettings {
        ChatSettings {
            model: model.to_owned().into(),
            reasoning: reasoning.to_owned().into(),
            ..ChatSettings::default()
        }
    }

    #[test]
    fn a_run_added_again_goes_once_more() {
        let mut draft = Draft::default();
        draft.add(settings("opus", "high"));
        draft.add(settings("opus", "max"));
        draft.add(settings("opus", "high"));
        let counts: Vec<usize> = draft.choices.iter().map(|choice| choice.count).collect();
        assert_eq!((counts, draft.total()), (vec![2, 1], 3));
        let levels: Vec<&str> = draft.runs().map(|run| &*run.reasoning).collect();
        assert_eq!(levels, ["high", "high", "max"]);
        // Fast is another run, and turned off again it is the same.
        let fast = |on| ChatSettings {
            fast_mode: Some(on),
            ..settings("opus", "high")
        };
        draft.add(fast(true));
        draft.add(fast(false));
        let counts: Vec<usize> = draft.choices.iter().map(|choice| choice.count).collect();
        assert_eq!(counts, [3, 1, 1]);
        // At none it goes.
        let first = draft.choices[0].id.clone();
        draft.count(&first, 0);
        draft.count("gone", 4);
        assert_eq!(draft.total(), 2);
    }
}
