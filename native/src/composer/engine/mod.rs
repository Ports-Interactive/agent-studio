//! Who answers: the one button beside Send, which says it at a glance, and its menu, where the agent,
//! its account, the model, the reasoning and Fast mode are chosen. Everything in it stays where it is
//! from one agent and one model to the next.
mod accounts;
mod offers;
mod stairs;
mod target;

pub use accounts::{payer, use_account};
pub(super) use stairs::level_mark;
pub use target::{Target, beside};

use super::{
    commands,
    standing::{self, Hint, Standing},
    view::Composer,
};
use crate::{
    kit::{self, Child, El, MenuAt, el, icon, print, switch, tabs},
    look::{
        HasLook,
        arranged::{self, Limits},
    },
    model::{
        ChatSettings, HasModel, Provider, Row,
        accounts::{ModelInfo, UsageKey, model_choices},
        names::selected_model_name,
    },
    ui::ModelMark,
    usage,
};
use gpui_kit::{App, Bounds, Context, Pixels, SharedString, Window};

pub(super) const MENU: &str = "engine";
const LEVEL: &str = "level";

/// A model by its own name: the one the CLI chooses by itself is called what it stands for.
pub(super) fn plain_name(name: &SharedString) -> SharedString {
    let own = name.strip_prefix("CLI default").map(str::trim_start);
    let own = own
        .and_then(|rest| rest.strip_prefix('·'))
        .map(str::trim_start);
    own.map_or_else(|| name.clone(), |own| own.to_owned().into())
}

/// Whether settings go in Codex's Persistent mode, and whether that can be chosen.
fn persistence(settings: &ChatSettings, model: Option<&ModelInfo>, drives: bool) -> (bool, bool) {
    // An orchestrator's turns end, for its workflow to wake it with what happened.
    let can = settings.provider == Provider::Codex && !drives;
    let offered = model.is_some_and(|model| model.persistent);
    (
        can && (settings.persists() || offered),
        settings.persists() && !drives,
    )
}

/// What is wrong with who answers where the next message goes, if anything is.
pub fn wrong(settings: &ChatSettings, cx: &App) -> Option<SharedString> {
    let next = cx.model().next.read(cx);
    let (location, saved) = (next.location(cx), next.chat(cx).is_some());
    standing::hint(settings, location.as_ref(), &next.computer(cx), saved, cx)?.wrong()
}

/// Whether the chat `row` could go on with another account.
pub fn has_other_account(row: &Row, cx: &App) -> bool {
    let own = &row.settings.connection_id;
    let mut offers = offers::of_chat(row, cx).into_iter();
    offers.any(|offer| offer.connection != *own)
}

/// What a button that shows who answers holds: the print, the name and the level, in whose place stands
/// that something is `wrong`.
pub fn faces(
    settings: &ChatSettings,
    wrong: Option<&SharedString>,
    size: f32,
    cx: &mut App,
) -> (Vec<Child>, SharedString) {
    let models = Target::models(settings, cx);
    let model = models.iter().find(|model| model.id == settings.model);
    let name = plain_name(&selected_model_name(&settings.model, &models));
    let payer = payer(settings, cx);
    let (_, persists) = persistence(settings, model, false);
    let level = stairs::level_name(settings, persists);
    let account = payer
        .as_ref()
        .map(|(name, _)| format!("{name}, "))
        .unwrap_or_default();
    let first = wrong.map(|wrong| format!("{wrong}, ")).unwrap_or_default();
    let says = format!("{first}{account}{name}, {level} reasoning");
    let mark = print(
        &ModelMark::of(settings.provider, &name),
        size,
        payer.map(|(_, color)| color),
    );
    let level = match wrong {
        Some(_) => icon("circle-alert", 15.).class("warn"),
        None => stairs::level_mark(settings, model, persists),
    };
    (
        vec![mark.into(), el("span").child(name).into(), level.into()],
        says.into(),
    )
}

/// Has the accounts of `provider` that can be chosen looked at again, as their list opens.
fn look_again(provider: Provider, offers: &[offers::Offer], cx: &mut App) {
    let accounts = cx.model().accounts.clone();
    accounts.update(cx, |accounts, cx| {
        for connection in offers.iter().filter_map(|offer| offer.connection.clone()) {
            accounts.recheck(&connection, cx);
            let key = UsageKey {
                provider,
                connection: Some(connection),
                ..UsageKey::default()
            };
            accounts.read_usage(&key, false, cx);
        }
    });
}

/// As `look_again`, for the agent `target` goes with.
fn look_at(target: &Target, cx: &mut App) {
    if let Some(settings) = target.settings(cx) {
        let offers = offers::accounts(settings.provider, None, cx);
        look_again(settings.provider, &offers, cx);
    }
}

