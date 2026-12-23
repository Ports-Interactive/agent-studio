//! Who uses what: Agent Studio itself, each chat and what runs for a workflow, then everything else,
//! each with its programs, the largest first by the column chosen.
use super::{
    super::words::{Column, by_column, owner_id, owner_name, percent, program_order},
    ResourcesWindow,
    lines::{Line, PAD, Table, cell},
};
use crate::{
    look::{HasLook, Tokens},
    model::resources::Details,
    reservations,
    ui::{Held, TextStyles, Touchable, flow, long_column, measured, ringed, scroll_box},
};
use gpui_kit::{
    AnyElement, Context, Div, IntoElement, ParentElement, Pixels, Role, SharedString, Styled,
    Window, base, div, prelude::*, px,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

/// How many programs an owner shows until all are asked for.
const FIRST: usize = 8;

/// How wide a column is: as wide as the widest number `lines` show in it, or its name.
fn wide(
    column: Column,
    lines: &[Line],
    details: &Details,
    look: &Rc<Tokens>,
    window: &Window,
) -> Pixels {
    let words = |text: &str, weight: f32| {
        let words = flow(look.text_sm, look.text, look).weight(weight).figures();
        words.words(text).width(window)
    };
    let owner = |at: usize| &details.owners[at];
    let says = lines.iter().filter_map(|line| match *line {
        Line::Owner(at) => Some(column.says(&owner(at).uses)),
        Line::Program(at, program) => Some(column.says(&owner(at).programs[program].uses)),
        Line::Ended(at) if column == Column::Cpu => Some(percent(owner(at).ended)),
        _ => None,
    });
    let widest = says.map(|says| words(&says, 400.));
    widest.fold(words(column.name(), 500.), Pixels::max) + px(PAD * 2.)
}

/// A number for lines that are as high as these at the same places.
fn version(lines: &[Line]) -> u64 {
    let mut hasher = DefaultHasher::new();
    lines.hash(&mut hasher);
    hasher.finish()
}

impl ResourcesWindow {
    /// The lines of the table: the owners of each half, and the programs of those that show them.
    fn lines(&self, details: &Details, names: &[SharedString]) -> Vec<Line> {
        let mut lines = Vec::new();
        for (group, studio) in [("Agent Studio", true), ("Everything else", false)] {
            lines.push(Line::Group(group));
            let owners = details.owners.iter().enumerate();
            let mut owners: Vec<_> = owners.filter(|(_, owner)| owner.studio == studio).collect();
            owners.sort_by(|(one, a), (other, b)| {
                by_column(
                    self.sort,
                    (&a.uses, &names[*one]),
                    (&b.uses, &names[*other]),
                )
            });
            for (at, owner) in owners {
                lines.push(Line::Owner(at));
                let id = owner_id(&owner.owner);
                if !self.expanded.contains(&id) {
                    continue;
                }
                let count = owner.programs.len();
                let shown = match self.all.contains(&id) {
                    true => count,
                    false => count.min(FIRST),
                };
                let programs = program_order(&owner.programs, self.sort).into_iter();
                lines.extend(
                    programs
                        .take(shown)
                        .map(|program| Line::Program(at, program)),
                );
                if owner.ended >= 0.1 {
                    lines.push(Line::Ended(at));
                }
                if count > FIRST {
                    lines.push(Line::More(at, count));
                }
            }
        }
        lines
    }

    pub(super) fn table(
        &self,
        details: &Rc<Details>,
        with_gpu: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = cx.look();
        let owners = details.owners.iter();
        let names = owners.map(|owner| owner_name(&owner.owner, &|id| reservations::title(id, cx)));
        let names: Vec<SharedString> = names.collect();
        let lines = self.lines(details, &names);
        let shown = Column::ALL.into_iter();
        let shown =
            shown.filter(|column| with_gpu || matches!(column, Column::Cpu | Column::Memory));
        let columns: Vec<(Column, Pixels)> = shown
            .map(|column| (column, wide(column, &lines, details, &look, window)))
            .collect();
        let heads = self.heads(&columns, window, cx);
        let (count, version) = (lines.len(), version(&lines));
        let table = Table {
            view: cx.entity(),
            details: details.clone(),
            names,
            lines,
            columns,
            sort: self.sort,
        };
        let column = long_column("lines", count, px(0.), move |at, window, cx| {
            table.line(at, window, cx)
        });
        let within = scroll_box("owners/lines")
            .flex_auto()
            .min_h(px(0.))
            .child(heads)
            .child(column.version(version));
        let table = div()
            .id("owners")
            .role(Role::Table)
            .flex()
            .flex_col()
            .flex_initial()
            .min_h(px(0.))
            .border_1()
            .border_color(look.border)
            .rounded(look.radius_xl)
            .font_features(look.interface.with(&[("tnum", 1)]))
            .child(within);
        measured("owners", table)
    }

    /// The names of the columns, each of which lists the owners by itself.
    fn heads(
        &self,
        columns: &[(Column, Pixels)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = cx.look();
        let columns: Vec<AnyElement> = columns
            .iter()
            .map(|&(column, width)| {
                let sorted = self.sort == column;
                let held = Held::new(("sort", column as usize), None, true, window, cx);
                let color = match sorted || held.hovered() {
                    true => look.text,
                    false => look.text_muted,
                };
                let button = base::Button::new(held.id.clone())
                    .track_focus(&held.focus)
                    .touches(&held.touch)
                    .sized(look.text_sm, &look)
                    .px(px(4.))
                    .py(px(2.))
                    .my(px(-2.))
                    .mx(px(-4.))
                    .weight(500.)
                    .text_color(color)
                    .cursor_pointer()
                    .accessibility_label(column.name())
                    .aria_selected(sorted)
                    .child(column.name())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sort = column;
                        cx.notify();
                    }));
                cell(width)
                    .child(ringed(button, &held, look.radius_xs))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .items_center()
            .py(px(8.))
            .border_b_1()
            .border_color(look.border)
            .text_color(look.text_muted)
            .child(div().flex_1().min_w(px(0.)).px(px(PAD)).child("Name"))
            .children(columns)
    }

    pub(super) fn toggle(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if !self.expanded.remove(id) {
            self.expanded.insert(id.clone());
        }
        cx.notify();
    }

    pub(super) fn toggle_all(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if !self.all.remove(id) {
            self.all.insert(id.clone());
        }
        cx.notify();
    }
}
