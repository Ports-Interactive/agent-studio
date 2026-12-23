//! ThemePicker.svelte: themes to choose one from, each drawn as a small window in its own colors.
use crate::{
    look::{
        HasLook, Tokens,
        colors::Rgb,
        themes::{Theme, preset},
    },
    motion::fading,
    ui::{Held, Hinted, RadioEnd, TextStyles, Touchable, auto_fill, part, radio_ends},
};
use gpui_kit::{
    App, Axis, BoxShadow, Div, ElementId, FocusHandle, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
    base, div, point, px,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

type Shown = Rc<BTreeMap<&'static str, Rgb>>;

thread_local! {
    /// The built-in themes never change, so each is worked out once.
    static BUILT_IN: RefCell<HashMap<String, Shown>> = RefCell::default();
}

/// The colors a theme shows, those it does not name worked out.
fn shown(theme: &Theme) -> Shown {
    if preset(&theme.id).is_none() {
        return Rc::new(theme.look().shown);
    }
    BUILT_IN.with(|known| {
        let mut known = known.borrow_mut();
        let shown = known.entry(theme.id.clone());
        shown.or_insert_with(|| Rc::new(theme.look().shown)).clone()
    })
}

type OnChange = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(super) struct ThemePicker {
    id: ElementId,
    label: SharedString,
    themes: Vec<(Theme, FocusHandle)>,
    value: String,
    on_change: OnChange,
}

/// `themes`, each with its place for the keyboard, of which the one called `value` is chosen.
pub(super) fn theme_picker(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    themes: Vec<(Theme, FocusHandle)>,
    value: impl Into<String>,
    on_change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> ThemePicker {
    ThemePicker {
        id: id.into(),
        label: label.into(),
        themes,
        value: value.into(),
        on_change: Rc::new(on_change),
    }
}

/// A line of a drawing, 3 pixels high and as wide as its share of what holds it.
fn bar(share: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .w(gpui_kit::relative(share))
        .h(px(3.))
        .rounded(px(2.))
        .bg(color)
}

/// What a theme's window holds: a sidebar beside a chat of a message, a reply, code and a composer.
fn drawing(shown: &Shown, radius: Pixels) -> impl IntoElement + use<> {
    let color = |name: &str| -> Hsla {
        let color = shown.get(name).copied();
        color.map_or(gpui_kit::transparent_black(), Into::into)
    };
    let (line, mark, edge) = (color("muted"), color("accent"), color("border"));
    let side = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(gpui_kit::relative(0.27))
        .gap(px(5.))
        .px(px(6.))
        .py(px(8.))
        .rounded_l(radius)
        .bg(color("sidebar"))
        .child(bar(0.7, mark))
        .child(bar(1., line.opacity(0.6)))
        .child(bar(0.6, line.opacity(0.6)));
    let bubble = div()
        .flex_none()
        .self_end()
        .w(gpui_kit::relative(0.46))
        .h(px(8.))
        .border_1()
        .border_color(edge)
        .rounded(px(4.))
        .rounded_br(px(1.))
        .bg(color("bubble"));
    let code = div()
        .flex()
        .gap(px(3.))
        .child(bar(0.22, color("keyword")))
        .child(bar(0.3, color("title")))
        .child(bar(0.16, color("string")));
    let composer = div()
        .flex()
        .items_center()
        .justify_end()
        .h(px(11.))
        .mt_auto()
        .px(px(2.))
        .border_1()
        .border_color(edge)
        .rounded(px(3.))
        .child(div().w(px(7.)).h(px(5.)).rounded(px(2.)).bg(mark));
    let chat = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .gap(px(5.))
        .pt(px(7.))
        .px(px(8.))
        .pb(px(6.))
        .child(bubble)
        .child(bar(0.84, color("text").opacity(0.85)))
        .child(code)
        .child(composer);
    div().flex().size_full().child(side).child(chat)
}

/// A ring `spread` around a window, over what shows between.
fn ring(spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    }
}

impl ThemePicker {
    fn theme(
        &self,
        theme: &Theme,
        held: &Held,
        [at, count]: [usize; 2],
        look: &Tokens,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let chosen = theme.id == self.value;
        let clear = look.border_strong.opacity(0.);
        let border = match () {
            () if chosen => clear,
            () if held.hovered() => look.border_hover,
            () => look.border_strong,
        };
        let border = fading(&held.id, "border", border, window, cx);
        let rings = [
            (3., look.accent_strong, "ring"),
            (1., look.surface_1, "gap"),
        ];
        let rings = rings.map(|(spread, color, name)| {
            let color = if chosen { color } else { color.opacity(0.) };
            ring(spread, fading(&held.id, name, color, window, cx))
        });
        let radius = look.radius_md;
        let colors = shown(theme);
        let ground = colors.get("background").copied().unwrap_or_default();
        let preview = div()
            .h(px(58.))
            // Which shows through its border too.
            .bg(Hsla::from(ground))
            .border_1()
            .border_color(border)
            .rounded(radius)
            .shadow(rings.to_vec())
            .child(drawing(&colors, (radius - px(1.)).max(px(0.))));
        let color = if chosen || held.hovered() {
            look.text
        } else {
            look.text_muted
        };
        let color = fading(&held.id, "color", color, window, cx);
        let id: SharedString = theme.id.clone().into();
        let on_change = self.on_change.clone();
        base::Radio::new(held.id.clone())
            .checked(chosen)
            .set_position(at + 1, count)
            .track_focus(&held.focus)
            .accessibility_label(theme.name.clone())
            .on_change(move |_, _, window, cx| on_change(&id, window, cx))
            .touches(&held.touch)
            .flex()
            .flex_col()
            .gap(px(6.))
            .min_w(px(0.))
            .rounded(radius)
            .text_color(color)
            .sized(look.text_xs, look)
            .weight(500.)
            .cursor_pointer()
            // The window alone is ringed, further out than its own ring.
            .child(crate::ui::ringed(preview, held, radius).offset(px(4.)))
            .child(
                // Two lines may not hold all of it.
                div()
                    .id("name")
                    .hint(theme.name.clone())
                    .px(px(1.))
                    .text_center()
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(theme.name.clone()),
            )
    }
}

impl RenderOnce for ThemePicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let count = self.themes.len();
        let mut ends = Vec::new();
        let mut tiles = Vec::with_capacity(count);
        for (at, (theme, focus)) in self.themes.iter().enumerate() {
            let id = part(&self.id, theme.id.clone());
            let held = Held::new(id, Some(focus), true, window, cx);
            if at == 0 || at + 1 == count {
                let (on_change, id) = (self.on_change.clone(), SharedString::from(&*theme.id));
                ends.push(RadioEnd {
                    focus: held.focus.clone(),
                    choose: Rc::new(move |window, cx| on_change(&id, window, cx)),
                });
            }
            tiles.push(
                self.theme(theme, &held, [at, count], &look, window, cx)
                    .into_any_element(),
            );
        }
        let group = base::RadioGroup::new(self.id.clone());
        let group = match <[RadioEnd; 2]>::try_from(ends) {
            Ok(ends) => radio_ends(group, ends),
            Err(_) => group,
        };
        // Three to a row at least.
        let grid = auto_fill(
            part(&self.id, "grid"),
            look.text_px(98.),
            [px(12.), px(10.)],
        );
        group
            .axis(Axis::Horizontal)
            .aria_label(self.label)
            .child(grid.at_most(0.3).children(tiles))
    }
}
