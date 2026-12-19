use super::*;
use crate::contexts::actions::PluginView;

impl Contexts {
    fn run_plugin(&mut self, action: Plugin, w: &mut Window, cx: &mut Context<Self>) {
        self.state.plugin(action);
        self.flush(w, cx)
    }
    pub(super) fn install(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.editors.value(Field::Install, cx).trim().to_owned();
        if !id.is_empty() {
            self.run_plugin(Plugin::Install { id }, w, cx)
        }
    }
    fn budget(&self, cx: &App) -> Option<f64> {
        self.editors
            .value(Field::Budget, cx)
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.)
    }
    fn evaluate(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.edit.trusted
            && let Some(max_cost_usd) = self.budget(cx)
        {
            self.run_plugin(
                Plugin::Eval {
                    id: self.edit.evaluate.clone(),
                    operation_id: new_id(),
                    max_cost_usd,
                    trusted: self.edit.trusted,
                },
                w,
                cx,
            );
        }
    }
    fn apply_runtime(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let list = |field| lines(&self.editors.value(field, cx));
        self.run_plugin(
            Plugin::Runtime {
                plugin_dirs: list(Field::Directories),
                plugin_urls: list(Field::Urls),
                skill_roots: list(Field::Roots),
            },
            w,
            cx,
        )
    }
    fn temporary_sources(&self, mutable: bool, cx: &Context<Self>) -> Div {
        let mut form = col()
            .items_start()
            .w_full()
            .min_w_0()
            .mt(zoom_px(18.))
            .flex_none()
            .gap(zoom_px(8.))
            .child(self.disclosure(
                "temporary",
                "Temporary sources for this conversation",
                self.edit.sources,
                cx,
                |s, _, cx| {
                    s.edit.sources = !s.edit.sources;
                    cx.notify();
                },
            ));
        if self.edit.sources {
            let chat = self.state.selection.conversation_id.is_some();
            let editable = mutable && chat;
            if !chat {
                form = form.child(muted("Send a message first."))
            }
            if self.state.selection.settings.provider == Provider::Claude {
                form = form
                    .child(self.field(Field::Directories, !editable, cx))
                    .child(self.field(Field::Urls, !editable, cx))
            } else {
                form = form.child(self.field(Field::Roots, !editable, cx))
            }
            form = form.child(self.button(
                "apply-runtime",
                "Apply temporary sources",
                editable,
                cx,
                Self::apply_runtime,
            ));
        }
        form
    }
    fn evaluation(&self, mutable: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let check = self.edit.trusted;
        let name = "I trust this plugin and its evaluation suite.";
        let trust = command("trust-plugin", name, ButtonKind::Quiet)
            .justify_start()
            .text_color(rgb(p.sub))
            .gap(zoom_px(8.))
            .min_h(control_px(30.))
            .role(Role::CheckBox)
            .aria_toggled(if check { Toggled::True } else { Toggled::False })
            .child(icon(
                if check { "square-check" } else { "square" },
                16.,
                if check { p.accent } else { p.muted },
            ))
            .child(label(name, 12., p.sub).min_w_0());
        col()
            .w_full()
            .min_w_0()
            .mt(zoom_px(15.))
            .gap(zoom_px(10.))
            .items_start()
            .child(label(
                "Can use this account’s paid usage.",
                12.,
                token("warning"),
            ))
            .child(self.field(Field::Budget, !mutable, cx))
            .child(self.bind(trust, "trust", mutable, cx, |s, _, cx| {
                s.edit.trusted = !s.edit.trusted;
                cx.notify()
            }))
            .child(self.button(
                "evaluate",
                "Run evaluation",
                mutable && check && self.budget(cx).is_some(),
                cx,
                Self::evaluate,
            ))
    }
    fn plugin_item(&self, i: usize, plugin: &PluginView, cx: &Context<Self>) -> Div {
        let p = palette();
        let busy = self.state.plugins.busy;
        let mutable = !busy && !self.state.selection.running;
        let enabled = plugin.enabled == Some(true);
        let status = match plugin.enabled {
            Some(true) => "Enabled",
            Some(false) => "Disabled",
            None => "State unknown",
        };
        let details = plugin.id.clone();
        let toggle = details.clone();
        let remove = details.clone();
        let mut actions = strip()
            .child(self.link(
                &format!("plugin-details-{i}"),
                "Details",
                !busy,
                cx,
                move |s, w, cx| {
                    s.run_plugin(
                        Plugin::Details {
                            id: details.clone(),
                        },
                        w,
                        cx,
                    )
                },
            ))
            .child(self.link(
                &format!("plugin-toggle-{i}"),
                if enabled { "Disable" } else { "Enable" },
                mutable && plugin.enabled.is_some(),
                cx,
                move |s, w, cx| {
                    s.run_plugin(
                        Plugin::Toggle {
                            id: toggle.clone(),
                            enabled: !enabled,
                        },
                        w,
                        cx,
                    )
                },
            ))
            .when(!plugin.built_in, |row| {
                row.child(self.link(
                    &format!("remove-{i}"),
                    "Uninstall",
                    mutable,
                    cx,
                    move |s, _, cx| {
                        s.edit.confirming = remove.clone();
                        cx.notify()
                    },
                ))
            });
        if self.state.selection.settings.provider == Provider::Claude {
            let eval = plugin.id.clone();
            actions = actions.child(self.link(
                &format!("offer-eval-{i}"),
                "Evaluate",
                mutable,
                cx,
                move |s, _, cx| {
                    s.edit.evaluate = eval.clone();
                    s.edit.trusted = false;
                    cx.notify();
                },
            ));
        }
        let mut item = col()
            .flex_none()
            .w_full()
            .min_w_0()
            .py(zoom_px(12.))
            .px(zoom_px(2.))
            .gap(zoom_px(7.))
            .border_b_1()
            .border_color(rgba(token_rgba("border")))
            .child(
                strip()
                    .child(title(plugin.name.clone(), 12., p.txt).min_w_0())
                    .when(plugin.built_in, |d| d.child(muted("Built in")))
                    .child(muted(plugin.version.clone()))
                    .child(muted(status)),
            )
            .child(muted(format!("{} · {}", plugin.scope, plugin.id)))
            .child(actions);
        if let Some((id, details)) = &self.state.plugins.details
            && id == &plugin.id
        {
            item = item.child(
                col().w_full().pl(zoom_px(12.)).children(
                    details
                        .iter()
                        .map(|line| label(format!("•  {line}"), 12., p.sub).min_w_0()),
                ),
            );
        }
        if !plugin.built_in && self.edit.confirming == plugin.id {
            let id = plugin.id.clone();
            item = item
                .child(label(
                    format!("Uninstall {} from this CLI profile?", plugin.name),
                    12.,
                    p.txt,
                ))
                .child(
                    strip()
                        .child(self.button(
                            "confirm-remove",
                            "Confirm uninstall",
                            mutable,
                            cx,
                            move |s, w, cx| {
                                s.run_plugin(Plugin::Uninstall { id: id.clone() }, w, cx)
                            },
                        ))
                        .child(self.link("keep-plugin", "Cancel", !busy, cx, |s, _, cx| {
                            s.edit.confirming.clear();
                            cx.notify()
                        })),
                )
        }
        if self.edit.evaluate == plugin.id {
            item = item.child(self.evaluation(mutable, cx))
        }
        item
    }
    pub(super) fn plugins(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut body = col().min_w_0().w_full().items_start().pt(zoom_px(12.));
        if self.state.selection.settings.provider == Provider::Gemini {
            return body.child(muted("Unavailable for this agent."));
        }
        let plugins = &self.state.plugins;
        let running = self.state.selection.running;
        let mutable = !running && !plugins.busy;
        body = body
            .child(self.link(
                "plugins-refresh",
                "Refresh plugins",
                !plugins.busy,
                cx,
                |s, w, cx| s.run_plugin(Plugin::List {}, w, cx),
            ))
            .when(running, |d| d.child(muted("Wait for the reply to finish.")))
            .children(error(&plugins.error));
        if !plugins.notice.is_empty() {
            body = body.child(
                label(plugins.notice.clone(), 12., p.sub)
                    .id("plugin-status")
                    .role(Role::Status)
                    .my(zoom_px(6.)),
            )
        }
        if plugins.busy {
            let evaluating = plugins.evaluation.is_some();
            body = body.child(
                muted(if evaluating {
                    "Running plugin evaluation…"
                } else {
                    "Waiting for the selected CLI…"
                })
                .my(zoom_px(5.)),
            );
            if evaluating {
                body = body.child(self.button(
                    "cancel-eval",
                    "Cancel evaluation",
                    !plugins.cancelling,
                    cx,
                    |s, w, cx| {
                        s.state.cancel_evaluation(false);
                        s.flush(w, cx)
                    },
                ))
            }
        }
        if let Some(info) = &plugins.result {
            if info.plugins.is_empty() {
                body = body.child(muted("No plugins installed.").my(zoom_px(10.)))
            }
            let mut matches = false;
            for (i, item) in info.plugins.iter().enumerate() {
                if self.query.is_empty()
                    || format!("{} {} {}", item.name, item.id, item.scope)
                        .to_lowercase()
                        .contains(&self.query)
                {
                    matches = true;
                    body = body.child(self.plugin_item(i, item, cx))
                }
            }
            if !matches && !info.plugins.is_empty() {
                body = body.child(muted("No sources match this filter.").my(zoom_px(10.)))
            }
        }
        let has_id = !self.editors.value(Field::Install, cx).trim().is_empty();
        body.child(
            col()
                .items_start()
                .w_full()
                .mt(zoom_px(18.))
                .gap(zoom_px(10.))
                .child(self.field(Field::Install, !mutable, cx))
                .child(self.button(
                    "install",
                    "Install plugin",
                    mutable && has_id,
                    cx,
                    Self::install,
                )),
        )
        .child(self.temporary_sources(mutable, cx))
    }
}
