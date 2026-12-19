//! Shared settings section and standalone modal. Measurements start from
//! AppearanceSettings.svelte and ThemePicker.svelte.
use super::{
    editor::{Change, Editor, Track},
    settings::{Number, Preference, Role as TextRole},
    themes::{self, Look, Mode, Theme},
    *,
};
use std::{collections::BTreeMap, sync::LazyLock};

pub(super) const COLORS: [(&str, &str); 20] = [
    ("accent", "Accent"),
    ("background", "Background"),
    ("sidebar", "Sidebar"),
    ("text", "Text"),
    ("surface", "Cards"),
    ("border", "Lines"),
    ("bubble", "Your messages"),
    ("code", "Code"),
    ("secondary", "Secondary"),
    ("muted", "Muted"),
    ("success", "Success"),
    ("warning", "Warning"),
    ("danger", "Error"),
    ("info", "Info"),
    ("keyword", "Keywords"),
    ("string", "Strings"),
    ("number", "Numbers"),
    ("title", "Functions"),
    ("type", "Types"),
    ("comment", "Comments"),
];
const GROUPS: [(&str, std::ops::Range<usize>); 4] = [
    ("Surfaces", 4..8),
    ("Text", 8..10),
    ("Status", 10..14),
    ("Code", 14..20),
];
type Shown = BTreeMap<&'static str, u32>;
static PREVIEWS: LazyLock<BTreeMap<&'static str, Shown>> = LazyLock::new(|| {
    themes::DESIGN
        .presets
        .iter()
        .map(|t| (t.id.as_str(), Look::new(t).shown))
        .collect()
});

pub(super) use crate::controls::button_height as height;
use crate::controls::{ButtonKind, command, glyph_button};
fn group() -> Div {
    col().min_w_0().w_full().flex_none().gap(zoom_px(10.))
}

pub(super) fn button(
    studio: &Studio,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    change: Change,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let id = id.into();
    let marker = studio.appearance_marker(&id);
    // GPUI rejects a second hover style on the same control in debug.
    // Pick the complete color and press treatment before wiring events.
    let action = match &change {
        Change::Save => command(
            id,
            name,
            if matches!(studio.look.editor, Some(Editor::ConfirmDelete)) {
                ButtonKind::Danger
            } else {
                ButtonKind::Primary
            },
        ),
        Change::Color(color) => crate::controls::button_base(id, name)
            .bg(rgb(color.rgb()))
            .hover(|d| d.opacity(0.85))
            .active(|d| d.opacity(0.72)),
        _ => command(id, name, ButtonKind::Quiet),
    };
    action
        .relative()
        .children(marker)
        .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
            s.look.anchor = e.position();
            s.change_appearance(change.clone(), w, cx);
            cx.stop_propagation();
        }))
}
pub(super) fn glyph(
    studio: &Studio,
    id: &'static str,
    glyph: &'static str,
    name: &'static str,
    action: Change,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    glyph_button(id, name, glyph)
        .relative()
        .children(studio.appearance_marker(id))
        .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
            s.look.anchor = e.position();
            s.change_appearance(action.clone(), w, cx);
            cx.stop_propagation();
        }))
}

fn mini_window(theme: &Theme, active: bool) -> Div {
    let custom;
    let shown = if let Some(colors) = PREVIEWS.get(theme.id.as_str()) {
        colors
    } else {
        custom = Look::new(theme).shown;
        &custom
    };
    let dash = |width, color| {
        div()
            .w(relative(width))
            .h(zoom_px(3.))
            .rounded(radius(2.))
            .bg(rgb(color))
            .flex_none()
    };
    let sidebar = col()
        .w(relative(0.27))
        .h_full()
        .flex_none()
        .bg(rgb(shown["sidebar"]))
        .rounded_l(radius(7.))
        .py(zoom_px(8.))
        .px(zoom_px(6.))
        .gap(zoom_px(5.))
        .child(dash(0.70, shown["accent"]))
        .child(dash(1., shown["muted"]).opacity(0.6))
        .child(dash(0.6, shown["muted"]).opacity(0.6));
    let chat = col()
        .flex_1()
        .min_w_0()
        .h_full()
        .px(zoom_px(8.))
        .pt(zoom_px(7.))
        .pb(zoom_px(6.))
        .gap(zoom_px(5.))
        .child(
            row().justify_end().child(
                div()
                    .w(relative(0.46))
                    .h(zoom_px(8.))
                    .border_1()
                    .border_color(rgb(shown["border"]))
                    .rounded(radius(4.))
                    .rounded_br(radius(1.))
                    .bg(rgb(shown["bubble"])),
            ),
        )
        .child(dash(0.84, shown["text"]).opacity(0.85))
        .child(
            row()
                .gap(zoom_px(3.))
                .child(dash(0.22, shown["keyword"]))
                .child(dash(0.3, shown["title"]))
                .child(dash(0.16, shown["string"])),
        )
        .child(fill_space())
        .child(
            row()
                .h(zoom_px(11.))
                .flex_none()
                .rounded(radius(3.))
                .px(zoom_px(2.))
                .justify_end()
                .border_1()
                .border_color(rgb(shown["border"]))
                .child(
                    div()
                        .w(zoom_px(7.))
                        .h(zoom_px(5.))
                        .bg(rgb(shown["accent"]))
                        .rounded(radius(2.)),
                ),
        );
    div()
        .w_full()
        .h(zoom_px(64.))
        .flex_none()
        .border_2()
        .p(zoom_px(1.))
        .rounded(radius(10.))
        .border_color(if active {
            rgb(palette().accent_strong)
        } else {
            rgba(0)
        })
        .child(
            row()
                .size_full()
                .rounded(radius(8.))
                .border_1()
                .border_color(rgba(token_rgba("border-strong")))
                .overflow_hidden()
                .bg(rgb(shown["background"]))
                .child(sidebar)
                .child(chat),
        )
}

