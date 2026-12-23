//! A form an MCP server asks its user to fill in, or a page it asks them to open
//! (ElicitationForm.svelte). Nothing is sent or opened by itself, and what is entered is kept in the
//! window's memory while its chat is left.
use super::{
    Asker,
    request::{Entered, Field, Kind as Asks, Request, Values, content},
    spread,
};
use crate::{
    look::{HasLook, Tokens},
    model::Elicitation,
    text::links,
    ui::{
        Button, Choice, Held, Kind, TextStyles, Tick, Touchable, aloud, field, measured, name_of,
        part, picker, ringed, tick,
    },
};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Div, ElementId, Entity,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
    base::{
        self,
        input::{InputEvent, InputState},
    },
    div,
    prelude::*,
    px,
};
use serde_json::json;
use std::{collections::HashMap, rc::Rc};

/// Where a text or a number is typed, in the window that shows it.
struct Typed {
    input: Entity<InputState>,
    window: AnyWindowHandle,
    _heard: Subscription,
}

/// A request as far as the user answered it, which outlives its card while its chat is left.
pub struct ElicitationForm {
    asker: Asker,
    receipt: Elicitation,
    request: Option<Rc<Request>>,
    values: Values,
    /// The values were entered, or begun with, which another reading of the form keeps.
    entered: bool,
    inputs: HashMap<SharedString, Typed>,
    loading: bool,
    /// Which reading of the form counts: one asked for before it is let go.
    reading: u64,
    busy: bool,
    sent: bool,
    /// The user opened its page.
    opened: bool,
    error: SharedString,
    changes: u64,
}

/// What a request that could not be read says.
const LOST: &str =
    "Could not load this MCP request. It may have ended, or its computer may be offline.";

impl ElicitationForm {
    pub fn new(asker: &Asker, receipt: &Elicitation) -> Self {
        Self {
            asker: asker.clone(),
            receipt: receipt.clone(),
            request: None,
            values: Values::new(),
            entered: false,
            inputs: HashMap::new(),
            loading: false,
            reading: 0,
            busy: false,
            sent: false,
            opened: false,
            error: SharedString::default(),
            changes: 0,
        }
    }

    pub fn changes(&self) -> u64 {
        self.changes
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.changes += 1;
        cx.notify();
    }

    /// Whether the user can still answer it.
    fn is_active(&self) -> bool {
        self.asker.running
            && self.receipt.status == "pending"
            && self.asker.run.as_ref() == Some(&self.receipt.run_id)
            && !self.sent
    }

    /// Follows the request as its reply reports it, and reads its form the first time it can be
    /// answered, or once it is another. A copy of the same receipt changes nothing.
    pub fn follow(&mut self, asker: &Asker, receipt: &Elicitation, cx: &mut Context<Self>) {
        let was = self.is_active();
        let same = self.receipt == *receipt && self.asker.is_same(asker);
        self.asker = asker.clone();
        self.receipt = receipt.clone();
        if !self.is_active() {
            self.request = None;
            self.inputs.clear();
            self.loading = false;
            self.reading += 1;
            return;
        }
        let begun = self.request.is_some() || self.loading || !self.error.is_empty();
        if !(was && same && begun) {
            self.read(cx);
        }
    }

