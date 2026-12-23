//! The lines of the table of who uses what, as each is drawn: the names of its two halves, who uses
//! the computer, and under those that show them their programs.
use super::{
    super::words::{Column, owner_chat, owner_id, percent},
    ResourcesWindow,
};
use crate::{
    look::{HasLook, Tokens},
    model::{
        HasModel, Place,
        resources::{Details, Use},
    },
    motion::{EASE, moving},
    ui::{
        Button, Held, Hinted, Kind, TextStyles, Touchable, faded, flow, icon, part, ringed,
        shows_focus, spoken_heading, touch,
    },
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, IntoElement, ParentElement, Pixels, Role,
    SharedString, Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// What stands beside what a cell holds.
pub const PAD: f32 = 12.;

/// A line of the table, by the places the app told its owners and their programs at.
#[derive(Clone, Copy, Hash)]
pub enum Line {
    Group(&'static str),
    Owner(usize),
    Program(usize, usize),
    /// What an owner's processes used that ended between two readings.
    Ended(usize),
    /// Shows all of an owner's programs, of which there are so many, or its first ones again.
    More(usize, usize),
}

/// The table as it is drawn, for the lines in view.
pub struct Table {
    pub view: Entity<ResourcesWindow>,
    pub details: Rc<Details>,
    /// Those of its owners.
    pub names: Vec<SharedString>,
    pub lines: Vec<Line>,
    /// The columns there are and how wide each is.
    pub columns: Vec<(Column, Pixels)>,
    pub sort: Column,
}

/// A line before it answers the pointer: what is read of it, and what it holds.
struct Drawn {
    id: ElementId,
    says: String,
    holds: Div,
}

/// A cell of numbers.
pub fn cell(width: Pixels) -> Div {
    let cell = div().flex_none().w(width).px(px(PAD));
    cell.flex().justify_end().whitespace_nowrap()
}

/// How many processes there are.
fn count(processes: usize, look: &Tokens) -> Div {
    div()
        .flex_none()
        .sized(look.text_xs, look)
        .text_color(look.text_faint)
        .child(format!("×{processes}"))
}

/// A name with what stands beside it, which leaves room for the numbers. A program's stands under
/// its owner's.
fn named(is_program: bool, look: &Tokens) -> Div {
    let within = if is_program {
        look.control_px(26.)
    } else {
        px(0.)
    };
    let cell = div().flex_1().min_w(px(0.)).py(px(5.)).pr(px(PAD));
    cell.pl(px(PAD) + within)
}

/// What a name's cell holds.
fn beside(look: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w(px(0.))
        .max_w(look.text_px(380.))
}

impl Table {
    pub fn line(&self, at: usize, window: &mut Window, cx: &mut App) -> AnyElement {
        let drawn = match self.lines[at] {
            Line::Group(name) => return group(name, at > 0, cx),
            Line::Owner(owner) => self.owner(owner, window, cx),
            Line::Program(owner, program) => self.program(owner, program, cx),
            Line::Ended(owner) => self.ended(owner, cx),
            Line::More(owner, total) => self.more(owner, total, cx),
        };
        let look = cx.look();
        let touch = touch(&drawn.id, window, cx);
        let hovered = touch.read(cx).hovered;
        let ends = at + 1 == self.lines.len();
        drawn
            .holds
            .flex()
            .items_center()
            .id(drawn.id)
            .role(Role::Row)
            .when(!drawn.says.is_empty(), |row| row.aria_label(drawn.says))
            .touches(&touch)
            .relative()
            // Within the corners of the table.
            .when(ends, |row| row.rounded_b(look.radius_xl - px(1.)))
            .when(hovered, |row| row.bg(look.hover))
            .into_any_element()
    }

    /// The cells of a line's numbers.
    fn numbers(&self, says: impl Fn(Column) -> String, look: &Tokens) -> Vec<Div> {
        let cells = self.columns.iter().map(|&(column, width)| {
            let color = match column == self.sort {
                true => look.text,
                false => look.text_secondary,
            };
            let cell = cell(width).py(px(5.)).text_color(color);
            cell.child(says(column))
        });
        cells.collect()
    }

    /// What is read of a line: its name, then each number with its column's name.
    fn read(&self, name: &str, uses: &Use) -> String {
        let columns = self.columns.iter();
        columns.fold(name.to_owned(), |says, (column, _)| {
            format!("{says}, {} {}", column.name(), column.says(uses))
        })
    }

    fn owner(&self, at: usize, window: &mut Window, cx: &mut App) -> Drawn {
        let look = cx.look();
        let owner = &self.details.owners[at];
        let name = &self.names[at];
        let id = ElementId::from(owner_id(&owner.owner));
        let expands = self.expands(at, window, cx);
        let chat = owner_chat(&owner.owner);
        let opens = chat.map(|chat| opens(&id, chat, name, window, cx));
        let words = flow(look.text_sm, look.text_secondary, &look).figures();
        let words = div()
            .id(part(&id, "name"))
            .min_w(px(0.))
            .child(words.one_line().words(name))
            .hint(name.clone());
        let several = (owner.processes > 0).then_some(owner.processes);
        let says = match several {
            Some(several) => format!("{name} ×{several}"),
            None => name.to_string(),
        };
        let name = beside(&look)
            .child(expands)
            .child(words)
            .children(several.map(|several| count(several, &look)))
            .children(opens);
        Drawn {
            id,
            says: self.read(&says, &owner.uses),
            holds: div()
                .child(named(false, &look).child(name))
                .children(self.numbers(|column| column.says(&owner.uses), &look)),
        }
    }

    /// The arrow that shows the programs of an owner.
    fn expands(&self, at: usize, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let look = cx.look();
        let owner = &self.details.owners[at];
        let id = owner_id(&owner.owner);
        let has_any = !owner.programs.is_empty();
        let open = self.view.read(cx).expanded.contains(&id);
        let held = part(&id.clone().into(), "programs");
        let held = Held::new(held, None, has_any, window, cx);
        let turned = if open { 0.25 } else { 0. };
        let fast = look.duration_fast;
        let turned = moving(&held.id, "arrow", turned, fast, EASE, window, cx);
        let color = match held.hovered() {
            true => look.text,
            false => look.text_muted,
        };
        let view = self.view.clone();
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .disabled(!has_any)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(look.control_px(20.))
            .rounded(look.radius_xs)
            .accessibility_label(format!("Programs of {}", self.names[at]))
            .aria_expanded(open)
            .when(has_any, |button| button.cursor_pointer())
            .on_click(move |_, _, cx| {
                view.update(cx, |view, cx| view.toggle(&id, cx));
            })
            .child(icon("chevron-right", 14.).color(color).turned(turned));
        let shown = if has_any { 1. } else { 0.3 };
        faded(ringed(button, &held, look.radius_xs), shown)
    }

    fn program(&self, owner: usize, at: usize, cx: &App) -> Drawn {
        let look = cx.look();
        let owner = &self.details.owners[owner];
        let program = &owner.programs[at];
        let words = flow(look.text_sm, look.text_secondary, &look).figures();
        let words = words.one_line().words(&program.name);
        let words = match program.distribution {
            Some(_) => words.said(" WSL", 400., look.text_muted),
            None => words,
        };
        let several = (program.processes > 1).then_some(program.processes);
        let says = match several {
            Some(several) => format!("{} ×{several}", words.says()),
            None => words.says(),
        };
        let words = div()
            .id("name")
            .min_w(px(0.))
            .child(words)
            .hint(program.name.clone());
        let name = beside(&look)
            .child(words)
            .children(several.map(|several| count(several, &look)));
        Drawn {
            id: (owner_id(&owner.owner), at).into(),
            says: self.read(&says, &program.uses),
            holds: div()
                .child(named(true, &look).child(name))
                .children(self.numbers(|column| column.says(&program.uses), &look)),
        }
    }

    fn ended(&self, owner: usize, cx: &App) -> Drawn {
        let look = cx.look();
        let owner = &self.details.owners[owner];
        let ended = percent(owner.ended);
        let name = named(true, &look)
            .text_color(look.text_muted)
            .child("Ended processes");
        let numbers = self.numbers(
            |column| match column {
                Column::Cpu => ended.clone(),
                _ => String::new(),
            },
            &look,
        );
        Drawn {
            id: part(&owner_id(&owner.owner).into(), "ended"),
            says: format!("Ended processes, CPU {ended}"),
            holds: div().child(name).children(numbers),
        }
    }

    fn more(&self, owner: usize, total: usize, cx: &App) -> Drawn {
        let id = owner_id(&self.details.owners[owner].owner);
        let label = match self.view.read(cx).all.contains(&id) {
            true => "Show fewer".into(),
            false => format!("Show all {total}"),
        };
        let (named, view) = (ElementId::from(id.clone()), self.view.clone());
        let more = Button::new(part(&named, "more"), label)
            .kind(Kind::Text)
            .on_click(move |_, _, cx| {
                view.update(cx, |view, cx| view.toggle_all(&id, cx));
            });
        Drawn {
            id: part(&named, "last line"),
            says: String::new(),
            holds: div().px(px(PAD)).py(px(5.)).child(more),
        }
    }
}

/// The name of a half of the table, with a line above it unless it begins it.
fn group(name: &'static str, below_another: bool, cx: &App) -> AnyElement {
    let look = cx.look();
    spoken_heading(name)
        .pt(px(12.))
        .pb(px(5.))
        .px(px(PAD))
        .when(below_another, |this| {
            this.border_t_1().border_color(look.border)
        })
        .weight(600.)
        .text_color(look.text)
        .child(name)
        .into_any_element()
}

/// The button of the row `row` that opens its chat, called `name`.
fn opens(
    row: &ElementId,
    chat: &SharedString,
    name: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let kept = part(row, "chat focus");
    let kept = window.use_keyed_state(kept, cx, |_, cx| cx.focus_handle());
    let focus = kept.read(cx).clone();
    // Shown over the row alone, or once the keyboard comes to it.
    let shown = touch(row, window, cx).read(cx).hovered || shows_focus(&focus, window);
    let side = cx.look().control_px(22.);
    let chat = chat.clone();
    let mark = icon("message-square", 13.);
    let button = Button::icon(part(row, "open"), mark, format!("Open {name}"))
        .hint("Open chat")
        .side(side)
        .track_focus(&focus)
        .on_click(move |_, _, cx| {
            super::close(cx);
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
        });
    faded(button, if shown { 1. } else { 0. })
}
