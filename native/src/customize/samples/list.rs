//! The sidebar over the chats of the samples: its rows as the list draws its own, laid out as that lays them, and what
//! stands around them.
use super::{
    Of,
    world::{BELOW, Below, Chat, DRAFT, Model, OPEN, PAST, PINNED, PROJECTS, Project, project_of},
};
use crate::{
    kit::{El, Sign, el, ib, icon, print, signed},
    look::{
        arranged::{Find, Group, List, Past, SideKind, Subs},
        ways::AtWork,
    },
    sidebar::{Gap, Is, LightState as State, Shape, Sizes, Standing, Stands, ago, brand, list_of},
};
use gpui_kit::SharedString;

/// A line of a list, and the lights beside it, which lie beneath all lines.
struct Line {
    high: f32,
    own: El,
    lights: Option<El>,
}

/// Lays lines one under another, as the sidebar lays its own.
struct Rows {
    y: f32,
    room: f32,
    lights: Vec<El>,
    lines: Vec<El>,
}

impl Rows {
    fn new() -> Self {
        Self {
            y: 0.,
            room: 0.,
            lights: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// Room before what comes next, of which the first needs none.
    fn gap(&mut self, room: f32) {
        if !self.lines.is_empty() {
            self.room = self.room.max(room);
        }
    }

    fn put(&mut self, line: Line) {
        self.y += std::mem::take(&mut self.room);
        let (y, high, at) = (self.y, line.high, self.lines.len());
        let place = || {
            el("div").style(format!(
                "position:absolute;left:0;right:0;top:{y}px;height:{high}px;--place:{at}"
            ))
        };
        self.lights
            .extend(line.lights.map(|own| place().child(own)));
        self.lines.push(place().child(line.own));
        self.y += high;
    }

    fn done(self, beneath: f32) -> El {
        let high = self.y + beneath;
        let all = el("div").style(format!("position:relative;height:{high}px"));
        el("div.rows").child(all.children(self.lights).children(self.lines))
    }
}

/// The heading of a group, open or folded away.
fn heading(glyph: Option<&str>, name: &'static str, note: SharedString, open: bool) -> El {
    let turn = icon("chevron-right", 13.)
        .class("turn")
        .class_if(open, "down");
    let face = el("button.fold")
        .children(glyph.map(|glyph| icon(glyph, 15.)))
        .child(el("span").child(name))
        .children((!note.is_empty()).then(|| el("small").child(note)))
        .child(turn);
    el("section.group").child(el("header").child(face))
}

impl Of<'_> {
    /// The print of `model`, in the color of its account where that shows.
    pub(super) fn print(&self, model: Model, size: f32, account: &str) -> El {
        let own = print(&model.mark(), size, None);
        match account.is_empty() {
            true => own,
            false => {
                let own = own.attr("data-framed", "");
                own.own("--of", format!("var(--account-{account})"))
            }
        }
    }

    /// The same with the sign of what works for another chat.
    pub(super) fn signed(&self, model: Model, size: f32, account: &str, sign: Sign) -> El {
        // Its frame has a color of the look, by the sheet.
        let framed = (!account.is_empty()).then(gpui_kit::black);
        let own = signed(&model.mark(), size, framed, sign);
        match framed {
            Some(_) => own.own("--of", format!("var(--account-{account})")),
            None => own,
        }
    }

    /// The color of the account in the list, where that shows there.
    fn in_list(&self, account: &'static str) -> &'static str {
        if self.own.row.account { account } else { "" }
    }

    fn row_print(&self, model: Model, size: f32, account: &'static str) -> El {
        self.print(model, size, self.in_list(account))
    }

    fn stands(&self, chat: &Chat) -> Stands {
        let is = Is::of(&chat.light(false), true);
        let ended = !matches!(is, Some(Is::Works | Is::Waits));
        let mut stands = Stands {
            is,
            ago: ended.then(|| ago(chat.since * 1000)),
            just: self.world.just(chat.id, self.now),
            sub: false,
            bare: !self.own.row.print,
        };
        // It goes on where it shows.
        if stands.says_since(&self.own.row.way) {
            let says = |now: i64| ago(now * 1000);
            stands.ago = Some(self.world.told(chat.since, self.passed, says));
        }
        stands
    }

    /// The row of a chat, which says where that is where it stands `apart` from the others of its project.
    fn row(&self, chat: &Chat, apart: bool) -> Line {
        let (own, way) = (&self.own.row, &self.own.row.way);
        let (stands, sizes) = (self.stands(chat), Sizes::of(self.own));
        let two = own.lines == 2;
        let project = project_of(chat);
        let does = chat.state.map(|_| chat.says);
        let said = stands.says(way).then_some(chat.says);
        let where_ = two.then_some(project.name);
        let under = said.or(does.filter(|_| two)).or(where_);
        let high = match under.is_some() {
            true => sizes.high(Shape::Saying),
            false => sizes.high(Shape::Chat),
        };
        let light = chat.light(own.plan);
        let shines = matches!(stands.is, Some(Is::Works | Is::Waits));
        let drawn = match way.works(AtWork::Line) {
            true => light.without_ring().draw(),
            false => light.draw(),
        };
        let took = (own.time && chat.works()).then(|| self.took(chat.since));
        let label = (apart && !two).then(|| {
            el("small.project")
                .child(icon(project.icon, 14.))
                .child(el("span").child(project.name))
        });
        let end = el("span.end")
            .children(label)
            .children(took)
            .children(stands.end(drawn.filter(|_| shines), &"".into(), way));
        let mark = own
            .print
            .then(|| self.row_print(chat.model, 17., chat.account));
        let face = el("button")
            .children(mark.map(|mark| stands.mark(mark, way)))
            .child(stands.name(chat.title.into(), under.map(Into::into), way))
            .child(end);
        let ring = light.ring().filter(|_| shines);
        let whole = stands.row(el("div.row"), way);
        let whole = match ring {
            Some(plan) => {
                let whole = whole.class("planned");
                whole.own("--at", format!("{}%", plan.share() * 100.))
            }
            None => whole,
        };
        let on = chat.id == OPEN && self.opens;
        let whole = whole.class_if(on, "on").class_if(under.is_some(), "two");
        Line {
            high,
            own: whole.child(face),
            lights: lit(&stands, false, high, self),
        }
    }

    fn below(&self, below: &Below) -> Line {
        let own = &self.own.row;
        let took = own.time.then(|| self.took(below.since));
        let end = el("span.end")
            .children(took)
            .children(crate::sidebar::Light::works().draw());
        let face = el("button")
            .child(self.signed(below.model, 15., self.in_list(below.account), below.sign()))
            .child(el("span.name").child(el("span").child(below.name)))
            .child(end);
        Line {
            high: Sizes::of(self.own).high(Shape::Below),
            own: el("div.row.sub").class(Is::Works.class()).child(face),
            lights: None,
        }
    }

    fn draft(&self) -> Line {
        let name = el("span.name").child(el("span").child(DRAFT.1));
        let face = el("button").child(icon("pencil", 15.)).child(name);
        Line {
            high: Sizes::of(self.own).high(Shape::Draft),
            own: el("div.row.draft").child(face),
            lights: None,
        }
    }

    fn titled(&self, shape: Shape, own: El) -> Line {
        Line {
            high: Sizes::of(self.own).high(shape),
            own,
            lights: None,
        }
    }

    /// The row of `chat` with what works for it.
    fn put(&self, chat: &Chat, rows: &mut Rows) {
        rows.put(self.row(chat, false));
        if chat.id != OPEN {
            return;
        }
        let shows = |below: &&Below| match self.own.row.subs {
            Subs::All => true,
            Subs::Chats => below.is_chat,
            Subs::Off => false,
        };
        for below in BELOW.iter().filter(shows) {
            rows.put(self.below(below));
        }
    }

    /// The chats `ids` with what works for them, and nothing else.
    pub(super) fn few(&self, ids: &[&str]) -> El {
        let mut rows = Rows::new();
        for id in ids {
            self.put(self.world.chat(id), &mut rows);
        }
        self.listed(rows.done(0.))
    }

    /// The rows by themselves, without the sidebar around them.
    fn listed(&self, rows: El) -> El {
        el("div.side.s-list").child(el("div.scroll").child(rows))
    }

    pub(super) fn list(&self) -> El {
        self.listed(self.chats())
    }

    fn chats(&self) -> El {
        let sizes = Sizes::of(self.own);
        let mut rows = Rows::new();
        let group = |rows: &mut Rows, head: El| {
            rows.gap(sizes.gap(Gap::Groups));
            rows.put(self.titled(Shape::Heading, head));
        };
        let world = self.world;
        let pinned = world.chat(PINNED);
        group(&mut rows, heading(Some("pin"), "Pinned", "".into(), true));
        rows.put(self.row(pinned, true));
        let others = || world.chats.iter().filter(|own| own.id != PINNED);
        match self.own.side.group {
            Group::Project => {
                for project in &PROJECTS {
                    let head = heading(Some(project.icon), project.name, project.on.into(), true);
                    group(&mut rows, head);
                    if DRAFT.0 == project.name {
                        rows.put(self.draft());
                    }
                    let own = others().filter(|own| project_of(own).name == project.name);
                    own.for_each(|own| self.put(own, &mut rows));
                }
            }
            Group::None => {
                group(
                    &mut rows,
                    heading(Some("message-circle"), "Chats", "".into(), true),
                );
                rows.put(self.draft());
                self.latest(others())
                    .for_each(|own| self.put(own, &mut rows));
            }
            Group::State => {
                for does in Standing::ALL {
                    let (glyph, name) = crate::sidebar::doing(does);
                    let own = others().filter(|own| own.state.map(Standing::of) == does);
                    let own: Vec<&Chat> = self.latest(own).collect();
                    if own.is_empty() && does.is_some() {
                        continue;
                    }
                    group(&mut rows, heading(Some(glyph), name, "".into(), true));
                    if does.is_none() {
                        rows.put(self.draft());
                    }
                    own.into_iter().for_each(|own| self.put(own, &mut rows));
                }
            }
        }
        rows.done(sizes.gap(Gap::End))
    }

    /// Those last used first, as a list that names no project has them.
    fn latest<'c>(&self, chats: impl Iterator<Item = &'c Chat>) -> impl Iterator<Item = &'c Chat> {
        let mut chats: Vec<&Chat> = chats.collect();
        chats.sort_by_key(|own| match own.works() {
            true => 0,
            false => own.since,
        });
        chats.into_iter()
    }