    /// Reads the form from the computer that runs its reply.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.reading += 1;
        let reading = self.reading;
        self.request = None;
        self.loading = true;
        self.error = SharedString::default();
        self.changed(cx);
        let input = json!({ "requestId": self.receipt.id });
        let read = self
            .asker
            .call::<Option<Request>>("manage_elicitation", "input", input, cx);
        cx.spawn(async move |form, cx| {
            let read = read.await.ok().flatten();
            let _ = form.update(cx, |form, cx| {
                if form.reading != reading {
                    return;
                }
                form.loading = false;
                match read.filter(|request| request.is_of(&form.receipt)) {
                    Some(request) => {
                        if !form.entered {
                            form.values = request.defaults();
                            form.entered = true;
                        }
                        form.inputs.clear();
                        form.request = Some(Rc::new(request));
                    }
                    None => form.error = LOST.into(),
                }
                form.changed(cx);
            });
        })
        .detach();
    }

    fn enter(&mut self, key: &SharedString, value: Option<Entered>, cx: &mut Context<Self>) {
        match value {
            Some(value) => self.values.insert(key.clone(), value),
            None => self.values.remove(key),
        };
        self.changed(cx);
    }

    /// Lets go of what a field that may be left out holds.
    fn clear(&mut self, key: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text(key, SharedString::default(), window, cx);
        self.enter(key, None, cx);
    }

    fn set_text(
        &mut self,
        key: &SharedString,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(typed) = self.inputs.get(key) {
            let input = typed.input.clone();
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    /// Where the value of `field` is typed.
    fn input(
        &mut self,
        field: &Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let here = window.window_handle();
        if let Some(typed) = self.inputs.get(&field.key)
            && typed.window == here
        {
            return typed.input.clone();
        }
        let begun = self.values.get(&field.key).map(Entered::text);
        let number = matches!(field.kind, Asks::Number | Asks::Integer);
        let input = cx.new(|cx| {
            let input = InputState::new(window, cx).default_value(begun.unwrap_or_default());
            match number {
                // As a browser's field for numbers takes nothing else.
                true => input.validate(|text, _| {
                    text.chars()
                        .all(|c| c.is_ascii_digit() || "+-.eE".contains(c))
                }),
                false => input,
            }
        });
        let key = field.key.clone();
        let heard = cx.subscribe_in(
            &input,
            window,
            move |form, input, event, _, cx| match event {
                InputEvent::Change => {
                    let text = input.read(cx).value();
                    form.enter(&key, Some(Entered::Text(text)), cx);
                }
                InputEvent::PressEnter { .. } => form.send("accept", cx),
                _ => {}
            },
        );
        let typed = Typed {
            input: input.clone(),
            window: here,
            _heard: heard,
        };
        self.inputs.insert(field.key.clone(), typed);
        input
    }

    /// Sends `accept` with what was entered, `decline` or `cancel`.
    fn send(&mut self, action: &'static str, cx: &mut Context<Self>) {
        if !self.is_active() || self.busy {
            return;
        }
        let mut input = json!({ "requestId": self.receipt.id, "action": action });
        if action == "accept"
            && let Some(request) = self.request.as_ref().filter(|r| r.receipt.mode == "form")
        {
            match content(&request.fields, &self.values) {
                Ok(content) => input["content"] = content,
                Err(error) => {
                    self.error = error.into();
                    return self.changed(cx);
                }
            }
        }
        self.busy = true;
        self.error = SharedString::default();
        self.changed(cx);
        let sent =
            self.asker
                .call::<serde::de::IgnoredAny>("manage_elicitation", "input", input, cx);
        cx.spawn(async move |form, cx| {
            let sent = sent.await;
            let _ = form.update(cx, |form, cx| {
                form.busy = false;
                match sent {
                    Ok(_) => {
                        form.sent = true;
                        form.values.clear();
                        form.inputs.clear();
                        form.request = None;
                    }
                    Err(error) if form.is_active() => form.error = error.into(),
                    Err(_) => {}
                }
                form.changed(cx);
            });
        })
        .detach();
    }

    fn open_page(&mut self, cx: &mut Context<Self>) {
        let address = self
            .request
            .as_ref()
            .and_then(|request| request.url.clone());
        let Some(address) = address.filter(|_| self.is_active()) else {
            return;
        };
        self.error = SharedString::default();
        self.changed(cx);
        let opening = links::open(&address, cx);
        cx.spawn(async move |form, cx| {
            let went = opening.await;
            let _ = form.update(cx, |form, cx| {
                match went {
                    // The server goes on once its page was seen.
                    Ok(()) => form.opened = true,
                    Err(_) => form.error = "Could not open the page. Try again.".into(),
                }
                form.changed(cx);
            });
        })
        .detach();
    }
}

type Act = fn(&mut ElicitationForm, &mut Context<ElicitationForm>);

/// The card of a request that waits, or a line that says what became of it.
pub fn draw(form: &Entity<ElicitationForm>, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let state = form.read(cx);
    let receipt = state.receipt.clone();
    let id = ElementId::from(super::name("elicitation", &receipt.id));
    if !state.is_active() {
        let became = match (&*receipt.status, state.sent) {
            ("pending", true) => "response sent",
            ("pending", false) => "closed",
            (status, _) => status,
        };
        let line = div()
            .text_size(look.text_sm)
            .leading(look.leading_normal)
            .text_color(look.text_muted)
            .child(aloud(format!(
                "{} · MCP request {became}",
                receipt.server_name
            )));
        return measured(name_of(&id), line).into_any_element();
    }
    let (loading, busy, opened) = (state.loading, state.busy, state.opened);
    let (request, error) = (state.request.clone(), state.error.clone());
    let button = |name: &'static str, label: &'static str, kind: Kind, act: Act| {
        let form = form.clone();
        Button::new(part(&id, name), label)
            .kind(kind)
            .on_click(move |_, _, cx| form.update(cx, act))
    };
    let paragraph = |look: &Tokens| {
        div()
            .my(px(8.))
            .text_size(look.text_md)
            .leading(look.leading_normal)
            .text_color(look.text_secondary)
    };
    let asked = match &request {
        None if loading => vec![
            paragraph(&look)
                .child(aloud("Loading request…"))
                .into_any_element(),
        ],
        None => Vec::new(),
        Some(request) => {
            let message = paragraph(&look)
                .text_color(look.text)
                .child(aloud(request.message.clone()));
            let mut asked = vec![message.into_any_element()];
            match &request.url {
                Some(address) => {
                    asked.push(
                        paragraph(&look)
                            .child(aloud("Open this page to continue."))
                            .into_any_element(),
                    );
                    asked.push(destination(address, &look).into_any_element());
                    let open = button("open", "Open page", Kind::Secondary, |form, cx| {
                        form.open_page(cx);
                    });
                    asked.push(div().flex().child(open.disabled(busy)).into_any_element());
                }
                None => {
                    let hint = format!(
                        "Sent to {}. Don’t enter passwords or other secrets.",
                        receipt.server_name
                    );
                    asked.push(quiet(hint, &look).my(px(8.)).into_any_element());
                    let fields: Vec<_> = request.fields.iter().collect();
                    for of in fields {
                        asked.push(entry(&id, form, of, busy, window, cx).into_any_element());
                    }
                    let label = if busy { "Sending…" } else { "Send answers" };
                    let send = button("send", label, Kind::Primary, |form, cx| {
                        form.send("accept", cx);
                    });
                    asked.push(div().flex().child(send.disabled(busy)).into_any_element());
                }
            }
            asked
        }
    };
    let continues = request
        .as_ref()
        .is_some_and(|request| request.url.is_some());
    let actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .mt(px(12.))
        .when(continues, |this| {
            let go_on = button("continue", "Continue", Kind::Primary, |form, cx| {
                form.send("accept", cx);
            });
            this.child(go_on.disabled(busy || !opened))
        })
        .when(request.is_none() && !loading, |this| {
            this.child(button(
                "retry",
                "Retry loading",
                Kind::Secondary,
                |form, cx| {
                    form.read(cx);
                },
            ))
        })
        .child(
            button("decline", "Decline", Kind::Secondary, |form, cx| {
                form.send("decline", cx);
            })
            .disabled(busy),
        )
        .child(
            button("cancel", "Cancel", Kind::Secondary, |form, cx| {
                form.send("cancel", cx);
            })
            .disabled(busy),
        );
    let whole = div()
        .id(id.clone())
        .role(Role::Region)
        .aria_label("MCP request")
        .max_w(look.text_px(640.))
        .px(px(18.))
        .py(px(16.))
        .border_1()
        .border_color(look.warning)
        .rounded(look.radius_xl)
        .bg(look.surface_1)
        .shadow(vec![spread(look.warning_soft, px(4.))])
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .sized(look.text_base, &look)
                .weight(600.)
                .text_color(look.text)
                .child(div().weight(900.).child(aloud(receipt.server_name.clone())))
                .child(
                    div()
                        .sized(look.text_sm, &look)
                        .weight(400.)
                        .text_color(look.text_muted)
                        .child(aloud("requests your input")),
                ),
        )
        .children(asked)
        .when(!error.is_empty(), |card| {
            let said = div()
                .id(part(&id, "error"))
                .role(Role::Alert)
                .aria_label(error.clone())
                .text_size(look.text_sm)
                .leading(look.leading_normal)
                .text_color(look.danger)
                .child(error);
            let name = name_of(&part(&id, "error"));
            card.child(div().my(px(8.)).child(measured(name, said)))
        })
        .child(actions);
    measured(name_of(&id), whole).into_any_element()
}

