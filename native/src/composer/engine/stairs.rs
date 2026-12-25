//! The steps of reasoning as stairs, each at its own place and as high for every model. What a model
//! has not stays low, so that nothing moves from one to the next.
use super::target::Target;
use crate::{
    kit::{El, el, icon},
    model::{
        ChatSettings,
        accounts::ModelInfo,
        names::{PERSISTENT_NAME, reasoning_name},
        next::PERSISTENT,
    },
};
use gpui_kit::{
    App, Context, FocusHandle, InteractiveElement as _, KeyDownEvent, MouseButton, MouseMoveEvent,
    SharedString, Window,
};
use std::rc::Rc;

/// The levels of reasoning, from the least to the most.
const LEVELS: [&str; 8] = [
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];
/// Those that have a place whether or not a model has them.
const USUAL: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// What choosing it sets, none where the model has no such level.
    pub level: Option<&'static str>,
    pub name: SharedString,
}

fn has(model: Option<&ModelInfo>, chosen: &str, level: &str) -> bool {
    let mut levels = model.iter().flat_map(|model| &model.reasoning_levels);
    level == chosen || levels.any(|own| *own == *level)
}

/// The steps of a model: Default, then each level from the least to the most, one it no longer lists
/// among them while a chat has it, and Codex's Persistent mode at the end where that is `offered`.
pub fn steps(model: Option<&ModelInfo>, chosen: &str, persistent: bool) -> Vec<Step> {
    let mut all = vec![Step {
        level: Some(""),
        name: reasoning_name(""),
    }];
    for level in LEVELS {
        let own = has(model, chosen, level);
        if own || USUAL.contains(&level) {
            all.push(Step {
                level: own.then_some(level),
                name: reasoning_name(level),
            });
        }
    }
    if persistent {
        // It has the place of a last level the model has not.
        if all.last().is_some_and(|last| last.level.is_none()) {
            all.pop();
        }
        all.push(Step {
            level: Some(PERSISTENT),
            name: PERSISTENT_NAME.into(),
        });
    }
    all
}

/// What of them is chosen.
fn chosen(settings: &ChatSettings, persists: bool) -> &str {
    match persists {
        true => PERSISTENT,
        false => &settings.reasoning,
    }
}

/// The level as a word: `Max`, `Persistent`.
pub fn level_name(settings: &ChatSettings, persists: bool) -> SharedString {
    match persists {
        true => PERSISTENT_NAME.into(),
        false => reasoning_name(&settings.reasoning),
    }
}

/// The level at a glance: a bar for each the model has, lit up to the one chosen. One nothing is known of,
/// as one its account lists no longer, has the usual ones.
pub fn level_mark(settings: &ChatSettings, model: Option<&ModelInfo>, persists: bool) -> El {
    let name = level_name(settings, persists);
    let mark = el("span.lvl")
        .class_if(!persists && settings.reasoning.is_empty(), "own-level")
        .title(format!("{name} reasoning"));
    if persists {
        return mark.child(icon("infinity", 15.));
    }
    let known = model.is_some_and(|model| !model.reasoning_levels.is_empty());
    let has = |level: &&str| {
        let usual = !known && !settings.reasoning.is_empty() && USUAL.contains(level);
        usual || has(model, &settings.reasoning, level)
    };
    let own: Vec<&str> = LEVELS.into_iter().filter(has).collect();
    let lit = own.iter().position(|level| **level == *settings.reasoning);
    let lit = lit.map_or(0, |at| at + 1);
    let most = own.len().saturating_sub(1).max(1) as f32;
    mark.children((0..own.len()).map(|at| {
        let high = 4. + at as f32 * 9. / most;
        el("i")
            .class_if(at < lit, "on")
            .style(format!("height:{high}px"))
    }))
}

/// The places for the keyboard, one for each step.
#[derive(Default)]
struct Places(Vec<FocusHandle>);