    /// The chats of History.
    fn history(&self) -> El {
        let sizes = Sizes::of(self.own);
        let past = self.own.side.past;
        let mut rows = Rows::new();
        let row = |chat: &(&'static str, &'static str, Model, &'static str), apart: bool| {
            let (title, project, model, account) = *chat;
            let project = PROJECTS.iter().find(|own| own.name == project);
            let project = project.unwrap_or(&PROJECTS[5]);
            let label = |project: &Project| {
                el("span.end").child(
                    el("small.project")
                        .child(icon(project.icon, 14.))
                        .child(el("span").child(project.name)),
                )
            };
            let two = self.own.row.lines == 2;
            let under = two.then(|| el("small").child(project.name));
            let mark = self.own.row.print;
            let mark = mark.then(|| self.row_print(model, 17., account));
            let name = el("span.name")
                .child(el("span").child(title))
                .children(under);
            let face = el("button").children(mark).child(name);
            Line {
                high: sizes.high(Shape::Chat),
                own: el("div.row")
                    .class_if(two, "two")
                    .child(face.children((apart && !two).then(|| label(project)))),
                lights: None,
            }
        };
        let folder = |project: &Project, count: Option<usize>| {
            let note = count
                .map(|count| count.to_string())
                .unwrap_or(project.on.into());
            heading(Some(project.icon), project.name, note.into(), true)
        };
        let is_of = |project: &Project, name: &str| match name {
            "" => project.name == PROJECTS[5].name,
            name => project.name == name,
        };
        if past == Past::Folders {
            for project in &PROJECTS {
                let all = PAST.iter().flat_map(|session| session.chats);
                let own: Vec<_> = all.filter(|chat| is_of(project, chat.1)).collect();
                rows.gap(sizes.gap(Gap::Groups));
                rows.put(self.titled(Shape::Heading, folder(project, Some(own.len()))));
                own.into_iter().for_each(|chat| rows.put(row(chat, false)));
            }
            return rows.done(sizes.gap(Gap::End));
        }
        for (at, session) in PAST.iter().enumerate() {
            let open = !session.chats.is_empty();
            let head = heading(None, session.began, session.count.to_string().into(), open);
            let head = match at {
                0 => head.class("by-day"),
                _ => head
                    .class("by-day")
                    .style("box-shadow:0 -1px 0 var(--line)"),
            };
            rows.gap(sizes.gap(Gap::Sessions));
            rows.put(self.titled(Shape::Session, head));
            if past == Past::Sessions {
                session
                    .chats
                    .iter()
                    .for_each(|chat| rows.put(row(chat, true)));
                continue;
            }
            for project in &PROJECTS {
                let own = session.chats.iter().filter(|chat| is_of(project, chat.1));
                let own: Vec<_> = own.collect();
                if own.is_empty() {
                    continue;
                }
                rows.gap(sizes.gap(Gap::InSession));
                rows.put(self.titled(Shape::Heading, folder(project, None)));
                own.into_iter().for_each(|chat| rows.put(row(chat, false)));
            }
        }
        rows.done(sizes.gap(Gap::End))
    }

