//! How the MCP servers of the profile look: each by how it stands, with the sign-in it asks for or what
//! turns it on and off, and behind its three dots what else can be done with it; the sign-in under way,
//! and what adds one.
use super::{Answer, OWN, Servers};
use crate::{
    context::{
        parts::{Pressed as _, labelled, named, open_link, quiet, trouble},
        reads::checked,
    },
    kit::{
        self, Child, El, Press, area, cancel, dialog, el, field, go, ib, icon, item, menu,
        shut_dialog, sure, tabs,
    },
    model::{
        Provider,
        sources::{Kind, Source, Standing},
    },
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Entity, IntoElement, Render, SharedString, Window,
};
use serde_json::{Value, json};

const ADD: &str = "add-server";
const SESSION: &str = "session-servers";

impl Servers {
    /// How a server stands: as the live session says, else as the profile has it.
    fn standing(&self, entry: &Source) -> Standing {
        let live = self.answer.iter().flat_map(|answer| &answer.servers);
        let mut live = live.filter(|live| live.name == entry.name);
        live.next().map_or(entry.status, |live| live.status)
    }

    /// What the CLI answered, and the sign-in it waits for.
    fn operation(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) -> El {
        let own = el("div.pr-note").key("servers/operation").role("status");
        let own = own.child(el("p").child(answer.message.clone()));
        if !answer.is_pending() {
            return own;
        }
        let codex = self.selection.provider == Provider::Codex;
        let mut acts = el("div.acts");
        if let Some(url) = answer.authorization_url.clone() {
            let copied = url.clone();
            acts = acts
                .child(go("Open the page").key("servers/open").press(cx.pressed(
                    move |servers: &mut Self, cx| {
                        if !open_link(&url, cx) {
                            servers.error = Some("Could not open sign-in. Try again.".into());
                            cx.notify();
                        }
                    },
                )))
                .child(
                    ib("copy", "Copy the link")
                        .key("servers/copy")
                        .press(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                            kit::tell("Copied.", cx);
                        }),
                );
        }
        let waits = self.waits.clone();
        acts = acts.child(
            el("button.soft")
                .key("servers/cancel")
                .disabled(self.busy)
                .child("Cancel")
                .press(cx.pressed(move |servers: &mut Self, cx| {
                    servers.ask(
                        json!({ "kind": "cancel", "operationId": waits.clone() }),
                        cx,
                    );
                })),
        );
        let own = own.child(acts);
        let own = match codex {
            true => own.child(el("small").child("On another computer, open the link there.")),
            false => own,
        };
        if !answer.callback_allowed {
            return own;
        }
        // Where the page's address goes when the browser could not bring it back itself.
        let open = self.callback_open;
        let toggles = el("button.quiet.turn-line")
            .key("servers/callback")
            .expanded(open)
            .child(
                icon("chevron-right", 13.)
                    .class("turn")
                    .class_if(open, "down"),
            )
            .child("The page did not come back")
            .press(cx.pressed(|servers: &mut Self, cx| {
                servers.callback_open = !servers.callback_open;
                cx.notify();
            }));
        let own = own.child(toggles);
        if !open {
            return own;
        }
        let callback = self.forms(window, cx).callback.clone();
        let given = !callback.read(cx).value().is_empty();
        let asks = "The address it ended at";
        own.child(labelled(
            asks,
            field(&callback, asks).key("servers/address"),
        ))
        .child(
            el("div.acts").child(
                el("button.soft")
                    .key("servers/finish")
                    .disabled(self.busy || !given)
                    .child("Finish")
                    .press(cx.pressed(|servers: &mut Self, cx| servers.finish(cx))),
            ),
        )
    }

    fn asks(servers: &Entity<Self>, asked: Value, cx: &mut App) {
        servers.update(cx, |servers, cx| servers.ask(asked, cx));
    }

    /// What else can be done with a server.
    fn more(
        servers: &Entity<Self>,
        name: &SharedString,
        press: &Press,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (servers, name) = (servers.clone(), name.clone());
        menu("server", press).ends().label(name.clone()).open(
            move |_, cx| {
                let own = servers.read(cx);
                let (held, unsent) = (own.is_held(cx), own.selection.chat.is_none());
                let claude = own.selection.provider == Provider::Claude;
                let does = |kind: &'static str| {
                    let (servers, name) = (servers.clone(), name.clone());
                    move |_: &mut Window, cx: &mut App| {
                        Self::asks(&servers, json!({ "kind": kind, "name": name }), cx);
                    }
                };
                let mut all: Vec<Child> = vec![
                    item("Sign in")
                        .icon("key-round")
                        .off(held)
                        .press(does("authenticate"))
                        .into(),
                ];
                if claude {
                    let again = item("Connect again").icon("refresh-cw").off(held || unsent);
                    all.push(again.press(does("reconnect")).into());
                    let there = item("Sign in on its computer").icon("monitor").off(held);
                    all.push(there.press(does("login")).into());
                }
                let leaves = does("logout");
                let title = format!("Sign out of {name}?");
                all.push(el("hr").into());
                all.push(
                    item("Sign out")
                        .icon("log-out")
                        .danger()
                        .off(held)
                        .press(move |window, cx| {
                            let leaves = leaves.clone();
                            sure(title.clone(), "Sign out")
                                .danger()
                                .text("Its saved sign-in goes from this profile.")
                                .ask(leaves, window, cx);
                        })
                        .into(),
                );
                all
            },
            window,
            cx,
        );
    }

    fn server(&mut self, entry: &Source, cx: &mut Context<Self>) -> El {
        let held = self.is_held(cx);
        let standing = self.standing(entry);
        let off = standing == Standing::Disabled;
        let needs = matches!(standing, Standing::NeedsAuth | Standing::NeedsReview);
        let failed = standing == Standing::Failed;
        let own = entry.name == OWN;
        let parts = [
            standing.name().to_owned(),
            entry.scope.to_string(),
            entry.detail.to_string(),
        ];
        let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        let dot = el("i.state-dot")
            .class_if(standing == Standing::Connected, "ok")
            .class_if(needs || failed, "warn");
        let row = el("div.line")
            .key(SharedString::from(format!("server/{}", entry.name)))
            .title(parts.join(", "))
            .child(dot)
            .child(named(
                entry.name.clone(),
                parts[..parts.len().min(2)].join(", "),
            ));
        if own {
            return row;
        }
        let name = entry.name.clone();
        let row = match needs {
            true => row.child(
                el("button.soft.small")
                    .key(SharedString::from(format!("server/{name}/sign-in")))
                    .says(format!("Sign in to {name}"))
                    .disabled(held)
                    .child("Sign in")
                    .press(cx.pressed({
                        let name = name.clone();
                        move |servers: &mut Self, cx| {
                            servers.ask(json!({ "kind": "authenticate", "name": name }), cx);
                        }
                    })),
            ),
            // Only Claude Code turns one off for a chat, while that is idle.
            false if self.selection.provider == Provider::Claude => {
                let name = name.clone();
                let held = held || self.selection.chat.is_none();
                row.child(checked(&entry.name, !off, held).press(cx.pressed(
                    move |servers: &mut Self, cx| {
                        let toggle = json!({ "kind": "toggle", "name": name, "enabled": off });
                        servers.ask(toggle, cx);
                    },
                )))
            }
            false => row,
        };
        let servers = cx.entity();
        row.child(
            ib("ellipsis", "More")
                .key(SharedString::from(format!("server/{name}/more")))
                .says(format!("More of {name}"))
                .press(move |press, window, cx| Self::more(&servers, &name, press, window, cx)),
        )
    }

    /// The servers `found` in the profile and those the live session has beside them.
    pub fn draw(
        &mut self,
        found: Vec<Source>,
        loading: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Child> {
        if self.selection.provider == Provider::Gemini {
            return vec![quiet("This agent tells of none.").into()];
        }
        let mut all: Vec<Child> = Vec::new();
        all.extend(self.error.clone().map(|error| Child::from(trouble(error))));
        if let Some(answer) = self
            .answer
            .clone()
            .filter(|answer| !answer.message.is_empty())
        {
            all.push(self.operation(answer, window, cx).into());
        }
        let live = self.answer.iter().flat_map(|answer| answer.servers.clone());
        let live = live.filter(|live| !found.iter().any(|entry| entry.name == live.name));
        let live: Vec<Source> = live
            .map(|live| Source {
                name: live.name,
                kind: Kind::Mcps,
                scope: "Live session".into(),
                status: live.status,
                ..Source::default()
            })
            .collect();
        let rows: Vec<Source> = found.into_iter().chain(live).collect();
        if rows.is_empty() {
            all.push(quiet(if loading { "Reading…" } else { "None." }).into());
        }
        for entry in &rows {
            all.push(self.server(entry, cx).into());
        }
        if self.is_running(cx) {
            all.push(quiet("Once this reply has ended they can be changed.").into());
        }
        let servers = cx.entity();
        let adds = el("button.soft")
            .key("servers/add")
            .disabled(self.is_held(cx))
            .child(icon("plus", 14.))
            .child("Add a server")
            .press({
                let servers = servers.clone();
                move |_, window, cx| Add::open(&servers, window, cx)
            });
        let codex = self.selection.provider == Provider::Codex;
        let more = ib("ellipsis", "More")
            .key("servers/more")
            .press(move |press, window, cx| {
                let servers = servers.clone();
                menu("server", press).ends().label("Servers").open(
                    move |_, cx| {
                        let own = servers.read(cx);
                        let (held, unsent) = (own.is_held(cx), own.selection.chat.is_none());
                        let does = |kind: &'static str| {
                            let servers = servers.clone();
                            move |_: &mut Window, cx: &mut App| {
                                Self::asks(&servers, json!({ "kind": kind }), cx);
                            }
                        };
                        let again = item("Ask how they stand").icon("refresh-cw").off(held);
                        let mut all: Vec<Child> = vec![again.press(does("status")).into()];
                        match codex {
                            true => {
                                let reload = item("Read the configuration again").icon("file-code");
                                all.push(reload.off(held).press(does("reload")).into());
                            }
                            false => {
                                let own = servers.clone();
                                let session = item("Servers of this chat alone").icon("code");
                                let session = session.off(held || unsent);
                                all.push(
                                    session
                                        .press(move |window, cx| Session::open(&own, window, cx))
                                        .into(),
                                );
                            }
                        }
                        all
                    },
                    window,
                    cx,
                );
            });
        all.push(el("div.acts").child(adds).child(more).into());
        all
    }
}

