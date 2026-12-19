use super::*;
use pc::resources::{
    Adapter, Attribution, ChartPoint, Details, Tile, Use, memory, percent, sorted,
};

fn graph(tile: &Tile) -> Stateful<Div> {
    let p = palette();
    let mut name = format!("{}, last 10 minutes", tile.kind.title());
    if !tile.peak.is_empty() {
        name.push_str(&format!(": at most {}", tile.peak))
    }
    let paths = tile.runs.clone();
    let chart = canvas(
        |_, _, _| {},
        move |bounds, _, w, _| {
            let x = |v: f64| bounds.left() + bounds.size.width * v as f32;
            let y = |v: f64| bounds.bottom() - bounds.size.height * v as f32;
            for run in &paths {
                let Some((first, rest)) = run.split_first() else {
                    continue;
                };
                if rest.is_empty() {
                    continue;
                }
                for studio in [false, true] {
                    let height = |pt: &ChartPoint| if studio { pt.studio } else { pt.total };
                    let mut path = PathBuilder::fill();
                    path.move_to(point(x(first.x), bounds.bottom()));
                    for pt in run {
                        path.line_to(point(x(pt.x), y(height(pt))))
                    }
                    if let Some(last) = rest.last() {
                        path.line_to(point(x(last.x), bounds.bottom()))
                    }
                    path.close();
                    if let Ok(fill) = path.build() {
                        w.paint_path(
                            fill,
                            rgba(token_rgba(if studio {
                                "accent-strong"
                            } else {
                                "chart-rest"
                            })),
                        )
                    }
                }
                let mut line = PathBuilder::stroke(zoom_px(1.));
                line.move_to(point(x(first.x), y(first.total)));
                for pt in rest {
                    line.line_to(point(x(pt.x), y(pt.total)))
                }
                if let Ok(line) = line.build() {
                    w.paint_path(line, rgb(p.muted))
                }
            }
        },
    )
    .size_full();
    div()
        .id(format!("graph-{:?}", tile.kind))
        .role(Role::Image)
        .aria_label(name)
        .w_full()
        .h(ui_px(64.))
        .flex_none()
        .rounded(radius(6.))
        .overflow_hidden()
        .bg(rgba(token_rgba("meter-track")))
        .child(chart)
}
fn part(
    name: impl Into<SharedString>,
    value: impl Into<SharedString>,
    swatch: Option<&str>,
) -> Div {
    row()
        .gap(zoom_px(6.))
        .when_some(swatch, |d, token| {
            d.child(
                div()
                    .size(zoom_px(8.))
                    .rounded(radius(2.))
                    .bg(rgba(token_rgba(token))),
            )
        })
        .child(small(name))
        .child(label(value, 11., palette().txt))
}
fn headline(name: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    row()
        .w_full()
        .flex_wrap()
        .justify_between()
        .gap_x(zoom_px(10.))
        .gap_y(zoom_px(2.))
        .child(title(name, 12., palette().txt))
        .child(title(value, 16., palette().txt))
}
fn resource_card() -> Div {
    col()
        .min_w_0()
        .py(zoom_px(12.))
        .px(zoom_px(14.))
        .gap(zoom_px(8.))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .rounded(radius(12.))
        .bg(rgb(palette().sheet))
}
fn tile_card(tile: &Tile) -> Div {
    resource_card()
        .flex_1()
        .min_w(ui_px(220.))
        .child(headline(tile.kind.title(), tile.total.clone()))
        .child(graph(tile))
        .child(label("10 min", 10., palette().dim).mt(zoom_px(-6.)))
        .child(
            row()
                .flex_wrap()
                .gap_x(zoom_px(14.))
                .gap_y(zoom_px(4.))
                .child(part(
                    "Agent Studio",
                    tile.studio.clone(),
                    Some("accent-strong"),
                ))
                .child(part(
                    "Everything else",
                    tile.other.clone(),
                    Some("chart-rest"),
                )),
        )
}
fn adapter(a: &Adapter) -> Div {
    let mut bar = div()
        .relative()
        .w_full()
        .h(zoom_px(5.))
        .rounded_full()
        .overflow_hidden()
        .bg(rgba(token_rgba("meter-track")));
    for (value, token) in [
        (a.utilization, "chart-rest"),
        (a.studio.min(a.utilization), "accent-strong"),
    ] {
        bar = bar.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .w(relative((value / 100.).clamp(0., 1.) as f32))
                .bg(rgba(token_rgba(token))),
        );
    }
    let mut facts = row()
        .flex_wrap()
        .gap_x(zoom_px(14.))
        .gap_y(zoom_px(4.))
        .child(part("Agent Studio", percent(a.studio), None));
    if let Some(used) = a.memory_used {
        let mut text = memory(used);
        if let Some(total) = a.memory_total.filter(|n| *n > 0.) {
            text.push_str(&format!(" of {}", memory(total)))
        }
        facts = facts.child(part("Memory", text, None)).child(part(
            "Agent Studio's memory",
            memory(a.studio_memory),
            None,
        ));
    }
    for engine in a.engines.iter().filter(|e| e.utilization > 0.) {
        facts = facts.child(part(engine.name(), percent(engine.utilization), None))
    }
    resource_card()
        .w_full()
        .child(headline(a.name.clone(), percent(a.utilization)))
        .child(bar)
        .child(facts)
}
fn width(column: Column) -> Pixels {
    ui_px(match column {
        Column::Cpu | Column::Gpu => 74.,
        Column::Memory => 98.,
        Column::GpuMemory => 118.,
    })
}
fn row_line() -> Div {
    row()
        .w_full()
        .min_w_0()
        .px(zoom_px(12.))
        .py(zoom_px(5.))
        .hover(|s| s.bg(rgba(palette().hover)))
}
fn flag(active: bool) -> Toggled {
    if active {
        Toggled::True
    } else {
        Toggled::False
    }
}

