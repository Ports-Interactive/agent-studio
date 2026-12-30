//! The whole window over the chats of the samples, as it is laid out by its look, and where each part of it lies.
use super::{HIGH, Of, WIDE, composer::Holds, messages};
use crate::{
    frame::RAIL,
    kit::{El, el},
    look::arranged::{List, PanelAt, SideKind},
};
use gpui_kit::{Bounds, Pixels};
use std::{cell::RefCell, rc::Rc};

/// What the page of the window shows.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Shows {
    /// The chat that goes through its plan.
    #[default]
    Working,
    /// One whose reply has ended, with so much in its message box.
    Ended(Holds),
    Now,
}

/// Where the parts of a window lie in it, by their names, once it was laid out.
pub type Lies = Rc<RefCell<Vec<(&'static str, Bounds<Pixels>)>>>;

/// The least a page keeps beside whatever stands at its sides.
const PAGE: f32 = 360.;

impl Of<'_> {
    /// `own` as the part `id` of the window, whose place is told where that is asked for.
    pub(super) fn part(&self, own: El, id: &'static str) -> El {
        let Some(lies) = self.lies.clone() else {
            return own;
        };
        own.lies(move |bounds, _, _| {
            let mut lies = lies.borrow_mut();
            lies.retain(|own| own.0 != id);
            lies.push((id, bounds));
        })
    }

    pub(super) fn window(&self, shows: Shows) -> El {
        let own = self.own;
        let side = match own.side.kind {
            SideKind::Hidden => 0.,
            SideKind::Rail => RAIL,
            SideKind::List => own.side.width.min(560.),
        };
        let list = (side > 0.).then(|| self.part(self.sidebar(List::Chats), "sidebar"));
        let tabs = own.top.tabs.then(|| self.part(self.tabs(), "tabs"));
        let main = match shows {
            Shows::Now => self.part(self.now(), "now"),
            shows => self.chat(shows),
        };
        let has_panel = own.panel.open && shows != Shows::Now;
        let panel = has_panel.then(|| {
            let whole = el("div.panel-box");
            let size = own.panel.size(false);
            let whole = match own.panel.at {
                PanelAt::Right => {
                    let wide = size.width.min(WIDE - side - PAGE);
                    whole.child(self.panel().style(format!("width:{wide}px")))
                }
                PanelAt::Bottom => {
                    let high = size.high.min(HIGH * 0.6);
                    whole.style(format!("height:{high}px")).child(self.panel())
                }
            };
            self.part(whole, "panel")
        });
        let sheet = el("div.sheet")
            .class_if(has_panel, "with-panel")
            .child(main)
            .children(panel);
        let whole = el("div.win").class_if(side == 0., "no-side");
        let whole = whole.children(list).children(tabs).child(sheet);
        self.part(whole, "window")
    }

    /// The page of a chat, at the end of its messages.
    fn chat(&self, shows: Shows) -> El {
        let (turns, holds, title) = match shows {
            Shows::Ended(holds) => (messages::ENDED, holds, "Round the heights to a tenth"),
            _ => (
                messages::OPEN,
                Holds::Running,
                "Show the wind under the tide",
            ),
        };
        let head = self.part(self.head(title, ("tidepool", "sailboat")), "header");
        // Its end shows, and what has no room goes out of it at the top.
        let chat = el("div.chat.pages")
            .style("display:flex;flex-direction:column;justify-content:flex-end;overflow:hidden")
            .child(self.column(turns).style("flex:none"));
        let strip = self.own.chat.strip.then(|| self.strip(turns));
        let below = el("div.below").child(
            el("div.col")
                .children(strip)
                .child(self.composer(holds))
                .children(self.limits(holds)),
        );
        el("main.main")
            .child(head)
            .child(self.part(chat, "messages"))
            .child(self.part(below, "composer"))
    }
}