/// Opens the menu of who answers for `target` where `at` says.
pub fn open(target: Target, at: MenuAt, window: &mut Window, cx: &mut App) {
    look_at(&target, cx);
    let holds = move |window: &mut Window, cx: &mut App| vec![menu(&target, window, cx).into()];
    at.label("Who answers").above().open(holds, window, cx);
}

/// The family a model is of, by its name: `Fable` of `Fable 5.5`.
fn family(name: &str) -> &str {
    name.split(' ').next().unwrap_or(name)
}

/// Opens the models of the chat's account that are of another family than its own, as a limit of one model
/// alone offers.
pub fn pick_model(press: &kit::Press, window: &mut Window, cx: &mut App) {
    let holds = |_: &mut Window, cx: &mut App| {
        let target = Target::Next;
        let settings = target.settings(cx).unwrap_or_default();
        let listed = Target::models(&settings, cx);
        let own = plain_name(&selected_model_name(&settings.model, &listed));
        let others = listed.iter().filter(|model| !model.id.is_empty());
        let others = others.map(|model| (model.id.clone(), plain_name(&model.name)));
        let others = others.filter(|(_, name)| family(name) != family(&own));
        let entry = |(id, name): (SharedString, SharedString)| {
            let mark = print(&ModelMark::of(settings.provider, &name), 17., None);
            let target = target.clone();
            kit::item(name).before(mark).press(move |_, cx| {
                target.choose_model(&id, cx);
                super::focus(cx);
            })
        };
        others
            .map(|other| entry(other).into())
            .collect::<Vec<Child>>()
    };
    kit::menu("pick", press)
        .label("Model")
        .ends()
        .open(holds, window, cx);
}

/// The models of the account, each by its print.
fn models(target: &Target, settings: &ChatSettings, models: &[ModelInfo]) -> El {
    let offered = model_choices(models, &settings.model).into_iter();
    let drawn = offered.map(|model| {
        let on = model.id == settings.model;
        // The CLI's own choice wears the print of the model it stands for.
        let own = plain_name(&model.name);
        let name: SharedString = match model.id.is_empty() {
            true => "Default".into(),
            false => own.clone(),
        };
        let target = target.clone();
        let id = model.id.clone();
        el("button")
            .key(SharedString::from(format!("model/{}", model.id)))
            .role("radio")
            .says(model.name.clone())
            .title(model.name.clone())
            .ticked(on)
            .child(print(&ModelMark::of(settings.provider, &own), 32., None))
            .child(el("span").child(name))
            .press(move |_, _, cx| target.choose_model(&id, cx))
    });
    let drawn: Vec<El> = drawn.collect();
    el("div.models")
        .key("models")
        .role("radiogroup")
        .says("Model")
        .children(drawn)
}

fn level(
    target: &Target,
    settings: &ChatSettings,
    model: Option<&ModelInfo>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let drives = *target == Target::Next && drives(cx);
    let persistence = persistence(settings, model, drives);
    let name = stairs::level_name(settings, persistence.1);
    el("div.level")
        .child(el("span").child("Reasoning").child(el("b").child(name)))
        .child(stairs::stairs(
            target,
            settings,
            model,
            persistence,
            window,
            cx,
        ))
}

/// Whether the chat the window shows drives a dynamic workflow, whose turns end for it to be woken.
fn drives(cx: &mut App) -> bool {
    let shown = super::view::shown(cx).composer.clone();
    let composer = shown.and_then(|(_, composer)| composer.upgrade());
    composer.is_some_and(|composer| composer.read(cx).orchestrates(cx))
}

fn menu(target: &Target, window: &mut Window, cx: &mut App) -> El {
    let whole = el("div.engine-menu").key("engine-menu");
    let Some(settings) = target.settings(cx) else {
        return whole;
    };
    let fresh = !target.has_begun(cx);
    let agents = if fresh {
        offers::agents(cx)
    } else {
        Vec::new()
    };
    let listed = Target::models(&settings, cx);
    let model = listed.iter().find(|model| model.id == settings.model);
    let tabs = (agents.len() > 1).then(|| {
        let list = agents
            .iter()
            .map(|agent| (*agent, agent.name().into(), None))
            .collect();
        let target = target.clone();
        tabs("Agent", &settings.provider, list, move |agent, _, cx| {
            target.choose_agent(agent, cx);
            look_at(&target, cx);
        })
        .class("evenly")
        .key("agents")
    });
    let (accounts, wide) = accounts::accounts(target, &settings, fresh, window, cx);
    let offers_fast =
        settings.provider != Provider::Gemini && model.is_some_and(|model| model.fast_mode);
    let of = target.clone();
    let fast = switch(
        "Fast, for more credits",
        None,
        settings.fast() && offers_fast,
        offers_fast,
        move |on, _, cx| of.choose_fast(on, cx),
    );
    let fast = match model.filter(|_| offers_fast) {
        Some(model) => fast.title(commands::fast_hint(model)),
        None => fast,
    };
    whole
        .class_if(wide, "wide")
        .children(tabs)
        .child(accounts)
        .child(models(target, &settings, &listed))
        .child(level(target, &settings, model, window, cx))
        .child(fast.key("fast"))
}

