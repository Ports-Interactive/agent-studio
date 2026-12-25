//! What the menu of who answers changes: what the next message goes with, or one of the runs a new chat
//! is compared by.
use crate::{
    comparisons,
    composer::balance,
    model::{
        ChatSettings, HasModel, Provider,
        accounts::Catalog,
        next::{PERSISTENT, settings_for},
    },
};
use gpui_kit::{App, SharedString};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Next,
    Run(SharedString),
}

/// What a new chat with `provider` goes with here, by the account of it that is used the least.
fn begun_with(provider: Provider, cx: &App) -> ChatSettings {
    let index = cx.model().workspace.read(cx).settings();
    let mut own = settings_for(&index.preferences, provider, &index.auto_compact_defaults);
    let offered = super::offers::accounts(provider, None, cx);
    let kept = |id: &SharedString| {
        offered
            .iter()
            .any(|offer| offer.connection.as_ref() == Some(id))
    };
    let connection = own.connection_id.take().filter(kept);
    own.connection_id = connection.or_else(|| offered.first()?.connection.clone());
    let location = cx.model().next.read(cx).location(cx);
    let least = location.and_then(|location| balance::least(&own, &location, cx));
    own.connection_id = least.or(own.connection_id);
    own
}

/// What a chat with another agent than `provider` would go with, where one can answer here.
pub fn beside(provider: Provider, cx: &App) -> Option<ChatSettings> {
    let agents = super::offers::agents(cx).into_iter();
    let other = agents.filter(|agent| *agent != provider).find(|agent| {
        let mut offers = super::offers::accounts(*agent, None, cx).into_iter();
        offers.any(|offer| !offer.signs_in && !offer.missing)
    });
    other.map(|other| begun_with(other, cx))
}

impl Target {
    pub fn settings(&self, cx: &App) -> Option<ChatSettings> {
        match self {
            Self::Next => Some(cx.model().next.read(cx).settings(cx)),
            Self::Run(id) => comparisons::run(id, cx),
        }
    }

    /// Whether it is of a chat that has begun, which keeps its agent.
    pub fn has_begun(&self, cx: &App) -> bool {
        *self == Self::Next && cx.model().next.read(cx).chat(cx).is_some()
    }

    pub fn models(settings: &ChatSettings, cx: &mut App) -> Catalog {
        let accounts = cx.model().accounts.clone();
        accounts.update(cx, |accounts, cx| {
            accounts.models(settings.provider, settings.connection_id.as_ref(), cx)
        })
    }

    /// Whether its account follows how much of each is used.
    pub fn is_least(&self, cx: &App) -> bool {
        let next = cx.model().next.read(cx);
        *self == Self::Next && next.scratch().is_some_and(|scratch| scratch.balanced)
    }

    /// The account with the most room for it now.
    pub fn least(&self, cx: &App) -> Option<SharedString> {
        let settings = self.settings(cx)?;
        let location = cx.model().next.read(cx).location(cx)?;
        balance::least(&settings, &location, cx)
    }

    fn change(&self, change: impl FnOnce(&mut ChatSettings), cx: &mut App) {
        let Some(mut settings) = self.settings(cx) else {
            return;
        };
        change(&mut settings);
        match self {
            Self::Run(id) => comparisons::change_run(id, settings, cx),
            Self::Next => {
                let next = cx.model().next.clone();
                next.update(cx, |next, cx| next.change(settings, None, cx));
            }
        }
    }

    pub fn choose_agent(&self, provider: Provider, cx: &mut App) {
        let followed = self.is_least(cx);
        match self {
            Self::Next => {
                let next = cx.model().next.clone();
                next.update(cx, |next, cx| next.choose_agent(provider, None, cx));
                if followed {
                    self.choose_least(cx);
                }
            }
            Self::Run(_) => {
                let own = begun_with(provider, cx);
                self.change(
                    |settings| {
                        *settings = ChatSettings {
                            instructions: settings.instructions.clone(),
                            ..own
                        };
                    },
                    cx,
                );
            }
        }
    }

    pub fn choose_account(&self, connection: Option<SharedString>, cx: &mut App) {
        match self {
            Self::Run(_) => self.change(|settings| settings.connection_id = connection, cx),
            Self::Next => {
                let Some(settings) = self.settings(cx) else {
                    return;
                };
                let next = cx.model().next.clone();
                next.update(cx, |next, cx| {
                    next.choose_agent(settings.provider, connection, cx);
                });
            }
        }
    }

    /// Goes with the account that is used the least, and for a new chat goes on doing so until another
    /// is chosen.
    pub fn choose_least(&self, cx: &mut App) {
        let least = self.least(cx);
        match self {
            Self::Run(_) => {
                if least.is_some() {
                    self.change(|settings| settings.connection_id = least, cx);
                }
            }
            Self::Next => {
                let next = cx.model().next.clone();
                let Some(id) = next.read(cx).scratch().map(|scratch| scratch.id.clone()) else {
                    return;
                };
                next.update(cx, |next, cx| {
                    next.change_scratch(
                        &id,
                        |scratch| {
                            scratch.balanced = true;
                            if least.is_some() {
                                scratch.settings.connection_id = least;
                            }
                        },
                        cx,
                    );
                });
            }
        }
    }

    pub fn choose_model(&self, id: &str, cx: &mut App) {
        if *self == Self::Next {
            let next = cx.model().next.clone();
            return next.update(cx, |next, cx| next.choose_model(id, cx));
        }
        let Some(settings) = self.settings(cx) else {
            return;
        };
        let models = Self::models(&settings, cx);
        let chosen = models.iter().find(|model| model.id == id);
        let preferences = &cx.model().workspace.read(cx).settings().preferences;
        let levels = preferences
            .reasoning_by_provider
            .get(settings.provider.id());
        let remembered = levels.and_then(|levels| levels.get(id)).cloned();
        let usual = chosen.map(|model| model.default_reasoning.clone());
        let persists = chosen.is_some_and(|model| model.persistent);
        let (id, reasoning) = (SharedString::from(id.to_owned()), remembered.or(usual));
        self.change(
            |settings| {
                settings.model = id;
                settings.reasoning = reasoning.unwrap_or_default();
                if settings.persists() && !persists {
                    settings.persistent = Some(false);
                }
            },
            cx,
        );
    }

    pub fn choose_reasoning(&self, level: &str, cx: &mut App) {
        if *self == Self::Next {
            let next = cx.model().next.clone();
            return next.update(cx, |next, cx| next.choose_reasoning(level, cx));
        }
        let level = SharedString::from(level.to_owned());
        self.change(
            |settings| match &*level {
                PERSISTENT => settings.persistent = Some(true),
                _ => {
                    settings.reasoning = level;
                    settings.persistent = settings.persistent.and(Some(false));
                }
            },
            cx,
        );
    }

    pub fn choose_fast(&self, on: bool, cx: &mut App) {
        self.change(|settings| settings.fast_mode = Some(on), cx);
    }
}
