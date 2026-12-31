//! A field for words and values. A value is a mark one can press, in the color of the step it comes from,
//! and `{{` or the button at its end brings the list of them, each with what it was last time. What the
//! workflow keeps is the text with `{{step.output}}` in it, as an agent writes one.
use super::{parts::writes_in, step::Step};
use crate::{
    kit::{Child, El, MenuAt, Press, around, close_menu, el, icon, item, menu, menu_at, scrolled},
    look::HasLook,
    ui::{self, TakesText as _},
    workflows::graph::values::{self, Giver, Named, only_value, written},
};
use agent_studio_core::workflows::{js, model::Graph, templates::placeholders};
use gpui_kit::{
    App, AppContext as _, Context, Edges, ElementId, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _,
    RenderOnce, Role, SharedString, Styled as _, Subscription, Window,
    base::input::{
        IndentInline, InlineToken, InputAccessibility, InputContent, InputEvent, InputState,
        OutdentInline, Textarea, TextareaState,
    },
    canvas, div, px,
};
use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

type Typed = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// What a value is called, and in which color, once more for what draws a mark of it.
type Marks = Rc<RefCell<Arc<Graph>>>;

/// `text` with its values as marks of `graph`.
fn content(text: &SharedString, graph: &Graph) -> InputContent {
    let mut whole = InputContent::new(text.clone());
    for (place, path) in placeholders(text) {
        let named = values::named(graph, path);
        let own = InlineToken::new(path.to_owned(), text[place.clone()].to_owned());
        let own = own.with_label(format!("{}: {}", named.from, named.name));
        // One written over several lines stays as it is written.
        if let Ok(with) = whole.clone().with_token(place, own) {
            whole = with;
        }
    }
    whole
}

/// The text of such a field, from frame to frame.
struct Saying {
    text: Entity<TextareaState>,
    /// The value it was given last.
    given: SharedString,
    marks: Marks,
    typed: Option<Typed>,
    step: Option<Step>,
    label: SharedString,
    _heard: Subscription,
}

impl Saying {
    fn new(
        value: &SharedString,
        graph: &Arc<Graph>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (first, of) = (value.clone(), graph.clone());
        let text = cx.new(|cx| {
            let mut text = TextareaState::new(window, cx);
            text.set_auto_grow(1, usize::MAX, cx);
            text.set_value(content(&first, &of), window, cx);
            text
        });
        let heard = cx.subscribe_in(&text, window, Self::hear);
        Self {
            text,
            given: value.clone(),
            marks: Rc::new(RefCell::new(graph.clone())),
            typed: None,
            step: None,
            label: SharedString::default(),
            _heard: heard,
        }
    }

    fn hear(
        &mut self,
        text: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let now = text.read(cx).value();
        let at = text.read(cx).cursor();
        // `{{` asks for a value, which takes its place.
        let begins = now.get(..at).is_some_and(|before| before.ends_with("{{"));
        let closed = now.get(at..).is_some_and(|after| after.starts_with("}}"));
        let was = self.given.len() + 1 == now.len();
        if begins && !closed && was {
            let (step, text, label) = (self.step.clone(), text.clone(), self.label.clone());
            window.defer(cx, move |window, cx| {
                let Some(step) = step else { return };
                let place = at - 2..at;
                let Some(bounds) = text.read(cx).range_to_bounds(&place) else {
                    return;
                };
                let at = menu_at("value", bounds);
                let choose = move |path: &str, window: &mut Window, cx: &mut App| {
                    bring(&text, Some(place.clone()), path, window, cx);
                };
                open_values(&step, at.label(label), None, choose, None, window, cx);
            });
        }
        self.mark(cx);
        self.given = now.clone();
        if let Some(typed) = self.typed.clone() {
            typed(&now, window, cx);
        }
    }

