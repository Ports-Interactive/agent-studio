//! ConnectionDialog.svelte and `.modal`: a title, its content and what closes it, over the window
//! blurred and dimmed.
use super::{Button, TextStyles, faded, icon, measured, scroll_box};
use crate::{look::HasLook, motion::entering, web};
use gpui_kit::{
    AnyElement, App, Context, Corners, ElementId, FocusHandle, Global, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window,
    base, canvas, div, prelude::*, px,
};
use smallvec::SmallVec;
use std::rc::Rc;

type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// How wide a dialog is, within the window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Width {
    /// A question to confirm.
    Small,
    #[default]
    Form,
    /// Keeps its height and lets its content scroll within it.
    Wide,
}

#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    title: SharedString,
    width: Width,
    busy: bool,
    on_close: Option<OnClose>,
    children: SmallVec<[AnyElement; 4]>,
}

/// A dialog that is open for as long as it is drawn.
pub fn dialog(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Dialog {
    Dialog {
        id: id.into(),
        title: title.into(),
        width: Width::default(),
        busy: false,
        on_close: None,
        children: SmallVec::new(),
    }
}

impl Dialog {
    pub fn width(mut self, width: Width) -> Self {
        self.width = width;
        self
    }

    /// Nothing closes it while it works.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Escape or its button asks to close it; a press beside it does not.
    pub fn on_close(mut self, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The dialogs open now, the last over the others.
#[derive(Default)]
struct Open(Vec<ElementId>);

impl Global for Open {}

/// What an open dialog keeps: its place for the keyboard within Kit's, and what in it had it last.
struct Shown {
    focus: FocusHandle,
    host: FocusHandle,
    last: Option<FocusHandle>,
}

impl Shown {
    /// Takes the keyboard as the dialog opens, and gives it back to what had it once the dialog is
    /// gone, unless something else took it meanwhile.
    fn new(id: &ElementId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let before = window.focused(cx);
        focus.focus(window, cx);
        cx.default_global::<Open>().0.push(id.clone());
        let id = id.clone();
        cx.on_release_in(window, move |this, window, cx| {
            cx.global_mut::<Open>().0.retain(|open| *open != id);
            let now = window.focused(cx);
            if (now.is_none() || now == this.last)
                && let Some(before) = &before
            {
                before.focus(window, cx);
            }
            web::look_behind(window, cx);
        })
        .detach();
        Self {
            last: Some(focus.clone()),
            focus,
            host: cx.focus_handle(),
        }
    }
}

/// What lies under a dialog: the window, blurred by 4px and dimmed.
fn backdrop(cx: &App) -> impl IntoElement {
    let tint = cx.look().backdrop;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            window.paint_backdrop_blur(bounds, Corners::default(), px(4.), tint);
            web::look_behind(window, cx);
        },
    )
    .absolute()
    .size_full()
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let kept = window.use_keyed_state((self.id.clone(), "shown"), cx, |window, cx| {
            Shown::new(&self.id, window, cx)
        });
        let (focus, host) = {
            let kept = kept.read(cx);
            (kept.focus.clone(), kept.host.clone())
        };
        if focus.contains_focused(window, cx) {
            let now = window.focused(cx);
            kept.update(cx, |kept, _| kept.last = now);
        }
        let (at, topmost) = {
            let open = &cx.global::<Open>().0;
            let at = open.iter().position(|open| *open == self.id).unwrap_or(0);
            (at, at + 1 == open.len())
        };
        let view = window.viewport_size();
        let within = |wide: f32, room: Pixels| look.page_px(wide).min(room - px(32.));
        let shown = entering(&self.id, look.duration, window, cx);
        let busy = self.busy;
        let close = self.on_close.clone();
        let button = Button::icon(
            (self.id.clone(), "close"),
            icon("x", 20.),
            format!("Close {}", self.title.to_lowercase()),
        )
        .disabled(busy)
        .when_some(close, |this, close| {
            this.on_click(move |_, window, cx| close(window, cx))
        });
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .mb(px(18.))
            .child(
                div()
                    .min_w(px(0.))
                    .text_size(look.text_xl)
                    .weight(600.)
                    .leading(look.leading_tight)
                    .letter_spacing(look.tracking_tighter, &look)
                    .child(self.title.clone()),
            )
            .child(div().flex_none().mr(px(-6.)).child(button));
        let wide = match self.width {
            Width::Small => 420.,
            Width::Form => 560.,
            Width::Wide => 940.,
        };
        let escapes = self.on_close.clone().filter(|_| !busy);
        let panel = div()
            .id((self.id.clone(), "panel"))
            .occlude()
            .track_focus(&focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                    && let Some(close) = &escapes
                {
                    close(window, cx);
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .w(within(wide, view.width))
            .overflow_hidden()
            .border_1()
            .border_color(look.border_strong)
            .rounded(look.radius_2xl)
            .bg(look.surface_overlay)
            .shadow(look.shadow_xl.clone())
            .text_color(look.text);
        let inner = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .py(px(22.))
            .child(header)
            .children(self.children);
        let most = view.height - px(48.);
        // Within its border.
        let edge = px(2.);
        let panel = match self.width {
            Width::Wide => {
                let tall = look.page_px(720.).min(most);
                panel.h(tall).child(inner.size_full())
            }
            _ => panel.child(
                scroll_box((self.id.clone(), "scroll"))
                    .max_h(most - edge)
                    .child(inner),
            ),
        };
        let name = super::name_of(&self.id);
        base::Dialog::new(cx)
            .open(true)
            .focus_handle(host)
            .layer(at, topmost)
            .accessibility_label(self.title)
            .close_on_backdrop_press(false)
            // Kit would take Enter with Escape, from the button it is pressed on.
            .close_on_escape(false)
            .backdrop(
                div()
                    .absolute()
                    .inset_0()
                    // Nothing under it answers the pointer.
                    .occlude()
                    .opacity(shown)
                    .child(backdrop(cx)),
            )
            .popup(faded(measured(name, panel), shown).reaching(px(200.)))
    }
}

/// The end of a dialog: what it can do, over a hairline.
pub fn dialog_actions(cx: &App) -> gpui_kit::Div {
    div()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap(px(8.))
        .pt(px(16.))
        .border_t_1()
        .border_color(cx.look().border)
}
