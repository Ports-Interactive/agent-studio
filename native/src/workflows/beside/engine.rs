//! Who does a step: the one button that says it as in a chat, and its menu, where the agent, its account,
//! the model and the reasoning are chosen.
use super::step::{Step, environment_of, place_of};
use crate::{
    kit::{Child, El, dot, el, icon, item, menu, print, scrolled, tabs},
    look::HasLook,
    model::{
        HasModel, Provider,
        accounts::ModelInfo,
        names::{PERSISTENT_NAME, reasoning_name},
        next::PERSISTENT,
    },
    ui::{ModelMark, account_color},
    workflows::{pickers, preferences},
};
use agent_studio_core::workflows::model::WORKFLOW_ACCOUNT;
use gpui_kit::{App, Hsla, InteractiveElement as _, KeyDownEvent, SharedString, Window};
use serde_json::{Value, json};

/// The levels of reasoning, from the least to the most.
const LEVELS: [&str; 8] = [
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];
/// Those that have a place whether or not a model has them.
const USUAL: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// A model by its own name: the one the CLI chooses by itself is called what it stands for.
fn plain_name(name: &SharedString) -> SharedString {
    let own = name.strip_prefix("CLI default").map(str::trim_start);
    let own = own
        .and_then(|rest| rest.strip_prefix('·'))
        .map(str::trim_start);
    own.map_or_else(|| name.clone(), |own| own.to_owned().into())
}

/// What a step's agent is set to.
struct Engine {
    provider: Provider,
    account: SharedString,
    model: SharedString,
    reasoning: SharedString,
    persists: bool,
    /// Whether Codex's Persistent mode can be chosen: an agent's step has a chat of its own to go on in.
    can_persist: bool,
    environment: SharedString,
    models: Vec<ModelInfo>,
}

impl Engine {
    fn of(step: &Step, cx: &mut App) -> Self {
        let provider = Provider::of(&step.text("provider")).unwrap_or(Provider::Claude);
        let account = step.text("connectionId");
        let place = place_of(step.config.get("location"));
        let own = if account == WORKFLOW_ACCOUNT {
            ""
        } else {
            &*account
        };
        let models = pickers::models(provider, own, cx);
        let model = step.text("model");
        let can_persist = step.node.kind == "agent" && provider == Provider::Codex;
        let persists = can_persist && step.is_on("persistent");
        let offered = models
            .iter()
            .any(|known| known.id == model && known.persistent);
        Self {
            environment: place
                .as_ref()
                .map_or_else(|| pickers::here(cx), environment_of),
            provider,
            model,
            reasoning: step.text("reasoning"),
            persists,
            can_persist: persists || can_persist && offered,
            models,
            account,
        }
    }

    fn chosen(&self) -> Option<&ModelInfo> {
        self.models.iter().find(|known| known.id == self.model)
    }

    fn name(&self) -> SharedString {
        let known = self.chosen().map(|known| plain_name(&known.name));
        known.unwrap_or_else(|| match self.model.is_empty() {
            true => self.provider.name().into(),
            false => self.model.clone(),
        })
    }

    fn level(&self) -> SharedString {
        match self.persists {
            true => PERSISTENT_NAME.into(),
            false => reasoning_name(&self.reasoning),
        }
    }

    fn has(&self, level: &str) -> bool {
        let mut levels = self
            .chosen()
            .into_iter()
            .flat_map(|model| &model.reasoning_levels);
        self.reasoning == level || levels.any(|own| *own == *level)
    }
}

/// An account by its name and its color.
fn account(connection: &str, cx: &App) -> Option<(SharedString, Hsla)> {
    let settings = cx.model().workspace.read(cx).settings();
    let account = settings.fleet.account_of(connection)?;
    let color = account_color(settings.account_color(&account.id), &cx.look());
    Some((account.name.clone(), color))
}