    /// Has the values in it be marks, as they are called now.
    fn mark(&self, cx: &mut Context<Self>) {
        let graph = self.marks.borrow().clone();
        self.text.update(cx, |text, cx| {
            let own = content(&text.value(), &graph);
            // Not while a letter is composed, nor within a value one writes by hand.
            let _ = text.set_tokens(own, cx);
        });
    }
}

/// Puts the value at `path` where the cursor is, or in place of `place`, with the keyboard behind it.
fn bring(
    text: &Entity<TextareaState>,
    place: Option<Range<usize>>,
    path: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let own = InlineToken::new(path.to_owned(), written(path));
    text.update(cx, |text, cx| {
        let place = place.unwrap_or_else(|| text.selected_range());
        let end = place.end;
        let whole = text.value();
        let place = match whole.get(place.clone()) {
            Some(_) => place,
            None => whole.len()..whole.len(),
        };
        if text
            .replace_range_with_token(place, own, window, cx)
            .is_ok()
            && end == whole.len()
        {
            // What is written next is apart from it.
            text.insert(" ", window, cx);
        }
        text.focus_handle(cx).focus(window, cx);
    });
}

/// How a field for words and values is drawn.
pub struct Say {
    id: SharedString,
    label: SharedString,
    value: SharedString,
    place: SharedString,
    rows: usize,
    typed: Typed,
}

/// The text `value` of `step`, called `label`, which `typed` hears as it changes.
pub fn say(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    place: impl Into<SharedString>,
    typed: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Say {
    Say {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        place: place.into(),
        rows: 1,
        typed: Rc::new(typed),
    }
}

impl Say {
    /// Has as many lines at rest, where one alone would be a line of text.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    pub fn draw(self, step: &Step, window: &mut Window, cx: &mut App) -> El {
        let graph = step.graph();
        let (first, of) = (self.value.clone(), graph.clone());
        let id = ElementId::from(self.id.clone());
        let saying = window.use_keyed_state((id.clone(), "saying"), cx, move |window, cx| {
            Saying::new(&first, &of, window, cx)
        });
        let text = saying.read(cx).text.clone();
        let (rows, typed) = (self.rows, self.typed);
        saying.update(cx, |saying, cx| {
            saying.typed = Some(typed);
            saying.step = Some(step.clone());
            saying.label.clone_from(&self.label);
            let renamed = !Arc::ptr_eq(&*saying.marks.borrow(), &graph);
            *saying.marks.borrow_mut() = graph;
            if saying.given != self.value {
                saying.given = self.value.clone();
                if text.read(cx).value() != self.value {
                    let own = content(&self.value, &saying.marks.borrow());
                    text.update(cx, |text, cx| text.set_value(own, window, cx));
                }
            } else if renamed {
                saying.mark(cx);
            }
        });
        writes_in(text.focus_handle(cx));
        let marks = saying.read(cx).marks.clone();
        let field = Field {
            id: id.clone(),
            text: text.clone(),
            label: self.label.clone(),
            hint: self.place,
            rows,
            marks,
            step: step.clone(),
        };
        let focuses = text.clone();
        let write = el("div.w-write")
            .key("write")
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focuses.focus_handle(cx).focus(window, cx);
            })
            .child(Child::Any(field.into_any_element()));
        // With the room it has at its edges.
        let write = match rows {
            1 => write,
            _ => write.style(format!("min-height:{}em", rows as f32 * 1.55 + 0.9)),
        };
        let (of, label) = (step.clone(), self.label);
        let says = format!("Bring a value into: {label}");
        let brings = el("button.w-bring")
            .key("bring")
            .title("A value ({{)")
            .says(says)
            .child(icon("braces", 13.))
            .press(move |press, window, cx| {
                let text = text.clone();
                let choose = move |path: &str, window: &mut Window, cx: &mut App| {
                    bring(&text, None, path, window, cx);
                };
                let at = menu("value", press).ends().label(label.clone());
                open_values(&of, at, None, choose, None, window, cx);
            });
        el("div.w-say")
            .key(id)
            .class_if(rows == 1, "one")
            .child(write)
            .child(brings)
    }
}

