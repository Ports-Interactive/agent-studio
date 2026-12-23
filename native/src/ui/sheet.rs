//! What the viewers of 1.x lay over the window (ArtifactViewer.svelte, SubagentPanel.svelte): a
//! drawer at its right, as high as the window, or a large panel in its middle. Each draws its own
//! header, and holds the keyboard until it closes.
use super::{
    TextStyles,
    dialog::{self, Standing, backdrop, stands_with},
    faded, layered, measured,
};
use crate::{look::HasLook, motion::entering};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, RenderOnce, SharedString, Styled, Window, base, div, prelude::*, px,
};
use smallvec::SmallVec;
use std::rc::Rc;

type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// Where a sheet lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetAt {
    Middle,
    Right,
}

#[derive(IntoElement)]
pub struct Sheet {
    id: ElementId,
    name: SharedString,
    lies: SheetAt,
    first: Option<FocusHandle>,
    on_close: OnClose,
    children: SmallVec<[AnyElement; 2]>,
}

/// One that is open for as long as it is drawn, which Escape asks to close with `on_close`.
pub fn sheet(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    lies: SheetAt,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Sheet {
    Sheet {
        id: id.into(),
        name: name.into(),
        lies,
        first: None,
        on_close: Rc::new(on_close),
        children: SmallVec::new(),
    }
}

impl Sheet {
    /// What in it has the keyboard as it opens.
    pub fn first(mut self, focus: &FocusHandle) -> Self {
        self.first = Some(focus.clone());
        self
    }
}

impl ParentElement for Sheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Sheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let Standing {
            focus,
            host,
            at,
            topmost,
        } = stands_with(&self.id, self.first.as_ref(), window, cx);
        // What had the keyboard may go with what the sheet held: the sheet has it then, for its keys
        // to go on working.
        if topmost {
            let (focus, id) = (focus.clone(), self.id.clone());
            window.defer(cx, move |window, cx| {
                if dialog::is_topmost(&id, cx) && !focus.contains_focused(window, cx) {
                    focus.focus(window, cx);
                }
            });
        }
        let shown = entering(&self.id, look.duration, window, cx);
        let view = window.viewport_size();
        let close = self.on_close;
        let panel = div()
            .id((self.id.clone(), "panel"))
            .occlude()
            .track_focus(&focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    close(window, cx);
                    cx.stop_propagation();
                }
            })
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_color(look.border_strong)
            .bg(look.surface_overlay)
            .shadow(look.shadow_xl.clone())
            .interface_text(&look)
            .map(|panel| match self.lies {
                SheetAt::Middle => panel
                    .w(px(1100.).min(view.width - px(32.)))
                    .h(px(850.).min(view.height - px(32.)))
                    .border_1()
                    .rounded(look.radius_2xl),
                SheetAt::Right => panel
                    .w(px(620.).min(view.width))
                    .h(view.height)
                    .border_l_1(),
            })
            .children(self.children);
        let name = super::name_of(&self.id);
        let host = base::Dialog::new(cx)
            .open(true)
            .focus_handle(host)
            .layer(at, topmost)
            .accessibility_label(self.name)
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
            .popup(faded(layered(measured(name, panel)), shown).reaching(px(200.)));
        match self.lies {
            SheetAt::Middle => host,
            SheetAt::Right => host.justify_end(),
        }
    }
}
