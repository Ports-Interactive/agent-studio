use super::*;

fn layout(width: f32) -> (Pixels, Pixels) {
    let indent = zoom_px(10.) + control_px(18.);
    let outer = zoom_px(if width < 480. { 28. } else { 40. }) + px(2.);
    let body = (px(width) - outer - indent).max(px(0.));
    let gap = zoom_px(10.);
    let count = (f32::from(body + gap) / f32::from(ui_px(220.) + gap))
        .floor()
        .max(1.);
    let card = ((body + gap) / count - gap).max(px(0.));
    (indent, card)
}

fn checked(value: bool) -> Toggled {
    if value { Toggled::True } else { Toggled::False }
}
fn check(value: bool, disabled: bool) -> Div {
    let p = palette();
    center()
        .size(control_px(18.))
        .flex_none()
        .rounded(radius(5.))
        .border_1()
        .border_color(rgba(token_rgba("border-hover")))
        .bg(rgba(token_rgba("input-bg")))
        .when(value, |d| {
            d.bg(rgb(p.accent)).border_color(rgb(p.accent)).child(
                svg()
                    .data(&include_bytes!("checked.svg")[..])
                    .size(control_px(12.))
                    .flex_none()
                    .text_color(rgb(p.accent_fg)),
            )
        })
        .when(!disabled, |d| {
            d.group_hover("balance-row", move |h| {
                if value {
                    let accent = rgb(token("accent-hover"));
                    h.bg(accent).border_color(accent)
                } else {
                    h.border_color(rgb(p.muted))
                }
            })
        })
}

impl Workspace {
    fn computer_caption<'a>(&'a self, environment: &str) -> (&'a str, bool) {
        let fleet = &self.store.meta.fleet;
        let Some(env) = fleet.environment(environment) else {
            return ("Unknown computer", false);
        };
        if env.platform == "wsl" && !env.string("discoveredOn").is_empty() {
            return (&env.name, true);
        }
        let name = fleet
            .computers
            .iter()
            .find(|c| c.id == env.computer_id)
            .map_or("Unknown computer", |c| c.name.as_str());
        let server = self
            .link
            .computers
            .get(environment)
            .is_some_and(|p| p.features.iter().any(|f| f == "server"));
        #[cfg(not(target_family = "wasm"))]
        let server = server
            || (environment == self.environment && self.native.as_ref().is_some_and(|n| n.server));
        (name, server)
    }
    fn account_dot(&self, owner: &str) -> Div {
        let color = self
            .store
            .meta
            .list("accountColors")
            .iter()
            .find(|v| v["accountId"] == owner)
            .and_then(|v| v["color"].as_str())
            .unwrap_or("blue");
        div()
            .size(zoom_px(8.))
            .flex_none()
            .rounded_full()
            .bg(rgb(crate::appearance::account_color(color)))
    }
}

impl Studio {
    fn balance_checkbox(
        &self,
        toggle: Toggle,
        name: &str,
        value: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = match &toggle {
            Toggle::Enabled => "balance-accounts".to_owned(),
            Toggle::Include(id) => format!("balance-{id}"),
        };
        let disabled = self.ws().balance.busy;
        self.action_base(id, name.to_owned(), cx, move |s, w, cx| {
            if !disabled {
                s.change_balance(&toggle, w, cx);
            }
        })
        .role(Role::CheckBox)
        .aria_toggled(checked(value))
        .group("balance-row")
        .min_w_0()
        .max_w_full()
        .gap(zoom_px(10.))
        .min_h(control_px(if touch_controls() { 36. } else { 20. }))
        .when(disabled, |d| {
            d.cursor_default()
                .tab_stop(false)
                .aria_disabled(true)
                .opacity(0.56)
        })
        .child(check(value, disabled))
    }

