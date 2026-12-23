//! How the MCPs tab looks: what can be done with the profile's servers, the sign-in under way, each of
//! them, and the live session's.
use super::{Answer, OWN, Servers};
use crate::{
    context::parts::{Piece, labelled, open_link, quiet, state, summary, text_button, trouble},
    look::HasLook,
    model::{
        Provider,
        sources::{Kind, Source, Standing},
    },
    ui::{
        Button, Choice, Kind as Look, TextStyles, aloud, disclosure, field, measured, picker,
        spoken, text_area,
    },
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Div, IntoElement, ParentElement,
    SharedString, Styled, Window, div, prelude::*, px,
};
use serde_json::json;
use std::rc::Rc;

/// What a press of a button does.
type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// How a piece of the tab is drawn.
type Draw = Box<dyn Fn(&mut Servers, &mut Window, &mut Context<Servers>) -> AnyElement>;

impl Servers {
    /// How a server stands: as the live session says, else as the profile has it.
    fn standing(&self, entry: &Source) -> Standing {
        let live = self.answer.iter().flat_map(|answer| &answer.servers);
        let mut live = live.filter(|live| live.name == entry.name);
        live.next().map_or(entry.status, |live| live.status)
    }

    fn head(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let held = self.is_held(cx);
        let codex = self.selection.provider == Provider::Codex;
        column()
            .pt(px(12.))
            .when(self.is_running(cx), |this| {
                let waits = state("servers/waits", "Wait for the reply to finish.");
                this.child(quiet(waits, look.text_sm, cx))
            })
            .child(
                row()
                    .child(
                        Button::new("servers/add", "Add server")
                            .disabled(held)
                            .on_click(cx.listener(|servers, _, _, cx| {
                                servers.adding = !servers.adding;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("servers/status", "Refresh server status")
                            .disabled(held)
                            .on_click(cx.listener(|servers, _, _, cx| {
                                servers.ask(json!({ "kind": "status" }), cx);
                            })),
                    )
                    .when(codex, |this| {
                        let reload = Button::new("servers/reload", "Reload configuration")
                            .disabled(held)
                            .on_click(cx.listener(|servers, _, _, cx| {
                                servers.ask(json!({ "kind": "reload" }), cx);
                            }));
                        this.child(reload)
                    }),
            )
    }

    /// The form of a server to add.
    fn editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let held = self.is_held(cx);
        let local = self.transport == "stdio";
        let forms = self.forms(window, cx);
        let (name, endpoint, list) = (
            forms.name.clone(),
            forms.endpoint.clone(),
            forms.arguments.clone(),
        );
        let example = if local {
            "npx"
        } else {
            "https://example.com/mcp"
        };
        endpoint.update(cx, |endpoint, cx| {
            endpoint.set_placeholder(example, window, cx)
        });
        let mut transports = vec![Choice::new("http", "HTTP")];
        if self.selection.provider == Provider::Claude {
            transports.push(Choice::new("sse", "SSE"));
        }
        transports.push(Choice::new("stdio", "Local command (stdio)"));
        let choose = cx.processor(|servers: &mut Self, transport: SharedString, _, cx| {
            servers.transport = transport;
            cx.notify();
        });
        let endpoint_label = if local { "Command" } else { "Server URL" };
        let editor = card(cx)
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .sized(look.text_sm, &look)
                    .weight(700.)
                    .child(aloud("Add to this CLI profile")),
            )
            .child(quiet(
                aloud("Only add servers you trust."),
                look.text_sm,
                cx,
            ))
            .child(label(
                "Server name",
                field("servers/name", "Server name", &name).labelled(),
                cx,
            ))
            .child(
                picker(
                    "servers/transport",
                    "Server transport",
                    Rc::new(transports),
                    self.transport.clone(),
                )
                .field()
                .on_change(move |id, window, cx| choose(id.clone(), window, cx)),
            )
            .child(label(
                endpoint_label,
                field("servers/endpoint", endpoint_label, &endpoint).labelled(),
                cx,
            ))
            .when(local, |this| {
                let area =
                    text_area("servers/arguments", "Arguments (JSON array)", &list).labelled();
                this.child(label("Arguments (JSON array)", area, cx))
            })
            .child(
                row()
                    .child(
                        Button::new("servers/save", "Save server")
                            .kind(Look::Primary)
                            .disabled(held)
                            .on_click(cx.listener(|servers, _, _, cx| servers.add(cx))),
                    )
                    .child(Button::new("servers/keep", "Cancel").on_click(cx.listener(
                        |servers, _, _, cx| {
                            servers.adding = false;
                            cx.notify();
                        },
                    ))),
            );
        measured("servers/editor", editor)
    }

    /// What the CLI answered, and the sign-in it waits for.
    fn operation(
        &mut self,
        answer: Answer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let said = state("servers/said", answer.message.clone());
        let message = quiet(said, look.text_sm, cx);
        let codex = self.selection.provider == Provider::Codex;
        let busy = self.busy;
        let mut operation = card(cx).flex().flex_col().gap(px(10.)).child(message);
        if answer.is_pending() {
            let mut acts = row();
            if let Some(url) = answer.authorization_url.clone() {
                let copied = url.clone();
                acts = acts
                    .child(
                        Button::new("servers/open", "Open sign-in")
                            .kind(Look::Primary)
                            .on_click(cx.listener(move |servers, _, _, cx| {
                                if !open_link(&url, cx) {
                                    let error = "Could not open sign-in. Try again.";
                                    servers.error = Some(error.into());
                                    cx.notify();
                                }
                            })),
                    )
                    .child(Button::new("servers/copy", "Copy sign-in link").on_click(
                        move |_, _, cx| {
                            let link = ClipboardItem::new_string(copied.to_string());
                            cx.write_to_clipboard(link);
                        },
                    ));
            }
            let waits = self.waits.clone();
            acts = acts.child(
                Button::new("servers/cancel", "Cancel sign-in")
                    .disabled(busy)
                    .on_click(cx.listener(move |servers, _, _, cx| {
                        let operation = waits.clone();
                        let cancel = json!({ "kind": "cancel", "operationId": operation });
                        servers.ask(cancel, cx);
                    })),
            );
            operation = operation
                .when(codex, |this| {
                    let there = aloud("On a remote computer, open the link there.");
                    this.child(quiet(there, look.text_sm, cx))
                })
                .child(acts)
                .when(answer.callback_allowed, |this| {
                    this.child(self.callback(busy, window, cx))
                });
        }
        measured("servers/operation", operation)
    }

    /// Where the page's address goes when the browser could not bring it back itself.
    fn callback(
        &mut self,
        busy: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let callback = self.forms(window, cx).callback.clone();
        let given = !callback.read(cx).value().is_empty();
        let toggle = cx.processor(|servers: &mut Self, open, _, cx| {
            servers.callback_open = open;
            cx.notify();
        });
        let finish = cx.listener(|servers: &mut Self, _, _, cx| servers.finish(cx));
        let question = "Browser callback could not reach this computer?";
        disclosure("servers/callback", question, self.callback_open)
            .heading(move |heading, cx| summary(heading, question, cx))
            .apart(px(8.))
            .content(move |_, cx| {
                let asks = "Paste the full redirect URL";
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(label(
                        asks,
                        field("servers/redirect", asks, &callback).labelled(),
                        cx,
                    ))
                    .child(
                        Button::new("servers/finish", "Complete sign-in")
                            .disabled(busy || !given)
                            .on_click(finish),
                    )
            })
            .on_change(toggle)
    }

    /// What a button does that asks for `kind` of the server `name`.
    fn asks(kind: &'static str, name: SharedString, cx: &mut Context<Self>) -> Press {
        Box::new(cx.listener(move |servers, _, _, cx| {
            servers.ask(json!({ "kind": kind, "name": name }), cx);
        }))
    }

    /// The server `entry`, `at` its place in the list.
    fn server(
        &mut self,
        entry: &Source,
        at: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let held = self.is_held(cx);
        let unsent = self.selection.chat.is_none();
        let standing = self.standing(entry);
        let off = standing == Standing::Disabled;
        let id = |part: &str| SharedString::from(format!("server/{}/{part}", entry.name));
        let small = |part: &str, text: SharedString| {
            spoken(id(part), text.clone())
                .sized(look.text_xs, &look)
                .text_color(look.text_muted)
                .child(text)
        };
        let asks = |kind, cx: &mut Context<Self>| Self::asks(kind, entry.name.clone(), cx);
        let mut acts = row().child(
            text_button(id("sign-in"), "Sign in")
                .disabled(held || off)
                .on_click(asks("authenticate", cx)),
        );
        if self.selection.provider == Provider::Claude {
            let name = entry.name.clone();
            acts = acts
                .child(
                    text_button(id("reconnect"), "Reconnect")
                        .disabled(held || unsent)
                        .on_click(asks("reconnect", cx)),
                )
                .child(
                    text_button(id("toggle"), if off { "Enable" } else { "Disable" })
                        .disabled(held || unsent)
                        .on_click(cx.listener(move |servers, _, _, cx| {
                            let toggle = json!({ "kind": "toggle", "name": name, "enabled": off });
                            servers.ask(toggle, cx);
                        })),
                )
                .child(
                    text_button(id("login"), "Sign in on computer")
                        .hint("Open Claude's own sign-in browser on the selected Windows computer")
                        .disabled(held)
                        .on_click(asks("login", cx)),
                );
        }
        let leaves = entry.name.clone();
        acts = acts.child(
            text_button(id("sign-out"), "Sign out")
                .disabled(held)
                .on_click(cx.listener(move |servers, _, _, cx| {
                    servers.leaving = Some(leaves.clone());
                    cx.notify();
                })),
        );
        let leaving = self.leaving.as_ref() == Some(&entry.name);
        let confirms = leaving.then(|| {
            let question = "Clear this server’s saved sign-in for this profile?";
            let question = spoken(id("question"), question).child(question);
            card(cx).child(quiet(question, look.text_sm, cx)).child(
                row()
                    .child(
                        Button::new(id("confirm"), "Confirm sign out")
                            .disabled(held)
                            .on_click(asks("logout", cx)),
                    )
                    .child(
                        Button::new(id("stay"), "Keep signed in").on_click(cx.listener(
                            |servers, _, _, cx| {
                                servers.leaving = None;
                                cx.notify();
                            },
                        )),
                    ),
            )
        });
        let detail = Some(entry.detail.clone()).filter(|detail| !detail.is_empty());
        let own = entry.name == OWN;
        let article = card(cx)
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                row()
                    .sized(look.text_sm, &look)
                    .child(
                        spoken(id("name"), entry.name.clone())
                            .weight(600.)
                            .child(entry.name.clone()),
                    )
                    .child(small("scope", entry.scope.clone()))
                    .child(small("standing", standing.name().into())),
            )
            .children(detail.map(|detail| {
                let detail = spoken(id("detail"), detail.clone()).child(detail);
                quiet(detail, look.text_sm, cx)
            }))
            .when(!own, |this| this.child(acts).children(confirms));
        measured(format!("server at {}", at + 1), article)
    }