fn key_step(key: &str, index: usize, count: usize) -> Option<usize> {
    match key {
        "left" | "up" => Some((index + count - 1) % count),
        "right" | "down" => Some((index + 1) % count),
        "home" => Some(0),
        "end" => Some(count - 1),
        _ => None,
    }
}
fn radio(
    studio: &Studio,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    change: Change,
    active: bool,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let group = change.radio_group().expect("appearance radio group");
    let choice = button(studio, id, label, change, cx)
        .role(Role::RadioButton)
        .tab_stop(active)
        .aria_toggled(if active {
            Toggled::True
        } else {
            Toggled::False
        });
    if !active {
        return choice;
    }
    let choice = choice.track_focus(&studio.look.radio_focus[group]);
    if studio.look.reveal_radio.get() != Some(group) {
        return choice;
    }

    // An arrow or Home/End can reach a theme outside the visible part of the
    // grid. Reveal it once, leaving subsequent wheel and touch input alone.
    studio.look.reveal_radio.set(None);
    let scroll = studio.look.scroll.clone();
    choice.child(
        canvas(
            move |b, w, _| {
                let visible = scroll.bounds();
                let margin = zoom_px(5.);
                let dy = if b.top() < visible.top() + margin {
                    visible.top() + margin - b.top()
                } else if b.bottom() > visible.bottom() - margin {
                    visible.bottom() - margin - b.bottom()
                } else {
                    return;
                };
                let old = scroll.offset();
                scroll.set_offset(point(
                    old.x,
                    (old.y + dy).clamp(-scroll.max_offset().y, px(0.)),
                ));
                w.request_animation_frame();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

fn theme_grid(studio: &Studio, mode: Mode, width: f32, cx: &Context<Studio>) -> Stateful<Div> {
    let p = palette();
    let gap = f32::from(zoom_px(4.));
    let minimum = (f32::from(ui_px(98.))).min(width * 0.30);
    let columns = (((width + gap) / (minimum + gap)).floor() as usize).max(1);
    let across = ((width - gap * (columns - 1) as f32 - 1.) / columns as f32).max(1.);
    let options = studio.look.settings.options(mode).collect::<Vec<_>>();
    let count = options.len();
    let current = &studio.look.settings.theme(mode).id;
    let group = if mode == Mode::Dark {
        "Dark theme"
    } else {
        "Light theme"
    };
    let mut grid = row()
        .id(group)
        .items_start()
        .w_full()
        .flex_none()
        .flex_wrap()
        .gap_x(px(gap))
        .gap_y(zoom_px(9.))
        .role(Role::RadioGroup)
        .aria_label(group);
    for (i, theme) in options.into_iter().enumerate() {
        let active = *current == theme.id;
        let choice = radio(
            studio,
            (group, i),
            theme.name.clone(),
            Change::Theme(mode, theme.id.clone()),
            active,
            cx,
        )
        .w(px(across))
        .flex_none()
        .flex_col()
        .gap(zoom_px(3.))
        .items_center()
        .justify_start()
        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
            let selected = &s.look.settings.theme(mode).id;
            let index = s
                .look
                .settings
                .options(mode)
                .position(|t| t.id == *selected)
                .unwrap_or(i);
            let Some(next) = key_step(e.keystroke.key.as_str(), index, count) else {
                return;
            };
            let id = s
                .look
                .settings
                .options(mode)
                .nth(next)
                .map(|t| t.id.clone());
            if let Some(id) = id {
                s.change_appearance(Change::Theme(mode, id), w, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
        }))
        .child(mini_window(theme, active))
        .child(
            label(
                theme.name.clone(),
                11.,
                if active { p.txt } else { p.muted },
            )
            .w_full()
            .line_height(ui_px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_center()
            .line_clamp(2),
        );
        grid = grid.child(choice);
    }
    grid
}

struct OptionRow {
    label: &'static str,
    icon: Option<&'static str>,
    active: bool,
    action: Change,
}
fn segments(
    studio: &Studio,
    id: &'static str,
    items: Vec<OptionRow>,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let p = palette();
    let actions = std::rc::Rc::new(
        items
            .iter()
            .map(|item| item.action.clone())
            .collect::<Vec<_>>(),
    );
    let active = items.iter().position(|item| item.active).unwrap_or(0);
    let mut group = row()
        .id(id)
        .role(Role::RadioGroup)
        .aria_label(id)
        .flex_1()
        .min_w_0()
        .bg(rgba(p.hover))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .p(zoom_px(2.))
        .gap(zoom_px(2.))
        .rounded(radius(9.));
    for (index, item) in items.into_iter().enumerate() {
        let color = if item.active { p.txt } else { p.muted };
        let actions = actions.clone();
        group = group.child(
            radio(
                studio,
                (id, index),
                item.label,
                item.action,
                index == active,
                cx,
            )
            .h(height() - zoom_px(6.))
            .px(zoom_px(5.))
            .flex_grow(1.)
            .gap(zoom_px(5.))
            .rounded(radius(7.))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                let Some(next) = key_step(e.keystroke.key.as_str(), active, actions.len()) else {
                    return;
                };
                s.change_appearance(actions[next].clone(), w, cx);
                w.prevent_default();
                cx.stop_propagation();
            }))
            .when(item.active, |d| d.bg(rgb(p.fill)).shadow_sm())
            .when_some(item.icon, |d, g| d.child(icon(g, 14., color)))
            .child(
                label(item.label, 12., color)
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
            ),
        );
    }
    group
}

fn toggle(
    studio: &Studio,
    id: &'static str,
    name: &'static str,
    checked: bool,
    change: Change,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let p = palette();
    button(studio, id, name, change, cx)
        .role(Role::CheckBox)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .min_h(height() - zoom_px(8.))
        .gap(zoom_px(8.))
        .justify_start()
        .child(
            center()
                .size(control_px(16.))
                .rounded(radius(4.))
                .border_1()
                .border_color(rgb(if checked { p.accent_strong } else { p.dim }))
                .when(checked, |d| {
                    d.bg(rgb(p.accent)).child(icon("check", 13., p.accent_fg))
                }),
        )
        .child(label(name, 12., p.sub))
}
fn stepper(name: &'static str, n: Number, studio: &Studio, cx: &Context<Studio>) -> Div {
    let value = n.value(&studio.look.settings);
    let (min, max) = n.bounds();
    let unit = if n == Number::Zoom { "%" } else { "" };
    let step = |glyph: &'static str, direction| {
        let enabled = if direction == 1 {
            value < max
        } else {
            value > min
        };
        let hint = if direction == 1 {
            "Increase"
        } else {
            "Decrease"
        };
        let body = icon(glyph, 14., palette().sub);
        if enabled {
            button(
                studio,
                (name, if direction == 1 { 2usize } else { 0 }),
                format!("{hint} {name}"),
                Change::Step(n, direction),
                cx,
            )
            .w(height() - zoom_px(4.))
            .h_full()
            .child(body)
            .into_any_element()
        } else {
            crate::controls::unavailable(
                center()
                    .id((name, if direction == 1 { 2usize } else { 0 }))
                    .role(Role::Button)
                    .aria_label(format!("{hint} {name}")),
            )
            .w(height() - zoom_px(4.))
            .h_full()
            .opacity(0.35)
            .child(body)
            .into_any_element()
        }
    };
    row()
        .h(height())
        .flex_none()
        .bg(rgb(palette().sunken))
        .rounded(radius(8.))
        .border_1()
        .border_color(rgba(token_rgba("border-strong")))
        .child(step("minus", -1))
        .child(
            button(
                studio,
                (name, 1usize),
                name,
                Change::Edit(Editor::Number(n)),
                cx,
            )
            .h_full()
            .w(ui_px(45.))
            .aria_value(format!("{value}{unit}"))
            .child(
                label(format!("{value}{unit}"), 12.5, palette().txt)
                    .font_weight(FontWeight::MEDIUM),
            ),
        )
        .child(step("plus", 1))
}
fn group_header(
    studio: &Studio,
    name: &'static str,
    changed: bool,
    reset: Change,
    cx: &Context<Studio>,
) -> Div {
    row()
        .min_h(control_px(32.))
        .child(title(name, 13., palette().txt))
        .child(fill_space())
        .when(changed, |d| {
            d.child(
                button(studio, (name, 0usize), format!("Reset {name}"), reset, cx)
                    .px(zoom_px(5.))
                    .child(label("Reset", 12.5, palette().sub)),
            )
        })
}

