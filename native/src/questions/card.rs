//! The questions of one request, shown one at a time (QuestionForm.svelte): choices, the user's own
//! words, steps between several, and what sends or skips them. While Claude still writes a question
//! the same card shows it, which answers nothing yet, so that it stays in place once it can be
//! answered.
use super::{
    Asker,
    answers::{Begun, skipped},
    form::QuestionForm,
    spread,
};
use crate::{
    look::{HasLook, Tokens},
    model::{Question, QuestionItem, QuestionOption},
    motion::{arriving, fading, pulsing},
    ui::{
        Button, Held, Hinted, Kind, TextStyles, Tick, Touchable, aloud, code_leading, disclosure,
        faded, icon, measured, name_of, part, ringed, text_area, tick, within_lines,
    },
};
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement, Styled,
    Window,
    base::{self, input::TextareaState},
    div,
    prelude::*,
    px,
};
use std::{rc::Rc, time::Duration};

/// How long `Writing…` takes to pulse once.
const PULSE: Duration = Duration::from_millis(1600);

/// A question that can be answered: who asked, the request, and how far its answer is.
#[derive(Clone)]
struct Live {
    asker: Asker,
    request: Rc<Question>,
    form: Entity<QuestionForm>,
}

impl Live {
    fn on(
        &self,
        act: impl Fn(&mut QuestionForm, &Self, &mut Window, &mut Context<QuestionForm>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let live = self.clone();
        move |window, cx| {
            let form = live.form.clone();
            form.update(cx, |form, cx| act(form, &live, window, cx));
        }
    }
}

/// How the card stands around what it holds.
fn card(id: &ElementId, active: bool, look: &Tokens) -> gpui_kit::Stateful<Div> {
    let (border, glow) = if active {
        (look.warning, look.warning_soft)
    } else {
        (look.accent_border, look.accent_soft)
    };
    div()
        .id(id.clone())
        .role(Role::Region)
        .aria_label("Agent questions")
        .min_w(px(0.))
        .px(px(18.))
        .py(px(16.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_xl)
        .bg(look.surface_1)
        .shadow(vec![spread(glow, px(4.))])
}

/// The questions of `request` as they wait for the user, or as they no longer do. Whoever shows
/// them leaves out those answered (`is_shown`).
pub fn draw(
    asker: &Asker,
    request: &Question,
    form: &Entity<QuestionForm>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = ElementId::from(super::name("question", &request.id));
    if !asker.is_waited_for(request) {
        return closed(&id, request, form, window, cx);
    }
    let live = Live {
        asker: asker.clone(),
        request: Rc::new(request.clone()),
        form: form.clone(),
    };
    open(&id, request, Some(live), window, cx)
}

/// A question its agent is still writing.
pub fn draw_writing(request: &Question, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = ElementId::from(super::name("question", &request.id));
    let look = cx.look();
    let shown = arriving(&id, look.duration, look.ease_out, window, cx);
    faded(open(&id, request, None, window, cx), shown).into_any_element()
}

/// The questions nobody waits for an answer to any more.
fn closed(
    id: &ElementId,
    request: &Question,
    form: &Entity<QuestionForm>,
    _: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let asked: Vec<SharedString> = request
        .questions
        .iter()
        .map(|question| question.question.clone())
        .collect();
    let folds = form.clone();
    let label = "Questions no longer awaiting answers";
    let heading = disclosure(part(id, "asked"), label, !form.read(cx).folded)
        .heading(move |heading, cx| {
            let look = cx.look();
            div()
                .flex()
                .items_center()
                .sized(look.text_sm, &look)
                .weight(500.)
                .text_color(look.text_muted)
                .child(heading.triangle(look.text_sm, look.text_muted, &look))
                .child(label)
        })
        .content(move |_, cx| {
            let look = cx.look();
            div().pb(px(4.)).children(asked.into_iter().map(|question| {
                div()
                    .mt(px(12.))
                    .text_size(look.text_md)
                    .leading(look.leading_normal)
                    .font_weight(FontWeight(700.))
                    .text_color(look.text_secondary)
                    .child(aloud(question))
            }))
        })
        .on_change(move |open, _, cx| {
            folds.update(cx, |form, cx| {
                form.folded = !open;
                form.changed(cx);
            })
        });
    measured(name_of(id), card(id, false, &look).child(heading)).into_any_element()
}

/// The card with the question shown, which answers nothing without a `live` one behind it.
fn open(
    id: &ElementId,
    request: &Question,
    live: Option<Live>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let count = request.questions.len();
    let form = live.as_ref().map(|live| live.form.read(cx));
    let step = form.map_or(0, |form| form.step.min(count.saturating_sub(1)));
    let busy = form.is_some_and(|form| form.busy);
    let error = form.map(|form| form.error.clone()).unwrap_or_default();
    let begun = form.map(|form| form.begun.clone()).unwrap_or_default();
    // A question still being written may have no text yet, and there may be none at all.
    let question = request.questions.get(step).cloned().unwrap_or_default();
    let last = step + 1 == count;
    let complete = begun.answers_all(request);

    let status = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .mb(px(14.))
        .text_size(look.text_base)
        .leading(look.leading_normal)
        .weight(600.)
        .text_color(look.text)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("message-circle-question-mark", 16.).color(look.warning))
                .child(aloud("Your input is needed")),
        )
        .children(counter(id, step, count, live.is_none(), window, cx));
    let steps = (count > 1).then(|| {
        let steps: Vec<_> = request
            .questions
            .iter()
            .enumerate()
            .map(|(at, question)| {
                let answered = begun.answers(question);
                step_button(
                    id,
                    at,
                    question,
                    [at == step, answered],
                    busy,
                    live.as_ref(),
                    window,
                    cx,
                )
            })
            .collect();
        div()
            .id(part(id, "steps"))
            .role(Role::Navigation)
            .aria_label("Question navigation")
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .mb(px(16.))
            .children(steps)
    });
    let asked = asked(id, &question, &begun, busy, live.as_ref(), window, cx);