/// The text itself.
#[derive(IntoElement)]
struct Field {
    id: ElementId,
    text: Entity<TextareaState>,
    label: SharedString,
    hint: SharedString,
    rows: usize,
    marks: Marks,
    step: Step,
}

/// How much of its width GPUI Kit never uses, for a scrollbar that lies over the text here.
const KEPT: f32 = 10.;

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let letters = around().map(|around| around.computed().letters.clone());
        let scale = window.scale_factor();
        let (font, size, line, color) = match &letters {
            Some(own) => (own.font(), px(own.size), px(own.line_px(scale)), own.color),
            None => (
                look.interface.font(gpui_kit::FontWeight(400.)),
                look.text_base,
                look.line(look.text_base),
                look.text,
            ),
        };
        let line = window.pixel_snap(line);
        let rows = self.rows;
        let (label, menu) = (self.label.clone(), ui::field_menu(&self.text));
        // What stands in one that is empty is told as well.
        let label = match self.hint.is_empty() || !self.text.read(cx).value().is_empty() {
            true => label,
            false => format!("{label}, {}", self.hint).into(),
        };
        self.text.update(cx, |text, _| {
            let mut colors = ui::editor_colors(&look);
            colors.foreground = color;
            text.set_editor_style(colors);
            text.set_editor_paddings(Edges::default());
            text.on_context_menu(menu);
            let role = if rows == 1 {
                Role::TextInput
            } else {
                Role::MultilineTextInput
            };
            text.set_accessibility(InputAccessibility::new(Some(role)).with_label(Some(label)));
        });
        if rows > 1 {
            ui::spelling::checked(&self.text, cx);
        }
        let hangs = ui::hanging(&font, size, window);
        let own = self.text.read(cx);
        let taken = own.display_map().wrap_row_count();
        let lines = taken.max(1);
        let empty = own.value().is_empty();
        let hint = empty.then(|| {
            let hint = div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(self.hint);
            hint.text_color(look.text_faint)
        });
        let marks = self.marks.clone();
        // The field keeps this for as long as it is there, so nothing in it may keep the field.
        let (step, held) = (self.step, self.text.downgrade());
        let typed = Textarea::new(&self.text)
            .token(move |context, _, _| {
                let named = values::named(&marks.borrow(), context.token().id());
                crate::workflows::graph::mark(&named)
                    .class_if(context.is_selected(), "chosen")
                    .into_any_element()
            })
            .on_token_click(move |event, window, cx| {
                let Some(held) = held.upgrade() else { return };
                let (place, path) = (event.range(), event.token().id().clone());
                let at = menu_at("value", event.bounds());
                let (text, gone, away) = (held.clone(), held, place.clone());
                let choose = move |path: &str, window: &mut Window, cx: &mut App| {
                    let own = InlineToken::new(path.to_owned(), written(path));
                    text.update(cx, |text, cx| {
                        let _ = text.replace_range_with_token(place.clone(), own, window, cx);
                    });
                };
                let drop: Act = Rc::new(move |window, cx| {
                    gone.update(cx, |text, cx| {
                        text.set_selected_range(away.clone(), cx);
                        text.replace("", window, cx);
                    });
                });
                open_values(
                    &step,
                    at.label("Value"),
                    Some(path),
                    choose,
                    Some(drop),
                    window,
                    cx,
                );
            });
        // How its text breaks is known once it was laid out this wide: as high as that has it then.
        let breaks = self.text.clone();
        let high = canvas(
            move |_, window, cx| {
                if breaks.read(cx).display_map().wrap_row_count() != taken {
                    window.defer(cx, move |_, cx| breaks.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, _, _, _| {},
        )
        .absolute();
        div()
            .id((self.id.clone(), "field"))
            .takes_text(&self.text)
            .relative()
            .w_full()
            .min_w(px(0.))
            .h(line * lines as f32)
            .font(font)
            .text_size(size)
            .line_height(line)
            .text_color(color)
            .cursor_text()
            // Tab goes on to what follows, and a field of one line takes no other.
            .capture_action(|_: &IndentInline, window, cx| {
                cx.stop_propagation();
                window.focus_next(cx);
            })
            .capture_action(|_: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            })
            .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                if rows == 1 && event.keystroke.key == "enter" {
                    cx.stop_propagation();
                    window.prevent_default();
                }
            })
            .children(hint)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right(px(-KEPT) - hangs)
                    .child(typed),
            )
            .child(high)
    }
}

