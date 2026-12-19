//! Account choices use execution-environment and provider boundaries. A
//! switch in a running chat edits the *next* reply, never the current run.
use super::*;
use studio_domain::Connection;
use studio_usage::LimitSlot;

const PROVIDERS: [Provider; 3] = [Provider::Codex, Provider::Claude, Provider::Gemini];

impl Workspace {
    pub(in crate::workspace) fn computer_id(&self) -> &str {
        let fleet = &self.store.meta.fleet;
        if let Some(place) = self.location() {
            return location::computer_id(fleet, place);
        }
        if self.selected().is_none() && !self.fresh.computer_id.is_empty() {
            return &self.fresh.computer_id;
        }
        let environment = fleet
            .connection(self.connection())
            .map_or(self.environment.as_str(), |c| &c.environment_id);
        fleet.environment(environment).map_or("", location::view)
    }
    pub(in crate::workspace) fn environment_online(&self, environment: &str) -> bool {
        let target = self.store.meta.fleet.host_of(environment);
        (!cfg!(target_family = "wasm") && self.environment == target)
            || (self.link.connected()
                && self
                    .link
                    .computers
                    .get(target)
                    .is_some_and(|peer| peer.online))
    }
    fn scoped(&self, connection: &Connection) -> bool {
        let fleet = &self.store.meta.fleet;
        if let Some(place) = self.location() {
            return location::target(fleet, place)
                .is_some_and(|host| host.id == connection.environment_id);
        }
        fleet
            .environment(&connection.environment_id)
            .is_some_and(|host| location::view(host) == self.computer_id())
    }
    fn offered(&self, c: &Connection) -> bool {
        self.environment_online(&c.environment_id)
            && if self.status(&c.id).is_null() {
                self.local(&c.id)
            } else {
                self.status(&c.id)["installed"] == true
            }
    }
    pub(super) fn sign_in_needed(&self, id: &str) -> bool {
        let status = self.status(id);
        status["installed"] == true && status["auth"] == "login"
    }
    pub(in crate::workspace) fn agent_choices(&self) -> Vec<Choice> {
        let fleet = &self.store.meta.fleet;
        let saved = self.selected().is_some();
        let mut options = Vec::new();
        for provider in PROVIDERS {
            if saved && provider != self.settings().provider {
                continue;
            }
            let available: Vec<_> = fleet
                .connections
                .iter()
                .filter(|c| {
                    self.scoped(c)
                        && self.provider(&c.id) == Some(provider)
                        && (self.offered(c) || (saved && c.id == self.connection()))
                })
                .collect();
            if available.is_empty() && saved {
                options.push(
                    Choice::new(self.connection().to_owned(), provider.name())
                        .icon(provider.id())
                        .detail("Unavailable on this computer")
                        .disabled(true),
                );
                continue;
            }
            let many = available.len() > 1;
            for c in available {
                let Some(account) = fleet.account(&c.account_id) else {
                    continue;
                };
                let name = if many {
                    format!("{} · {}", provider.name(), account.name)
                } else {
                    provider.name().into()
                };
                let mut option = Choice::new(c.id.clone(), name).icon(provider.id());
                if many {
                    let color = self
                        .store
                        .meta
                        .list("accountColors")
                        .iter()
                        .find(|item| item["accountId"] == account.id)
                        .and_then(|item| item["color"].as_str())
                        .unwrap_or("blue");
                    option = option.mark(color.to_string());
                }
                if !self.offered(c) {
                    option = option
                        .detail(if many {
                            "Unavailable connection"
                        } else {
                            "Unavailable on this computer"
                        })
                        .disabled(true);
                } else if self.sign_in_needed(&c.id) {
                    option = option
                        .detail("Sign-in needed")
                        .attention(true)
                        .title("Choosing this account opens Connections to sign in to it");
                } else if self.status(&c.id).is_null() {
                    option = option.detail("Checking availability…");
                }
                options.push(option);
            }
        }
        options
    }
    pub(super) fn selected_agent_name(&self) -> (String, Option<&str>) {
        let provider = self.settings().provider;
        let fleet = &self.store.meta.fleet;
        let named = fleet
            .connections
            .iter()
            .filter(|c| {
                self.scoped(c)
                    && self.provider(&c.id) == Some(provider)
                    && (self.offered(c) || (self.selected().is_some() && c.id == self.connection()))
            })
            .nth(1)
            .is_some();
        if named && let Some(account) = fleet.owner(self.connection()) {
            let color = self
                .store
                .meta
                .list("accountColors")
                .iter()
                .find(|n| n["accountId"] == account.id)
                .and_then(|n| n["color"].as_str())
                .unwrap_or("blue");
            return (
                format!("{} · {}", provider.name(), account.name),
                Some(color),
            );
        }
        (provider.name().to_owned(), None)
    }
    pub(in crate::workspace) fn can_switch_account(&self) -> bool {
        let provider = self.settings().provider;
        self.selected().is_some()
            && matches!(provider, Provider::Codex | Provider::Claude)
            && self.store.meta.fleet.connections.iter().any(|c| {
                c.id != self.connection()
                    && self.scoped(c)
                    && self.provider(&c.id) == Some(provider)
                    && self.offered(c)
            })
    }
    pub(in crate::workspace) fn agent_picker_open(&self, cx: &App) -> bool {
        self.writing
            .header
            .menus
            .as_ref()
            .is_some_and(|menus| menus.agent.read(cx).is_open())
    }
    pub(super) fn agent_enabled(&self, cx: &App) -> bool {
        self.ready
            && !self.worker(cx)
            && !self.starting()
            && self.writing.header.pending.is_none()
            && if self.selected().is_none() {
                self.location().is_some() || cfg!(target_family = "wasm")
            } else {
                self.can_switch_account()
            }
    }
    pub(super) fn agent_tooltip(&self) -> String {
        let lead = if self.selected().is_some() {
            if self.can_switch_account() {
                "Another account applies to the next message. "
            } else {
                "Fixed for this conversation. "
            }
        } else if self.account_chosen_by_usage() {
            "Account chosen by usage. "
        } else {
            ""
        };
        let action = if self.settings().flag("planMode") {
            "Plan mode: proposes changes before making them."
        } else {
            "Full access: tools run without approval prompts."
        };
        format!("{lead}{action}")
    }
}
impl Studio {
    pub(in crate::workspace) fn open_agent_picker(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ws().agent_enabled(cx) {
            return;
        }
        self.setup_header(w, cx);
        if let Some(menu) = &self.ws().writing.header.menus {
            menu.agent.update(cx, |p, cx| p.show(w, cx))
        }
    }
    pub(super) fn pick_agent(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        if !ws.agent_enabled(cx) || !ws.agent_choices().iter().any(|c| !c.disabled && c.id == id) {
            return;
        }
        let needs = ws.sign_in_needed(id);
        self.choose_account(id, w, cx);
        if needs && self.ws().connection() == id {
            self.open_connections(id, w, cx);
        }
        cx.notify();
    }
    pub(super) fn refresh_agents(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let choices = ws.agent_choices();
        let environment = ws.location().map(|loc| loc.target().to_owned());
        let chat = ws.active.clone();
        let session = self.session;
        let serial = ws.writing.header.agent_open.wrapping_add(1);
        self.ws_mut().writing.header.agent_open = serial;
        for c in choices.iter().filter(|c| !c.disabled) {
            let id = c.id.as_ref();
            if self.ws().local(id)
                && matches!(
                    self.ws().provider(id),
                    Some(Provider::Codex | Provider::Claude)
                )
            {
                self.check_account(id.to_owned(), w, cx);
            }
            if self.ws().authenticated(id) {
                let mut settings = self.ws().usage_settings(id);
                settings.model.clear();
                self.poll_usage(settings, false, None, w, cx);
            }
        }
        cx.spawn_in(w, async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_secs(60))
                .await;
            let _ = weak.update_in(app, |s, w, cx| {
                if s.session == session
                    && s.ws().active == chat
                    && s.ws().writing.header.agent_open == serial
                    && s.ws().agent_picker_open(cx)
                    && s.ws().location().map(Location::target) == environment.as_deref()
                    && s.visible_workspace(w)
                {
                    s.refresh_agents(w, cx);
                }
            });
        })
        .detach();
    }
}
#[derive(IntoElement)]
pub(super) struct Bars {
    pub owner: WeakEntity<Studio>,
    pub account: SharedString,
    pub stacked: bool,
    pub columns: Rc<RefCell<Vec<LimitSlot>>>,
}
impl RenderOnce for Bars {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let group = self.owner.upgrade().and_then(|owner| {
            let cols = self.columns.borrow();
            owner.read(cx).picker_quota(
                &self.account,
                (!self.stacked).then_some(cols.as_slice()),
                false,
            )
        });
        div()
            .min_w_0()
            .w_full()
            .when(self.stacked, |d| d.pl(zoom_px(36.)).pt(zoom_px(3.)))
            .children(group)
    }
}