    let back = (step > 0).then(|| {
        let button = Button::new(part(id, "back"), "Back").disabled(busy);
        match &live {
            Some(live) => {
                let goes = live.on(move |form, _, window, cx| form.go(step - 1, window, cx));
                button.on_click(move |_, window, cx| goes(window, cx))
            }
            None => button.inert(true),
        }
    });
    let label = match (busy, last) {
        (true, _) => "Sending…",
        (_, true) => "Send answers",
        _ => "Next",
    };
    let main = Button::new(part(id, "send"), label)
        .kind(Kind::Primary)
        .disabled(busy || (last && !complete));
    let main = match &live {
        Some(live) => {
            let goes = live.on(|form, live, window, cx| {
                form.go_on(&live.asker, &live.request, window, cx);
            });
            main.on_click(move |_, window, cx| goes(window, cx))
        }
        None => main.inert(true),
    };
    let skip = Button::new(part(id, "skip"), "Skip questions")
        .kind(Kind::Text)
        .quiet()
        .disabled(busy);
    let skip = match &live {
        Some(live) => {
            let skips = live.on(|form, live, _, cx| {
                form.send(&live.asker, skipped(&live.request.id), cx);
            });
            skip.on_click(move |_, window, cx| skips(window, cx))
        }
        None => skip.inert(true),
    };
    let actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .children(back)
        .child(main)
        .child(div().ml(px(4.)).child(skip));

    let whole = card(id, true, &look)
        .when_some(live, |card, live| card.on_key_down(keys(live, step)))
        .child(status)
        .children(steps)
        .child(asked)
        .when(count > 1 && last && !complete, |card| {
            card.child(quiet_line("Answer all questions to send.", &look))
        })
        .when(!error.is_empty(), |card| {
            card.child(measured(
                name_of(&part(id, "error")),
                div()
                    .id(part(id, "error"))
                    .role(Role::Alert)
                    .aria_label(error.clone())
                    .text_size(look.text_md)
                    .leading(look.leading_normal)
                    .text_color(look.danger)
                    .child(error),
            ))
        })
        .child(actions);
    measured(name_of(id), whole).into_any_element()
}