/// The agent chosen here is the one new steps start with.
fn choose(step: &Step, chosen: Vec<(&str, Option<Value>)>, cx: &mut App) {
    let mut agent = None;
    step.change(
        |config| {
            for (field, value) in chosen {
                match value {
                    Some(value) => _ = config.insert(field.to_owned(), value),
                    None => _ = config.shift_remove(field),
                }
            }
            agent = Some(config.clone());
        },
        cx,
    );
    let Some(agent) = agent else { return };
    let of = |field: &str| agent.get(field).cloned().unwrap_or_else(|| "".into());
    let provider = Provider::of(of("provider").as_str().unwrap_or_default());
    let kept = json!({
        "connectionId": of("connectionId"), "model": of("model"), "reasoning": of("reasoning"),
    });
    preferences::keep(provider.unwrap_or(Provider::Claude), kept, true, cx);
}

fn choose_provider(step: &Step, provider: Provider, cx: &mut App) {
    let last = preferences::agent(Some(provider), cx);
    let chosen = vec![
        ("provider", Some(provider.id().into())),
        ("connectionId", Some("".into())),
        ("model", Some(last.model.to_string().into())),
        ("reasoning", Some(last.reasoning.to_string().into())),
        ("persistent", None),
    ];
    choose(step, chosen, cx);
}

fn choose_model(step: &Step, engine: &Engine, model: &ModelInfo, cx: &mut App) {
    let levels = &model.reasoning_levels;
    let reasoning = match levels.contains(&engine.reasoning) || engine.reasoning.is_empty() {
        true => engine.reasoning.clone(),
        false => preferences::highest(levels),
    };
    let mut chosen = vec![
        ("model", Some(model.id.to_string().into())),
        ("reasoning", Some(reasoning.to_string().into())),
    ];
    if !model.persistent {
        chosen.push(("persistent", None));
    }
    choose(step, chosen, cx);
}

fn choose_level(step: &Step, level: &str, cx: &mut App) {
    let chosen = match level == PERSISTENT {
        true => vec![("persistent", Some(true.into()))],
        false => vec![("reasoning", Some(level.into())), ("persistent", None)],
    };
    choose(step, chosen, cx);
}

/// The level at a glance: a bar for each the model has, lit up to the one chosen.
fn level_mark(engine: &Engine) -> El {
    let mark = el("span.lvl")
        .class_if(!engine.persists && engine.reasoning.is_empty(), "own-level")
        .title(format!("{} reasoning", engine.level()));
    if engine.persists {
        return mark.child(icon("infinity", 15.));
    }
    let own: Vec<&str> = LEVELS
        .into_iter()
        .filter(|level| engine.has(level))
        .collect();
    let lit = own.iter().position(|level| **level == *engine.reasoning);
    let lit = lit.map_or(0, |at| at + 1);
    let most = own.len().saturating_sub(1).max(1) as f32;
    mark.children((0..own.len()).map(|at| {
        let high = 4. + at as f32 * 9. / most;
        el("i")
            .class_if(at < lit, "on")
            .style(format!("height:{high}px"))
    }))
}

/// The button that says who does `step`, which opens the menu of it.
pub fn engine(step: &Step, cx: &mut App) -> El {
    let own = Engine::of(step, cx);
    let (name, level) = (own.name(), own.level());
    let known = account(&own.account, cx);
    let pays: SharedString = match own.account.as_ref() {
        "" => "the account with the most room".into(),
        WORKFLOW_ACCOUNT => "the account of its chat".into(),
        _ => known
            .as_ref()
            .map_or("another account".into(), |(name, _)| name.clone()),
    };
    let mark = ModelMark::of(own.provider, &name);
    let words = el("span.name")
        .child(el("span").child(name.clone()))
        .child(el("small").child(format!("{level}, {pays}")));
    let of = step.clone();
    el("button.w-engine")
        .key(step.field_id("engine"))
        .attr("aria-haspopup", "menu")
        .says(format!("{name}, {level}, {pays}"))
        .child(print(&mark, 20., known.map(|(_, color)| color)))
        .child(words)
        .child(level_mark(&own))
        .child(icon("chevron-down", 13.))
        .press(move |press, window, cx| {
            let of = of.clone();
            let holds = move |window: &mut Window, cx: &mut App| -> Vec<Child> {
                // What the step is set to now, as each choice shows at once.
                let step = Step::of(&of.side, &of.editor, &of.id, cx);
                step.map(|step| choices(&step, window, cx).into())
                    .into_iter()
                    .collect()
            };
            menu("engine", press)
                .label("Who works")
                .open(holds, window, cx);
        })
}

