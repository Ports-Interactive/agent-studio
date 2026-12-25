//! A form an MCP server asks its user to fill in, or a page it asks them to open
//! (ElicitationForm.svelte). Nothing is sent or opened by itself, and what is entered is kept in the
//! window's memory while its chat is left.
use super::{
    Asker,
    request::{Entered, Field, Kind as Asks, Request, Values, content},
};
use crate::{
    kit::{Choice, El, Press, el, field, go, icon, pick, soft},
    model::Elicitation,
    text::links,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, InteractiveElement as _, KeyDownEvent,
    SharedString, Subscription, Window,
    base::input::{InputEvent, InputState},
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
        let (key, kept) = (field.key.clone(), field.required);
        let heard = cx.subscribe_in(
            &input,
            window,
            move |form, input, event, _, cx| match event {
                InputEvent::Change => {
                    let text = input.read(cx).value();
                    // One that may be left out is, with nothing in it.
                    let text = (kept || !text.is_empty()).then_some(text);
                    form.enter(&key, text.map(Entered::Text), cx);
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

/// From how many options on they are chosen from a menu.
const MANY: usize = 8;

/// The card of a request that waits, or a line that says what became of it.
pub fn draw(form: &Entity<ElicitationForm>, window: &mut Window, cx: &mut App) -> El {
    let state = form.read(cx);
    let receipt = state.receipt.clone();
    let key = super::name("elicitation", &receipt.id);
    let server = receipt.server_name.clone();
    if !state.is_active() {
        let became = match (&*receipt.status, state.sent) {
            ("pending", true) => "answered",
            ("pending", false) => "closed",
            (status, _) => status,
        };
        return el("p.aside")
            .key(key)
            .child(icon("plug", 14.))
            .child(el("span").child(format!("{server}, request {became}")));
    }
    let (loading, busy, opened) = (state.loading, state.busy, state.opened);
    let (request, error) = (state.request.clone(), state.error.clone());
    let act =
        |own: El, name: &str, act: fn(&mut ElicitationForm, &mut Context<ElicitationForm>)| {
            let form = form.clone();
            own.key(format!("{key}/{name}"))
                .disabled(busy)
                .press(move |_, _, cx| form.update(cx, act))
        };
    let mut asked: Vec<El> = Vec::new();
    let mut first: Vec<El> = Vec::new();
    match &request {
        None if loading => asked.push(el("small").child("Loading…")),
        None => first.push(act(go("Try again"), "retry", |form, cx| form.read(cx))),
        Some(request) => {
            let message = el("p")
                .style("white-space:pre-line")
                .child(request.message.clone());
            asked.push(message);
            match &request.url {
                Some(address) => {
                    asked.push(el("code.address").child(address.clone()));
                    let open = act(go("Open page"), "open", |form, cx| form.open_page(cx));
                    let goes = act(go("Continue"), "continue", |form, cx| {
                        form.send("accept", cx)
                    });
                    first.push(if opened { goes } else { open });
                    if opened {
                        first.push(act(soft("Open page again"), "open", |form, cx| {
                            form.open_page(cx);
                        }));
                    }
                }
                None => {
                    for of in &request.fields {
                        asked.push(entry(&key, form, of, busy, window, cx));
                    }
                    let warns = "Do not enter passwords or other secrets.";
                    asked.push(el("small").child(warns));
                    let label = if busy { "Sending…" } else { "Send" };
                    first.push(act(go(label), "send", |form, cx| form.send("accept", cx)));
                }
            }
        }
    }
    el("div.ask.several")
        .key(key.clone())
        .role("region")
        .says("MCP request")
        .child(el("small").child(el("b").child(server)).child(" asks"))
        .children(asked)
        .children((!error.is_empty()).then(|| {
            el("p.aside.is-bad")
                .key(format!("{key}/error"))
                .role("alert")
                .says(error.clone())
                .child(error)
        }))
        .child(
            el("div.acts")
                .children(first)
                .child(act(soft("Decline"), "decline", |form, cx| {
                    form.send("decline", cx)
                }))
                .child(el("span.gap"))
                .child(act(
                    el("button.quiet").child("Cancel"),
                    "cancel",
                    |form, cx| {
                        form.send("cancel", cx);
                    },
                )),
        )
}

/// A field of a form under its name.
fn entry(
    key: &str,
    form: &Entity<ElicitationForm>,
    of: &Field,
    busy: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let key = format!("{key}/{}", of.key);
    let value = form.read(cx).values.get(&of.key).cloned();
    let title = of.title.clone();
    let enters = {
        let (form, own) = (form.clone(), of.key.clone());
        move |value: Option<Entered>, cx: &mut App| {
            form.update(cx, |form, cx| form.enter(&own, value, cx));
        }
    };
    let control = match of.kind {
        Asks::Array => {
            let chosen = match &value {
                Some(Entered::Several(chosen)) => chosen.clone(),
                _ => Vec::new(),
            };
            let list = of.options.iter().map(|option| {
                let (enters, chosen, own) = (enters.clone(), chosen.clone(), option.value.clone());
                let on = chosen.contains(&own);
                let press = move |cx: &mut App| {
                    let kept = chosen.iter().filter(|known| **known != own).cloned();
                    let next: Vec<_> = kept.chain((!on).then(|| own.clone())).collect();
                    enters((!next.is_empty()).then_some(Entered::Several(next)), cx);
                };
                choice(
                    format!("{key}/{}", option.value),
                    &option.label,
                    true,
                    on,
                    busy,
                    press,
                )
            });
            options(&title, true, list.collect())
        }
        Asks::Boolean => {
            let list = [("true", "Yes", true), ("false", "No", false)].map(|(name, label, own)| {
                let on = value == Some(Entered::Answer(own));
                let (enters, kept) = (enters.clone(), of.required);
                let press = move |cx: &mut App| {
                    enters((kept || !on).then_some(Entered::Answer(own)), cx);
                };
                choice(
                    format!("{key}/{name}"),
                    &label.into(),
                    false,
                    on,
                    busy,
                    press,
                )
            });
            options(&title, false, list.into())
        }
        _ if of.options.len() > MANY => {
            let shown = value.as_ref().map(Entered::text).unwrap_or_default();
            let none = (!of.required).then(|| Choice::new(SharedString::default(), "Leave out"));
            let list = of.options.iter();
            let list = list.map(|option| Choice::new(option.value.clone(), option.label.clone()));
            pick(
                title.clone(),
                shown,
                none.into_iter().chain(list).collect(),
                move |id, _, cx| {
                    enters((!id.is_empty()).then_some(Entered::Text(id)), cx);
                },
            )
            .wide()
            .off(busy)
            .unknown("Choose")
            .draw()
            .key(key.clone())
        }
        _ if !of.options.is_empty() => {
            let shown = value.as_ref().map(Entered::text);
            let list = of.options.iter().map(|option| {
                let on = shown.as_ref() == Some(&option.value);
                let (enters, own, kept) = (enters.clone(), option.value.clone(), of.required);
                let press = move |cx: &mut App| {
                    enters((kept || !on).then(|| Entered::Text(own.clone())), cx);
                };
                choice(
                    format!("{key}/{}", option.value),
                    &option.label,
                    false,
                    on,
                    busy,
                    press,
                )
            });
            options(&title, false, list.collect())
        }
        kind => {
            let input = form.update(cx, |form, cx| form.input(of, window, cx));
            if input.read(cx).presentation().is_disabled() != busy {
                input.update(cx, |input, cx| input.set_disabled(busy, cx));
            }
            let typed = field(&input, title.clone()).key(key.clone());
            match kind {
                Asks::Number | Asks::Integer => {
                    let (form, of) = (form.clone(), of.clone());
                    typed.capture_key_down(move |event: &KeyDownEvent, window, cx| {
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
                    })
                }
                _ => typed,
            }
        }
    };
    let optional = (!of.required).then(|| el("small").child(" (optional)"));
    let format = of.pattern.clone().map(|pattern| {
        el("small")
            .child("Format ")
            .child(el("code").child(pattern))
    });
    el("div.asked")
        .key(format!("{key}/field"))
        .role("group")
        .says(title.clone())
        .child(el("p").child(title).children(optional))
        .children((!of.description.is_empty()).then(|| el("small").child(of.description.clone())))
        .child(control)
        .children(format)
}

fn options(title: &SharedString, several: bool, list: Vec<El>) -> El {
    el("div.opts")
        .role(if several { "group" } else { "radiogroup" })
        .says(title.clone())
        .children(list)
}

/// One of several options, as those of a question.
fn choice(
    key: String,
    label: &SharedString,
    several: bool,
    on: bool,
    busy: bool,
    press: impl Fn(&mut App) + 'static,
) -> El {
    el("button")
        .key(key)
        .role(if several { "checkbox" } else { "radio" })
        .ticked(on)
        .class_if(on, "on")
        .child(el("i.tick").class_if(several, "box"))
        .child(el("span").child(label.clone()))
        .press_if((!busy).then_some(move |_: &Press, _: &mut Window, cx: &mut App| press(cx)))
}
