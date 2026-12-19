use super::*;

impl Installation {
    fn short(&self) -> String {
        match self.phase {
            Phase::Updated => self
                .previous
                .as_deref()
                .map_or_else(|| "Updated".into(), |s| format!("Updated from {s}")),
            Phase::Checking => "Checking for updates…".into(),
            Phase::Current => "Up to date".into(),
            Phase::Waiting => "Update waiting".into(),
            Phase::Failed => "Update failed".into(),
            Phase::Busy | Phase::Managed | Phase::Blocked => "Not updated automatically".into(),
        }
    }
    fn summary(&self, time: &str) -> String {
        let name = name(self.provider);
        let message = self.message.as_deref();
        match self.phase {
            Phase::Checking => format!("Checking for a newer {name}…"),
            Phase::Current => {
                let summary = message.unwrap_or("Up to date.");
                if time.is_empty() {
                    summary.into()
                } else {
                    format!("{summary} Checked {time}.")
                }
            }
            Phase::Updated => {
                let previous = self
                    .previous
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map_or(String::new(), |s| format!(" from {s}"));
                let at = if time.is_empty() {
                    String::new()
                } else {
                    format!(" at {time}")
                };
                let version = self.version.as_deref().unwrap_or("a newer version");
                format!("Updated{previous} to {version}{at}.")
            }
            Phase::Waiting | Phase::Busy | Phase::Managed | Phase::Blocked => message
                .unwrap_or("Agent Studio leaves this installation as it is.")
                .into(),
            Phase::Failed => {
                message.map_or_else(|| format!("{name} could not update."), ToOwned::to_owned)
            }
        }
    }
    fn summary_for(&self, ws: &Workspace) -> String {
        let time = self
            .checked_at
            .filter(|n| *n > 0)
            .map(|n| ws.calendar.time(&domain::iso(n)))
            .unwrap_or_default();
        self.summary(&time)
    }
}

impl Workspace {
    pub(in crate::workspace) fn cli_version(
        &self,
        env: &Environment,
        provider: Provider,
    ) -> Option<Div> {
        if !self.local_inventory(env) {
            return None;
        }
        let item = self
            .clis
            .updates
            .current
            .as_ref()?
            .find(&env.id, provider)?;
        let p = palette();
        let summary = item.summary_for(self);
        let version = item.version.clone().unwrap_or_else(|| "unknown".into());
        Some(
            row()
                .w_full()
                .gap(zoom_px(10.))
                .flex_wrap()
                .child(label("Version", 12., p.muted).flex_none())
                .child(
                    label(version, 12., p.sub)
                        .font_family(code_font())
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    label(
                        item.short(),
                        12.,
                        if item.phase == Phase::Failed {
                            p.alert
                        } else {
                            p.muted
                        },
                    )
                    .id(format!("cli-update-{}-{}", env.id, provider.id()))
                    .tooltip(move |w, cx| Tooltip::new(summary.clone()).build(w, cx)),
                ),
        )
    }
}