fn choices(step: &Step, window: &mut Window, cx: &mut App) -> El {
    let own = Engine::of(step, cx);
    let agents: Vec<Provider> = Provider::ALL
        .into_iter()
        .filter(|agent| {
            *agent == own.provider || !pickers::accounts(*agent, &own.environment, cx).is_empty()
        })
        .collect();
    let of = step.clone();
    let agents = (agents.len() > 1).then(|| {
        let list = agents
            .iter()
            .map(|agent| (*agent, agent.name().into(), None))
            .collect();
        tabs("Agent", &own.provider, list, move |agent, _, cx| {
            choose_provider(&of, agent, cx)
        })
        .class("evenly")
        .key("agents")
    });
    el("div.engine-menu")
        .key("engine-menu")
        .children(agents)
        .child(accounts(step, &own, window, cx))
        .child(models(step, &own))
        .child(
            el("div.level")
                .child(
                    el("span")
                        .child("Reasoning")
                        .child(el("b").child(own.level())),
                )
                .child(stairs(step, &own)),
        )
}

fn accounts(step: &Step, own: &Engine, window: &mut Window, cx: &mut App) -> El {
    let puts = |id: SharedString| {
        let step = step.clone();
        move |_: &mut Window, cx: &mut App| {
            choose(
                &step,
                vec![("connectionId", Some(id.to_string().into()))],
                cx,
            );
        }
    };
    let entry = |id: &SharedString, name: SharedString, mark: El| {
        item(name)
            .before(mark)
            .on(own.account == *id)
            .stays()
            .press(puts(id.clone()))
    };
    let mut all: Vec<Child> = vec![
        entry(&"".into(), "Least used".into(), icon("sparkles", 14.)).into(),
        entry(
            &WORKFLOW_ACCOUNT.into(),
            "The one of its chat".into(),
            icon("workflow", 14.),
        )
        .into(),
    ];
    let known = pickers::accounts(own.provider, &own.environment, cx);
    let is_known = |id: &str| known.iter().any(|account| account.id == *id);
    let elsewhere =
        !own.account.is_empty() && own.account != WORKFLOW_ACCOUNT && !is_known(&own.account);
    for own in &known {
        let color = account(&own.id, cx).map(|(_, color)| color);
        let mark = color.map_or_else(|| el("span"), |color| dot(color, None));
        all.push(entry(&own.id, own.name.clone(), mark).into());
    }
    if elsewhere {
        let known = account(&own.account, cx);
        let (name, mark) = match known {
            Some((name, color)) => (name, dot(color, None)),
            None => ("Another account".into(), el("span")),
        };
        all.push(entry(&own.account, name, mark).into());
    }
    let list = el("div.acc-list").children(all);
    el("div.accounts")
        .key("accounts")
        .child(scrolled("accounts", list, window, cx))
}

/// The models of the account, each by its print.
fn models(step: &Step, own: &Engine) -> El {
    let mut listed = own.models.clone();
    if own.chosen().is_none() {
        let id = own.model.clone();
        listed.push(ModelInfo {
            name: id.clone(),
            id,
            ..ModelInfo::default()
        });
    }
    let drawn = listed.into_iter().map(|model| {
        let plain = plain_name(&model.name);
        let name: SharedString = match model.id.is_empty() {
            true => "Default".into(),
            false => plain.clone(),
        };
        let step = step.clone();
        el("button")
            .key(SharedString::from(format!("model/{}", model.id)))
            .role("radio")
            .says(model.name.clone())
            .title(model.name.clone())
            .ticked(model.id == own.model)
            .child(print(&ModelMark::of(own.provider, &plain), 32., None))
            .child(el("span").child(name))
            .press(move |_, _, cx| {
                let now = Engine::of(&step, cx);
                choose_model(&step, &now, &model, cx);
            })
    });
    let drawn: Vec<El> = drawn.collect();
    el("div.models")
        .key("models")
        .role("radiogroup")
        .says("Model")
        .children(drawn)
}