impl Composer {
    /// The settings its button shows, none while nothing can be chosen yet.
    fn engine_settings(&self) -> Option<ChatSettings> {
        self.standing
            .as_ref()
            .map(|standing| standing.settings.clone())
    }

    /// Whether nothing can be chosen for the next message.
    fn is_fixed(&self) -> bool {
        let standing = self.standing.as_ref();
        let fixed = |it: &Standing| {
            it.read_only || it.talk.is_some() || it.location.is_none() && it.chat.is_none()
        };
        standing.is_none_or(fixed)
    }

    /// The button that says who answers, or the two of the model and of the reasoning.
    pub(super) fn engine(&self, cx: &mut Context<Self>) -> Vec<El> {
        let settings = self.engine_settings().unwrap_or_default();
        let hint = self.standing.as_ref().and_then(|own| own.hint.as_ref());
        let wrong = hint.and_then(Hint::wrong);
        let (mut faces, says) = faces(&settings, wrong.as_ref(), 17., cx);
        let fast = settings.fast() && self.offers_fast();
        let lies = self.opens.engine.clone();
        let button = |key: &'static str| {
            el("button.engine")
                .key(key)
                .attr("aria-haspopup", "menu")
                .disabled(self.is_fixed())
        };
        let opens = |press: &kit::Press, window: &mut Window, cx: &mut App| {
            open(Target::Next, kit::menu(MENU, press).ends(), window, cx);
        };
        if cx.own().engine == arranged::Engine::One {
            let one = button("engine")
                .title(says.clone())
                .says(says)
                .lies(move |bounds, _, _| lies.set(bounds))
                .children(faces)
                .children(fast.then(|| icon("zap", 13.)));
            return vec![one.press(opens)];
        }
        let mark = faces.pop().filter(|_| wrong.is_some());
        let (_, persists) = persistence(&settings, self.model(), self.orchestrates(cx));
        let name = stairs::level_name(&settings, persists);
        let model = button("engine")
            .says(says)
            .lies(move |bounds, _, _| lies.set(bounds))
            .children(faces)
            .children(fast.then(|| icon("zap", 13.)))
            .children(mark)
            .child(icon("chevron-down", 13.))
            .press(opens);
        let level = button("level")
            .says(format!("{name} reasoning"))
            .child(stairs::level_mark(&settings, self.model(), persists))
            .child(el("span").child(name))
            .child(icon("chevron-down", 13.))
            .press(|press, window, cx| {
                let holds = |window: &mut Window, cx: &mut App| {
                    let target = Target::Next;
                    let settings = target.settings(cx).unwrap_or_default();
                    let models = Target::models(&settings, cx);
                    let model = models.iter().find(|model| model.id == settings.model);
                    let level = level(&target, &settings, model, window, cx);
                    vec![el("div.engine-menu").key("engine-menu").child(level).into()]
                };
                let at = kit::menu(LEVEL, press).ends().above().label("Reasoning");
                at.open(holds, window, cx);
            });
        vec![model, level]
    }

    /// Opens the menu of who answers, as a command does.
    pub(super) fn open_engine(&self, window: &mut Window, cx: &mut App) {
        if self.is_fixed() {
            return;
        }
        let at: Bounds<Pixels> = self.opens.engine.get();
        open(Target::Next, kit::menu_at(MENU, at).ends(), window, cx);
    }

    /// The limit that would stop it first, as a ring that fills.
    pub(super) fn ring(&self, cx: &mut Context<Self>) -> Option<El> {
        if cx.own().limits != Limits::Ring {
            return None;
        }
        let settings = self.engine_settings()?;
        let fable = false;
        let shares = usage::limits_of(&settings, fable, cx).into_iter();
        let used = |share: &usage::Share| share.stand.used.unwrap_or(0.);
        let first = shares.max_by(|one, other| used(one).total_cmp(&used(other)));
        let ring = el("button.ring").key("limits");
        let (ring, says) = match first {
            Some(own) => (own.stand.ring(ring), own.says),
            None => (ring, "Limits".into()),
        };
        Some(
            ring.title(says.clone())
                .says(says)
                .press(|_, _, cx| super::limits::open(cx)),
        )
    }
}
