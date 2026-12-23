//! What covers the whole window over everything else, as FileViewer.svelte does: a dialog without a
//! panel, which holds the keyboard until it closes.
use super::{TextStyles, dialog::stands, faded, layered};
use crate::{look::HasLook, motion::entering};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, SharedString, Styled, Window, base, div,
};
use smallvec::SmallVec;
use std::rc::Rc;

type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;
type OnKey = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Cover {
    id: ElementId,
    name: SharedString,
    on_close: OnClose,
    on_key: Option<OnKey>,
    children: SmallVec<[AnyElement; 4]>,
}

/// One that is open for as long as it is drawn, which Escape asks to close with `on_close`.
pub fn cover(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Cover {
    Cover {
        id: id.into(),
        name: name.into(),
        on_close: Rc::new(on_close),
        on_key: None,
        children: SmallVec::new(),
    }
}

impl Cover {
    /// Hears the keys that nothing in it used.
    pub fn on_key(
        mut self,
        on_key: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_key = Some(Box::new(on_key));
        self
    }
}

impl ParentElement for Cover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Cover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let standing = stands(&self.id, window, cx);
        let shown = entering(&self.id, look.duration, window, cx);
        let view = window.viewport_size();
        // What had the keyboard may go with what the cover held: the cover has it then, for its keys
        // to go on working.
        if standing.topmost {
            let (focus, id) = (standing.focus.clone(), self.id.clone());
            window.defer(cx, move |window, cx| {
                let topmost = super::dialog::is_topmost(&id, cx);
                if topmost && !focus.contains_focused(window, cx) {
                    focus.focus(window, cx);
                }
            });
        }
        let (close, on_key) = (self.on_close, self.on_key);
        let whole = div()
            .id((self.id.clone(), "whole"))
            .occlude()
            .track_focus(&standing.focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    close(window, cx);
                    cx.stop_propagation();
                } else if let Some(on_key) = &on_key {
                    on_key(event, window, cx);
                }
            })
            .relative()
            .w(view.width)
            .h(view.height)
            .overflow_hidden()
            .interface_text(&look)
            .text_color(look.viewer_text)
            .children(self.children);
        base::Dialog::new(cx)
            .open(true)
            .focus_handle(standing.host)
            .layer(standing.at, standing.topmost)
            .accessibility_label(self.name)
            .close_on_backdrop_press(false)
            // Kit would take Enter with Escape, from the button it is pressed on.
            .close_on_escape(false)
            // The scrim fades by itself beneath what lies on it, as a dialog's backdrop does.
            .backdrop(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .opacity(shown)
                    .bg(look.viewer_scrim),
            )
            // The window shows through its scrim.
            .popup(faded(layered(whole), shown))
    }
}
