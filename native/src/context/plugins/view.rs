//! How the Plugins tab looks: a plugin after another with what can be done with it, and the forms.
use super::{Action, Plugin, Plugins, lines};
use crate::{
    context::parts::{Piece, labelled, quiet, state, summary, text_button, trouble},
    look::{HasLook, Tokens},
    model::{Provider, new_id},
    ui::{
        Button, TextStyles, aloud, checkbox, disclosure, field, measured, spoken, spoken_item,
        text_area,
    },
};
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, IntoElement, ParentElement, SharedString, Stateful,
    Styled, Window, base::input::TextareaState, div, prelude::*, px,
};

impl Plugins {
    fn head(&self, running: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let line = |id: &'static str, text: SharedString| quiet(state(id, text), look.text_sm, cx);
        let evaluating = self.evaluation.is_some();
        let none = self.answer.as_ref();
        let none = none.is_some_and(|answer| answer.plugins.is_empty());
        div()
            .pt(px(12.))
            .child(
                div().flex().child(
                    act("plugins/again", "Refresh plugins", &look)
                        .disabled(self.busy)
                        .on_click(cx.listener(|plugins, _, _, cx| plugins.run(Action::List, cx))),
                ),
            )
            .when(running, |this| {
                this.child(quiet(
                    aloud("Wait for the reply to finish."),
                    look.text_xs,
                    cx,
                ))
            })
            .children(
                self.error
                    .clone()
                    .map(|error| trouble("plugins/error", error, cx)),
            )
            .children(self.notice.clone().map(|said| line("plugins/notice", said)))
            .when(self.busy, |this| {
                let waits = match evaluating {
                    true => "Running plugin evaluation…",
                    false => "Waiting for the selected CLI…",
                };
                this.child(line("plugins/waits", waits.into()))
            })
            .when(evaluating, |this| {
                this.child(
                    div()
                        .flex()
                        .child(Button::new("plugins/cancel", "Cancel evaluation").on_click(
                            cx.listener(|plugins, _, _, cx| plugins.stop_evaluation(cx)),
                        )),
                )
            })
            .when(none, |this| {
                this.child(quiet(aloud("No plugins installed."), look.text_sm, cx))
            })
    }

    /// The plugin `plugin`, `at` its place in the list.
    fn plugin(
        &mut self,
        plugin: &Plugin,
        at: usize,
        running: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let (busy, id) = (self.busy, plugin.id.clone());
        let name = |part: &str| SharedString::from(format!("plugin/{}/{part}", plugin.id));
        let small = |part: &str, text: SharedString| {
            spoken(name(part), text.clone())
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child(text)
        };
        let stands = match plugin.enabled {
            None => "State unknown",
            Some(true) => "Enabled",
            Some(false) => "Disabled",
        };
        let on = plugin.enabled == Some(true);
        let (details, toggled, asks, evaluated) = (id.clone(), id.clone(), id.clone(), id.clone());
        let mut acts = row()
            .child(
                act(name("details"), "Details", &look)
                    .disabled(busy)
                    .on_click(cx.listener(move |plugins, _, _, cx| {
                        plugins.run(
                            Action::Details {
                                id: details.clone(),
                            },
                            cx,
                        );
                    })),
            )
            .child(
                act(name("toggle"), if on { "Disable" } else { "Enable" }, &look)
                    .disabled(busy || running || plugin.enabled.is_none())
                    .on_click(cx.listener(move |plugins, _, _, cx| {
                        let id = toggled.clone();
                        plugins.run(Action::Toggle { id, enabled: !on }, cx);
                    })),
            )
            .child(
                act(name("uninstall"), "Uninstall", &look)
                    .disabled(busy || running)
                    .on_click(cx.listener(move |plugins, _, _, cx| {
                        plugins.confirming = Some(asks.clone());
                        cx.notify();
                    })),
            );
        if self.selection.provider == Provider::Claude {
            acts = acts.child(
                act(name("evaluate"), "Evaluate", &look)
                    .disabled(busy || running)
                    .on_click(cx.listener(move |plugins, _, _, cx| {
                        plugins.evaluates = Some(evaluated.clone());
                        plugins.trusted = false;
                        cx.notify();
                    })),
            );
        }
        let detailed = self.detailed.as_ref().filter(|(of, _)| *of == id);
        let detailed = detailed.map(|(_, lines)| {
            // A list as a page sets one: a dot before each line, in the room at its left.
            div()
                .my(look.text_sm)
                .pl(px(40.))
                .children(lines.iter().enumerate().map(|(at, line)| {
                    spoken_item(name(&format!("line {at}")), line.clone())
                        .relative()
                        .child(div().absolute().left(px(-16.)).child("•"))
                        .child(line.clone())
                }))
        });
        let confirming = self.confirming.as_ref() == Some(&id);
        let confirms = confirming.then(|| {
            let gone = id.clone();
            let question = format!("Uninstall {} from this CLI profile?", plugin.name);
            div().child(prose(name("question"), question, cx)).child(
                row()
                    .child(
                        Button::new(name("confirm"), "Confirm uninstall")
                            .disabled(busy || running)
                            .on_click(cx.listener(move |plugins, _, _, cx| {
                                plugins.run(Action::Uninstall { id: gone.clone() }, cx);
                            })),
                    )
                    .child(act(name("keep"), "Cancel", &look).on_click(cx.listener(
                        |plugins, _, _, cx| {
                            plugins.confirming = None;
                            cx.notify();
                        },
                    ))),
            )
        });
        let evaluates = self.evaluates.as_ref() == Some(&id);
        let evaluates = evaluates.then(|| self.evaluation(id.clone(), running, window, cx));
        let article = div()
            .px(px(2.))
            .py(px(12.))
            .border_b_1()
            .border_color(look.border)
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .child(
                row()
                    .child(
                        spoken(name("name"), plugin.name.clone())
                            .weight(600.)
                            .child(plugin.name.clone()),
                    )
                    .child(small("version", plugin.version.clone()))
                    .child(small("state", stands.into())),
            )
            .child(small(
                "scope",
                format!("{} · {}", plugin.scope, plugin.id).into(),
            ))
            .child(acts)
            .children(detailed)
            .children(confirms)
            .children(evaluates);
        measured(format!("plugin at {}", at + 1), article)
    }

