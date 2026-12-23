//! A window over the window that tells a lot: ReservationsDialog.svelte, ResourcesDialog.svelte and
//! TimeReportDialog.svelte. Its title stands over a hairline, it is as high as what it holds up to
//! most of the window, and a press beside it closes it as Escape and its button do.
use super::{
    Button, Held, Icon, TextStyles, Touchable, bar_room,
    dialog::{Open, Shown, backdrop},
    faded, icon, kept_but_for, layered, measured, ringed, scroll_box, sliding_but_for,
};
use crate::{
    look::HasLook,
    model::HasModel,
    motion::{EASE, entering, fading, moving},
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Edges, ElementId, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, ScrollHandle, SharedString,
    Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the room beside its content takes: its edges and what stands within them.
const BESIDE: f32 = 2. + 48.;

#[derive(IntoElement)]
pub struct Report {
    id: ElementId,
    title: SharedString,
    eyebrow: Option<SharedString>,
    action: Option<AnyElement>,
    most: [f32; 2],
    gap: f32,
    close: FocusHandle,
    scroll: ScrollHandle,
    under_title: Option<AnyElement>,
    /// What is under its title belongs to it: the hairline is under both.
    joined: bool,
    on_close: Option<OnClose>,
    children: Vec<AnyElement>,
}

/// How wide and how high one is at most, unless told otherwise.
const MOST: [f32; 2] = [880., 960.];

/// How wide one of at most `wide` is in this window.
fn width(wide: f32, window: &Window, cx: &App) -> Pixels {
    // A browser keeps a dialog this far from the edges.
    let most = window.viewport_size().width - px(34.);
    cx.look().page_px(wide).min(most)
}

/// How wide what it holds is, beside its scrollbar if it has one.
pub fn report_width(scroll: &ScrollHandle, window: &Window, cx: &App) -> Pixels {
    report_room(MOST[0], scroll, window, cx)
}

/// As `report_width`, of one that is at most `wide` (`Report::at_most`).
pub fn report_room(wide: f32, scroll: &ScrollHandle, window: &Window, cx: &App) -> Pixels {
    let scrolls = scroll.max_offset().y > px(0.5);
    let bar = if scrolls { bar_room(window) } else { px(0.) };
    width(wide, window, cx) - px(BESIDE) - bar
}

/// One that is open for as long as it is drawn. `close` is the place of its close button for the
/// keyboard, which it takes as it opens, and `scroll` how far what it holds is scrolled.
pub fn report(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    close: &FocusHandle,
    scroll: &ScrollHandle,
) -> Report {
    Report {
        id: id.into(),
        title: title.into(),
        eyebrow: None,
        action: None,
        most: MOST,
        gap: 14.,
        close: close.clone(),
        scroll: scroll.clone(),
        under_title: None,
        joined: false,
        on_close: None,
        children: Vec::new(),
    }
}

impl Report {
    /// As wide and as high as this at most, in pixels of a page at its usual size.
    pub fn at_most(mut self, wide: f32, high: f32) -> Self {
        self.most = [wide, high];
        self
    }

    /// A few quiet words above its title, which say what it is of.
    pub fn eyebrow(mut self, words: impl Into<SharedString>) -> Self {
        self.eyebrow = Some(words.into());
        self
    }

    /// Something to do with what it tells, before its close button.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// How far apart what it holds stands.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// A row under its title that stays while the rest scrolls.
    pub fn under_title(mut self, row: Option<impl IntoElement>) -> Self {
        self.under_title = row.map(IntoElement::into_any_element);
        self
    }

    /// A row that belongs to its title, over the hairline that is under both.
    pub fn with_title(mut self, row: impl IntoElement) -> Self {
        self.under_title = Some(row.into_any_element());
        self.joined = true;
        self
    }

    pub fn on_close(mut self, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }

    /// Holds `part` too, which scrolls by itself: it is as high as the others leave it room, so
    /// that they stay in view.
    pub fn scrolls(mut self, part: impl IntoElement) -> Self {
        self.children.push(part.into_any_element());
        self
    }
}

impl ParentElement for Report {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        let whole = |part: AnyElement| div().flex_none().child(part).into_any_element();
        self.children.extend(elements.into_iter().map(whole));
    }
}