// ---------- the list of values ----------
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Whether `giver` or one of its values is called by what is sought.
fn found(giver: Giver, sought: &str) -> Option<Giver> {
    let values = giver.values.iter().filter(|(_, name)| {
        sought.is_empty()
            || format!("{} {name}", giver.name)
                .to_lowercase()
                .contains(sought)
    });
    let values: Vec<_> = values.cloned().collect();
    (!values.is_empty()).then_some(Giver { values, ..giver })
}

/// Opens the values the texts of `step` can name, `now` among them, from the nearest step on. `drop`
/// takes the one it stands for out.
fn open_values(
    step: &Step,
    at: MenuAt,
    now: Option<SharedString>,
    choose: impl Fn(&str, &mut Window, &mut App) + 'static,
    drop: Option<Act>,
    window: &mut Window,
    cx: &mut App,
) {
    let finds = cx.new(|cx| InputState::new(window, cx).placeholder("Find a value"));
    let begins = finds.focus_handle(cx);
    let givers = values::givers(&step.graph(), &step.id);
    // What each was last time is read as the menu opens, not with each letter that is sought by.
    let was = |path: &str, cx: &App| -> SharedString {
        let text = step.last_text(path, cx).unwrap_or_default();
        js::head(js::first_line(&text), 80).to_owned().into()
    };
    let known: Vec<(Giver, Vec<SharedString>)> = givers
        .into_iter()
        .map(|giver| {
            let was = giver.values.iter().map(|(path, _)| was(path, cx)).collect();
            (giver, was)
        })
        .collect();
    let choose = Rc::new(choose);
    let first: Rc<RefCell<Option<String>>> = Rc::default();
    let (takes, enters) = (choose.clone(), first.clone());
    let holds = move |window: &mut Window, cx: &mut App| -> Vec<Child> {
        let sought = finds.read(cx).value().trim().to_lowercase();
        *first.borrow_mut() = None;
        let sections = known.iter().filter_map(|(giver, was)| {
            let shown = found(giver.clone(), &sought)?;
            let entries = shown.values.iter().map(|(path, name)| {
                first.borrow_mut().get_or_insert_with(|| path.clone());
                let at = giver.values.iter().position(|(own, _)| own == path);
                let (choose, own) = (choose.clone(), path.clone());
                item(name.clone())
                    .on(now.as_deref() == Some(path.as_str()))
                    .note(at.map(|at| was[at].clone()).unwrap_or_default())
                    .press(move |window, cx| choose(&own, window, cx))
            });
            let mark = el("span.w-ic").child(icon(giver.icon, 12.));
            let heading = el("h5").child(mark).child(giver.name.clone());
            let entries: Vec<Child> = entries.map(Into::into).collect();
            let section = el("section").class(giver.family.class());
            Some(
                section
                    .key(giver.name.clone())
                    .child(heading)
                    .children(entries),
            )
        });
        let sections: Vec<El> = sections.collect();
        let none = sections
            .is_empty()
            .then(|| el("p.none").child("Nothing found."));
        let list = el("div.menu-list.w-values")
            .children(sections)
            .children(none);
        let (takes, enters) = (takes.clone(), enters.clone());
        let mut all: Vec<Child> = vec![
            finder(&finds, "Find a value", move |window, cx| {
                let path = enters.borrow().clone();
                if let Some(path) = path {
                    close_menu(window, cx);
                    takes(&path, window, cx);
                }
            })
            .into(),
            scrolled("values", list, window, cx).into(),
        ];
        if let Some(drop) = drop.clone() {
            all.push(el("hr").into());
            let out = item("Take it out")
                .icon("x")
                .press(move |window, cx| drop(window, cx));
            all.push(out.into());
        }
        all
    };
    at.first(&begins).open(holds, window, cx);
}