    /// The servers of the live session alone, by their definitions.
    fn session(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let held = self.is_held(cx) || self.selection.chat.is_none();
        let session = self.forms(window, cx).session.clone();
        let toggle = cx.processor(|servers: &mut Self, open, _, cx| {
            servers.session_open = open;
            cx.notify();
        });
        let apply = cx.listener(|servers: &mut Self, _, _, cx| servers.set_servers(cx));
        let name = "Live session servers";
        let live = card(cx).child(
            disclosure("servers/session", name, self.session_open)
                .heading(move |heading, cx| summary(heading, name, cx))
                .apart(px(8.))
                .content(move |_, cx| {
                    let asks = "Server definitions (JSON)";
                    let area = text_area("servers/definitions", asks, &session)
                        .rows(5)
                        .labelled();
                    div().child(label(asks, area, cx)).child(
                        div().flex().child(
                            Button::new("servers/apply", "Apply session servers")
                                .disabled(held)
                                .on_click(apply),
                        ),
                    )
                })
                .on_change(toggle),
        );
        let hint = "Reconnect, Enable/Disable and session servers need an idle chat.";
        column()
            .child(measured("servers/live", live))
            .child(quiet(aloud(hint), look.text_xs, cx))
    }

    /// The servers `found` in the profile and those the live session has beside them, where their name,
    /// scope or state has `filter`.
    pub fn pieces(
        &mut self,
        found: Vec<Source>,
        filter: &str,
        _running: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Piece> {
        if self.selection.provider == Provider::Gemini {
            return vec![Piece::new("servers", |_, cx| {
                let look = cx.look();
                quiet(aloud("Unavailable for this agent."), look.text_sm, cx).pt(px(12.))
            })];
        }
        let servers = cx.entity();
        let piece = |key: SharedString, draw: Draw| {
            let servers = servers.clone();
            Piece::new(key, move |window, cx| {
                servers.update(cx, |servers, cx| {
                    // One card under another, with room between them.
                    div().pb(px(12.)).child(draw(servers, window, cx))
                })
            })
        };
        let mut pieces = vec![piece(
            "servers".into(),
            Box::new(|servers, _, cx| servers.head(cx).into_any_element()),
        )];
        if self.adding {
            pieces.push(piece(
                "servers/editor".into(),
                Box::new(|servers, window, cx| servers.editor(window, cx).into_any_element()),
            ));
        }
        if let Some(error) = self.error.clone() {
            pieces.push(piece(
                "servers/error".into(),
                Box::new(move |_, _, cx| {
                    trouble("servers/error", error.clone(), cx).into_any_element()
                }),
            ));
        }
        if let Some(answer) = self.answer.clone() {
            pieces.push(piece(
                "servers/operation".into(),
                Box::new(move |servers, window, cx| {
                    let operation = servers.operation(answer.clone(), window, cx);
                    operation.into_any_element()
                }),
            ));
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
        let has = |entry: &Source| {
            let status = serde_json::to_value(entry.status).unwrap_or_default();
            let status = status.as_str().unwrap_or_default().to_owned();
            let of = format!("{} {} {status}", entry.name, entry.scope);
            of.to_lowercase().contains(filter)
        };
        let rows: Vec<Source> = found.into_iter().chain(live).filter(has).collect();
        if rows.is_empty() {
            let says = match filter.is_empty() {
                true => "No MCP servers found.",
                false => "No sources match this filter.",
            };
            pieces.push(piece(
                "servers/none".into(),
                Box::new(move |_, _, cx| {
                    let look = cx.look();
                    quiet(aloud(says), look.text_sm, cx).into_any_element()
                }),
            ));
        }
        for (at, entry) in rows.into_iter().enumerate() {
            pieces.push(piece(
                format!("server/{}", entry.name).into(),
                Box::new(move |servers, _, cx| servers.server(&entry, at, cx).into_any_element()),
            ));
        }
        if self.selection.provider == Provider::Claude {
            pieces.push(piece(
                "servers/session".into(),
                Box::new(|servers, window, cx| servers.session(window, cx).into_any_element()),
            ));
        }
        pieces
    }
}

/// `.actions` and `.heading`: what does not fit goes on in another line, whole.
fn row() -> Div {
    let row = div().flex().flex_wrap().items_center().gap(px(10.));
    row.whitespace_nowrap()
}

fn column() -> Div {
    div().flex().flex_col().gap(px(12.))
}

/// A server, a form or what the CLI answered, each a quiet card.
fn card(cx: &App) -> Div {
    let look = cx.look();
    div()
        .px(px(14.))
        .py(px(12.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_lg)
        .bg(look.hover)
}

/// A field under its label, whose lines are as high as its font asks for.
fn label(name: &'static str, field: impl IntoElement, cx: &App) -> Div {
    let look = cx.look();
    labelled(name, field, 8., cx).sized(look.text_sm, &look)
}
