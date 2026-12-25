//! ConnectionDialog.svelte and `.modal`: a title, its content and what closes it, over the window
//! blurred and dimmed.
use super::{
    Button, Icon, TextStyles, aloud, error_banner, faded, icon, layered, measured, scroll_box,
};
use crate::{
    look::{HasLook, Tokens},
    motion::entering,
    web,
};
use gpui_kit::{
    AnyElement, App, Context, Corners, ElementId, FocusHandle, Global, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, RenderOnce, Role, SharedString, Stateful,
    Styled, Window, base, canvas, div, prelude::*, px,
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
    /// As `Wide`, for what is filled in down a column.
    Tall,
}

/// The frame of `.modal`, whose sizes each dialog sets, in place of ConnectionDialog.svelte's. What
/// it holds shrinks to the room it has, and scrolls where it asks to.
#[derive(Clone, Copy, Debug)]
pub struct Modal {
    pub wide: f32,
    /// How high it is, for one that keeps its height.
    pub tall: Option<f32>,
    /// How much of the window's height it leaves free at least.
    pub leaves: f32,
    /// The room above, beside and below what it holds.
    pub around: [f32; 3],
    /// The room between its title and what it holds.
    pub under_title: f32,
}

impl Default for Modal {
    fn default() -> Self {
        Self {
            wide: 540.,
            tall: None,
            leaves: 48.,
            around: [24., 24., 24.],
            under_title: 20.,
        }
    }
}

#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    title: SharedString,
    width: Width,
    modal: Option<Modal>,
    eyebrow: Option<SharedString>,
    before: Option<AnyElement>,
    close_name: Option<SharedString>,
    first: Option<FocusHandle>,
    busy: bool,
    question: bool,
    leading: Option<Icon>,
    on_close: Option<OnClose>,
    children: SmallVec<[AnyElement; 4]>,
}

