use super::*;
use pc::{Active, Hold, Kind};

fn contact(view: &Entity<Capacity>, key: String, id: &str, own: &str, cx: &App) -> AnyElement {
    let s = view.read(cx);
    let name = if id == own {
        "This chat".into()
    } else {
        s.names.title(id)
    };
    let button = title(name.clone(), 12., palette().txt).min_w_0().truncate();
    if id == own || !s.names.opens(id) {
        return button.into_any_element();
    }
    let who = id.to_owned();
    let d = button
        .id(key.clone())
        .tab_index(0)
        .role(Role::Button)
        .aria_label(format!("Open {name}"))
        .cursor_pointer()
        .underline()
        .hover(|d| d.text_color(rgb(palette().accent_text)));
    usable(d, &key, view, cx, move |s, w, cx| s.chat(&who, w, cx)).into_any_element()
}
fn gauge(view: &Entity<Capacity>, active: bool, cx: &App) -> Stateful<Div> {
    let key = if active {
        "pc-running-menu"
    } else {
        "pc-wait-menu"
    };
    let d = if active {
        glyph_button(key, "Reservations", "gauge").size(control_px(24.))
    } else {
        quiet(key, "Reservations")
            .px_0()
            .h(control_px(22.))
            .child(icon("gauge", 13., palette().sub))
            .child("Reservations")
    };
    usable(d, key.trim_start_matches("pc-"), view, cx, |s, w, cx| {
        s.show(Page::Reservations, w, cx)
    })
}
fn fact_rows(hold: &Hold) -> Div {
    let p = palette();
    let mut result = col().gap(zoom_px(6.)).w_full();
    let mut parts = Vec::new();
    for fact in &hold.facts {
        let Some(value) = &fact.value else { continue };
        let wide = fact.wide == Some(true);
        let group = col()
            .min_w_0()
            .child(small(fact.label.clone()))
            .child(line(value, !wide, p.txt));
        if wide {
            if !parts.is_empty() {
                result = result.child(
                    row()
                        .items_start()
                        .flex_wrap()
                        .gap(zoom_px(12.))
                        .children(std::mem::take(&mut parts)),
                )
            }
            result = result.child(group.w_full());
        } else {
            parts.push(group.min_w(ui_px(148.)).flex_1())
        }
    }
    if !parts.is_empty() {
        result = result.child(
            row()
                .items_start()
                .flex_wrap()
                .gap(zoom_px(12.))
                .children(parts),
        )
    }
    result
}
fn holding(view: &Entity<Capacity>, hold: &Hold, id: &str, cx: &App) -> Div {
    let p = palette();
    let ready = hold.ready == Some(true);
    let color = if ready { p.accent_strong } else { p.orange };
    let border = if ready {
        "accent-border"
    } else {
        "warning-border"
    };
    let bg = if ready { "accent-soft" } else { "warning-soft" };
    let now = millis();
    let mut head = row()
        .w_full()
        .gap(zoom_px(10.))
        .child(icon(
            if ready { "circle-check" } else { "hourglass" },
            17.,
            color,
        ))
        .child(title(hold.heading.clone(), 14., p.txt).min_w_0().flex_1());
    if let Some(at) = hold.since {
        head = head.child(
            label(age(now, at), 12., color)
                .flex_none()
                .font_weight(FontWeight::MEDIUM),
        )
    }
    let mut body = col()
        .w_full()
        .gap(zoom_px(8.))
        .pt(zoom_px(12.))
        .pb(zoom_px(12.))
        .pl(zoom_px(13.))
        .pr(zoom_px(14.))
        .child(head);
    if let Some(holder) = &hold.holder {
        let text = if holder.purpose.is_empty() {
            holder.does.clone()
        } else {
            format!("{}: {}", holder.does, holder.purpose)
        };
        body = body.child(
            row()
                .gap(zoom_px(4.))
                .min_w_0()
                .flex_wrap()
                .child(contact(
                    view,
                    "holder".into(),
                    &holder.conversation_id,
                    id,
                    cx,
                ))
                .child(tone(text)),
        );
    }
    body = body.children(note(hold.turn.as_ref(), now));
    if let Some(measured) = hold.measured(now, |at| view.read(cx).time(at)) {
        body = body.child(tone(measured))
    }
    if let Some(text) = &hold.reason {
        body = body.child(tone(text.clone()))
    }
    if !hold.work.is_empty() {
        let mut list = col()
            .w_full()
            .min_w_0()
            .gap(zoom_px(3.))
            .children(hold.work_heading.clone().map(small));
        for (i, work) in hold.work.iter().enumerate() {
            let mut entry = row()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .gap(zoom_px(8.))
                .px(zoom_px(9.))
                .py(zoom_px(5.))
                .bg(rgb(p.sheet))
                .rounded(radius(7.));
            if let Some(chat) = &work.conversation_id {
                entry = entry.child(contact(view, format!("blocking-{i}"), chat, id, cx))
            }
            let label = if work.hand_over == Some(true) {
                "Asked to hand over what it holds"
            } else {
                &work.label
            };
            entry = entry.child(tip(
                line(label, true, p.sub).flex_1(),
                ("blocked", i),
                label.replace('`', ""),
            ));
            if let Some(n) = work.bytes {
                entry = entry.child(muted(pc::bytes(n)).flex_none())
            }
            if let Some(at) = work.since {
                entry = entry.child(muted(age(now, at)).flex_none())
            }
            list = list.child(entry);
        }
        body = body.child(list)
    }
    if !hold.facts.is_empty() {
        body = body.child(fact_rows(hold))
    }
    body = body.child(row().child(gauge(view, false, cx)));
    let panel = col()
        .id("pc-hold")
        .role(Role::Group)
        .aria_label(hold.heading.clone())
        .relative()
        .w_full()
        .min_w_0()
        .flex_none()
        .border_1()
        .border_color(rgba(token_rgba(border)))
        .rounded(radius(10.))
        .bg(rgba(token_rgba(bg)))
        .overflow_hidden()
        .children(view.read(cx).at("wait"))
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(zoom_px(4.))
                .bg(rgb(color)),
        )
        .child(body);
    col().w_full().mt(zoom_px(2.)).mb(zoom_px(4.)).child(panel)
}