fn sample() -> Div {
    let p = palette();
    let prose =
        "Every row was drawn again when one changed. shown now keeps them, as the notes ask:";
    let code = "// Drafts stay out\nconst shown = (row: Row) =>\n  pick(row, 'sent', 40);";
    let style = |text: &str, key: &str, color: u32| {
        let start = text.find(key).unwrap();
        (
            start..start + key.len(),
            HighlightStyle {
                color: Some(rgb(color).into()),
                ..Default::default()
            },
        )
    };
    let mut bold = style(prose, "Every row", p.txt);
    bold.1.font_weight = Some(FontWeight::SEMIBOLD);
    let mut inline = style(prose, "shown", token("code-text"));
    inline.1.background_color = Some(rgba(token_rgba("code-inline-bg")).into());
    let lines = StyledText::new(prose).with_highlights([
        bold,
        inline,
        style(prose, "the notes", p.accent_text),
    ]);
    let syntax = StyledText::new(code).with_highlights([
        style(code, "// Drafts stay out", token("syntax-comment")),
        style(code, "const", token("syntax-keyword")),
        style(code, "Row", token("syntax-type")),
        style(code, "pick", token("syntax-title")),
        style(code, "'sent'", token("syntax-string")),
        style(code, "40", token("syntax-number")),
    ]);
    group()
        .p(zoom_px(16.))
        .rounded(radius(10.))
        .border_1()
        .border_color(rgba(token_rgba("border")))
        .bg(rgb(p.bg))
        .gap(zoom_px(14.))
        .overflow_hidden()
        .font_family(chat_font())
        .text_size(chat_px(14.))
        .line_height(chat_px(14. * line_spacing()))
        .text_color(rgb(p.prose))
        .child(
            row().justify_end().child(
                div()
                    .bg(rgb(token("bubble-bg")))
                    .text_color(rgb(token("bubble-text")))
                    .border_1()
                    .border_color(rgba(token_rgba("bubble-border")))
                    .rounded(radius(15.))
                    .rounded_br(radius(5.))
                    .px(zoom_px(13.))
                    .py(zoom_px(10.))
                    .line_height(chat_px(14. * (line_spacing() - 0.1)))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Why is the list so slow?"),
            ),
        )
        .child(lines)
        .child(
            div()
                .w_full()
                .rounded(radius(10.))
                .border_1()
                .border_color(rgba(token_rgba("border")))
                .bg(rgb(token("code-bg")))
                .text_color(rgb(token("code-text")))
                .p(zoom_px(16.))
                .font_family(code_font())
                .font_features(code_features())
                .text_size(code_px(12.5))
                .line_height(code_px(20.))
                .child(syntax),
        )
        .child("•  Scrolling stays smooth\n•  1,200 rows take 8 ms")
        .child(
            row()
                .font_family(interface_font())
                .flex_wrap()
                .gap(zoom_px(7.))
                .child(label("4.6s", 11.5, p.muted))
                .child(label("Files edited 2", 11.5, p.muted))
                .child(label("+18", 11.5, p.green))
                .child(label("−7", 11.5, token("danger"))),
        )
}