    /// The prints alone, one below another.
    fn rail(&self) -> El {
        let pegs = self.world.chats.iter().map(|chat| {
            let light = chat.light(self.own.row.plan).draw();
            el("button.peg")
                .class_if(chat.id == OPEN && self.opens, "on")
                .child(self.print(chat.model, 22., chat.account))
                .children(light)
        });
        el("aside.side.rail")
            .child(el("button.logo").child(brand(18.)))
            .child(ib("search", "Search or run"))
            .child(ib("plus", "New chat"))
            .child(self.part(el("div.scroll").child(el("div.rows").children(pegs)), "row"))
            .child(ib("rotate-ccw-clock", "History"))
            .child(ib("settings", "Settings"))
    }

    fn atop(&self) -> El {
        let top = el("div.side-top").child(el("button.logo").child(brand(18.)));
        let top = match self.own.side.find {
            Find::Field => top.child(
                el("button.find")
                    .child(icon("search", 15.))
                    .child(el("span").child("Search or run"))
                    .child(el("kbd").child(self.search.clone())),
            ),
            Find::Icon => {
                let mark = el("span.wordmark").child(el("b").child("agent"));
                top.child(mark.child("studio"))
                    .child(ib("search", "Search or run"))
            }
        };
        top.child(ib("plus", "New chat"))
    }