pub fn stairs(
    target: &Target,
    settings: &ChatSettings,
    model: Option<&ModelInfo>,
    (offered, persists): (bool, bool),
    window: &mut Window,
    cx: &mut App,
) -> El {
    let steps = steps(model, &settings.reasoning, offered);
    let at = steps
        .iter()
        .position(|step| step.level == Some(chosen(settings, persists)));
    let places = window.use_keyed_state("stairs", cx, |_, _| Places::default());
    let focuses = places.update(cx, |places, cx: &mut Context<Places>| {
        while places.0.len() < steps.len() {
            places.0.push(cx.focus_handle());
        }
        Rc::new(places.0.clone())
    });
    let own: Rc<Vec<(usize, &'static str)>> = Rc::new(
        steps
            .iter()
            .enumerate()
            .filter_map(|(at, step)| Some((at, step.level?)))
            .collect(),
    );
    let count = steps.len();
    let of = model
        .map(|model| super::plain_name(&model.name))
        .unwrap_or_default();
    let drawn = steps.into_iter().enumerate().map(|(n, step)| {
        let up = 0.16 + 0.84 * n as f32 / (count - 1).max(1) as f32;
        let Some(level) = step.level else {
            return el("span.no-step")
                .title(format!("{of} has no “{}”", step.name))
                .child(el("i"))
                .child(el("span").child("\u{a0}"));
        };
        let (on, endless) = (at == Some(n), level == PERSISTENT);
        let lit = n > 0 && !endless && !persists && at.is_some_and(|at| n <= at);
        let choose = {
            let (target, focus) = (target.clone(), focuses[n].clone());
            move |window: &mut Window, cx: &mut App| {
                if !on {
                    target.choose_reasoning(level, cx);
                }
                focus.focus(window, cx);
            }
        };
        let (pressed, dragged) = (choose.clone(), choose.clone());
        el("button")
            .key(SharedString::from(format!(
                "level/{}",
                if n == 0 { "default" } else { level }
            )))
            .role("radio")
            .says(step.name.clone())
            .ticked(on)
            .class_if(level.is_empty(), "own-level")
            .class_if(endless, "endless")
            .class_if(lit, "lit")
            .own("--up", up)
            .focused_by(&focuses[n].clone().tab_stop(on || at.is_none() && n == 0))
            // The pointer goes along them as over a slider.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| pressed(window, cx))
            .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                if event.pressed_button == Some(MouseButton::Left) && !on {
                    dragged(window, cx);
                }
            })
            .press(move |_, window, cx| choose(window, cx))
            .child(el("i").children(endless.then(|| icon("infinity", 15.))))
            .child(el("span").child(step.name))
    });
    let drawn: Vec<El> = drawn.collect();
    let target = target.clone();
    el("div.stairs")
        .key("reasoning")
        .role("radiogroup")
        .says("Reasoning")
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let last = own.len().saturating_sub(1);
            let now = own.iter().position(|(n, _)| Some(*n) == at).unwrap_or(0);
            let to = match event.keystroke.key.as_str() {
                "right" | "up" => (now + 1).min(last),
                "left" | "down" => now.saturating_sub(1),
                "home" => 0,
                "end" => last,
                _ => return,
            };
            cx.stop_propagation();
            if let Some((n, level)) = own.get(to) {
                target.choose_reasoning(level, cx);
                focuses[*n].focus(window, cx);
            }
        })
        .children(drawn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(levels: &[&'static str], persistent: bool) -> ModelInfo {
        ModelInfo {
            reasoning_levels: levels.iter().map(|level| (*level).into()).collect(),
            persistent,
            ..ModelInfo::default()
        }
    }

    fn levels(steps: &[Step]) -> Vec<Option<&str>> {
        steps.iter().map(|step| step.level).collect()
    }

    #[test]
    fn every_model_has_the_same_places_from_the_least_to_the_most() {
        let some = model(&["high", "low", "xhigh"], false);
        let own = steps(Some(&some), "", false);
        let expected = [
            Some(""),
            Some("low"),
            None,
            Some("high"),
            Some("xhigh"),
            None,
        ];
        assert_eq!(levels(&own), expected);
        // A chat's own level stays where the model no longer lists it.
        assert_eq!(
            levels(&steps(Some(&some), "medium", false))[2],
            Some("medium")
        );
        assert_eq!(steps(None, "", false).len(), 6);
        // Levels few models have come in between, and Persistent takes the place of a last one that is
        // not there.
        let codex = model(&["minimal", "low", "medium", "high", "xhigh"], true);
        let own = levels(&steps(Some(&codex), "", true)).len();
        assert_eq!(own, 7);
        let whole = model(&["low", "medium", "high", "xhigh", "max"], true);
        let own = steps(Some(&whole), "", true);
        assert_eq!((own.len(), own[6].name.as_ref()), (7, "Persistent"));
    }
}