/// The server to add, in a dialog.
struct Add(Entity<Servers>);

impl Add {
    fn open(servers: &Entity<Servers>, window: &mut Window, cx: &mut App) {
        servers.update(cx, |servers, cx| {
            servers.adding = true;
            servers.error = None;
            servers.forms(window, cx);
        });
        let own = servers.clone();
        let view = cx.new(|cx| {
            // It is gone once the CLI took the server.
            cx.observe(&own, |_, servers, cx| {
                if !servers.read(cx).adding {
                    cx.defer(|cx| shut_dialog(ADD, cx));
                }
                cx.notify();
            })
            .detach();
            Self(own.clone())
        });
        kit::open_dialog(ADD, view, window, cx);
    }

    fn close(servers: &Entity<Servers>, cx: &mut App) {
        servers.update(cx, |servers, cx| {
            servers.adding = false;
            cx.notify();
        });
        shut_dialog(ADD, cx);
    }
}

impl Render for Add {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let servers = self.0.clone();
        let (transport, claude, held, error, name, endpoint, list) = {
            let forms = servers.update(cx, |servers, cx| {
                let forms = servers.forms(window, cx);
                (
                    forms.name.clone(),
                    forms.endpoint.clone(),
                    forms.arguments.clone(),
                )
            });
            let own = servers.read(cx);
            (
                own.transport.clone(),
                own.selection.provider == Provider::Claude,
                own.is_held(cx),
                own.error.clone(),
                forms.0,
                forms.1,
                forms.2,
            )
        };
        let local = transport == "stdio";
        let example = if local { "npx" } else { "https://…" };
        endpoint.update(cx, |endpoint, cx| {
            endpoint.set_placeholder(example, window, cx)
        });
        let mut ways: Vec<(SharedString, SharedString, Option<SharedString>)> = vec![
            ("stdio".into(), "Command".into(), None),
            ("http".into(), "Address".into(), None),
        ];
        if claude {
            ways.push(("sse".into(), "Address, SSE".into(), None));
        }
        let own = servers.clone();
        let ways = tabs("Reached by", &transport, ways, move |transport, _, cx| {
            own.update(cx, |servers, cx| {
                servers.transport = transport;
                cx.notify();
            });
        });
        let asks = if local { "Command" } else { "Address" };
        let ready = !name.read(cx).value().trim().is_empty()
            && !endpoint.read(cx).value().trim().is_empty();
        let more = local.then(|| {
            let asks = "What follows it, as a JSON list";
            labelled(asks, area(&list, asks, 2))
        });
        let (closes, cancels, adds) = (servers.clone(), servers.clone(), servers);
        dialog(ADD, "Add a server")
            .size("small")
            .on_close(move |_, cx| Self::close(&closes, cx))
            .child(labelled("Name", field(&name, "Name").key("servers/name")))
            .child(ways)
            .child(field(&endpoint, asks).key("servers/endpoint"))
            .children(more)
            .child(el("p.d-note").child("Only add servers you trust."))
            .children(error.map(trouble))
            .foot(cancel("Cancel", move |_, cx| Self::close(&cancels, cx)))
            .foot(
                go("Add")
                    .key("servers/save")
                    .disabled(held || !ready)
                    .press(move |_, _, cx| adds.update(cx, |servers, cx| servers.add(cx))),
            )
            .draw(window, cx)
    }
}

