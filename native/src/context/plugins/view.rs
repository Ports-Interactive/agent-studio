//! How the plugins of the profile look: each turned on and off by its box, with what else can be done with
//! it behind its three dots, what installs one, and the folders that hold more for this chat alone.
use super::{Action, Plugin, Plugins, lines};
use crate::{
    context::{
        parts::{Pressed as _, labelled, named, quiet, trouble},
        reads::checked,
    },
    kit::{
        self, Child, El, Press, area, cancel, dialog, el, field, go, ib, icon, item, menu,
        shut_dialog, sure, switch,
    },
    model::Provider,
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window};

const INSTALL: &str = "install-plugin";
const EVALUATE: &str = "evaluate-plugin";
const FOLDERS: &str = "plugin-folders";

impl Plugins {
    /// How many the CLI listed.
    pub fn count(&self) -> Option<usize> {
        self.answer.as_ref().map(|answer| answer.plugins.len())
    }

    fn more(
        plugins: &Entity<Self>,
        plugin: &Plugin,
        press: &Press,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (plugins, plugin) = (plugins.clone(), plugin.clone());
        menu("plugin", press)
            .ends()
            .label(plugin.name.clone())
            .open(
                move |_, cx| {
                    let own = plugins.read(cx);
                    let running = super::is_running(own.selection.chat.as_deref(), cx);
                    let held = own.busy || running;
                    let claude = own.selection.provider == Provider::Claude;
                    let does = |action: Action| {
                        let plugins = plugins.clone();
                        move |_: &mut Window, cx: &mut App| {
                            plugins.update(cx, |plugins, cx| plugins.run(action.clone(), cx));
                        }
                    };
                    let id = plugin.id.clone();
                    let tells = item("What it brings").icon("info").off(own.busy);
                    let mut all: Vec<Child> =
                        vec![tells.press(does(Action::Details { id: id.clone() })).into()];
                    if claude {
                        let (own, id) = (plugins.clone(), id.clone());
                        let tests = item("Evaluate").icon("flask-conical").off(held);
                        all.push(
                            tests
                                .press(move |window, cx| Evaluate::open(&own, &id, window, cx))
                                .into(),
                        );
                    }
                    let goes = does(Action::Uninstall { id });
                    let title = format!("Uninstall {}?", plugin.name);
                    all.push(el("hr").into());
                    all.push(
                        item("Uninstall")
                            .icon("trash")
                            .danger()
                            .off(held)
                            .press(move |window, cx| {
                                let goes = goes.clone();
                                sure(title.clone(), "Uninstall")
                                    .danger()
                                    .text("It goes from this profile.")
                                    .ask(goes, window, cx);
                            })
                            .into(),
                    );
                    all
                },
                window,
                cx,
            );
    }

    fn plugin(&self, plugin: &Plugin, running: bool, cx: &mut Context<Self>) -> El {
        let parts = [plugin.version.clone(), plugin.scope.clone()];
        let parts: Vec<String> = parts
            .iter()
            .filter(|part| !part.is_empty())
            .map(ToString::to_string)
            .collect();
        let on = plugin.enabled != Some(false);
        let (id, own) = (plugin.id.clone(), plugin.clone());
        let plugins = cx.entity();
        el("div.line")
            .key(SharedString::from(format!("plugin/{id}")))
            .title(plugin.id.clone())
            .child(named(plugin.name.clone(), parts.join(", ")))
            .child(
                checked(&plugin.name, on, self.busy || running).press(cx.pressed(
                    move |plugins: &mut Self, cx| {
                        let id = id.clone();
                        plugins.run(Action::Toggle { id, enabled: !on }, cx);
                    },
                )),
            )
            .child(
                ib("ellipsis", "More")
                    .key(SharedString::from(format!("plugin/{}/more", plugin.id)))
                    .says(format!("More of {}", plugin.name))
                    .press(move |press, window, cx| Self::more(&plugins, &own, press, window, cx)),
            )
    }