/// The field a menu of ours is found in, whose Enter does `enter`.
pub fn finder(
    finds: &Entity<InputState>,
    label: &'static str,
    enter: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    let input = el("input.menu-find")
        .key("find")
        .child(crate::kit::typed(finds, label));
    el("label.w-find")
        .key("find-in-it")
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "enter" {
                cx.stop_propagation();
                enter(window, cx);
            }
        })
        .child(icon("search", 14.))
        .child(input)
}

/// What chooses one value, as a condition's or what a loop goes through. A text that is more than one
/// value is written as any other.
pub fn value_pick(
    id: impl Into<SharedString>,
    label: &'static str,
    value: &str,
    step: &Step,
    put: impl Fn(String, &mut App) + 'static,
) -> El {
    let path = only_value(value).map(|path| SharedString::from(path.to_owned()));
    let named: Option<Named> = path.as_ref().map(|path| values::named(&step.graph(), path));
    let shown: El = match &named {
        Some(named) => crate::workflows::graph::mark(named),
        None => el("span").child("Choose a value"),
    };
    let (of, put) = (step.clone(), Rc::new(put));
    el("button.soft.w-valpick")
        .key(id.into())
        .attr("aria-haspopup", "menu")
        .says(match &named {
            Some(named) => format!("{label}: {}, {}", named.from, named.name),
            None => format!("{label}: Choose a value"),
        })
        .child(shown)
        .child(icon("chevron-down", 13.))
        .press(move |press: &Press, window, cx| {
            let put = put.clone();
            let choose = move |path: &str, _: &mut Window, cx: &mut App| put(written(path), cx);
            let at = menu("value", press).label(label);
            open_values(&of, at, path.clone(), choose, None, window, cx);
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::fixtures::{definition, edge, node};
    use serde_json::json;

    fn graph() -> Graph {
        let made = definition(json!({ "graph": {
            "nodes": [node("start", "start", 0., 0.), node("draft", "agent", 0., 0.)],
            "edges": [edge("start", "out", "draft")],
        } }));
        made.graph
    }

    #[test]
    fn a_text_shows_its_values_as_marks_and_stays_as_it_is_written() {
        let text = SharedString::from("Read {{draft.output}}, then {{ gone.output }}.");
        let content = content(&text, &graph());
        assert_eq!(*content.text(), text);
        let marks: Vec<_> = content
            .tokens()
            .iter()
            .map(|own| own.token().clone())
            .collect();
        assert_eq!(marks.len(), 2);
        assert_eq!(
            (&**marks[0].id(), &**marks[0].label()),
            ("draft.output", "draft: Its answer")
        );
        // One that names nothing any more says so.
        assert_eq!(&**marks[1].label(), "gone.output: Gone");
    }

    #[test]
    fn a_value_is_found_by_its_name_and_by_its_steps() {
        let giver = || Giver {
            name: "Write it".into(),
            icon: "bot",
            family: crate::workflows::graph::Family::Agents,
            values: vec![
                ("draft.output".into(), "Its answer".into()),
                ("draft.json.done".into(), "All done".into()),
            ],
        };
        assert_eq!(found(giver(), "").unwrap().values.len(), 2);
        assert_eq!(found(giver(), "write").unwrap().values.len(), 2);
        assert_eq!(found(giver(), "all d").unwrap().values.len(), 1);
        assert!(found(giver(), "reply").is_none());
    }
}