impl Capacity {
    pub(super) fn resources(&self, _wide: Pixels, cx: &Context<Self>) -> Div {
        let tracker = self.state.tracker();
        let Some(usage) = tracker.current.as_ref() else {
            return muted("Reading…");
        };
        let mut d = col()
            .w_full()
            .flex_none()
            .min_w_0()
            .gap(zoom_px(18.))
            .child(
                row()
                    .items_stretch()
                    .flex_wrap()
                    .w_full()
                    .gap(zoom_px(10.))
                    .children(tracker.tiles.iter().map(tile_card)),
            );
        if let Some(details) = usage.details.as_ref() {
            d = d.child(self.owners(details, usage.columns(), cx));
            if !details.adapters.is_empty() {
                d = d.child(
                    col()
                        .w_full()
                        .gap(zoom_px(8.))
                        .child(title("GPUs", 14., palette().txt))
                        .children(details.adapters.iter().map(adapter)),
                );
            }
        } else {
            d = d.child(muted("Reading…"))
        }
        d
    }
    fn owners(&self, details: &Details, columns: &[Column], cx: &Context<Self>) -> Stateful<Div> {
        let p = palette();
        let sort = self.detail.column;
        let mut header = row()
            .w_full()
            .px(zoom_px(12.))
            .py(zoom_px(4.))
            .border_b_1()
            .border_color(rgba(token_rgba("border")))
            .child(muted("Name").flex_1());
        for column in columns.iter().copied() {
            let id = format!("sort-{column:?}");
            let active = sort == column;
            let control = command(id.clone(), column.title(), ButtonKind::Quiet)
                .aria_toggled(flag(active))
                .w(width(column))
                .h(control_px(26.))
                .justify_end()
                .text_size(ui_px(12.))
                .text_color(rgb(if active { p.txt } else { p.muted }))
                .child(column.title());
            header = header.child(self.bind(control, &id, cx, move |s, _, cx| {
                s.detail.column = column;
                cx.notify()
            }))
        }
        let min = columns.iter().fold(ui_px(204.), |sum, c| sum + width(*c));
        let mut table = col().min_w(min).w_full().child(header);
        for studio in [true, false] {
            let name = if studio {
                "Agent Studio"
            } else {
                "Everything else"
            };
            table = table.child(
                title(name, 12., p.txt)
                    .pt(zoom_px(12.))
                    .pb(zoom_px(5.))
                    .px(zoom_px(12.))
                    .when(!studio, |d| {
                        d.border_t_1().border_color(rgba(token_rgba("border")))
                    }),
            );
            let owners = sorted(
                details.owners.iter().filter(|o| o.studio == studio),
                sort,
                &self.names,
            );
            for owner in owners {
                table = table.child(self.owner(owner, columns, cx))
            }
        }
        div()
            .id("resource-table")
            .w_full()
            .min_w_0()
            .overflow_x_scroll()
            .border_1()
            .border_color(rgba(token_rgba("border")))
            .rounded(radius(12.))
            .child(table)
    }
    fn cells(
        &self,
        mut d: Div,
        columns: &[Column],
        mut value: impl FnMut(Column) -> String,
    ) -> Div {
        for c in columns.iter().copied() {
            let ink = if self.detail.column == c {
                palette().txt
            } else {
                palette().sub
            };
            d = d.child(
                label(value(c), 12., ink)
                    .w(width(c))
                    .flex_none()
                    .text_right()
                    .truncate(),
            )
        }
        d
    }
    fn owner(&self, owner: &Attribution, columns: &[Column], cx: &Context<Self>) -> Div {
        let p = palette();
        let id = owner.owner.id();
        let name = owner.name(&self.names);
        let expanded = self.detail.expanded.contains(&id);
        let key = format!("programs-{id}");
        let button = command(
            key.clone(),
            format!("Programs of {name}"),
            ButtonKind::Quiet,
        )
        .aria_expanded(expanded)
        .size(control_px(22.))
        .flex_none()
        .child(icon(
            if expanded {
                "chevron-down"
            } else {
                "chevron-right"
            },
            14.,
            p.sub,
        ));
        let button = if owner.programs.is_empty() {
            unavailable(button)
        } else {
            let who = id.clone();
            self.bind(button, &key, cx, move |s, _, cx| {
                if !s.detail.expanded.remove(&who) {
                    s.detail.expanded.insert(who.clone());
                }
                cx.notify();
            })
        };
        let mut title = row()
            .min_w_0()
            .flex_1()
            .gap(zoom_px(4.))
            .child(button)
            .child(tip(
                tone(name.clone()).min_w_0().truncate(),
                format!("pc-owner-{id}"),
                name,
            ));
        if owner.processes > 0 {
            title = title.child(small(format!("×{}", owner.processes)).flex_none())
        }
        if let Some(chat) = owner.owner.chat() {
            title = title.child(self.open_chat(&format!("resource-chat-{id}"), chat, false, cx))
        }
        let mut d = col()
            .w_full()
            .child(self.cells(row_line().child(title), columns, |c| owner.display(c)));
        if !expanded {
            return d;
        }
        let programs = sorted(owner.programs.iter(), self.detail.column, &self.names);
        let total = programs.len();
        for (i, program) in programs
            .iter()
            .take(self.show_count(&key, total, 8))
            .enumerate()
        {
            let mut name = program.name.clone();
            if program.distribution.is_some() {
                name.push_str(" WSL")
            }
            let mut row_name = row()
                .pl(zoom_px(26.))
                .min_w_0()
                .flex_1()
                .gap(zoom_px(4.))
                .child(tip(
                    tone(name.clone()).min_w_0().truncate(),
                    format!("program-{id}-{i}"),
                    name,
                ));
            if program.processes > 1 {
                row_name = row_name.child(small(format!("×{}", program.processes)).flex_none())
            }
            d = d.child(self.cells(row_line().child(row_name), columns, |c| program.display(c)));
        }
        if owner.ended >= 0.1 {
            d = d.child(self.cells(
                row_line().child(muted("Ended processes").pl(zoom_px(26.)).flex_1()),
                columns,
                |c| {
                    if c == Column::Cpu {
                        percent(owner.ended)
                    } else {
                        String::new()
                    }
                },
            ))
        }
        if let Some(more) = self.more(&key, total, 8, cx) {
            d = d.child(row().pl(zoom_px(38.)).child(more))
        }
        d
    }
}