/// `.hint`: a quiet line about a field.
fn quiet(text: impl Into<SharedString>, look: &Tokens) -> Div {
    div()
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(aloud(text))
}

/// The address of a page to open, whole.
fn destination(address: &SharedString, look: &Tokens) -> impl IntoElement + use<> {
    div()
        .my(px(8.))
        .px(px(10.))
        .py(px(6.))
        .border_1()
        .border_color(look.border)
        .rounded(look.radius_md)
        .bg(look.code_bg)
        .font(look.code.font(gpui_kit::FontWeight(400.)))
        .text_size(look.text_xs)
        .leading(look.leading_normal)
        .text_color(look.text_secondary)
        .child(aloud(address.clone()))
}

/// A field of a form under its name.
fn entry(
    id: &ElementId,
    form: &Entity<ElicitationForm>,
    of: &Field,
    busy: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let id = part(id, of.key.clone());
    let value = form.read(cx).values.get(&of.key).cloned();
    let title = of.title.clone();
    let marked = if of.required { " *" } else { " (optional)" };
    let key = of.key.clone();
    let chooses = {
        let (form, key) = (form.clone(), key.clone());
        move |value: Entered, cx: &mut App| {
            form.update(cx, |form, cx| form.enter(&key, Some(value), cx));
        }
    };
    let list = |options: Vec<Choice>, value: SharedString| {
        picker(id.clone(), title.clone(), Rc::new(options), value)
            .field()
            .placeholder("Choose an answer")
            .disabled(busy)
    };
    let control = match of.kind {
        Asks::Array => {
            let chosen = match &value {
                Some(Entered::Several(chosen)) => chosen.clone(),
                _ => Vec::new(),
            };
            let options: Vec<_> = of
                .options
                .iter()
                .map(|option| {
                    let on = chosen.contains(&option.value);
                    let (chooses, chosen) = (chooses.clone(), chosen.clone());
                    let of = option.value.clone();
                    let change = move |on: bool, cx: &mut App| {
                        let kept = chosen.iter().filter(|known| **known != of).cloned();
                        let next = kept.chain(on.then(|| of.clone())).collect();
                        chooses(Entered::Several(next), cx);
                    };
                    check(&id, option.label.clone(), on, busy, change, window, cx)
                })
                .collect();
            div().children(options).into_any_element()
        }
        Asks::Boolean => {
            let shown = match value {
                Some(Entered::Answer(true)) => "true",
                Some(Entered::Answer(false)) => "false",
                _ => "",
            };
            list(
                vec![Choice::new("true", "Yes"), Choice::new("false", "No")],
                shown.into(),
            )
            .on_change(move |id, _, cx| chooses(Entered::Answer(id == "true"), cx))
            .into_any_element()
        }
        _ if !of.options.is_empty() => {
            let options = of.options.iter();
            let options =
                options.map(|option| Choice::new(option.value.clone(), option.label.clone()));
            let shown = value.as_ref().map(Entered::text).unwrap_or_default();
            list(options.collect(), shown)
                .on_change(move |id, _, cx| chooses(Entered::Text(id.clone()), cx))
                .into_any_element()
        }
        kind => {
            let input = form.update(cx, |form, cx| form.input(of, window, cx));
            if input.read(cx).presentation().is_disabled() != busy {
                input.update(cx, |input, cx| input.set_disabled(busy, cx));
            }
            let steps = matches!(kind, Asks::Number | Asks::Integer).then(|| {
                let (form, of, input) = (form.clone(), of.clone(), input.clone());
                move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                    let up = match event.keystroke.key.as_str() {
                        "up" => true,
                        "down" => false,
                        _ => return,
                    };
                    cx.stop_propagation();
                    let next = of.stepped(&input.read(cx).value(), up);
                    form.update(cx, |form, cx| {
                        form.set_text(&of.key, next.clone(), window, cx);
                        form.enter(&of.key, Some(Entered::Text(next)), cx);
                    });
                }
            });
            div()
                .when_some(steps, |this, steps| this.capture_key_down(steps))
                .child(field(id.clone(), title.clone(), &input))
                .into_any_element()
        }
    };
    let clears = (!of.required && form.read(cx).values.contains_key(&of.key)).then(|| {
        let (form, key) = (form.clone(), key.clone());
        let clear = Button::new(part(&id, "clear"), format!("Clear {title}"))
            .kind(Kind::Text)
            .disabled(busy)
            .on_click(move |_, window, cx| {
                form.update(cx, |form, cx| form.clear(&key, window, cx));
            });
        div().flex().child(clear)
    });
    let whole = div()
        .flex_1()
        .min_w(px(0.))
        .child(
            div()
                .px(px(2.))
                .pb(px(6.))
                .sized(look.text_base, &look)
                .weight(600.)
                .text_color(look.text)
                .child(aloud(format!("{title}{marked}"))),
        )
        .when(!of.description.is_empty(), |this| {
            this.child(quiet(of.description.clone(), &look).my(px(8.)))
        })
        .child(control)
        .children(of.pattern.clone().map(|pattern| {
            quiet("Required format: ", &look)
                .my(px(8.))
                .flex()
                .flex_wrap()
                .child(
                    div()
                        .font(look.code.font(gpui_kit::FontWeight(400.)))
                        .child(aloud(pattern)),
                )
        }))
        .children(clears);
    // A box of its own, whose room nothing in it shares.
    div()
        .id(part(&id, "field"))
        .role(Role::Group)
        .aria_label(title)
        .flex()
        .my(px(14.))
        .child(whole)
}

/// One of several options, as the browser's own checkbox and its label.
fn check(
    id: &ElementId,
    label: SharedString,
    checked: bool,
    busy: bool,
    change: impl Fn(bool, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let id = part(id, label.clone());
    let held = Held::new(id.clone(), None, !busy, window, cx);
    let mark = ringed(tick(Tick::Check, checked, &held, busy), &held, px(0.));
    let row = div()
        .flex()
        .items_center()
        .gap(px(9.))
        .py(px(5.))
        .sized(look.text_md, &look)
        .text_color(look.text_secondary)
        .child(mark)
        .child(label.clone());
    let drawn = base::Checkbox::new(id.clone())
        .checked(checked)
        .disabled(busy)
        .track_focus(&held.focus)
        .accessibility_label(label)
        .touches(&held.touch)
        .on_change(move |state, _, _, cx| change(state == base::CheckboxState::Checked, cx))
        .child(row);
    measured(name_of(&part(&id, "row")), drawn).into_any_element()
}