impl RenderOnce for Report {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let kept = window.use_keyed_state((self.id.clone(), "shown"), cx, |window, cx| {
            let shown = Shown::new(&self.id, None, window, cx);
            self.close.focus(window, cx);
            shown
        });
        let (focus, host) = {
            let kept = kept.read(cx);
            (kept.focus.clone(), kept.host.clone())
        };
        if focus.contains_focused(window, cx) {
            let now = window.focused(cx);
            kept.update(cx, |kept, _| kept.last = now);
        } else if window
            .focused(cx)
            .is_some_and(|now| kept.read(cx).last == Some(now))
        {
            // What had the keyboard is gone from it, and it goes on taking its keys.
            focus.focus(window, cx);
        }
        let (at, topmost) = {
            let open = &cx.global::<Open>().0;
            let at = open.iter().position(|open| *open == self.id).unwrap_or(0);
            (at, at + 1 == open.len())
        };
        let shown = entering(&self.id, look.duration, window, cx);
        let on_close = self.on_close.unwrap_or_else(|| Rc::new(|_, _| {}));
        let (escapes, beside, closes) = (on_close.clone(), on_close.clone(), on_close);
        let title = div()
            .text_color(look.text)
            .text_size(look.text_xl)
            .weight(600.)
            .leading(look.leading_tight)
            .letter_spacing(look.tracking_tighter, &look)
            .child(self.title.clone());
        let heading = div().min_w(px(0.)).flex_1();
        let heading = match self.eyebrow {
            None => heading.child(title),
            Some(words) => heading
                .child(
                    div()
                        .one_line()
                        .sized(look.text_xs, &look)
                        .weight(500.)
                        .text_color(look.text_muted)
                        .child(words),
                )
                .child(title.mt(px(2.))),
        };
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .pt(px(18.))
            .pr(px(20.))
            .pb(px(12.))
            .pl(px(24.))
            .when(!self.joined, |this| {
                this.border_b_1().border_color(look.border)
            })
            .child(heading)
            .children(self.action)
            .child(
                Button::icon(
                    (self.id.clone(), "close"),
                    icon("x", 20.),
                    format!("Close {}", self.title.to_lowercase()),
                )
                .track_focus(&self.close)
                .on_click(move |_, window, cx| closes(window, cx)),
            );
        let [wide, high] = self.most;
        let most = (window.viewport_size().height * 0.92).min(look.page_px(high));
        let under_title = self.under_title.map(|row| match self.joined {
            false => row,
            true => div()
                .flex_none()
                .px(px(24.))
                .pb(px(14.))
                .border_b_1()
                .border_color(look.border)
                .child(row)
                .into_any_element(),
        });
        let body = scroll_box((self.id.clone(), "body"))
            .track(&self.scroll)
            .column(
                px(self.gap),
                Edges {
                    top: px(18.),
                    ..Edges::all(px(24.))
                },
            )
            .flex_auto()
            .min_h(px(0.))
            .sized(look.text_sm, &look)
            .children(self.children);
        let panel = div()
            .id((self.id.clone(), "panel"))
            .occlude()
            .track_focus(&focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    escapes(window, cx);
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .w(width(wide, window, cx))
            .max_h(most)
            .overflow_hidden()
            .border_1()
            .border_color(look.border_strong)
            .rounded(look.radius_2xl)
            .bg(look.surface_overlay)
            .shadow(look.shadow_xl.clone())
            .text_color(look.text_secondary)
            .child(header)
            .children(under_title)
            .child(body);
        let name = super::name_of(&self.id);
        base::Dialog::new(cx)
            .open(true)
            .focus_handle(host)
            .layer(at, topmost)
            .accessibility_label(self.title)
            // Kit would close at the press, before it is known where it ends.
            .close_on_backdrop_press(false)
            .close_on_escape(false)
            .backdrop(
                div()
                    .id((self.id.clone(), "beside"))
                    .absolute()
                    .inset_0()
                    .occlude()
                    .opacity(shown)
                    .on_click(move |_, window, cx| beside(window, cx))
                    .child(backdrop(cx)),
            )
            .popup(layered(measured(name, panel)))
    }
}