/// `.muted.small`: a short line about what stands beside it.
fn quiet_line(text: impl Into<SharedString>, look: &Tokens) -> Div {
    div()
        .lined(look.text_xs, look.leading_normal, look)
        .text_color(look.text_muted)
        .child(aloud(text))
}

/// The size of the text around the card: that of a chat while its agent still writes the question.
fn around(live: Option<&Live>, look: &Tokens) -> Pixels {
    live.map_or(look.text_md, |live| live.asker.around)
}

/// Which question of how many shows, or that it is still written.
fn counter(
    id: &ElementId,
    step: usize,
    count: usize,
    writing: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let look = cx.look();
    let text = |text: String| {
        div()
            .text_size(look.text_xs)
            .weight(500.)
            .font_features(look.interface.with(&[("tnum", 1)]))
            .text_color(look.text_muted)
            .child(aloud(text))
    };
    if writing {
        let shown = pulsing(&part(id, "writing"), PULSE, window, cx);
        return Some(faded(text("Writing…".into()), shown).into_any_element());
    }
    (count > 1).then(|| text(format!("Question {} of {count}", step + 1)).into_any_element())
}

/// The button of a question among the others, checked once it is answered.
#[allow(clippy::too_many_arguments, reason = "each says one thing of the step")]
fn step_button(
    id: &ElementId,
    at: usize,
    question: &QuestionItem,
    [current, answered]: [bool; 2],
    busy: bool,
    live: Option<&Live>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let id = part(id, format!("step-{}", at + 1));
    let usable = !busy && live.is_some();
    let held = Held::new(id, None, usable, window, cx);
    let (background, border, color) = match current {
        true => (look.accent_soft, look.accent_border, look.accent_text),
        false if held.hovered() => (look.surface_2, look.border_hover, look.text),
        false => (look.surface_2, look.border_strong, look.text_secondary),
    };
    // Pointed at, its outline and its number light up, the open one's outline alone.
    let border = if held.hovered() {
        look.border_hover
    } else {
        border
    };
    let color = if held.hovered() { look.text } else { color };
    let background = fading(&held.id, "background", background, window, cx);
    let border = fading(&held.id, "border", border, window, cx);
    let color = fading(&held.id, "color", color, window, cx);
    let name = match question.header.is_empty() {
        true => question.question.clone(),
        false => question.header.clone(),
    };
    let said = if answered { ", answered" } else { "" };
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .disabled(!usable)
        .touches(&held.touch)
        .accessibility_label(format!("Question {}: {name}{said}", at + 1))
        .aria_selected(current)
        .hint(name)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .min_h(px(32.))
        .min_w(px(40.))
        .px(px(10.))
        .py(px(4.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_md)
        .bg(background)
        .sized(look.text_sm, &look)
        .weight(500.)
        .font_features(look.interface.with(&[("tnum", 1)]))
        .text_color(color)
        .when(usable, |button| button.cursor_pointer())
        .when(busy, |button| button.cursor_not_allowed())
        .child((at + 1).to_string())
        .child(
            div()
                .flex()
                .when(!answered, |mark| mark.opacity(0.))
                .child(icon("check", 14.).color(look.success)),
        )
        .when_some(live, |button, live| {
            let goes = live.on(move |form, _, window, cx| form.go(at, window, cx));
            button.on_click(move |_, window, cx| goes(window, cx))
        });
    let button = ringed(button, &held, look.radius_md);
    faded(button, if busy { crate::ui::DISABLED } else { 1. })
}

/// The question itself, its options and the room for the user's own words.
fn asked(
    id: &ElementId,
    question: &QuestionItem,
    begun: &Begun,
    busy: bool,
    live: Option<&Live>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let around = around(live, &look);
    let several = question.multi_select;
    let heading = part(id, "legend");
    let focus = live.map(|live| live.form.read(cx).heading.clone());
    let held = Held::new(heading.clone(), focus.as_ref(), live.is_some(), window, cx);
    let legend = div()
        .id(heading)
        .role(Role::Heading)
        .aria_label(question.question.clone())
        .when_some(focus, |this, focus| this.track_focus(&focus))
        // A browser insets it so.
        .px(px(2.))
        // One not written yet keeps its line, so the text arrives without moving the card.
        .min_h(code_leading(look.text_md, look.leading_snug, look.scale))
        .lined(look.text_md, look.leading_snug, &look)
        .weight(600.)
        .text_color(look.text)
        .child(question.question.clone());
    // Its room is its own, which nothing under it shares.
    let legend = div()
        .flex()
        .pb(px(8.))
        .child(div().min_w(px(0.)).child(ringed(legend, &held, px(0.))));
    let count = question.options.len();
    let options: Vec<_> = question
        .options
        .iter()
        .enumerate()
        .map(|(at, choice)| {
            let chosen = begun.is_chosen(question, &choice.label);
            let live = live.filter(|_| !busy);
            option(
                id,
                [at, count],
                question,
                choice,
                chosen,
                busy,
                live,
                window,
                cx,
            )
        })
        .collect();
    let options = match several {
        true => div()
            .id(part(id, "options"))
            .role(Role::Group)
            .aria_label(question.question.clone())
            .children(options)
            .into_any_element(),
        // Changes with the question, so that each has its own choice of where Tab enters.
        false => base::RadioGroup::new(part(id, format!("options-{}", question.id)))
            .aria_label(question.question.clone())
            .children(options)
            .into_any_element(),
    };
    let field = live.map(|live| {
        live.form
            .update(cx, |form, cx| form.field(question, window, cx))
    });
    let field = field.unwrap_or_else(|| {
        window.use_keyed_state(part(id, "unwritten"), cx, |window, cx| {
            TextareaState::new(window, cx)
        })
    });
    if field.read(cx).presentation().is_disabled() != (busy || live.is_none()) {
        field.update(cx, |field, cx| {
            field.set_disabled(busy || live.is_none(), cx)
        });
    }
    let own = if count > 0 {
        "Your own answer"
    } else {
        "Your answer"
    };
    div()
        .mb(px(16.))
        .min_w(px(0.))
        .child(legend)
        .when(count > 0, |this| {
            let how = if several {
                "Choose any that apply."
            } else {
                "Choose one."
            };
            this.child(quiet_line(how, &look).mb(px(8.)))
        })
        .when(count > 0, |this| this.child(options))
        .child(
            div()
                .mt(px(12.))
                .child(
                    div()
                        .mb(px(6.))
                        .sized(look.text_xs, &look)
                        .weight(500.)
                        .text_color(look.text_muted)
                        .child(own),
                )
                .child(
                    text_area(
                        part(id, "text"),
                        format!("Your answer: {}", question.question),
                        &field,
                    )
                    .least(px(64.))
                    .spelled(),
                )
                // It stands on a line of text, whose letters would reach below it.
                .child(div().h(look.line(around) - look.baseline(around))),
        )
}

/// A choice of a question: a radio button where one is asked for, or a checkbox.
#[allow(
    clippy::too_many_arguments,
    reason = "each says one thing of the option"
)]
fn option(
    id: &ElementId,
    [at, count]: [usize; 2],
    question: &QuestionItem,
    choice: &QuestionOption,
    chosen: bool,
    busy: bool,
    live: Option<&Live>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let look = cx.look();
    let id = part(id, format!("option-{at}"));
    let held = Held::new(id.clone(), None, live.is_some(), window, cx);
    let (background, border) = match () {
        () if chosen => (look.accent_soft, look.accent_border),
        () if held.hovered() => (look.input_bg, look.border_hover),
        () => (look.input_bg, look.border_strong),
    };
    let background = fading(&id, "background", background, window, cx);
    let border = fading(&id, "border", border, window, cx);
    let kind = if question.multi_select {
        Tick::Check
    } else {
        Tick::Radio
    };
    let radius = match kind {
        Tick::Radio => look.control_px(8.),
        Tick::Check => px(0.),
    };
    let mark = ringed(tick(kind, chosen, &held, busy), &held, radius);
    let said = SharedString::from(match choice.description.is_empty() {
        true => choice.label.to_string(),
        false => format!("{}, {}", choice.label, choice.description),
    });
    let words = div()
        .min_w(px(0.))
        .child(
            within_lines(look.text_base, around(live, &look), &look)
                .weight(500.)
                .text_color(look.text)
                .child(choice.label.clone()),
        )
        .when(!choice.description.is_empty(), |this| {
            this.child(
                div()
                    .mt(px(2.))
                    .sized(look.text_sm, &look)
                    .text_color(look.text_muted)
                    .child(choice.description.clone()),
            )
        });
    let goes_on = live.map(|live| {
        live.on(|form, live, window, cx| {
            form.go_on(&live.asker, &live.request, window, cx);
        })
    });
    let choose = live.map(|live| {
        let (question, label) = (question.clone(), choice.label.clone());
        let live = live.clone();
        move |on: bool, window: &mut Window, cx: &mut App| {
            live.form.update(cx, |form, cx| {
                form.choose(&question, &label, on, window, cx);
            })
        }
    });
    // A row of the mark and its words, all of which chooses it.
    let row = |row: Div| {
        row.flex()
            .items_start()
            .gap(px(11.))
            .px(px(12.))
            .py(px(10.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_lg)
            .bg(background)
            .when(live.is_some(), |this| this.cursor_pointer())
            .child(
                div()
                    .flex_none()
                    // Its middle on the choice's first line.
                    .my(look.text_px(10.) - look.control_px(8.))
                    .child(mark),
            )
            .child(words)
    };
    let drawn = match kind {
        Tick::Radio => base::Radio::new(id.clone())
            .checked(chosen)
            .disabled(live.is_none())
            .set_position(at + 1, count)
            .track_focus(&held.focus)
            .accessibility_label(said)
            .touches(&held.touch)
            .when_some(choose, |radio, choose| {
                radio.on_change(move |on, _, window, cx| choose(on, window, cx))
            })
            .child(row(div()))
            .into_any_element(),
        Tick::Check => base::Checkbox::new(id.clone())
            .checked(chosen)
            .disabled(live.is_none())
            .track_focus(&held.focus)
            .accessibility_label(said)
            .touches(&held.touch)
            .when_some(choose, |check, choose| {
                check.on_change(move |state, _, window, cx| {
                    choose(state == base::CheckboxState::Checked, window, cx)
                })
            })
            .child(row(div()))
            .into_any_element(),
    };
    div()
        .my(px(6.))
        // Enter goes on, as it submits a page's form, and does not choose.
        .when_some(goes_on, |this, goes_on| {
            this.capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    goes_on(window, cx);
                }
            })
        })
        .child(measured(name_of(&part(&id, "row")), drawn))
}

/// A digit chooses the option of its number wherever no words are typed.
fn keys(live: Live, step: usize) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let stroke = &event.keystroke;
        if stroke.modifiers.modified() {
            return;
        }
        let Some(question) = live.request.questions.get(step) else {
            return;
        };
        let form = live.form.read(cx);
        if form.is_written(question, window, cx) {
            return;
        }
        let digit = stroke.key.parse::<usize>().ok();
        let choice = digit.and_then(|digit| question.options.get(digit.checked_sub(1)?));
        if let Some(choice) = choice {
            let on = !question.multi_select || !form.begun.is_chosen(question, &choice.label);
            cx.stop_propagation();
            live.form.update(cx, |form, cx| {
                form.choose(question, &choice.label, on, window, cx);
            });
        }
    }
}