    /// The line of Now, with a light for each chat that does something.
    fn fleet(&self) -> El {
        let mut lit: Vec<(usize, &str)> = Vec::new();
        for chat in &self.world.chats {
            lit.extend(chat.state.map(|state| match state {
                State::Asks | State::CutOff | State::Hangs => (0, "needs"),
                State::Failed => (1, "needs bad"),
                State::Works => (2, "work"),
                State::Waits(_) => (3, "wait"),
                State::Done => (4, "done"),
            }));
        }
        lit.sort_by_key(|own| own.0);
        // One more is a workflow's, which waits for an answer too.
        let needs = 1 + lit.iter().filter(|own| own.0 < 2).count();
        let lamps = [(0, "needs")].into_iter().chain(lit);
        let lamps = lamps.map(|(_, class)| {
            let lamp = el("i.lamp");
            class.split(' ').fold(lamp, El::class)
        });
        el("button.fleet")
            .class_if(!self.opens, "on")
            .child(icon("inbox", 16.))
            .child(el("span").child("Now"))
            .child(el("span.lights").children(lamps))
            .child(el("b.need").child(needs.to_string()))
    }

    fn lists(&self, shown: List) -> El {
        let lists = self.own.lists.iter().map(|list| {
            let (name, glyph) = list_of(*list);
            el("button")
                .role("tab")
                .selected(*list == shown)
                .child(el("span").child(name))
                .child(icon(glyph, 15.))
        });
        el("div.lists").children(lists)
    }

    /// The whole sidebar on one of its lists, or its prints alone.
    pub(super) fn sidebar(&self, list: List) -> El {
        if self.own.side.kind == SideKind::Rail {
            return el("div.side-box").child(self.rail());
        }
        let rows = match list {
            List::History => self.history(),
            _ => self.chats(),
        };
        let own = el("aside.side")
            .style("width:var(--side-w)")
            .child(self.atop())
            .children(self.own.side.lights.then(|| self.fleet()))
            .child(self.lists(list))
            .child(self.part(el("div.scroll").child(rows), "row"))
            .child(self.part(self.foot(), "footer"));
        el("div.side-box").child(own)
    }
}

/// The lights beside a row, in a row of their own that has nothing else.
fn lit(stands: &Stands, sub: bool, high: f32, of: &Of) -> Option<El> {
    let way = &of.own.row.way;
    let lights = stands.lights(way);
    if lights.is_empty() {
        return None;
    }
    let row = el("div.row.alight").class_if(sub, "sub");
    let row = row.style(format!("height:{high}px"));
    Some(stands.row(row, way).children(lights))
}
