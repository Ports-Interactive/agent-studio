//! The card of a file a reply shows (FileCard.svelte), and the small controls and notes the cards and
//! the viewer share.
use crate::{
    look::{HasLook, Tokens},
    motion::fading,
    ui::{
        Held, Hinted, Icon, TextStyles, Touchable, aloud, icon, ringed, shows_focus, spoken,
        spoken_state,
    },
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, FocusHandle, Hsla, IntoElement, KeyDownEvent, ParentElement,
    Pixels, RenderOnce, SharedString, Stateful, Styled, Window, base, div, prelude::*, px,
    relative,
};
use std::rc::Rc;

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// `card` holding the keyboard in `focus` from a press within it until one elsewhere, as a page's
/// focus goes: the wheel zooms what it shows for as long, and scrolls the chat otherwise
/// (wheel-focus.ts).
pub fn worked_with(card: Stateful<Div>, focus: &FocusHandle) -> Stateful<Div> {
    let held = focus.clone();
    card.track_focus(focus)
        .on_mouse_down_out(move |_, window, cx| {
            let held = held.clone();
            // Once what was pressed has had the press. It may have taken the keyboard, or left it where
            // it is, as the list does that a control in the card opened.
            window.defer(cx, move |window, cx| {
                if held.contains_focused(window, cx) && !window.default_prevented() {
                    window.blur(cx);
                }
            });
        })
}

/// Where a control stands: in the chat, or in the viewer, which is dark in every theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Chat,
    Viewer,
}

impl Tone {
    /// The quiet color of a control, the one it has under the pointer, and what it lies on then.
    fn colors(self, look: &Tokens) -> (Hsla, Hsla, Hsla) {
        match self {
            Self::Chat => (look.text_muted, look.text, look.hover),
            Self::Viewer => (
                look.viewer_text_muted,
                look.viewer_text,
                look.viewer_control_hover,
            ),
        }
    }
}

/// A small quiet button of a card's bar: an icon, a word or both.
#[derive(IntoElement)]
pub struct Action {
    id: ElementId,
    name: SharedString,
    icon: Option<Icon>,
    label: Option<SharedString>,
    tone: Tone,
    disabled: bool,
    act: Option<Act>,
}

/// One that shows an icon alone, whose `name` assistive technology says.
pub fn action(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Action {
    Action {
        id: id.into(),
        name: name.into(),
        icon: Some(icon),
        label: None,
        tone: Tone::default(),
        disabled: false,
        act: None,
    }
}

impl Action {
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.act = Some(Rc::new(act));
        self
    }
}

impl RenderOnce for Action {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id, None, !self.disabled, window, cx);
        let (rest, lit, over) = self.tone.colors(&look);
        let (color, background) = match held.hovered() {
            true => (lit, over),
            false => (rest, over.opacity(0.)),
        };
        let color = fading(&held.id, "color", color, window, cx);
        let background = fading(&held.id, "background", background, window, cx);
        let padding = if self.label.is_some() { 7. } else { 6. };
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .disabled(self.disabled)
            .touches(&held.touch)
            .accessibility_label(self.name)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .h(look.control_px(22.))
            .px(px(padding))
            .rounded(look.radius_sm)
            .bg(background)
            .text_color(color)
            .sized(look.text_xs, &look)
            .whitespace_nowrap()
            .map(|button| match self.disabled {
                true => button.opacity(0.5),
                false => button.cursor_pointer(),
            })
            .when_some(self.act, |button, act| {
                button.on_click(move |_, window, cx| {
                    // What it stands on may open with a click.
                    cx.stop_propagation();
                    act(window, cx);
                })
            })
            .children(self.icon.map(|icon| icon.color(color)))
            .children(self.label);
        ringed(button, &held, look.radius_sm)
    }
}

/// Reads or plays again what failed.
pub fn retry(id: impl Into<ElementId>, act: impl Fn(&mut Window, &mut App) + 'static) -> Action {
    action(id, icon("rotate-ccw", 12.), "Retry")
        .label("Retry")
        .on_click(act)
}

/// What stands in a file's place while it is read, or says why it is not there.
#[derive(IntoElement)]
pub struct Note {
    id: ElementId,
    text: SharedString,
    failed: bool,
    icon: Option<Icon>,
    retry: Option<Action>,
    tone: Tone,
    padding: f32,
}