/// The steps of a model: Default, then each level from the least to the most, and Codex's Persistent
/// mode at the end where that is offered. What it has not keeps its place, none in it.
fn steps(own: &Engine) -> Vec<Option<&'static str>> {
    let mut all = vec![Some("")];
    let levels = LEVELS
        .into_iter()
        .filter(|level| own.has(level) || USUAL.contains(level));
    all.extend(levels.map(|level| own.has(level).then_some(level)));
    if own.can_persist {
        if all.last() == Some(&None) {
            all.pop();
        }
        all.push(Some(PERSISTENT));
    }
    all
}

/// The steps of reasoning as stairs, each at its own place and as high for every model.
fn stairs(step: &Step, own: &Engine) -> El {
    let steps = steps(own);
    let now = if own.persists {
        PERSISTENT
    } else {
        &*own.reasoning
    };
    let at = steps.iter().position(|level| *level == Some(now));
    let count = steps.len();
    let of = own.name();
    let drawn = steps.iter().enumerate().map(|(n, level)| {
        let Some(level) = *level else {
            return el("span.no-step")
                .title(format!("{of} has no such level"))
                .child(el("i"))
                .child(el("span").child("\u{a0}"));
        };
        let up = 0.16 + 0.84 * n as f32 / (count - 1).max(1) as f32;
        let (on, endless) = (at == Some(n), level == PERSISTENT);
        let lit = n > 0 && !endless && !own.persists && at.is_some_and(|at| n <= at);
        let name = match endless {
            true => PERSISTENT_NAME.into(),
            false => reasoning_name(level),
        };
        let step = step.clone();
        el("button")
            .key(SharedString::from(format!("level/{level}")))
            .role("radio")
            .says(name.clone())
            .ticked(on)
            .class_if(level.is_empty(), "own-level")
            .class_if(endless, "endless")
            .class_if(lit, "lit")
            .own("--up", up)
            .tab(on || at.is_none() && n == 0)
            .press(move |_, _, cx| choose_level(&step, level, cx))
            .child(el("i").children(endless.then(|| icon("infinity", 15.))))
            .child(el("span").child(name))
    });
    let drawn: Vec<El> = drawn.collect();
    let (step, own) = (
        step.clone(),
        steps.iter().flatten().copied().collect::<Vec<_>>(),
    );
    let now = own.iter().position(|level| *level == now).unwrap_or(0);
    el("div.stairs")
        .key("reasoning")
        .role("radiogroup")
        .says("Reasoning")
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let last = own.len().saturating_sub(1);
            let to = match event.keystroke.key.as_str() {
                "right" | "up" => (now + 1).min(last),
                "left" | "down" => now.saturating_sub(1),
                "home" => 0,
                "end" => last,
                _ => return,
            };
            cx.stop_propagation();
            choose_level(&step, own[to], cx);
        })
        .children(drawn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(levels: &[&'static str], reasoning: &'static str, persists: bool) -> Engine {
        Engine {
            provider: Provider::Codex,
            account: SharedString::default(),
            model: "own".into(),
            reasoning: reasoning.into(),
            persists,
            can_persist: persists,
            environment: SharedString::default(),
            models: vec![ModelInfo {
                id: "own".into(),
                name: "Own".into(),
                reasoning_levels: levels.iter().map(|level| (*level).into()).collect(),
                ..ModelInfo::default()
            }],
        }
    }

    #[test]
    fn every_model_has_the_same_places_from_the_least_to_the_most() {
        let own = steps(&engine(&["low", "high", "xhigh"], "", false));
        assert_eq!(
            own,
            [
                Some(""),
                Some("low"),
                None,
                Some("high"),
                Some("xhigh"),
                None
            ]
        );
        // A level the model no longer lists stays while the step has it, and Persistent takes the
        // place of a last one that is not there.
        let own = steps(&engine(&["low", "medium", "high", "xhigh"], "medium", true));
        assert_eq!(own.len(), 6);
        assert_eq!(own[5], Some(PERSISTENT));
    }
}