impl Studio {
    pub(in crate::workspace) fn cli_update_card(
        &self,
        width: f32,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let ws = self.ws();
        if ws.native.as_ref().is_none_or(|host| host.server)
            || native::installed_verification().is_some()
        {
            return None;
        }
        let p = palette();
        let updates = &ws.clis.updates;
        let mut card = self.setting("terminal", "CLI updates", width);
        if let Some(current) = &updates.current {
            let disabled = updates.busy;
            let mut switches = col().w_full().gap(zoom_px(6.));
            for provider in [Provider::Claude, Provider::Codex, Provider::Gemini] {
                let checked = current.automatic.enabled(provider);
                let title = format!("Update {} automatically", name(provider));
                switches = switches.child(
                    self.action(
                        format!("cli-automatic-{}", provider.id()),
                        title.clone(),
                        cx,
                        move |s, w, cx| {
                            if !disabled {
                                s.cli_action(Action::Automatic(provider, !checked), w, cx);
                            }
                        },
                    )
                    .role(Role::CheckBox)
                    .aria_toggled(if checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .min_h(control_px(28.))
                    .gap(zoom_px(8.))
                    .w_full()
                    .when(disabled, |d| crate::controls::unavailable(d).opacity(0.55))
                    .child(
                        center()
                            .size(control_px(16.))
                            .flex_none()
                            .rounded(radius(4.))
                            .border_1()
                            .border_color(rgb(if checked { p.accent_strong } else { p.dim }))
                            .when(checked, |d| {
                                d.bg(rgb(p.accent)).child(icon("check", 13., p.accent_fg))
                            }),
                    )
                    .child(label(title, 13., p.txt).min_w_0().flex_1()),
                );
            }
            card = card
                .child(switches)
                .when_some(current.notice.as_ref(), |d, notice| {
                    d.child(label(notice.clone(), 12., p.sub).w_full())
                });
            if current.statuses.is_empty() {
                card = card.child(label("Not checked yet.", 12., p.muted));
            } else {
                let mut rows = col().w_full().gap(zoom_px(8.));
                let fleet = &ws.store.meta.fleet;
                for item in &current.statuses {
                    let env = fleet
                        .environment(&item.environment_id)
                        .map(|place| domain::accounts::display_name(fleet, place))
                        .unwrap_or("This computer");
                    let version = item
                        .version
                        .clone()
                        .unwrap_or_else(|| "Version unknown".into());
                    let row_title = row()
                        .w_full()
                        .flex_wrap()
                        .gap(zoom_px(9.))
                        .child(title(name(item.provider), 13., p.txt))
                        .child(label(env.to_owned(), 12., p.sub).min_w_0().truncate())
                        .child(
                            label(version, 12., p.sub)
                                .font_family(code_font())
                                .min_w_0()
                                .truncate(),
                        );
                    rows = rows.child(
                        col()
                            .w_full()
                            .gap(zoom_px(4.))
                            .px(zoom_px(12.))
                            .py(zoom_px(10.))
                            .rounded(radius(10.))
                            .border_1()
                            .border_color(rgb(p.line))
                            .child(row_title)
                            .child(
                                label(
                                    item.summary_for(ws),
                                    12.,
                                    if item.phase == Phase::Failed {
                                        p.alert
                                    } else {
                                        p.muted
                                    },
                                )
                                .w_full(),
                            ),
                    );
                }
                card = card.child(rows);
            }
            let checking = updates.busy || current.checking();
            let action = if checking {
                row()
                    .gap(zoom_px(8.))
                    .h(control_px(32.))
                    .child(spinning(self.motion, p.muted).size(control_px(13.)))
                    .child(label("Checking…", 13., p.muted))
            } else {
                row().child(self.pill(
                    "check-cli-updates",
                    "Check for updates",
                    false,
                    cx,
                    |s, w, cx| s.cli_action(Action::Check, w, cx),
                ))
            };
            card = card.child(action);
        } else if updates.reading {
            card = card.child(label("Checking…", 12., p.muted));
        }
        if let Some(error) = &updates.error {
            let color = if updates.current.is_none() {
                p.muted
            } else {
                p.alert
            };
            card = card.child(label(error.clone(), 12., color).w_full());
        }
        Some(card)
    }
}

#[cfg(test)]
mod tests {
    use super::{Installation, Phase, Provider};
    #[test]
    fn summaries_keep_the_version_and_provider_reason() {
        let mut item = Installation {
            provider: Provider::Claude,
            environment_id: "host".into(),
            phase: Phase::Updated,
            version: Some("2.0.49".into()),
            previous: Some("2.0.48".into()),
            checked_at: None,
            message: None,
        };
        assert_eq!(item.short(), "Updated from 2.0.48");
        assert_eq!(
            item.summary("12:27"),
            "Updated from 2.0.48 to 2.0.49 at 12:27."
        );
        item.phase = Phase::Current;
        assert_eq!(item.summary("12:28"), "Up to date. Checked 12:28.");
        item.phase = Phase::Failed;
        assert_eq!(item.summary(""), "Claude Code could not update.");
        item.message = Some("No release received.".into());
        assert_eq!(item.summary(""), "No release received.");
        item.phase = Phase::Managed;
        assert_eq!(item.short(), "Not updated automatically");
        assert_eq!(item.summary(""), "No release received.");
    }
}