    /// The form of a paid evaluation.
    fn evaluation(
        &mut self,
        id: SharedString,
        running: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = self.busy;
        let budget = self.forms(window, cx).budget.clone();
        budget.update(cx, |budget, cx| budget.set_disabled(busy, cx));
        let amount = self.budget(cx);
        let trusts = cx.processor(|plugins: &mut Self, trusted, _, cx| {
            plugins.trusted = trusted;
            cx.notify();
        });
        form(cx)
            .child(prose(
                "plugins/paid",
                "Can use this account’s paid usage.",
                cx,
            ))
            .child(labelled(
                "Evaluation budget (USD)",
                field("plugins/budget", "Evaluation budget (USD)", &budget).labelled(),
                10.,
                cx,
            ))
            .child(
                checkbox(
                    "plugins/trusted",
                    "I trust this plugin and its evaluation suite.",
                    self.trusted,
                )
                .disabled(busy)
                .on_change(trusts),
            )
            .child(
                div().flex().child(
                    Button::new("plugins/evaluate", "Run evaluation")
                        .disabled(busy || running || !self.trusted || amount.is_none())
                        .on_click(cx.listener(move |plugins, _, _, cx| {
                            let Some(max_cost_usd) = plugins.budget(cx) else {
                                return;
                            };
                            let operation_id = new_id();
                            plugins.evaluation = Some(operation_id.clone());
                            let id = id.clone();
                            let action = Action::Eval {
                                id,
                                operation_id,
                                max_cost_usd,
                                trusted: true,
                            };
                            plugins.run(action, cx);
                        })),
                ),
            )
            .into_any_element()
    }

    fn install(
        &mut self,
        running: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let still = self.busy || running;
        let id = self.forms(window, cx).install.clone();
        id.update(cx, |id, cx| id.set_disabled(still, cx));
        let named = id.read(cx).value().trim().to_owned();
        let install =
            cx.listener(|plugins: &mut Self, _, window, cx| plugins.install_named(window, cx));
        form(cx)
            .child(labelled(
                "Plugin identifier",
                field("plugins/id", "Plugin identifier", &id).labelled(),
                10.,
                cx,
            ))
            .child(
                div().flex().child(
                    Button::new("plugins/install", "Install plugin")
                        .disabled(still || named.is_empty())
                        .on_click(install),
                ),
            )
    }

