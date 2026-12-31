//! The bars of the window over the chats of the samples: the foot of the sidebar, the tabs above and the head of the
//! open chat, each made of the buttons its reader chose.
use super::{Of, world::OPEN};
use crate::{
    customize::bars::{Bar, called},
    kit::{El, el, ib, icon},
    look::arranged::Meters,
};

/// How busy the computer of the samples is, by its name, its share and how much of that is Agent Studio's.
const BUSY: [(&str, f32, f32, &str); 3] = [
    ("CPU", 61., 38., "61%"),
    ("Memory", 72., 21., "46 GB"),
    ("Graphics", 25., 4., "25%"),
];

/// The chats that have a tab.
const TABS: [&str; 4] = [OPEN, "map", "forecast", "offline"];

/// The window's own buttons, but where the system has them elsewhere.
fn window_keys() -> Option<El> {
    let button = || el("button").child(el("i"));
    let own = el("span.winkeys.real").children([button(), button(), button()]);
    (!cfg!(target_os = "macos")).then_some(own)
}

/// What goes back, which stands before the tabs or first in the head where there are none. Nothing was there before.
fn back() -> El {
    ib("arrow-left", "Back").class("tt-back").class("dim")
}

impl Of<'_> {
    /// A button of a bar as it looks there, those of the page itself by what it holds.
    fn piece(&self, bar: Bar, id: &str) -> El {
        match (bar, id) {
            (_, "gap") => el("span.gap"),
            (Bar::Foot, "meters") => self.meters(),
            (Bar::Head, "pr") => el("button.pr-chip")
                .child(el("span.pr-icon.merged").child(icon("git-merge", 15.)))
                .child("#209"),
            (_, id) => {
                let (name, glyph) = called(id);
                let on = id == "panel" && self.own.panel.open;
                ib(glyph, name).class_if(on, "is-on")
            }
        }
    }

    pub(super) fn bar(&self, bar: Bar) -> El {
        let pieces = bar.pieces(self.own).iter();
        let above = |id: &str| crate::customize::is_above(id, self.own);
        let pieces = pieces.filter(|id| !above(id));
        el("div.bar").children(pieces.map(|id| self.piece(bar, id)))
    }

    fn meters(&self) -> El {
        let waits = el("small").child("1 waits");
        if self.own.meters == Meters::Compact {
            let bars = BUSY
                .iter()
                .map(|(_, share, ..)| el("i").child(el("b").style(format!("height:{share}%"))));
            return el("button.meters").children(bars).child(waits);
        }
        let all = BUSY.iter().map(|(name, share, own, says)| {
            let part = |of: &'static str, share: &f32| el(of).own("--v", format!("{share}%"));
            let bar = el("span.meter").attr("data-tone", "plain");
            let names = el("span.names").child(el("small").child(*name));
            el("span")
                .child(names.child(el("b").child(*says)))
                .child(bar.child(part("i", share)).child(part("i.own", own)))
        });
        let all = el("span.loads-in").children(all);
        el("button.loads").child(all).child(waits)
    }

    pub(super) fn foot(&self) -> El {
        let has = self.own.foot.iter().any(|id| id == "meters");
        let above = has && crate::customize::is_above("meters", self.own);
        el("footer.foot")
            .children(above.then(|| self.meters()))
            .child(self.bar(Bar::Foot))
    }

    /// The tabs above, with the window's own buttons at their end.
    pub(super) fn tabs(&self) -> El {
        let tabs = TABS.iter().enumerate().map(|(at, id)| {
            let chat = self.world.chat(id);
            let face = el("button")
                .child(self.print(chat.model, 16., chat.account))
                .child(el("span").child(chat.title))
                .children(chat.light(self.own.row.plan).draw());
            el("div.tt-tab").class_if(at == 0, "on").child(face)
        });
        let row = el("div.tt-row").own("--count", TABS.len());
        el("div.toptabs")
            .child(back())
            .child(el("div.tt-strip").child(el("div.tt").child(row.children(tabs))))
            .child(ib("plus", "New tab").class("tt-new"))
            .child(el("span.gap"))
            .children(window_keys())
    }

    /// The head of the chat called `title` in `project`.
    pub(super) fn head(&self, title: &'static str, project: (&'static str, &str)) -> El {
        let (name, glyph) = project;
        let place = self.own.head_project.then(|| {
            let place = el("button.where").child(icon(glyph, 15.));
            [place.child(el("span").child(name)), el("em").child("/")]
        });
        let title = el("div.title")
            .children(place.into_iter().flatten())
            .child(el("button.named").child(title))
            .child(
                el("button.branch-chip")
                    .child(icon("git-branch", 13.))
                    .child(el("span").child("wind-under-tide")),
            );
        el("header.head")
            .children((!self.own.top.tabs).then(back))
            .child(title)
            .child(self.bar(Bar::Head))
            .children((!self.own.top.tabs).then(window_keys).flatten())
    }

    /// The tabs over the head of a chat, as the top of the window has them.
    pub(super) fn top(&self) -> El {
        let open = self.world.chat(OPEN);
        let head = self.head(open.title, ("tidepool", "sailboat"));
        el("div.s-top")
            .children(self.own.top.tabs.then(|| self.tabs()))
            .child(el("main.main").child(head))
    }
}
