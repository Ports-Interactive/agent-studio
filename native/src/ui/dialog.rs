//! A dialog: a title, its content and what closes it, over the window blurred and dimmed.
use super::{Button, TextStyles, faded, icon, layered, measured, scroll_box};
use crate::{look::HasLook, motion::entering, web};
use gpui_kit::{
    AnyElement, App, Context, Corners, ElementId, FocusHandle, Global, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, RenderOnce, SharedString, Styled, Window, base,
    canvas, div, prelude::*, px,
};
use smallvec::SmallVec;
use std::rc::Rc;

type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    title: SharedString,
    on_close: Option<OnClose>,
    children: SmallVec<[AnyElement; 4]>,
}

/// A dialog that is open for as long as it is drawn.
pub fn dialog(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Dialog {
    Dialog {
        id: id.into(),
        title: title.into(),
        on_close: None,
        children: SmallVec::new(),
    }
}

impl Dialog {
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
pub(super) struct Open(pub(super) Vec<ElementId>);

impl Global for Open {}

/// What an open dialog keeps: its place for the keyboard within Kit's, and what in it had it last.
pub(super) struct Shown {
    pub(super) focus: FocusHandle,
    pub(super) host: FocusHandle,
    pub(super) last: Option<FocusHandle>,
    /// Something in it had the keyboard as it was drawn.
    pub(super) held: bool,
}

/// Where a dialog stands among those that are open, and its places for the keyboard: Kit's own, and
/// that of its content.
pub(crate) struct Standing {
    pub focus: FocusHandle,
    pub host: FocusHandle,
    pub at: usize,
    pub topmost: bool,
}

/// As `stands`, with the keyboard where `first` says as it opens.
pub(crate) fn stands_with(
    id: &ElementId,
    first: Option<&FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> Standing {
    let kept = window.use_keyed_state((id.clone(), "shown"), cx, |window, cx| {
        Shown::new(id, first, window, cx)
    });
    let (focus, host) = {
        let kept = kept.read(cx);
        (kept.focus.clone(), kept.host.clone())
    };
    let (at, topmost) = {
        let open = &cx.global::<Open>().0;
        let at = open.iter().position(|open| open == id).unwrap_or(0);
        (at, at + 1 == open.len())
    };
    let now = window.focused(cx);
    if focus.contains_focused(window, cx) {
        kept.update(cx, |kept, _| (kept.last, kept.held) = (now, true));
    } else if topmost && kept.read(cx).held && now == kept.read(cx).last {
        // What had the keyboard in it is gone, as a button that was pressed can be: the dialog has it
        // then, so that Escape still closes it.
        focus.focus(window, cx);
    }
    Standing {
        focus,
        host,
        at,
        topmost,
    }
}

impl Shown {
    /// Takes the keyboard as the dialog opens, and gives it back to what had it once the dialog is
    /// gone, unless something else took it meanwhile.
    pub(super) fn new(
        id: &ElementId,
        first: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let before = window.focused(cx);
        let first = first.unwrap_or(&focus).clone();
        first.focus(window, cx);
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
            last: Some(first),
            focus,
            host: cx.focus_handle(),
            held: false,
        }
    }
}

/// What lies under a dialog: the window, blurred by 4px and dimmed.
pub(super) fn backdrop(cx: &App) -> impl IntoElement + use<> {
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
        let Standing {
            focus,
            host,
            at,
            topmost,
        } = stands_with(&self.id, None, window, cx);
        let view = window.viewport_size();
        let shown = entering(&self.id, look.duration, window, cx);
        let close = self.on_close.clone();
        let close_name = format!("Close {}", self.title.to_lowercase());
        let button = Button::icon((self.id.clone(), "close"), icon("x", 20.), close_name)
            .when_some(close, |this, close| {
                this.on_click(move |_, window, cx| close(window, cx))
            });
        let title = div()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(10.))
            .min_w(px(0.))
            .text_size(look.text_xl)
            .weight(600.)
            .leading(look.leading_tight)
            .letter_spacing(look.tracking_tighter, &look)
            // It fills its row: one as wide as its text can come out a pixel short of it, and wrap.
            .child(div().flex_1().min_w(px(0.)).child(self.title.clone()));
        let header = div()
            .flex()
            .flex_none()
            .justify_between()
            .gap(px(16.))
            .items_center()
            .mb(px(18.))
            .child(title)
            .child(div().flex_none().mr(px(-6.)).child(button));
        let escapes = self.on_close.clone();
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
            .w(look.page_px(560.).min(view.width - px(32.)))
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
        let panel = panel.child(
            scroll_box((self.id.clone(), "scroll"))
                .max_h(most - edge)
                .child(inner),
        );
        // What lies behind it is blurred, which puts it on a layer of its own.
        let panel = layered(measured(super::name_of(&self.id), panel));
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
            .popup(faded(panel, shown).reaching(px(200.)))
    }
}
