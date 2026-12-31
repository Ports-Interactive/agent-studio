//! The runs a new chat that compares will send, chosen from what its pickers hold, and what of the
//! comparisons this window alone knows: which are being prepared, and whose run shows by itself.
//! None of it is saved, as in 1.x.
use super::{grid::Grid, list, names};
use crate::{
    composer,
    model::{
        ChatSettings, HasModel, Location, Place, accounts::ModelInfo, new_id,
        next::ScratchesChanged,
    },
    sidebar,
};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString};
use std::collections::HashMap;

/// A run: an agent, account, model and reasoning.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choice {
    pub id: SharedString,
    pub settings: ChatSettings,
}

impl Choice {
    fn of(settings: ChatSettings) -> Self {
        Self {
            id: new_id(),
            settings,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Draft {
    pub choices: Vec<Choice>,
    /// Each run starts once the one before it ends.
    pub one_at_a_time: bool,
}

impl Draft {
    /// Another run beside the others, of `listed` a model none of them has yet, or else as the last.
    fn add(&mut self, listed: &[ModelInfo], usual: impl Fn(&ModelInfo) -> SharedString) {
        let Some(last) = self.choices.last().map(|choice| choice.settings.clone()) else {
            return;
        };
        let has = |model: &&ModelInfo| {
            let mut choices = self.choices.iter();
            choices.any(|choice| {
                choice.settings.provider == last.provider && choice.settings.model == model.id
            })
        };
        let mut others = listed
            .iter()
            .filter(|model| !model.id.is_empty() && !has(model));
        let settings = match others.next() {
            Some(model) => ChatSettings {
                model: model.id.clone(),
                reasoning: usual(model),
                persistent: last.persistent.and(Some(false)),
                ..last
            },
            None => last,
        };
        self.choices.push(Choice::of(settings));
    }

    pub fn total(&self) -> usize {
        self.choices.len()
    }

    /// What each run is sent with, in order.
    pub fn runs(&self) -> impl Iterator<Item = &ChatSettings> {
        self.choices.iter().map(|choice| &choice.settings)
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
            // Whoever goes to a comparison finds it whole, and whoever comes back to its first run finds that by itself
            // where they left it so.
            cx.observe(&model.nav, |comparing, nav, cx| {
                let nav = nav.read(cx);
                let led = nav.chat().and_then(|chat| Self::led_by(chat, cx));
                let alone = led.filter(|own| {
                    nav.is_within() || comparing.alone.as_ref().is_some_and(|alone| alone == own)
                });
                if comparing.alone != alone {
                    comparing.alone = alone;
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

    /// Turns comparing on, with who answers now, another model of the same agent and one of another, or
    /// off again.
    pub fn toggle(cx: &mut App) {
        let Some(scratch) = Self::scratch(cx) else {
            return;
        };
        let settings = cx.model().next.read(cx).settings(cx);
        let (listed, usual) = Self::listed(&settings, cx);
        let other = composer::beside(settings.provider, cx);
        Self::of(cx).update(cx, |comparing, cx| {
            if comparing.preparing.is_some() {
                return;
            }
            if comparing.drafts.remove(&scratch).is_none() {
                let mut draft = Draft {
                    choices: vec![Choice::of(settings)],
                    one_at_a_time: false,
                };
                draft.add(&listed, usual);
                draft.choices.extend(other.map(Choice::of));
                comparing.drafts.insert(scratch, draft);
            }
            comparing.say(None, cx);
        });
        // What reads where a new chat starts, which a comparison's runs do not.
        let next = cx.model().next.clone();
        next.update(cx, |_, cx| cx.notify());
    }

    /// The models of the account `settings` go with, and the reasoning each was given last or has by
    /// itself.
    fn listed(
        settings: &ChatSettings,
        cx: &mut App,
    ) -> (Vec<ModelInfo>, impl Fn(&ModelInfo) -> SharedString + use<>) {
        let accounts = cx.model().accounts.clone();
        let listed = accounts.update(cx, |accounts, cx| {
            accounts.models(settings.provider, settings.connection_id.as_ref(), cx)
        });
        let preferences = &cx.model().workspace.read(cx).settings().preferences;
        let levels = preferences
            .reasoning_by_provider
            .get(settings.provider.id())
            .cloned();
        let usual = move |model: &ModelInfo| {
            let remembered = levels.as_ref().and_then(|levels| levels.get(&*model.id));
            remembered.unwrap_or(&model.default_reasoning).clone()
        };
        (listed, usual)
    }

    /// Adds a run.
    pub fn add(cx: &mut App) {
        let last = Self::draft(cx).and_then(|draft| draft.choices.last());
        let Some(last) = last.map(|choice| choice.settings.clone()) else {
            return;
        };
        let (listed, usual) = Self::listed(&last, cx);
        Self::change(|draft| draft.add(&listed, usual), cx);
        Self::of(cx).update(cx, |comparing, cx| comparing.say(None, cx));
    }

    /// Takes the run `id` out. Without any the new chat compares no more.
    pub fn remove(id: &SharedString, cx: &mut App) {
        Self::change(|draft| draft.choices.retain(|choice| choice.id != *id), cx);
        if Self::draft(cx).is_some_and(|draft| draft.choices.is_empty()) {
            Self::toggle(cx);
        }
    }

    pub fn run(id: &str, cx: &App) -> Option<ChatSettings> {
        let choices = &Self::draft(cx)?.choices;
        let choice = choices.iter().find(|choice| choice.id == id)?;
        Some(choice.settings.clone())
    }

    pub fn change_run(id: &str, settings: ChatSettings, cx: &mut App) {
        let changes = |draft: &mut Draft| {
            if let Some(choice) = draft.choices.iter_mut().find(|choice| choice.id == id) {
                choice.settings = settings;
            }
        };
        Self::change(changes, cx);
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
        let place = Place::Chat(chat.clone());
        model.nav.update(cx, |nav, cx| match *nav.place() == place {
            // The first stands for all of them, in whose place it shows by itself.
            true => nav.opens_within(cx),
            false => nav.go(place, cx),
        });
        // The window goes nowhere where that run stood for all of them.
        sidebar::reads(cx);
    }

    /// The comparison `chat` is the first run of.
    fn led_by(chat: &str, cx: &App) -> Option<SharedString> {
        let settings = cx.model().workspace.read(cx).settings();
        let comparison = list::of(&settings.comparisons, chat)?;
        let leads = list::lead(comparison).is_some_and(|lead| lead == chat);
        leads.then(|| comparison.id.clone())
    }

    /// Shows the comparison `chat` is the first run of whole again, as going to it does.
    pub fn show(chat: &str, cx: &mut App) {
        let Some(id) = Self::led_by(chat, cx) else {
            return;
        };
        Self::of(cx).update(cx, |comparing, cx| {
            if comparing.alone.as_ref() == Some(&id) {
                comparing.alone = None;
                cx.notify();
            }
        });
        let (nav, place) = (cx.model().nav.clone(), Place::Chat(chat.to_owned().into()));
        nav.update(cx, |nav, cx| nav.leaves_within(&place, cx));
        sidebar::reads(cx);
    }

    /// Whether `chat` is the first run of a comparison and shows by itself, in the place of all of them.
    pub fn is_alone(chat: &str, cx: &App) -> bool {
        let alone = Self::known(cx).and_then(|comparing| comparing.alone.as_ref());
        alone.is_some() && Self::led_by(chat, cx).as_ref() == alone
    }

    /// The comparison the chat `chat` stands for in the window: the one it is the first run of,
    /// unless that run shows by itself.
    pub fn shown_for(chat: &str, cx: &App) -> Option<SharedString> {
        let alone = Self::known(cx).and_then(|comparing| comparing.alone.as_ref());
        Self::led_by(chat, cx).filter(|own| Some(own) != alone)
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
    fn each_run_added_has_a_model_of_its_own_as_long_as_there_is_one() {
        let model = |id: &str| ModelInfo {
            id: id.to_owned().into(),
            name: id.to_owned().into(),
            default_reasoning: "low".into(),
            ..ModelInfo::default()
        };
        let listed = [model(""), model("opus"), model("fable"), model("haiku")];
        let usual = |model: &ModelInfo| model.default_reasoning.clone();
        let mut draft = Draft {
            choices: vec![Choice::of(settings("opus", "high"))],
            one_at_a_time: false,
        };
        for _ in 0..3 {
            draft.add(&listed, usual);
        }
        let runs: Vec<(&str, &str)> = draft
            .runs()
            .map(|run| (&*run.model, &*run.reasoning))
            .collect();
        let expected = [
            ("opus", "high"),
            ("fable", "low"),
            ("haiku", "low"),
            ("haiku", "low"),
        ];
        assert_eq!((runs.as_slice(), draft.total()), (expected.as_slice(), 4));
    }
}