/// The servers of the live session alone, by their definitions.
struct Session(Entity<Servers>);

impl Session {
    fn open(servers: &Entity<Servers>, window: &mut Window, cx: &mut App) {
        servers.update(cx, |servers, cx| {
            servers.error = None;
            servers.forms(window, cx);
        });
        let own = servers.clone();
        let view = cx.new(|cx| {
            cx.observe(&own, |_, _, cx| cx.notify()).detach();
            Self(own.clone())
        });
        kit::open_dialog(SESSION, view, window, cx);
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let servers = self.0.clone();
        let session = servers.update(cx, |servers, cx| servers.forms(window, cx).session.clone());
        let own = servers.read(cx);
        let (held, error) = (own.is_held(cx), own.error.clone());
        let close = |_: &mut Window, cx: &mut App| shut_dialog(SESSION, cx);
        dialog(SESSION, "Servers of this chat alone")
            .size("small")
            .on_close(close)
            .child(area(&session, "Servers as JSON", 6).class("code"))
            .children(error.map(trouble))
            .foot(cancel("Cancel", close))
            .foot(
                go("Use them")
                    .key("servers/apply")
                    .disabled(held)
                    .press(move |_, _, cx| {
                        servers.update(cx, |servers, cx| servers.set_servers(cx));
                        if servers.read(cx).error.is_none() {
                            shut_dialog(SESSION, cx);
                        }
                    }),
            )
            .draw(window, cx)
    }
}