/// `part` of a report, which fades in as it comes to it.
pub fn report_part(
    id: impl Into<ElementId>,
    part: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let duration = cx.look().duration;
    let shown = entering(&id.into(), duration, window, cx);
    faded(part, shown).into_any_element()
}

/// As `report_part`, for a part `width` wide that is moved as it was drawn while the report scrolls
/// (`sliding_but_for`): `view` draws it by `draw`, and again once the number `of` it is another or
/// anything else it read changes. What the view keeps for itself is told by that number alone. One that
/// is `long` makes only the rows in sight of a list (`long_column`), and is drawn wherever it is.
pub fn report_slides<V: 'static>(
    id: impl Into<ElementId>,
    width: Pixels,
    (of, long): (u64, bool),
    draw: impl Fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) -> AnyElement {
    let (id, view) = (id.into(), cx.entity());
    let model = cx.model();
    // What a report shows of these is of another day, or its number says it.
    let but_for = [
        view.entity_id(),
        model.accounts.entity_id(),
        model.next.entity_id(),
        model.device.entity_id(),
    ];
    let named = ElementId::NamedChild(std::sync::Arc::new(id.clone()), "slides".into());
    let draw =
        move |window: &mut Window, cx: &mut App| view.update(cx, |view, cx| draw(view, window, cx));
    // It is the same part either way, whose controls keep the keyboard as its list gets long.
    let part = match long {
        true => kept_but_for("report", named, width, (of, &but_for), draw, window, cx),
        false => sliding_but_for("report", named, width, (of, &but_for), draw, window, cx),
    };
    report_part(id, part, window, cx)
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The small quiet button of a report (`.quiet-button`, `.show-more`).
#[derive(IntoElement)]
pub struct QuietButton {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    small: bool,
    expanded: Option<bool>,
    disabled: bool,
    on_click: Option<OnClick>,
}

pub fn quiet_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> QuietButton {
    QuietButton {
        id: id.into(),
        label: label.into(),
        icon: None,
        small: false,
        expanded: None,
        disabled: false,
        on_click: None,
    }
}

impl QuietButton {
    pub fn leading(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// In smaller letters, under a list.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Whether what it unfolds shows, which assistive technology says.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(on_click));
        self
    }
}

impl RenderOnce for QuietButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, !self.disabled, window, cx);
        let id = held.id.clone();
        let (border, color) = match (self.disabled, held.hovered()) {
            (true, _) => (look.border_strong, look.text_faint),
            (_, true) => (look.border_hover, look.text),
            _ => (look.border_strong, look.text_secondary),
        };
        let border = fading(&id, "border", border, window, cx);
        let color = fading(&id, "color", color, window, cx);
        let size = if self.small {
            look.text_xs
        } else {
            look.text_sm
        };
        let button = base::Button::new(id.clone())
            .track_focus(&held.focus)
            .disabled(self.disabled)
            .touches(&held.touch)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(5.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_sm)
            .bg(look.surface_2)
            .text_color(color)
            .sized(size, &look)
            .weight(500.)
            .whitespace_nowrap()
            .accessibility_label(self.label.clone())
            .when_some(self.expanded, |button, expanded| {
                button.aria_expanded(expanded)
            })
            .map(|button| match self.disabled {
                true => button.cursor_not_allowed(),
                false => button.cursor_pointer(),
            })
            .when_some(self.on_click, |button, on_click| {
                button.on_click(move |event, window, cx| on_click(event, window, cx))
            })
            .children(self.icon.map(|icon| icon.color(color)))
            .child(self.label);
        let opacity = if self.disabled { super::DISABLED } else { 1. };
        let fast = look.duration_fast;
        let opacity = moving(&id, "opacity", opacity, fast, EASE, window, cx);
        faded(ringed(button, &held, look.radius_sm), opacity)
    }
}
