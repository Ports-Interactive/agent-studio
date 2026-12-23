//! The Plugins tab (PluginManagement.svelte): the plugins of the selected CLI profile, turned on and off,
//! installed by name and taken out, with a paid evaluation of one and the folders that hold more for this
//! chat alone. Everything is done by the CLI of the computer that runs the account; reading them changes
//! nothing.
mod view;

use super::{inspector::is_running, parts::entered};
use crate::{
    client::Host,
    model::{HasModel, Provider, sources::Selection},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, SharedString, Task, Window,
    base::input::{InputState, TextareaState},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What the CLI is asked to do with its plugins and skills (`pluginActionSchema`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    List,
    Details {
        id: SharedString,
    },
    Install {
        id: SharedString,
    },
    Toggle {
        id: SharedString,
        enabled: bool,
    },
    Uninstall {
        id: SharedString,
    },
    Skill {
        path: SharedString,
        enabled: bool,
    },
    Runtime {
        plugin_dirs: Vec<String>,
        plugin_urls: Vec<String>,
        skill_roots: Vec<String>,
    },
    Eval {
        id: SharedString,
        operation_id: SharedString,
        max_cost_usd: f64,
        trusted: bool,
    },
    Cancel {
        operation_id: SharedString,
    },
}

impl Action {
    /// Whether what was read of the account no longer holds once it is done.
    fn changes(&self) -> bool {
        !matches!(
            self,
            Self::List | Self::Details { .. } | Self::Eval { .. } | Self::Cancel { .. }
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Plugin {
    id: SharedString,
    name: SharedString,
    #[serde(default)]
    version: SharedString,
    #[serde(default)]
    scope: SharedString,
    /// None where the CLI does not say.
    #[serde(default)]
    enabled: Option<bool>,
}

/// What the CLI answered (`PluginResult`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Answer {
    plugins: Vec<Plugin>,
    message: SharedString,
    details: Vec<SharedString>,
    plugin_dirs: Vec<String>,
    plugin_urls: Vec<String>,
    skill_roots: Vec<String>,
}

/// Has the account's CLI do `action`, on the computer that runs it. What was read of the account before
/// a change is read again, whether or not the change was made.
pub fn manage(
    selection: &Selection,
    action: Action,
    cx: &mut App,
) -> Task<Result<Answer, SharedString>> {
    let Some(connection) = selection.connection.clone() else {
        return Task::ready(Err("Select an account connection first.".into()));
    };
    let provider = selection.provider.id();
    let written = serde_json::to_value(&action).unwrap_or_default();
    let known = agent_studio_core::plugins::Action::deserialize(&written);
    let valid = known.map_err(|error| error.to_string());
    if let Err(error) = valid.and_then(|action| action.validate(provider)) {
        return Task::ready(Err(error.into()));
    }
    let model = cx.model().clone();
    let host = model.workspace.read(cx).host_of(Some(&connection));
    let arguments = arguments(selection, written);
    let asked = model
        .client
        .at::<Answer>(&host, "manage_plugins", arguments);
    cx.spawn(async move |cx| {
        let answer = asked.await;
        if action.changes() {
            model.sources.update(cx, |sources, cx| sources.forget(cx));
        }
        answer.map_err(SharedString::from)
    })
}

/// The arguments of a call that manages what the account of `selection` has.
pub(super) fn arguments(selection: &Selection, action: Value) -> Value {
    json!({
        "provider": selection.provider.id(), "connectionId": selection.connection,
        "conversationId": selection.chat, "location": selection.location, "action": action,
    })
}

/// What is written in the forms.
struct Forms {
    install: Entity<InputState>,
    budget: Entity<InputState>,
    dirs: Entity<TextareaState>,
    urls: Entity<TextareaState>,
    roots: Entity<TextareaState>,
}

pub struct Plugins {
    selection: Selection,
    answer: Option<Answer>,
    error: Option<SharedString>,
    notice: Option<SharedString>,
    busy: bool,
    forms: Option<Forms>,
    /// What the CLI said of the temporary sources, for the forms once they are made.
    sources: Option<[String; 3]>,
    confirming: Option<SharedString>,
    detailed: Option<(SharedString, Vec<SharedString>)>,
    /// The plugin to evaluate, whether it is trusted, and the evaluation under way.
    evaluates: Option<SharedString>,
    trusted: bool,
    evaluation: Option<SharedString>,
    temporary_open: bool,
    /// The CLI did what it was asked, so the name of what to install goes.
    installed: bool,
}

/// The lines of a form, without the blank ones.
fn lines(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

impl Plugins {
    pub fn new(selection: Selection, cx: &mut Context<Self>) -> Self {
        // An evaluation costs money: it goes on for nobody once the tab is left.
        cx.on_release(|plugins, cx| plugins.cancel(cx)).detach();
        let mut plugins = Self {
            selection,
            answer: None,
            error: None,
            notice: None,
            busy: false,
            forms: None,
            sources: None,
            confirming: None,
            detailed: None,
            evaluates: None,
            trusted: false,
            evaluation: None,
            temporary_open: false,
            installed: false,
        };
        if plugins.is_supported() {
            plugins.run(Action::List, cx);
        }
        plugins
    }

    fn is_supported(&self) -> bool {
        self.selection.provider != Provider::Gemini
    }

    /// Ends the evaluation under way, whether or not anyone hears how that went.
    fn cancel(&self, cx: &mut App) {
        let Some(operation_id) = self.evaluation.clone() else {
            return;
        };
        let written = serde_json::to_value(Action::Cancel { operation_id }).unwrap_or_default();
        let model = cx.model().clone();
        let connection = self.selection.connection.as_deref();
        let host: Host = model.workspace.read(cx).host_of(connection);
        let arguments = arguments(&self.selection, written);
        // It is asked as it is made.
        drop(model.client.at::<Value>(&host, "manage_plugins", arguments));
    }

    fn stop_evaluation(&mut self, cx: &mut Context<Self>) {
        let Some(operation_id) = self.evaluation.clone() else {
            return;
        };
        let cancelled = manage(&self.selection, Action::Cancel { operation_id }, cx);
        cx.spawn(async move |plugins, cx| {
            if let Err(error) = cancelled.await {
                let _ = plugins.update(cx, |plugins, cx| {
                    let error = format!("Cancellation was not confirmed: {error}");
                    plugins.error = Some(error.into());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn run(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        let answer = manage(&self.selection, action.clone(), cx);
        let selection = self.selection.clone();
        cx.spawn(async move |plugins, cx| {
            let answer = answer.await;
            let again = plugins.update(cx, |plugins, cx| {
                let again = plugins.take(action, answer);
                cx.notify();
                again.then(|| manage(&selection, Action::List, cx))
            });
            let Ok(again) = again else { return };
            let listed = match again {
                Some(listed) => Some(listed.await),
                None => None,
            };
            let _ = plugins.update(cx, |plugins, cx| {
                match listed {
                    Some(Ok(listed)) => plugins.answer = Some(listed),
                    Some(Err(error)) => plugins.error = Some(error),
                    None => {}
                }
                plugins.busy = false;
                plugins.evaluation = None;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows what `action` came to. Answers whether the plugins are to be listed again after it.
    fn take(&mut self, action: Action, answer: Result<Answer, SharedString>) -> bool {
        let answer = match answer {
            Ok(answer) => answer,
            Err(error) => {
                self.error = Some(error);
                return false;
            }
        };
        match action {
            Action::Details { id } => self.detailed = Some((id, answer.details)),
            Action::List => {
                self.sources = Some([
                    answer.plugin_dirs.join("\n"),
                    answer.plugin_urls.join("\n"),
                    answer.skill_roots.join("\n"),
                ]);
                self.answer = Some(answer);
            }
            _ => {
                self.notice = Some(answer.message);
                self.installed = true;
                self.confirming = None;
                self.evaluates = None;
                self.trusted = false;
                return true;
            }
        }
        false
    }

    fn forms(&mut self, window: &mut Window, cx: &mut Context<Self>) -> &Forms {
        if self.forms.is_none() {
            let area = |placeholder: &'static str, window: &mut Window, cx: &mut App| {
                cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder))
            };
            self.forms = Some(Forms {
                install: entered(
                    "plugin@configured-source",
                    |plugins: &mut Self, window, cx| plugins.install_named(window, cx),
                    window,
                    cx,
                ),
                budget: cx.new(|cx| InputState::new(window, cx).default_value("1")),
                dirs: area("", window, cx),
                urls: area("https://example.com/plugin.zip", window, cx),
                roots: area("", window, cx),
            });
        }
        let forms = self.forms.as_ref().expect("they were made");
        if let Some([dirs, urls, roots]) = self.sources.take() {
            for (area, text) in [
                (&forms.dirs, dirs),
                (&forms.urls, urls),
                (&forms.roots, roots),
            ] {
                area.update(cx, |area, cx| area.set_value(text, window, cx));
            }
        }
        if std::mem::take(&mut self.installed) {
            let install = &forms.install;
            install.update(cx, |install, cx| install.set_value("", window, cx));
        }
        forms
    }

    /// The most an evaluation may cost, or none while that is no amount.
    fn budget(&self, cx: &App) -> Option<f64> {
        let budget = self.forms.as_ref()?.budget.read(cx).value();
        let budget: f64 = budget.trim().parse().ok()?;
        (budget.is_finite() && budget > 0.).then_some(budget)
    }

    /// Installs the plugin the form names. The form keeps its name until the CLI has it.
    fn install_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.forms(window, cx).install.read(cx).value();
        let id = id.trim().to_owned();
        if !id.is_empty() && !is_running(self.selection.chat.as_deref(), cx) {
            self.run(Action::Install { id: id.into() }, cx);
        }
    }
}