fn active_item(view: &Entity<Capacity>, item: &Active, index: usize, id: &str, cx: &App) -> Div {
    let now = millis();
    let p = palette();
    let turn = item.kind == Kind::Turn;
    let mut head = row()
        .min_w_0()
        .gap(zoom_px(8.))
        .child(marks::work(
            item.kind,
            16.,
            if turn { p.muted } else { p.accent_strong },
        ))
        .child(title(item.heading.clone(), 12., p.txt).min_w_0().truncate());
    if let Some(at) = item.since {
        head = head.child(
            label(
                age(now, at),
                12.,
                if turn { p.muted } else { p.accent_text },
            )
            .flex_none()
            .font_weight(FontWeight::MEDIUM),
        )
    }
    if index == 0 {
        head = head.child(fill_space()).child(gauge(view, true, cx))
    }
    let mut body = col()
        .w_full()
        .min_w_0()
        .gap(zoom_px(5.))
        .px(zoom_px(13.))
        .pt(zoom_px(9.))
        .pb(zoom_px(10.))
        .when(index != 0, |d| {
            d.border_t_1().border_color(rgba(token_rgba("border")))
        })
        .child(head);
    if let Some(text) = item.purpose.as_ref().filter(|s| !s.is_empty()) {
        body = body.child(tone(text.clone()))
    }
    for (i, task) in item.tasks.iter().enumerate() {
        let mut run = row().gap(zoom_px(8.)).w_full().min_w_0().child(tip(
            line(&task.label, true, p.sub).flex_1(),
            format!("pc-task-{index}-{i}"),
            task.label.replace('`', ""),
        ));
        if item.tasks.len() > 1 || item.kind == Kind::Measuring {
            if let Some(n) = task.bytes {
                run = run.child(muted(pc::bytes(n)).flex_none())
            }
            run = run.child(muted(age(now, task.since)).flex_none())
        }
        body = body.child(run);
    }
    body = body.children(note(item.turn.as_ref(), now));
    if !item.facts.is_empty() {
        let mut list = row()
            .flex_wrap()
            .gap_x(zoom_px(16.))
            .gap_y(zoom_px(2.))
            .min_w_0()
            .w_full();
        for (i, fact) in item.facts.iter().enumerate() {
            let mut field = row()
                .min_w_0()
                .flex_wrap()
                .gap(zoom_px(5.))
                .child(small(fact.label.clone()));
            if let Some(value) = &fact.value {
                field = field.child(line(value, false, p.sub).text_size(ui_px(11.)))
            }
            for (j, other) in fact.chats.iter().enumerate() {
                if j > 0 {
                    field = field.child(small(","))
                }
                field = field.child(contact(
                    view,
                    format!("waiting-{index}-{i}-{j}"),
                    other,
                    id,
                    cx,
                ))
            }
            list = list.child(field);
        }
        body = body.child(list)
    }
    body
}

/// Replace the live pc_wait row. The history reducer already chooses that row.
pub fn reservation_card(view: &Entity<Capacity>, id: &str, cx: &App) -> Option<AnyElement> {
    let cards = view.read(cx).cards.chats.get(id)?;
    if let Some(hold) = cards.hold.as_ref() {
        return Some(holding(view, hold, id, cx).into_any_element());
    }
    // A call waiting only for its branch to land gets the train here.
    cards
        .active
        .iter()
        .any(|a| a.kind == Kind::Train)
        .then(|| under_way(view, id, &cards.active, cx))
}
/// Append a hold only when it has not replaced a tool row. Active work follows it.
pub fn reservation_tail(
    view: &Entity<Capacity>,
    id: &str,
    has_reservation: bool,
    cx: &App,
) -> Option<AnyElement> {
    let s = view.read(cx);
    let cards = s.cards.chats.get(id)?;
    let mut list = col().w_full().min_w_0();
    let show_hold = !has_reservation
        && cards
            .hold
            .as_ref()
            .is_some_and(|h| h.kind != pc::HoldKind::Window);
    let show_work = !(cards.active.is_empty() || has_reservation && cards.hold.is_none());
    if !show_hold && !show_work {
        return None;
    }
    if let Some(hold) = cards.hold.as_ref().filter(|_| show_hold) {
        list = list.child(holding(view, hold, id, cx))
    }
    if show_work {
        list = list.child(under_way(view, id, &cards.active, cx));
    }
    Some(list.into_any_element())
}

fn under_way(view: &Entity<Capacity>, id: &str, active: &[Active], cx: &App) -> AnyElement {
    let s = view.read(cx);
    let panel = col()
        .id("pc-active")
        .role(Role::Group)
        .aria_label("Under way on this computer")
        .w_full()
        .relative()
        .min_w_0()
        .bg(rgb(palette().sheet))
        .rounded(radius(10.))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .mt(zoom_px(4.))
        .mb(zoom_px(6.))
        .children(s.at("active"))
        .children(
            active
                .iter()
                .enumerate()
                .map(|(i, item)| active_item(view, item, i, id, cx)),
        );
    appear(panel, format!("pc-active-{id}"), !cx.reduce_motion())
}