    /// The folders and files that hold more plugins or skills for this chat alone.
    fn temporary(
        &mut self,
        running: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let unsent = self.selection.chat.is_none();
        let still = self.busy || running || unsent;
        let claude = self.selection.provider == Provider::Claude;
        let forms = self.forms(window, cx);
        let (dirs, urls, roots) = (forms.dirs.clone(), forms.urls.clone(), forms.roots.clone());
        for area in [&dirs, &urls, &roots] {
            area.update(cx, |area, cx| area.set_disabled(still, cx));
        }
        let toggle = cx.processor(|plugins: &mut Self, open, _, cx| {
            plugins.temporary_open = open;
            cx.notify();
        });
        let apply = cx.listener(|plugins: &mut Self, _, window, cx| {
            let forms = plugins.forms(window, cx);
            let [plugin_dirs, plugin_urls, skill_roots] =
                [&forms.dirs, &forms.urls, &forms.roots].map(|area| area.clone());
            let of = |area: Entity<TextareaState>, cx: &App| lines(&area.read(cx).value());
            let action = Action::Runtime {
                plugin_dirs: of(plugin_dirs, cx),
                plugin_urls: of(plugin_urls, cx),
                skill_roots: of(skill_roots, cx),
            };
            plugins.run(action, cx);
        });
        let label = "Temporary sources for this conversation";
        // Its line is as high as those around it.
        let line = look.text_sm * look.leading_normal;
        let above = look.half_leading(line, look.text_sm);
        let below = line - look.line(look.text_sm) - above;
        div().mt(px(18.)).child(
            disclosure("plugins/temporary", label, self.temporary_open)
                .heading(move |heading, cx| summary(heading, label, cx).pt(above).pb(below))
                .content(move |_, cx| {
                    let look = cx.look();
                    let area =
                        |id: &'static str, label: &'static str, state: &Entity<_>, cx: &App| {
                            labelled(
                                label,
                                text_area(id, label, state).rows(3).labelled(),
                                10.,
                                cx,
                            )
                        };
                    div()
                        .text_size(look.text_sm)
                        .leading(look.leading_normal)
                        .when(unsent, |this| {
                            this.child(prose("plugins/unsent", "Send a message first.", cx))
                        })
                        .map(|this| match claude {
                            true => this
                                .child(area(
                                    "plugins/dirs",
                                    "Plugin directories or zip files",
                                    &dirs,
                                    cx,
                                ))
                                .child(area("plugins/urls", "Plugin zip URLs", &urls, cx)),
                            false => this.child(area(
                                "plugins/roots",
                                "Additional skill directories",
                                &roots,
                                cx,
                            )),
                        })
                        .child(
                            div().flex().child(
                                Button::new("plugins/apply", "Apply temporary sources")
                                    .disabled(still)
                                    .on_click(apply),
                            ),
                        )
                })
                .on_change(toggle),
        )
    }

    /// Its plugins, those whose name, id or scope has `filter`.
    pub fn pieces(&mut self, filter: &str, running: bool, cx: &mut Context<Self>) -> Vec<Piece> {
        let plugins = cx.entity();
        if !self.is_supported() {
            return vec![Piece::new("plugins", |_, cx| {
                prose("plugins/none", "Unavailable for this agent.", cx)
            })];
        }
        let head = plugins.clone();
        let mut pieces = vec![Piece::new("plugins", move |_, cx| {
            head.update(cx, |plugins, cx| plugins.head(running, cx))
        })];
        let has = |plugin: &&Plugin| {
            let of = format!("{} {} {}", plugin.name, plugin.id, plugin.scope);
            of.to_lowercase().contains(filter)
        };
        let listed = self.answer.iter().flat_map(|answer| &answer.plugins);
        for (at, plugin) in listed.filter(has).enumerate() {
            let (of, plugin) = (plugins.clone(), plugin.clone());
            let key = format!("plugin/{}{}", plugin.id, plugin.scope);
            pieces.push(Piece::new(key, move |window, cx| {
                of.update(cx, |plugins, cx| {
                    plugins.plugin(&plugin, at, running, window, cx)
                })
            }));
        }
        let (install, temporary) = (plugins.clone(), plugins);
        pieces.push(Piece::new("plugins/install", move |window, cx| {
            install.update(cx, |plugins, cx| plugins.install(running, window, cx))
        }));
        pieces.push(Piece::new("plugins/temporary", move |window, cx| {
            temporary.update(cx, |plugins, cx| plugins.temporary(running, window, cx))
        }));
        pieces
    }
}

/// `.title` and `.actions`: what does not fit goes on in another line, whole.
fn row() -> Div {
    let row = div().flex().flex_wrap().items_center().gap(px(10.));
    row.whitespace_nowrap()
}

/// A button among the words of the tab, whose lines are as high as theirs.
fn act(id: impl Into<SharedString>, label: &'static str, look: &Tokens) -> Button {
    text_button(id, label).lines(look.leading_normal)
}

/// A paragraph of the tab, as 1.x's `p` is where nothing makes it quieter.
fn prose(id: impl Into<SharedString>, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let (look, text) = (cx.look(), text.into());
    spoken(id.into(), text.clone())
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .text_color(look.text_secondary)
        .child(text)
}

/// `.form`: fields one under another.
fn form(cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .mt(px(18.))
        .text_size(look.text_sm)
        .leading(look.leading_normal)
}