impl Studio {
    fn swatches(
        &self,
        range: std::ops::Range<usize>,
        width: f32,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
        // ColorPicker.svelte extends each hover/focus box into the margin,
        // keeping the actual swatches aligned with the headings and sample.
        let mut wells = col().mx(-zoom_px(8.)).flex_none().gap(zoom_px(2.));
        let across = if width < f32::from(ui_px(240.)) { 1 } else { 2 };
        let mut line = row().w_full().gap(zoom_px(8.));
        let length = range.len();
        for (i, &(key, name)) in COLORS[range].iter().enumerate() {
            let color = self.look.specified(key);
            let text = color.hex();
            let mut caption = col().min_w_0().flex_1().child(
                label(name, 12., palette().sub)
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(ui_px(15.6)),
            );
            if !compact {
                caption = caption.child(
                    label(text.clone(), 11., palette().muted)
                        .line_height(ui_px(14.))
                        .font_family(code_font()),
                );
            }
            let well = button(
                self,
                key,
                format!("{name}, {text}"),
                Change::Edit(Editor::Color(key, color.hsv())),
                cx,
            )
            .flex_1()
            .justify_start()
            .aria_expanded(matches!(self.look.editor,Some(Editor::Color(open,_)) if open==key))
            .a11y_synthetic_children(|tree| {
                tree.parent_node()
                    .set_has_popup(gpui_kit::accesskit::HasPopup::Dialog);
            })
            .px(zoom_px(8.))
            .py(zoom_px(5.))
            .rounded(radius(8.))
            .gap(zoom_px(9.))
            .min_h(height().max(control_px(34.)))
            .child(
                div()
                    .size(control_px(22.))
                    .rounded(radius(6.))
                    .flex_none()
                    .bg(rgb(color.rgb()))
                    .border_1()
                    .border_color(rgba(token_rgba("border-hover"))),
            )
            .child(caption);
            let mut entry = row().flex_1().min_w_0().gap(zoom_px(2.)).child(well);
            // Preserve the desktop shortcut where a full button fits.
            // The picker itself always offers Reset for a changed value.
            if !touch_controls()
                && width >= f32::from(ui_px(300.))
                && self.look.reset(key).is_some()
            {
                entry = entry.child(
                    button(
                        self,
                        (
                            "reset-color",
                            i + COLORS.iter().position(|pair| pair.0 == key).unwrap(),
                        ),
                        format!("Reset {name}"),
                        Change::Reset(key),
                        cx,
                    )
                    .size(control_px(28.))
                    .child(icon("rotate-ccw", 13., palette().muted)),
                );
            }
            line = line.child(entry);
            if (i + 1) % across == 0 || i + 1 == length {
                wells = wells.child(line);
                line = row().w_full().gap(zoom_px(8.));
            }
        }
        wells
    }