pub fn note(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Note {
    Note {
        id: id.into(),
        text: text.into(),
        failed: false,
        icon: None,
        retry: None,
        tone: Tone::default(),
        padding: 12.,
    }
}

impl Note {
    pub fn failed(mut self, retry: Action) -> Self {
        self.failed = true;
        self.retry = Some(retry);
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self.retry = self.retry.map(|retry| retry.tone(tone));
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }
}

impl RenderOnce for Note {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let color = match (self.failed, self.tone) {
            (true, _) => look.danger,
            (false, Tone::Chat) => look.text_muted,
            (false, Tone::Viewer) => look.viewer_text_muted,
        };
        div()
            .flex()
            .flex_1()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .p(px(self.padding))
            .text_color(color)
            .sized(look.text_xs, &look)
            .text_center()
            .children(self.icon.map(|icon| icon.color(color)))
            // Its lines break in a narrow tile.
            .child(
                spoken_state(self.id, self.text.clone(), self.failed)
                    .min_w(px(0.))
                    .child(self.text),
            )
            .children(self.retry)
    }
}

/// Keeps the arrow keys for what scrolls or plays with them while it has the keyboard, rather than have
/// the viewer step to the next file.
pub fn own_keys(event: &KeyDownEvent, _: &mut Window, cx: &mut App) {
    if matches!(event.keystroke.key.as_str(), "left" | "right") {
        cx.stop_propagation();
    }
}

/// The ring inside a box that fills its place and has the keyboard, `outline-offset: -2px`.
pub fn ring_within(
    focus: &FocusHandle,
    radius: Pixels,
    window: &Window,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    shows_focus(focus, window).then(|| {
        div()
            .absolute()
            .inset_0()
            .border_2()
            .border_color(cx.look().focus_ring)
            .rounded(radius)
    })
}

/// Numbers whose figures are all as wide, `font-variant-numeric: tabular-nums`.
pub trait Figures: Styled + Sized {
    fn figures(self, look: &Tokens) -> Self {
        self.font_features(look.interface.with(&[("tnum", 1)]))
    }
}

impl<E: Styled + Sized> Figures for E {}

/// The frame every card of a file has, which its border answers the pointer with. What it holds goes in
/// before the last of it, `touches`: a page in it hides the pointer from what lies behind that page.
pub fn frame(held: &Held, look: &Tokens) -> gpui_kit::Stateful<Div> {
    let border = match held.hovered() {
        true => look.border_hover,
        false => look.border,
    };
    div()
        .id(held.id.clone())
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w(px(0.))
        .p(px(4.))
        .border_1()
        .border_color(border)
        .rounded(look.radius_sm)
        .bg(look.surface_1)
        .text_color(look.text_muted)
        .sized(look.text_2xs, look)
}

/// A file's name after its icon, whole under the pointer: at most three fifths of its row, and `most`
/// wide.
pub fn named(id: ElementId, icon: Icon, name: SharedString, most: f32, look: &Tokens) -> Div {
    let name = spoken(id, name.clone())
        .flex()
        .items_center()
        .gap(px(4.))
        .min_w(px(0.))
        .max_w(look.text_px(most))
        .hint(name.clone())
        .child(icon.color(look.text_muted))
        .child(div().one_line().child(name));
    div().flex().min_w(px(0.)).max_w(relative(0.6)).child(name)
}

/// A table, a document, a video or a sound a reply shows, with its name and Expand below it.
#[derive(IntoElement)]
pub struct FileCard {
    id: ElementId,
    name: SharedString,
    detail: SharedString,
    icon: &'static str,
    expand: Act,
    children: Vec<AnyElement>,
}

pub fn file_card(
    id: impl Into<ElementId>,
    icon: &'static str,
    name: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    expand: impl Fn(&mut Window, &mut App) + 'static,
) -> FileCard {
    FileCard {
        id: id.into(),
        name: name.into(),
        detail: detail.into(),
        icon,
        expand: Rc::new(expand),
        children: Vec::new(),
    }
}

impl ParentElement for FileCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for FileCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let held = Held::new(self.id.clone(), None, true, window, cx);
        let expand = self.expand;
        let name = (self.id.clone(), "name").into();
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .min_w(px(0.))
            .child(named(
                name,
                icon(self.icon, 13.),
                self.name.clone(),
                320.,
                &look,
            ))
            .child(div().flex_1())
            .child(div().figures(&look).child(aloud(self.detail)))
            .child(
                action(
                    (self.id, "expand"),
                    icon("maximize-2", 13.),
                    format!("Expand {}", self.name),
                )
                .on_click(move |window, cx| expand(window, cx)),
            );
        frame(&held, &look)
            .w_full()
            .children(self.children)
            .child(bar)
            .touches(&held.touch)
    }
}