    pub fn draw(&mut self, running: bool, _: &mut Window, cx: &mut Context<Self>) -> Vec<Child> {
        if !self.is_supported() {
            return vec![quiet("This agent has none.").into()];
        }
        let mut all: Vec<Child> = Vec::new();
        all.extend(self.error.clone().map(|error| Child::from(trouble(error))));
        let notice = self.notice.clone().filter(|notice| !notice.is_empty());
        all.extend(notice.map(|notice| Child::from(quiet(notice))));
        if self.evaluation.is_some() {
            let stops = el("button.soft")
                .key("plugins/cancel")
                .child("Stop")
                .press(cx.pressed(|plugins: &mut Self, cx| {
                    plugins.stop_evaluation(cx);
                }));
            let says = el("small").child("Evaluates…");
            all.push(el("div.acts").child(stops).child(says).into());
        }
        let own = self.answer.as_ref().map(|answer| answer.plugins.clone());
        match &own {
            None if self.busy => all.push(quiet("Reading…").into()),
            None => {}
            Some(own) if own.is_empty() => all.push(quiet("None.").into()),
            Some(_) => {}
        }
        for plugin in own.unwrap_or_default() {
            all.push(self.plugin(&plugin, running, cx).into());
            let told = self.detailed.as_ref().filter(|(id, _)| *id == plugin.id);
            if let Some((_, details)) = told {
                let rows = details.iter().map(|line| el("li").child(line.clone()));
                all.push(el("ul.d-list").children(rows.collect::<Vec<_>>()).into());
            }
        }
        let held = self.busy || running;
        let (adds, folders) = (cx.entity(), cx.entity());
        let unsent = self.selection.chat.is_none();
        let add = el("button.soft")
            .key("plugins/install")
            .disabled(held)
            .child(icon("plus", 14.))
            .child("Install a plugin")
            .press(move |_, window, cx| Install::open(&adds, window, cx));
        let temporary = el("button.quiet")
            .key("plugins/folders")
            .disabled(held || unsent)
            .child("For this chat alone")
            .press(move |_, window, cx| Folders::open(&folders, window, cx));
        let again = self.error.is_some().then(|| {
            el("button.soft")
                .key("plugins/again")
                .disabled(self.busy)
                .child("Read again")
                .press(cx.pressed(|plugins: &mut Self, cx| {
                    plugins.run(Action::List, cx);
                }))
        });
        all.push(
            el("div.acts")
                .child(add)
                .child(temporary)
                .children(again)
                .into(),
        );
        if running {
            all.push(quiet("Once this reply has ended they can be changed.").into());
        }
        all
    }
}

/// Has a dialog of the plugins drawn as they change, and go once the CLI did what it was asked.
fn follows<V: 'static>(plugins: &Entity<Plugins>, name: &'static str, cx: &mut Context<V>) {
    let was_busy = std::cell::Cell::new(false);
    cx.observe(plugins, move |_, plugins, cx| {
        let own = plugins.read(cx);
        let done = was_busy.replace(own.busy) && !own.busy && own.error.is_none();
        if done {
            cx.defer(move |cx| shut_dialog(name, cx));
        }
        cx.notify();
    })
    .detach();
}

/// The name of a plugin to install, in a dialog.
struct Install(Entity<Plugins>);

impl Install {
    fn open(plugins: &Entity<Plugins>, window: &mut Window, cx: &mut App) {
        plugins.update(cx, |plugins, cx| {
            plugins.error = None;
            plugins.forms(window, cx);
        });
        let own = plugins.clone();
        let view = cx.new(|cx| {
            follows(&own, INSTALL, cx);
            Self(own.clone())
        });
        kit::open_dialog(INSTALL, view, window, cx);
    }
}

impl Render for Install {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let plugins = self.0.clone();
        let name = plugins.update(cx, |plugins, cx| plugins.forms(window, cx).install.clone());
        let own = plugins.read(cx);
        let (busy, error) = (own.busy, own.error.clone());
        let ready = !name.read(cx).value().trim().is_empty();
        let close = |_: &mut Window, cx: &mut App| shut_dialog(INSTALL, cx);
        dialog(INSTALL, "Install a plugin")
            .size("small")
            .on_close(close)
            .child(field(&name, "Install a plugin").key("plugins/name"))
            .children(error.map(trouble))
            .foot(cancel("Cancel", close))
            .foot(
                go(if busy { "Installs…" } else { "Install" })
                    .key("plugins/yes")
                    .disabled(busy || !ready)
                    .press(move |_, window, cx| {
                        plugins.update(cx, |plugins, cx| plugins.install_named(window, cx));
                    }),
            )
            .draw(window, cx)
    }
}

/// A paid evaluation of a plugin, asked for with the most it may cost.
struct Evaluate(Entity<Plugins>);

impl Evaluate {
    fn open(plugins: &Entity<Plugins>, id: &SharedString, window: &mut Window, cx: &mut App) {
        plugins.update(cx, |plugins, cx| {
            plugins.evaluates = Some(id.clone());
            plugins.trusted = false;
            plugins.error = None;
            plugins.forms(window, cx);
        });
        let own = plugins.clone();
        let view = cx.new(|cx| {
            cx.observe(&own, |_, _, cx| cx.notify()).detach();
            Self(own.clone())
        });
        kit::open_dialog(EVALUATE, view, window, cx);
    }
}