    fn colors_card(&self, width: f32, cx: &Context<Self>) -> Stateful<Div> {
        let view = &self.look;
        let theme = view.theme();
        let own = themes::preset(&theme.id).is_none();
        let p = palette();
        // Let touch hit targets extend into the 16px card padding, like
        // the wells. Wrap the controls instead of squeezing out the name.
        let edge = if touch_controls() {
            zoom_px(12.)
        } else {
            px(0.)
        };
        let count = if own { 3. } else { 2. };
        let room = px(width) + edge - (height() + zoom_px(2.)) * count;
        let mut header = row()
            .min_h(control_px(32.))
            .gap(zoom_px(2.))
            .child(title("Colors", 13., p.txt));
        if own {
            header = header.child(
                button(
                    self,
                    "theme-name",
                    "Theme name",
                    Change::Edit(Editor::Name),
                    cx,
                )
                .min_w_0()
                .flex_1()
                .justify_start()
                .aria_description(theme.name.clone())
                .px(zoom_px(if room < ui_px(140.) { 1. } else { 8. }))
                .ml(zoom_px(if room < ui_px(140.) { 0. } else { 4. }))
                .child(label(theme.name.clone(), 12., p.muted).line_clamp(2)),
            );
        } else {
            header = header.child(
                label(theme.name.clone(), 12., p.muted)
                    .ml(zoom_px(12.))
                    .truncate()
                    .flex_1(),
            );
        }
        let actions = row()
            .flex_none()
            .gap(zoom_px(2.))
            .mr(-edge)
            .child(glyph(
                self,
                "duplicate",
                "copy-plus",
                "Duplicate theme",
                Change::Duplicate,
                cx,
            ))
            .child(glyph(
                self,
                "copy-theme",
                "copy",
                "Copy theme as text",
                Change::Copy,
                cx,
            ))
            .when(own, |d| {
                d.child(glyph(
                    self,
                    "delete-theme",
                    "trash",
                    "Delete theme",
                    Change::Delete,
                    cx,
                ))
            });
        let header = if room < ui_px(119.) {
            col().min_w_0().child(header).child(actions.justify_end())
        } else {
            header.child(actions)
        };
        let value = theme.contrast;
        let mut boxx = group()
            .id("appearance-colors")
            .role(Role::Group)
            .aria_label("Colors")
            .child(header)
            .child(self.swatches(0..4, width, false, cx))
            .child(
                row()
                    .gap(zoom_px(10.))
                    .child(label("Contrast", 12., p.sub))
                    .child(self.look_track(Track::Contrast, (value + 1.) / 2., cx)),
            );
        boxx = boxx.child(
            button(self, "more-colors", "More colors", Change::More, cx)
                .aria_expanded(view.more)
                .min_h(height() - zoom_px(12.))
                .justify_start()
                .gap(zoom_px(5.))
                .child(icon(
                    if view.more {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    14.,
                    p.muted,
                ))
                .child(label("More colors", 12., p.muted).font_weight(FontWeight::MEDIUM)),
        );
        if view.more {
            for (name, range) in GROUPS {
                boxx = boxx
                    .child(title(name, 12., p.sub))
                    .child(self.swatches(range, width, true, cx));
            }
        }
        boxx
    }

    fn text_card(&self, width: f32, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.look.settings;
        let p = palette();
        let changed = s.fonts.iter().any(|f| !f.is_empty())
            || s.sizes != [13., 14., 12.5]
            || s.leading != 1.7
            || !s.ligatures;
        let mut body = group()
            .id("appearance-text")
            .role(Role::Group)
            .aria_label("Text")
            .child(group_header(self, "Text", changed, Change::ResetText, cx));
        for role in TextRole::ALL {
            let key = &s.fonts[role as usize];
            let heading = role.label();
            let choice = div()
                .min_w_0()
                .relative()
                .children(self.appearance_marker(ElementId::from(("font", role as usize))))
                .child(self.look.font_pickers[role as usize].clone());
            let narrow = width < f32::from(ui_px(295.)) || touch_controls();
            let selector = stepper(heading, Number::Size(role), self, cx);
            // A compressed field can lose both its value and chevron.
            // The stepper needs space for the value and two touch buttons.
            let step_width = ui_px(45.) + (height() - zoom_px(4.)) * 2. + px(2.);
            let available = px(width) - step_width - zoom_px(9.);
            if available < ui_px(111.) {
                body = body
                    .child(label(heading, 12., p.sub))
                    .child(choice.w_full())
                    .child(row().justify_end().child(selector));
            } else {
                let mut line = row().w_full().gap(zoom_px(9.));
                if narrow {
                    body = body.child(label(heading, 12., p.sub));
                } else {
                    line = line.child(label(heading, 12., p.sub).w(ui_px(58.)));
                }
                body = body.child(line.child(choice.flex_1()).child(selector));
            }
            if let Some(status) = self.look.fonts.status(key, role) {
                body = body.child(label(
                    status,
                    11.5,
                    if status == "Loading…" {
                        p.blue
                    } else {
                        p.orange
                    },
                ));
            }
        }
        body = body.child(
            row()
                .justify_between()
                .child(label("Line spacing", 12., p.sub))
                .child(stepper("Line spacing", Number::Leading, self, cx)),
        );
        if !s.fonts[TextRole::Code as usize].is_empty() {
            body = body.child(toggle(
                self,
                "ligatures",
                "Ligatures in code",
                s.ligatures,
                Change::Ligatures,
                cx,
            ));
        }
        body
    }
    fn layout_card(&self, width: f32, cx: &Context<Self>) -> Stateful<Div> {
        let s = &self.look.settings;
        let changed = s.chat_width != 820.
            || s.corners != 1.
            || s.zoom != 1.
            || !s.animations
            || !s.sidebar_motion
            || s.meters != MeterStyle::Compact;
        let line = |name: &'static str, options| {
            let label = label(name, 12., palette().sub);
            let choices = segments(self, name, options, cx);
            if width < f32::from(ui_px(391.)) {
                col()
                    .gap(zoom_px(5.))
                    .child(label)
                    .child(row().child(choices))
            } else {
                row()
                    .gap(zoom_px(9.))
                    .child(label.w(ui_px(81.)))
                    .child(choices)
            }
        };
        let options =
            |values: [(&'static str, f64); 4], current: f64, change: fn(f64) -> Change| {
                values
                    .into_iter()
                    .map(|(label, v)| OptionRow {
                        label,
                        icon: None,
                        active: current == v,
                        action: change(v),
                    })
                    .collect::<Vec<_>>()
            };
        let mut body = group()
            .id("appearance-layout")
            .role(Role::Group)
            .aria_label("Layout")
            .child(group_header(
                self,
                "Layout",
                changed,
                Change::ResetLayout,
                cx,
            ))
            .child(line(
                "Chat width",
                options(
                    [
                        ("Narrow", 680.),
                        ("Default", 820.),
                        ("Wide", 1080.),
                        ("Full", 0.),
                    ],
                    s.chat_width,
                    Change::Width,
                ),
            ))
            .child(line(
                "Corners",
                options(
                    [
                        ("Square", 0.),
                        ("Subtle", 0.5),
                        ("Default", 1.),
                        ("Round", 1.5),
                    ],
                    s.corners,
                    Change::Corners,
                ),
            ));
        if cfg!(not(target_family = "wasm")) {
            let meters = [
                ("Full", MeterStyle::Bars),
                ("Compact", MeterStyle::Compact),
                ("Button", MeterStyle::Button),
                ("Off", MeterStyle::Off),
            ];
            body = body
                .child(
                    row()
                        .justify_between()
                        .child(label("Zoom", 13., palette().sub))
                        .child(stepper("Zoom", Number::Zoom, self, cx)),
                )
                .child(line(
                    "Resources",
                    meters
                        .into_iter()
                        .map(|(label, style)| OptionRow {
                            label,
                            icon: None,
                            active: s.meters == style,
                            action: Change::Meters(style),
                        })
                        .collect(),
                ));
        }
        body.child(toggle(
            self,
            "sidebar-motion",
            "Sidebar animations",
            s.sidebar_motion,
            Change::Sidebar,
            cx,
        ))
        .child(toggle(
            self,
            "animations",
            "Animations",
            s.animations,
            Change::Motion,
            cx,
        ))
        .when(self.look.os.1, |d| {
            d.child(label("Reduced motion", 12., palette().muted))
        })
    }

    /// A standalone GPUI section. Width and height are logical viewport pixels
    /// after the enclosing settings frame has allocated its title and sidebar.
    pub(crate) fn appearance_panel(&self, width: f32, high: f32, cx: &mut Context<Self>) -> Div {
        let view = &self.look;
        let p = palette();
        let narrow = width <= f32::from(zoom_px(650.));
        let outer = f32::from(zoom_px(if narrow { 18. } else { 36. }));
        let card = if self.workspace.is_some() {
            (width - 2. * outer).min(f32::from(ui_px(720.))).max(1.)
        } else {
            width
        };
        let inset = f32::from(zoom_px(if narrow { 16. } else { 20. }));
        let inner = (card - 2. * inset - if self.workspace.is_some() { 2. } else { 0. }).max(1.);
        let two = inner >= f32::from(ui_px(640.));
        let left = if two {
            (inner - f32::from(zoom_px(24.))) * 0.5
        } else {
            inner
        };
        let main_width = left.max(1.);
        let options = [
            ("Dark", "moon", Preference::Dark),
            ("Light", "sun", Preference::Light),
            ("System", "monitor", Preference::System),
        ]
        .into_iter()
        .map(|(label, icon, mode)| OptionRow {
            label,
            icon: (inner >= f32::from(ui_px(240.))).then_some(icon),
            active: view.mode == mode,
            action: Change::Preference(mode),
        })
        .collect();
        let mut body = col()
            .w_full()
            .flex_none()
            .px(px(inset))
            .pb(zoom_px(25.))
            .pt(zoom_px(14.))
            .gap(zoom_px(16.))
            .when(self.workspace.is_some(), |d| {
                d.child(self.settings_heading("palette", "Appearance"))
            })
            .child(
                row().child(
                    div()
                        .w(px(inner.min(f32::from(ui_px(if touch_controls() {
                            300.
                        } else {
                            227.
                        })))))
                        .flex()
                        .child(segments(self, "Theme", options, cx)),
                ),
            );
        for mode in [Mode::Dark, Mode::Light] {
            if view.mode == Preference::System {
                body = body.child(title(
                    if mode == Mode::Dark {
                        "Dark theme"
                    } else {
                        "Light theme"
                    },
                    13.,
                    p.sub,
                ));
            } else if view.current() != mode {
                continue;
            }
            body = body.child(theme_grid(self, mode, inner, cx));
        }
        body = body.child(
            row().child(
                button(
                    self,
                    "import-theme",
                    "Import theme",
                    Change::Edit(Editor::Import),
                    cx,
                )
                .h(height() - zoom_px(10.))
                .px(zoom_px(2.))
                .gap(zoom_px(6.))
                .child(icon("import", 14., p.accent_text))
                .child(label("Import theme", 12., p.accent_text).font_weight(FontWeight::MEDIUM)),
            ),
        );
        body = body.child(rule().my(zoom_px(4.)));
        let groups = col()
            .w(px(left))
            .min_w_0()
            .gap(zoom_px(26.))
            .child(self.colors_card(main_width, cx))
            .child(self.text_card(main_width, cx))
            .child(self.layout_card(main_width, cx));
        if two {
            let scroll = view.scroll.clone();
            let shift = view.sample_top.clone();
            let top = shift.get();
            body = body.child(
                row()
                    .items_start()
                    .gap(zoom_px(24.))
                    .child(groups)
                    .child(div().relative().top(top).flex_1().min_w_0().child(sample()))
                    .on_children_prepainted(move |bounds, w, _| {
                        let [controls, preview] = bounds.as_slice() else {
                            return;
                        };
                        let limit = (controls.size.height - preview.size.height).max(px(0.));
                        let next = (scroll.bounds().top() + zoom_px(16.) - controls.top())
                            .clamp(px(0.), limit);
                        if (next - top).abs() > px(0.25) {
                            shift.set(next);
                            w.request_animation_frame();
                        }
                    }),
            );
        } else {
            view.sample_top.set(px(0.));
            body = body.child(sample()).child(groups);
        }
        if self.workspace.is_some() {
            body = self.settings_sections(body, card, outer, cx);
        }
        let scroll = col()
            .id("appearance-scroll")
            .when(self.workspace.is_some(), |d| {
                d.track_focus(&view.focus).tab_stop(false)
            })
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&view.scroll)
            .child(body);
        let mut host = div()
            .relative()
            .w(px(width))
            .h(px(high))
            .min_h_0()
            .min_w_0()
            .child(scroll)
            .children(self.appearance_marker("scroll"))
            .child(base::Scrollbar::vertical(&view.scroll));
        if let Some(editor) = view.editor {
            host = host.child(self.look_popup(editor, width, high, cx));
        }
        host.child(self.capture_look_drag(cx))
    }