/// A dialog that is open for as long as it is drawn.
pub fn dialog(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Dialog {
    Dialog {
        id: id.into(),
        title: title.into(),
        width: Width::default(),
        modal: None,
        eyebrow: None,
        before: None,
        close_name: None,
        first: None,
        busy: false,
        question: false,
        leading: None,
        on_close: None,
        children: SmallVec::new(),
    }
}

impl Dialog {
    pub fn width(mut self, width: Width) -> Self {
        self.width = width;
        self
    }

    /// Asks something to confirm (`.modal`): its own actions answer it, so it has no button to close
    /// it.
    pub fn question(mut self) -> Self {
        self.question = true;
        self
    }

    /// Stands before the title.
    pub fn leading(mut self, icon: Icon) -> Self {
        self.leading = Some(icon);
        self
    }

    pub fn modal(mut self, modal: Modal) -> Self {
        self.modal = Some(modal);
        self
    }

    /// A few quiet words above the title of a `Modal`.
    pub fn eyebrow(mut self, words: impl Into<SharedString>) -> Self {
        self.eyebrow = Some(words.into());
        self
    }

    /// Nothing closes it while it works.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Stands before the title, as the way back from a part of the dialog.
    pub fn before(mut self, before: impl IntoElement) -> Self {
        self.before = Some(before.into_any_element());
        self
    }

    /// What its closing button is called, where its title changes with what it shows.
    pub fn close_name(mut self, name: impl Into<SharedString>) -> Self {
        self.close_name = Some(name.into());
        self
    }

    /// What in it has the keyboard as it opens: the dialog itself unless told.
    pub fn first(mut self, focus: &FocusHandle) -> Self {
        self.first = Some(focus.clone());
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

/// Has the dialog `id` open for as long as it is drawn, with the keyboard.
pub(super) fn stands(id: &ElementId, window: &mut Window, cx: &mut App) -> Standing {
    stands_with(id, None, window, cx)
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

/// Whether a dialog is open, or anything else that lies over the window as one does, but those named.
pub fn others_open(named: &[&'static str], cx: &App) -> bool {
    let open = cx.try_global::<Open>();
    let is_named = |id: &ElementId| named.iter().any(|name| *id == ElementId::from(*name));
    open.is_some_and(|open| !open.0.iter().all(is_named))
}

/// Whether the dialog `id` is open, over every other.
pub(super) fn is_topmost(id: &ElementId, cx: &App) -> bool {
    let open = cx.try_global::<Open>();
    open.is_some_and(|open| open.0.last() == Some(id))
}

impl Width {
    /// How wide it is in a window `view` wide.
    fn within(self, view: Pixels, look: &Tokens) -> Pixels {
        let wide = match self {
            Self::Small => 420.,
            Self::Form => 560.,
            Self::Wide => 940.,
            Self::Tall => 640.,
        };
        look.page_px(wide).min(view - px(32.))
    }
}

/// The room a dialog of this width has across for its content, within its border and padding.
pub fn dialog_room(width: Width, window: &Window, cx: &App) -> Pixels {
    let view = window.viewport_size().width;
    width.within(view, &cx.look()) - px(2. + 24. * 2.)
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
        } = stands_with(&self.id, self.first.as_ref(), window, cx);
        let view = window.viewport_size();
        let shown = entering(&self.id, look.duration, window, cx);
        // A `.modal` fades in within its backdrop, which fades in with it.
        let within = if self.modal.is_some() { shown } else { 1. };
        let busy = self.busy;
        let close = self.on_close.clone();
        let named = || format!("Close {}", self.title.to_lowercase()).into();
        let close_name = self.close_name.clone().unwrap_or_else(named);
        let button = Button::icon((self.id.clone(), "close"), icon("x", 20.), close_name)
            .disabled(busy)
            .when_some(close, |this, close| {
                this.on_click(move |_, window, cx| close(window, cx))
            });
        let tall = self.width == Width::Tall;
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
            .children(self.leading)
            // It fills its row: one as wide as its text can come out a pixel short of it, and wrap.
            .child(div().flex_1().min_w(px(0.)).child(self.title.clone()));
        let header = div()
            .flex()
            .flex_none()
            .justify_between()
            .gap(px(16.))
            .map(|this| match self.modal {
                None if self.question => this.items_center().mb(px(10.)).child(title),
                None => this
                    .items_center()
                    .mb(px(if tall { 16. } else { 18. }))
                    .map(|this| match self.before {
                        None => this.child(title),
                        Some(before) => this.child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .gap(px(6.))
                                .min_w(px(0.))
                                .child(before)
                                .child(title),
                        ),
                    })
                    .child(
                        div()
                            .flex_none()
                            .when(!tall, |this| this.mr(px(-6.)))
                            .child(button),
                    ),
                Some(modal) => this
                    .items_start()
                    .mb(px(modal.under_title))
                    .child(
                        div()
                            .min_w(px(0.))
                            .children(self.eyebrow.map(|words| eyebrow(words, &look)))
                            .child(title.mt(px(4.))),
                    )
                    .child(div().flex_none().mt(px(-4.)).mr(px(-6.)).child(button)),
            });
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
            .w(match self.modal {
                Some(modal) => look.page_px(modal.wide).min(view.width - px(48.)),
                None => self.width.within(view.width, &look),
            })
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
            .map(|this| match self.modal {
                None if self.question => this.p(px(24.)),
                None => this
                    .px(px(24.))
                    .pt(px(22.))
                    .pb(px(if tall { 20. } else { 22. })),
                Some(Modal {
                    around: [above, beside, below],
                    ..
                }) => this.pt(px(above)).px(px(beside)).pb(px(below)),
            })
            .child(header)
            .children(self.children);
        let most = view.height - px(48.);
        // Within its border.
        let edge = px(2.);
        let panel = match (self.modal, self.width) {
            (Some(modal), _) => {
                let most = view.height - px(modal.leaves);
                match modal.tall {
                    Some(tall) => panel
                        .h(look.page_px(tall).min(most))
                        .child(inner.size_full()),
                    None => panel.max_h(most).child(inner.min_h(px(0.))),
                }
            }
            (None, Width::Wide) => {
                let tall = look.page_px(720.).min(most);
                panel.h(tall).child(inner.size_full())
            }
            (None, Width::Tall) => {
                let tall = look.page_px(740.).min(view.height - px(40.));
                panel.h(tall).child(inner.size_full())
            }
            _ => panel.child(
                scroll_box((self.id.clone(), "scroll"))
                    .max_h(most - edge)
                    .child(inner),
            ),
        };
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
            .popup(faded(panel, shown * within).reaching(px(200.)))
    }
}

/// `.eyebrow`: small words on a line of their own, as high as the text around it.
fn eyebrow(words: SharedString, look: &Tokens) -> impl IntoElement + use<> {
    let (small, around) = (look.text_xs, look.text_md);
    div().h(look.line(around)).child(
        div()
            .pt(look.baseline(around) - look.baseline(small))
            .sized(small, look)
            .weight(500.)
            .text_color(look.text_muted)
            .child(aloud(words)),
    )
}

/// A paragraph of a dialog.
pub fn dialog_text(cx: &App) -> gpui_kit::Div {
    let look = cx.look();
    div()
        .text_color(look.text_muted)
        .text_size(look.text_base)
        .leading(look.leading_normal)
}

/// What went wrong with what a dialog was to do, above what it can do.
pub fn dialog_error(text: impl Into<SharedString>, cx: &App) -> Stateful<gpui_kit::Div> {
    let text = text.into();
    error_banner(text.clone(), None, cx)
        .id("dialog-error")
        .role(Role::Alert)
        .aria_label(text)
        .mb(px(16.))
        .px(px(12.))
        .border_1()
        .rounded(cx.look().radius_md)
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
