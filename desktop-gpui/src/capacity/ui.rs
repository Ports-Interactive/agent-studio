use super::*;

pub(super) fn tone(value: impl Into<SharedString>) -> Div {
    label(value, 12., palette().sub)
}
pub(super) fn muted(value: impl Into<SharedString>) -> Div {
    label(value, 12., palette().muted)
}
pub(super) fn small(value: impl Into<SharedString>) -> Div {
    label(value, 11., palette().muted)
}
pub(super) fn card() -> Div {
    col()
        .min_w_0()
        .w_full()
        .flex_none()
        .px(zoom_px(16.))
        .py(zoom_px(14.))
        .rounded(radius(10.))
        .bg(rgb(palette().sheet))
        .border_1()
        .border_color(rgba(token_rgba("border")))
}
pub(super) fn heading(glyph: &str, name: impl Into<SharedString>) -> Div {
    row()
        .min_w_0()
        .gap(zoom_px(7.))
        .mb(zoom_px(10.))
        .child(icon(glyph, 14., palette().muted))
        .child(title(name, 13., palette().txt).min_w_0().truncate())
}
pub(super) fn quiet(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    command(id, name, ButtonKind::Quiet)
        .h(control_px(28.))
        .px(zoom_px(7.))
        .gap(zoom_px(5.))
        .text_size(ui_px(12.))
        .font_weight(FontWeight::MEDIUM)
}
pub(super) fn compact_button(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
) -> Stateful<Div> {
    command(id, name, ButtonKind::MutedSecondary)
        .h(control_px(30.))
        .px(zoom_px(10.))
        .gap(zoom_px(6.))
        .text_size(ui_px(12.))
}
pub(super) fn unavailable(d: Stateful<Div>) -> Stateful<Div> {
    d.tab_stop(false)
        .cursor_default()
        .opacity(0.46)
        .aria_disabled(true)
}
pub(super) fn age(now: u64, since: u64) -> String {
    pc::elapsed(now.saturating_sub(since))
}
pub(super) fn tag(name: impl Into<SharedString>, good: bool) -> Div {
    let p = palette();
    label(name, 10., if good { p.accent_text } else { p.orange })
        .flex_none()
        .font_weight(FontWeight::SEMIBOLD)
        .rounded_full()
        .line_height(ui_px(18.))
        .px(zoom_px(7.))
        .bg(rgba(token_rgba(if good {
            "accent-soft"
        } else {
            "warning-soft"
        })))
}
pub(super) fn line(value: &str, short: bool, color: u32) -> Div {
    let mut text = String::new();
    let mut runs = Vec::new();
    let label = if short {
        pc::short_label(value)
    } else {
        std::borrow::Cow::Borrowed(value)
    };
    for (i, part) in label.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        text.push_str(part);
        runs.push(TextRun {
            len: part.len(),
            font: font(if i % 2 == 1 {
                code_font()
            } else {
                interface_font()
            }),
            color: rgb(color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    let single_code = label.starts_with('`') && runs.len() == 1;
    div()
        .min_w_0()
        .text_size(ui_px(if single_code { 11. } else { 12. }))
        .line_height(ui_px(17.))
        .when(short, |d| d.truncate())
        .child(StyledText::new(text).with_runs(runs))
}
pub(super) fn note(turn: Option<&pc::Turn>, now: u64) -> Option<Div> {
    let t = turn?;
    let mut text = t.note(now)?;
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase()
    }
    let stalled = t.stalled_at.is_some() && t.kept_until.is_none();
    let color = if stalled {
        palette().orange
    } else {
        palette().muted
    };
    Some(
        row()
            .gap(zoom_px(5.))
            .when(stalled, |d| d.child(icon("triangle-alert", 13., color)))
            .child(label(text, 11., color)),
    )
}
pub(super) fn tip(
    d: Div,
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
) -> Stateful<Div> {
    let value = value.into();
    d.id(id)
        .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx))
}
pub(super) fn usable(
    d: Stateful<Div>,
    id: &str,
    view: &Entity<Capacity>,
    cx: &App,
    action: impl Fn(&mut Capacity, &mut Window, &mut Context<Capacity>) + 'static,
) -> Stateful<Div> {
    let v = view.clone();
    d.relative()
        .children(view.read(cx).at(id))
        .on_click(move |_, w, cx| v.update(cx, |s, cx| action(s, w, cx)))
}
impl Capacity {
    pub(super) fn bind(
        &self,
        d: Stateful<Div>,
        id: &str,
        cx: &Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        d.relative()
            .children(self.at(id))
            .on_click(cx.listener(move |s, _, w, cx| action(s, w, cx)))
    }
    pub(super) fn open_chat(
        &self,
        key: &str,
        id: &str,
        full: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let name = self.names.title(id);
        let label = format!("Open {name}");
        let mut d = if full {
            compact_button(key.to_string(), label.clone())
        } else {
            quiet(key.to_string(), label.clone())
        }
        .flex_none()
        .child(icon("message-square", 13., palette().sub));
        if full {
            d = d.child("Open chat")
        } else {
            d = d
                .size(control_px(26.))
                .px_0()
                .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
        }
        if !self.names.opens(id) {
            return unavailable(d);
        }
        let who = id.to_owned();
        self.bind(d, key, cx, move |s, w, cx| s.chat(&who, w, cx))
    }
    pub(super) fn show_count(&self, key: &str, total: usize, limit: usize) -> usize {
        if self.detail.shown.contains(key) {
            total
        } else {
            total.min(limit)
        }
    }
    pub(super) fn more(
        &self,
        key: &str,
        total: usize,
        limit: usize,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        if total <= limit {
            return None;
        }
        let expanded = self.detail.shown.contains(key);
        let name = if expanded {
            "Show fewer".into()
        } else {
            format!("Show all {total}")
        };
        let id = format!("more-{key}");
        let d = compact_button(id.clone(), name.clone())
            .text_size(ui_px(11.))
            .mt(zoom_px(10.))
            .aria_expanded(expanded)
            .child(name);
        let key = key.to_string();
        Some(self.bind(d, &id, cx, move |s, _, cx| s.toggle_detail(&key, cx)))
    }
    pub(super) fn when(&self, at: u64, now: u64) -> String {
        let (Some(date), Some(now)) = (self.local(at), self.local(now)) else {
            return String::new();
        };
        let days = now
            .date()
            .since(date.date())
            .map_or(i32::MAX, |span| span.get_days());
        let day = match days {
            0 => "Today".into(),
            1 => "Yesterday".into(),
            2..=6 => self.dates.zoned(&date, DateStyle::Weekday),
            _ if date.year() == now.year() => self.dates.zoned(&date, DateStyle::WeekdayMonthDay),
            _ => self.dates.zoned(&date, DateStyle::YearMonthDay),
        };
        format!("{day} {}", self.dates.zoned(&date, DateStyle::PaddedTime))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_pointer_style_for_reservation_navigation() {
        let _button = super::compact_button("pc-all", "All");
    }
}