    fn balance_computer(
        &self,
        group: &quota::BalanceGroup<'_>,
        excluded: &HashSet<String>,
        width: Pixels,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ws = self.ws();
        let p = palette();
        let (name, server) = ws.computer_caption(group.environment_id);
        let provider = group.provider;
        let key = format!("balance-{}-{}", provider.id(), group.environment_id);
        let readings = group
            .connections
            .iter()
            .filter(|c| ws.balance_included(c, excluded))
            .map(|c| ws.account_reading(provider, c))
            .collect::<Vec<_>>();
        let mut body = col()
            .id(key.clone())
            .role(Role::Group)
            .aria_label(name.to_owned())
            .flex_none()
            .min_w_0()
            .w(width)
            .max_w_full()
            .pt(zoom_px(11.))
            .px(zoom_px(12.))
            .pb(zoom_px(13.))
            .gap(zoom_px(9.))
            .rounded(radius(10.))
            .border_1()
            .border_color(rgba(token_rgba("border")))
            .bg(rgba(token_rgba("surface-2")))
            .child(
                row()
                    .id(format!("{key}-heading"))
                    .role(Role::Heading)
                    .aria_label(name.to_owned())
                    .gap(zoom_px(7.))
                    .min_w_0()
                    .w_full()
                    .mb(zoom_px(1.))
                    .child(icon(
                        if server { "server" } else { "monitor" },
                        14.,
                        p.muted,
                    ))
                    .child(
                        label(name.to_owned(), 12., p.sub)
                            .font_weight(FontWeight::MEDIUM)
                            .flex_1()
                            .min_w_0(),
                    ),
            )
            .children(ws.pool_bars(provider, &key, &readings, None));
        for c in &group.connections {
            let account = ws.store.meta.fleet.account(&c.account_id);
            let name = account.map_or("", |a| a.name.as_str());
            let sign_in =
                ws.status(&c.id)["installed"] == true && ws.status(&c.id)["auth"] == "login";
            let checkbox = self
                .balance_checkbox(
                    Toggle::Include(c.id.clone()),
                    name,
                    !excluded.contains(&c.id),
                    cx,
                )
                .child(ws.account_dot(&c.account_id).mr(zoom_px(-4.)))
                .child(
                    row()
                        .flex_wrap()
                        .min_w_0()
                        .flex_shrink(1.)
                        .gap_x(zoom_px(8.))
                        .child(label(name.to_owned(), 13., p.txt).min_w_0().max_w_full())
                        .when(sign_in, |d| d.child(label("Sign-in needed", 11., p.orange))),
                )
                .when(sign_in, |d| d.aria_description("Sign-in needed"));
            body = body.child(checkbox)
        }
        body
    }

    pub(in crate::workspace) fn balance_settings(&self, width: f32, cx: &Context<Self>) -> Div {
        let ws = self.ws();
        let p = palette();
        let enabled = ws.balance_enabled();
        let name = "Start on the least used account";
        let mut body = self.setting("scale", "New chats", width).child(
            self.balance_checkbox(Toggle::Enabled, name, enabled, cx)
                .child(label(name, 13., p.txt).min_w_0().flex_shrink(1.)),
        );
        if enabled {
            let groups = quota::balance_groups(&ws.store.meta.fleet);
            if !groups.is_empty() {
                let (indent, card) = layout(width);
                let mut agents = col()
                    .id("balance-groups")
                    .role(Role::Group)
                    .aria_label("Accounts new chats start on")
                    .mt(zoom_px(2.))
                    .ml(indent)
                    .mb(zoom_px(2.))
                    .gap(zoom_px(18.))
                    .min_w_0();
                let excluded = ws.balance_excluded();
                for group in groups.chunk_by(|a, b| a.provider == b.provider) {
                    let provider = group[0].provider;
                    let agent = provider.name();
                    let key = format!("balance-agent-{}", provider.id());
                    let section = col()
                        .id(key.clone())
                        .role(Role::Group)
                        .aria_label(agent)
                        .gap(zoom_px(10.))
                        .min_w_0()
                        .w_full()
                        .child(
                            row()
                                .id(format!("{key}-name"))
                                .role(Role::Heading)
                                .aria_label(agent)
                                .gap(zoom_px(8.))
                                .child(
                                    provider_mark(provider.id(), None, 22.)
                                        .border_1()
                                        .border_color(rgba(
                                            (token(match provider.id() {
                                                "claude" => "model-opus",
                                                "gemini" => "art-gemini-1",
                                                _ => "art-gpt-2",
                                            }) << 8)
                                                | 51,
                                        )),
                                )
                                .child(title(agent, 13., p.txt)),
                        )
                        .child(
                            row()
                                .w_full()
                                .min_w_0()
                                .items_stretch()
                                .gap(zoom_px(10.))
                                .flex_wrap()
                                .children(
                                    group
                                        .iter()
                                        .map(|g| self.balance_computer(g, &excluded, card, cx)),
                                ),
                        );
                    agents = agents.child(section);
                }
                body = body.child(agents);
            }
        }
        if ws.balance.failed {
            body = body.child(
                label("The setting could not be saved.", 12., token("danger"))
                    .id("balance-error")
                    .role(Role::Alert),
            );
        }
        body
    }
}