    pub(crate) fn appearance_modal(&self, width: f32, high: f32, cx: &mut Context<Self>) -> Div {
        let p = palette();
        let edge = if width < 600. || touch_controls() {
            0.
        } else {
            f32::from(zoom_px(18.))
        };
        let wide = if edge == 0. {
            width
        } else {
            (width - 2. * edge).min(f32::from(ui_px(720.))).max(1.)
        };
        let height = if edge == 0. {
            high
        } else {
            (high - 2. * edge).min(f32::from(ui_px(820.))).max(1.)
        };
        let heading = f32::from(control_px(if width < 600. { 50. } else { 54. })).min(height * 0.4);
        let wide_inside = (wide - 2.).max(1.);
        let body = self.appearance_panel(wide_inside, (height - heading - 3.).max(1.), cx);
        let frame = col()
            .id("appearance-dialog")
            .role(Role::Dialog)
            .aria_label("Appearance")
            .tab_group()
            .track_focus(&self.look.focus)
            .tab_stop(false)
            .occlude()
            .w(px(wide))
            .h(px(height))
            .rounded(if edge == 0. { px(0.) } else { radius(15.) })
            .bg(rgb(p.sheet))
            .border_1()
            .border_color(rgba(token_rgba("border-strong")))
            .shadow_lg()
            .overflow_hidden()
            .child(
                row()
                    .w_full()
                    .h(px(heading))
                    .flex_none()
                    .px(zoom_px(18.))
                    .gap(zoom_px(9.))
                    .child(icon("palette", 18., p.sub))
                    .child(title("Appearance", 14., p.txt))
                    .child(fill_space())
                    .child(
                        self.hit("done", Act::Dismiss, cx)
                            .aria_label("Close settings")
                            .role(Role::Button)
                            .tab_index(0)
                            .size(control_px(32.))
                            .justify_center()
                            .child(icon("x", 17., p.sub)),
                    ),
            )
            .child(rule())
            .child(body);
        center()
            .absolute()
            .inset_0()
            .child(self.shade(cx))
            .child(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::{COLORS, GROUPS, PREVIEWS, key_step, themes};
    #[test]
    fn editor_exposes_every_theme_key_once() {
        use std::collections::BTreeSet;
        let shown: BTreeSet<_> = COLORS.into_iter().map(|(k, _)| k).collect();
        assert_eq!(shown, themes::KEYS.into_iter().collect());
        assert_eq!(
            GROUPS.into_iter().flat_map(|(_, r)| r).collect::<Vec<_>>(),
            (4..20).collect::<Vec<_>>()
        );
        assert_eq!(PREVIEWS.len(), 22);
    }
    #[test]
    fn keyboard_radios_wrap() {
        assert_eq!(key_step("left", 0, 3), Some(2));
        assert_eq!(key_step("down", 2, 3), Some(0));
        assert_eq!(key_step("end", 2, 4), Some(3));
        assert_eq!(key_step("space", 0, 3), None);
    }
}