impl Render for Evaluate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let plugins = self.0.clone();
        let budget = plugins.update(cx, |plugins, cx| plugins.forms(window, cx).budget.clone());
        let own = plugins.read(cx);
        let (trusted, amount, busy) = (own.trusted, own.budget(cx), own.busy);
        let close = |_: &mut Window, cx: &mut App| shut_dialog(EVALUATE, cx);
        let trusts = plugins.clone();
        dialog(EVALUATE, "Evaluate this plugin?")
            .size("small")
            .on_close(close)
            .child(el("p").child("It uses this account, and can cost money."))
            .child(labelled(
                "At most, in dollars",
                field(&budget, "At most, in dollars"),
            ))
            .child(
                switch(
                    "I trust this plugin and its tests",
                    None,
                    trusted,
                    true,
                    move |on, _, cx| {
                        trusts.update(cx, |plugins, cx| {
                            plugins.trusted = on;
                            cx.notify();
                        });
                    },
                )
                .key("plugins/trusted"),
            )
            .foot(cancel("Cancel", close))
            .foot(
                go("Evaluate")
                    .key("plugins/evaluate")
                    .disabled(busy || !trusted || amount.is_none())
                    .press(move |_, _, cx| {
                        shut_dialog(EVALUATE, cx);
                        plugins.update(cx, |plugins, cx| {
                            let budget = plugins.budget(cx).filter(|_| plugins.trusted);
                            let (Some(id), Some(max_cost_usd)) =
                                (plugins.evaluates.clone(), budget)
                            else {
                                return;
                            };
                            let operation_id: SharedString = crate::model::new_id();
                            plugins.evaluation = Some(operation_id.clone());
                            let trusted = true;
                            let action = Action::Eval {
                                id,
                                operation_id,
                                max_cost_usd,
                                trusted,
                            };
                            plugins.run(action, cx);
                        });
                    }),
            )
            .draw(window, cx)
    }
}

/// The folders and archives that hold more plugins and skills for this chat alone.
struct Folders(Entity<Plugins>);

impl Folders {
    fn open(plugins: &Entity<Plugins>, window: &mut Window, cx: &mut App) {
        plugins.update(cx, |plugins, cx| {
            plugins.error = None;
            plugins.forms(window, cx);
        });
        let own = plugins.clone();
        let view = cx.new(|cx| {
            follows(&own, FOLDERS, cx);
            Self(own.clone())
        });
        kit::open_dialog(FOLDERS, view, window, cx);
    }
}

impl Render for Folders {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let plugins = self.0.clone();
        let (dirs, urls, roots) = plugins.update(cx, |plugins, cx| {
            let forms = plugins.forms(window, cx);
            (forms.dirs.clone(), forms.urls.clone(), forms.roots.clone())
        });
        let own = plugins.read(cx);
        let claude = own.selection.provider == Provider::Claude;
        let (busy, error) = (own.busy, own.error.clone());
        let close = |_: &mut Window, cx: &mut App| shut_dialog(FOLDERS, cx);
        let own = dialog(FOLDERS, "For this chat alone")
            .size("small")
            .on_close(close);
        let own = match claude {
            true => {
                let (folders, archives) = ("Plugin folders or zip files", "Plugin zips by address");
                own.child(labelled(folders, area(&dirs, folders, 2)))
                    .child(labelled(archives, area(&urls, archives, 2)))
            }
            false => {
                let skills = "Folders of more skills";
                own.child(labelled(skills, area(&roots, skills, 3)))
            }
        };
        own.child(el("p.d-note").child("One on each line. Only from those you trust."))
            .children(error.map(trouble))
            .foot(cancel("Cancel", close))
            .foot(
                go("Use them")
                    .key("plugins/apply")
                    .disabled(busy)
                    .press(move |_, _, cx| {
                        let read = |own: &Entity<gpui_kit::base::input::TextareaState>,
                                    cx: &App| {
                            lines(&own.read(cx).value())
                        };
                        let action = Action::Runtime {
                            plugin_dirs: if claude { read(&dirs, cx) } else { Vec::new() },
                            plugin_urls: if claude { read(&urls, cx) } else { Vec::new() },
                            skill_roots: if claude { Vec::new() } else { read(&roots, cx) },
                        };
                        plugins.update(cx, |plugins, cx| plugins.run(action, cx));
                    }),
            )
            .draw(window, cx)
    }
}
