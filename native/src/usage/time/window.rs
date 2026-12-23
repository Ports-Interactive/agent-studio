//! TimeReportDialog.svelte: where the time of a chat went, or of one of its replies, over the window.
//! It is read a while at a time, so that a chat of thousands of calls holds nothing up.
use super::{
    makeup::makeup_bar, parts, reading::Reader, report::Report, rows::Widths, timeline::timeline,
    words,
};
use crate::{
    look::{HasLook, Tokens},
    model::{Chat, HasModel, Place},
    ui::{
        Button, Hinted, TabStyle, TextStyles, fit_grid, flow, icon, made_of, measured,
        quiet_button, report, report_room, report_slides, spoken, tabs,
    },
    usage::{
        figures::{Figures, middling},
        words::{counted, reply_time},
    },
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, ElementId, Entity, FocusHandle,
    IntoElement, ParentElement, Pixels, Render, ScrollHandle, SharedString, Styled, Task, Window,
    div, px,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

/// What the window goes by among what lies over the app's.
const NAME: &str = "time-report";
/// How wide and how high it is at most.
const MOST: [f32; 2] = [940., 980.];
/// How long it reads at once, and what it leaves the window between.
const WHILE: Duration = Duration::from_millis(3);
const PAUSE: Duration = Duration::from_millis(1);
/// How long its button says the report was copied.
const SAID: Duration = Duration::from_millis(1500);
/// How many rows of each list a copy has.
const COPIED_ROWS: usize = 20;

pub struct TimeWindow {
    chat: Entity<Chat>,
    /// The reply it is about, or the whole chat.
    scope: Option<SharedString>,
    whole: Option<Rc<Report>>,
    one: Option<(SharedString, Rc<Report>)>,
    /// What it has yet to read, the first of it under way, and how many messages the chat had then.
    left: VecDeque<(Option<SharedString>, Reader)>,
    count: usize,
    reads: Task<()>,
    /// Its steps are the stretches between the notes, rather than the plan's.
    pub(super) by_notes: bool,
    /// The lists that show all they have.
    all: HashSet<SharedString>,
    /// The notes of a report from the longest stretch to the shortest.
    pub(super) notes: Option<(Rc<Report>, Rc<[usize]>)>,
    pub(super) widths: HashMap<&'static str, Measured>,
    copied: bool,
    forgets: Task<()>,
    close: FocusHandle,
    scroll: ScrollHandle,
}

/// The widths of a list's numbers, and what they were measured for.
pub(super) struct Measured {
    pub report: Rc<Report>,
    pub look: Rc<Tokens>,
    pub shown: usize,
    pub widths: Widths,
}

/// Opens the report of the chat `chat`, at one of its replies where that is named.
pub fn open(chat: &str, reply: Option<&SharedString>, cx: &mut App) {
    let model = cx.model().clone();
    let held = model
        .workspace
        .update(cx, |workspace, cx| workspace.hold(chat, cx));
    let Some(chat) = held else {
        return;
    };
    let view = cx.new(|cx| TimeWindow::new(chat, reply.cloned(), cx));
    model.nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
}

impl TimeWindow {
    pub fn new(chat: Entity<Chat>, scope: Option<SharedString>, cx: &mut Context<Self>) -> Self {
        // Only a message more or less changes what it tells.
        cx.observe(&chat, |this, chat, cx| {
            if chat.read(cx).messages.len() != this.count {
                this.read(cx);
            }
        })
        .detach();
        let nav = cx.model().nav.clone();
        let place: Place = nav.read(cx).place().clone();
        cx.observe(&nav, move |_, nav, cx| {
            if *nav.read(cx).place() != place {
                close(cx);
            }
        })
        .detach();
        let mut this = Self {
            chat,
            scope,
            whole: None,
            one: None,
            left: VecDeque::new(),
            count: 0,
            reads: Task::ready(()),
            by_notes: false,
            all: HashSet::new(),
            notes: None,
            widths: HashMap::new(),
            copied: false,
            forgets: Task::ready(()),
            close: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        };
        this.read(cx);
        this
    }

    fn reader(&self, scope: Option<SharedString>, cx: &App) -> (Option<SharedString>, Reader) {
        let chat = self.chat.read(cx);
        let folder = chat
            .location
            .as_ref()
            .map(|location| location.path.as_ref());
        (scope.clone(), Reader::new(folder, scope))
    }

    /// Reads the chat, from its beginning.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.count = self.chat.read(cx).messages.len();
        // The one reply first: it is what shows.
        let one = self.scope.clone().map(|scope| self.reader(Some(scope), cx));
        self.left = one.into_iter().chain([self.reader(None, cx)]).collect();
        self.go_on(cx);
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        if !self.read_a_while(cx) {
            return;
        }
        self.reads = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PAUSE).await;
                match this.update(cx, |this, cx| this.read_a_while(cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        });
    }

    /// Answers whether there is more to read.
    fn read_a_while(&mut self, cx: &mut Context<Self>) -> bool {
        let began = Instant::now();
        while let Some((_, reader)) = self.left.front_mut() {
            let rest = WHILE.saturating_sub(began.elapsed());
            if !reader.read(&self.chat.read(cx).messages, rest) {
                return true;
            }
            let Some((scope, reader)) = self.left.pop_front() else {
                break;
            };
            let report = Rc::new(reader.done());
            match scope {
                Some(reply) => self.one = Some((reply, report)),
                None => self.whole = Some(report),
            }
            cx.notify();
        }
        false
    }

    /// Goes to a reply, or to the whole chat.
    pub(super) fn choose(&mut self, scope: Option<SharedString>, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        let known = self.one.as_ref().map(|(reply, _)| reply);
        if self.scope.is_some() && self.scope.as_ref() != known {
            self.left.retain(|(of, _)| of.is_none());
            let reader = self.reader(self.scope.clone(), cx);
            self.left.push_front(reader);
            self.go_on(cx);
        }
        cx.notify();
    }

    /// Which of the chat's replies with a time it is about.
    fn position(&self) -> Option<usize> {
        let (whole, scope) = (self.whole.as_ref()?, self.scope.as_ref()?);
        whole.list.iter().position(|reply| reply.id == *scope)
    }

    /// Whether it is about the whole chat, as it is for a reply that recorded no time.
    pub(super) fn is_whole(&self) -> bool {
        self.scope.is_none() || (self.whole.is_some() && self.position().is_none())
    }

    /// How many of the chat's replies recorded a time.
    pub(super) fn replies(&self) -> usize {
        self.whole.as_ref().map_or(0, |whole| whole.list.len())
    }

    /// The report that shows, or none while it is read.
    fn shown(&self) -> Option<Rc<Report>> {
        if self.is_whole() {
            return self.whole.clone();
        }
        let one = self.one.as_ref();
        let (_, report) = one.filter(|(reply, _)| Some(reply) == self.scope.as_ref())?;
        Some(report.clone())
    }

    /// The id of what is called `name` in what shows now: another scope's is made anew.
    pub(super) fn of_scope(&self, name: &str) -> SharedString {
        let scope = self.scope.as_deref().unwrap_or("chat");
        format!("{NAME}/{scope}/{name}").into()
    }

    /// How many of a list's `count` show, the first `few` or all of them, and the button under it
    /// that changes it.
    pub(super) fn listed(
        &self,
        name: &'static str,
        [count, few]: [usize; 2],
        cx: &mut Context<Self>,
    ) -> (usize, Option<AnyElement>) {
        let key = self.of_scope(name);
        let whole = self.all.contains(&key);
        if count <= few {
            return (count, None);
        }
        let label = match whole {
            true => "Show fewer".into(),
            false => format!("Show all {count}"),
        };
        let button = quiet_button(SharedString::from(format!("{key}/more")), label)
            .small()
            .expanded(whole)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.all.remove(&key) {
                    this.all.insert(key.clone());
                }
                cx.notify();
            }));
        let button = measured(format!("more/{name}"), button);
        let row = div().flex().mt(px(10.)).child(button).into_any_element();
        (if whole { count } else { few }, Some(row))
    }

    fn copy(&mut self, report: &Report, cx: &mut Context<Self>) {
        let scope = if self.is_whole() {
            "Whole chat"
        } else {
            "This response"
        };
        let title = self.chat.read(cx).title.clone();
        let text = words::markdown(report, &title, scope, COPIED_ROWS);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        self.forgets = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAID).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        });
        cx.notify();
    }

    fn copy_button(&self, shown: Option<&Rc<Report>>, cx: &mut Context<Self>) -> AnyElement {
        let (sign, label) = match self.copied {
            true => ("check", "Copied"),
            false => ("copy", "Copy report"),
        };
        let told = shown.filter(|report| report.has_details()).cloned();
        let button = quiet_button("copy-time-report", label)
            .leading(icon(sign, 13.))
            .disabled(told.is_none())
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(report) = &told {
                    this.copy(report, cx);
                }
            }));
        measured("copy", button).into_any_element()
    }

    /// Whole chat or one response, and which one.
    fn scope_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = cx.look();
        let whole = self.is_whole();
        let choices = vec![
            ("chat".into(), "Whole chat".into()),
            ("reply".into(), "One response".into()),
        ];
        let own = cx.weak_entity();
        let scopes = tabs(
            "time-scope",
            "Time report scope",
            choices,
            if whole { "chat" } else { "reply" },
        )
        .style(TabStyle::Tray)
        .off((self.replies() == 0 && whole).then_some("reply"))
        .on_change(move |scope, _, cx| {
            let reply = scope.as_ref() == "reply";
            let _ = own.update(cx, |this, cx| {
                let last = this.whole.as_ref().and_then(|whole| whole.list.last());
                let last = last.map(|reply| reply.id.clone());
                match reply {
                    // Again on the tab that shows goes to the last one, as the first press does.
                    true => this.choose(last, cx),
                    false => this.choose(None, cx),
                }
            });
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(14.))
            .gap_y(px(8.))
            .child(measured("scopes", scopes))
            .children((!whole).then(|| self.stepper(&look, cx)))
            .into_any_element()
    }

    fn stepper(&self, look: &Rc<Tokens>, cx: &mut Context<Self>) -> AnyElement {
        let at = self.position();
        let count = self.replies();
        let step = |id: &'static str, name: &'static str, sign: &'static str, to: Option<usize>| {
            let button = Button::icon(id, icon(sign, 16.), name)
                .disabled(to.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let list = this.whole.as_ref().map(|whole| &whole.list);
                    let next = list.zip(to).and_then(|(list, to)| list.get(to));
                    if let Some(next) = next.map(|reply| reply.id.clone()) {
                        this.choose(Some(next), cx);
                    }
                }));
            measured(id, button)
        };
        let before = at.and_then(|at| at.checked_sub(1));
        let after = at.map(|at| at + 1).filter(|at| *at < count);
        let label = at.zip(self.whole.as_ref()).map(|(at, whole)| {
            let label = whole.list[at].label.clone();
            let place = format!("{} of {count}", at + 1);
            spoken("reply-name", format!("{place} {label}"))
                .hint(label.clone())
                .child(
                    flow(look.text_sm, look.text, look)
                        .one_line()
                        .said(place, 400., look.text_muted)
                        .words(format!(" {label}")),
                )
        });
        div()
            .flex()
            .flex_1()
            .flex_basis(look.text_px(240.))
            .items_center()
            .gap(px(4.))
            .min_w(px(0.))
            .child(step("earlier", "Earlier response", "chevron-left", before))
            .child(div().flex_1().min_w(px(0.)).children(label))
            .child(step("later", "Later response", "chevron-right", after))
            .into_any_element()
    }

    /// How long it took in all, and who spent that.
    fn hero(&self, report: &Rc<Report>, window: &Window, cx: &App) -> AnyElement {
        let look = cx.look();
        let whole = self.is_whole();
        let mut about = Vec::new();
        if whole {
            about.push(counted(report.replies, "reply", "replies"));
        }
        if report.requests > 0 {
            about.push(words::requests(report));
        }
        if whole && report.missing > 0 {
            about.push(format!("{} without time", report.missing));
        }
        let (time, about) = (reply_time(report.ms), about.join(" · "));
        let below =
            middling(look.text_3xl, look.leading_tight, &look) - look.baseline(look.text_sm);
        let total = spoken("total", format!("{time} {about}"))
            .flex()
            .flex_wrap()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .child(
                div()
                    .text_size(look.text_3xl)
                    .leading(look.leading_tight)
                    .weight(600.)
                    .figures_spaced(look.tracking_tighter, &look)
                    .text_color(look.text)
                    .child(time),
            )
            .child(div().mt(below).text_color(look.text_muted).child(about));
        let hero = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(measured("total", total));
        if report.families.is_empty() {
            let of = if whole { "chat" } else { "response" };
            let says = format!("Not recorded for this {of}.");
            let none = spoken("none", says.clone())
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child(says);
            return hero.child(none).into_any_element();
        }
        let families = report
            .families
            .iter()
            .map(|share| parts::family(*share, cx));
        let families: Vec<AnyElement> = families.collect();
        let room = report_room(MOST[0], &self.scroll, window, cx);
        let grid = fit_grid("families", look.text_px(150.), [px(8.), px(8.)], room);
        hero.child(makeup_bar(self.of_scope("makeup"), report.families.clone(), 1.).tall())
            .child(measured("families", grid.children(families)))
            .into_any_element()
    }
}

impl Render for TimeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let shown = self.shown();
        let dialog = report(NAME, "Time report", &self.close, &self.scroll)
            .at_most(MOST[0], MOST[1])
            .eyebrow(self.chat.read(cx).title.clone())
            .action(self.copy_button(shown.as_ref(), cx))
            .with_title(self.scope_bar(cx))
            .on_close(|_, cx| close(cx));
        let Some(shown) = shown else {
            let reading = spoken("reading", "Reading…")
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child("Reading…");
            return dialog.child(reading);
        };
        let room = report_room(MOST[0], &self.scroll, window, cx);
        let mut all: Vec<_> = self.all.iter().collect();
        all.sort_unstable();
        let of = made_of((
            Rc::as_ptr(&shown).addr(),
            self.whole.as_ref().map(|whole| Rc::as_ptr(whole).addr()),
            (&self.scope, self.by_notes),
            all,
        ));
        let mut children = Vec::new();
        for name in SECTIONS {
            if !self.has(name, &shown) {
                continue;
            }
            // Each fades in as its scope shows.
            let id = ElementId::from(self.of_scope(name));
            let shown = shown.clone();
            let draw = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.section(name, &shown, room, window, cx)
            };
            let of = (of, self.is_long(name));
            children.push(report_slides(id, room, of, draw, window, cx));
        }
        dialog.children(children)
    }
}

/// What the window tells, one under another.
const SECTIONS: [&str; 8] = [
    "total", "timeline", "replies", "steps", "agents", "kinds", "commands", "calls",
];

impl TimeWindow {
    /// Whether there is anything of a section to show.
    fn has(&self, name: &str, report: &Report) -> bool {
        match name {
            "timeline" => report.timeline.is_some(),
            "replies" => self.is_whole() && report.list.len() > 1,
            "steps" => !report.steps.is_empty() || !report.notes.is_empty(),
            "agents" => !report.agents.is_empty(),
            "kinds" => !report.parts.is_empty(),
            "commands" => !report.commands.is_empty(),
            "calls" => !report.ran.is_empty() || !report.written.is_empty(),
            _ => true,
        }
    }

    /// Whether a section shows all of a long list, of which it makes only the rows in sight: it cannot
    /// be moved as it was drawn.
    fn is_long(&self, name: &str) -> bool {
        let lists: &[&str] = match name {
            "steps" => &["plan", "notes"],
            "calls" => &["ran", "written"],
            "replies" => &["replies"],
            "agents" => &["agents"],
            "commands" => &["commands"],
            _ => &[],
        };
        let mut lists = lists.iter();
        lists.any(|list| self.all.contains(&self.of_scope(list)))
    }

    fn section(
        &mut self,
        name: &'static str,
        shown: &Rc<Report>,
        room: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let section = match name {
            "timeline" => {
                let line = timeline(self.of_scope("ribbon"), shown.clone());
                let card = parts::card("chart-no-axes-gantt", "Timeline", cx);
                Some(card.child(line).into_any_element())
            }
            "replies" => self.responses(shown, window, cx),
            "steps" => self.steps(shown, window, cx),
            "agents" => self.agents(shown, window, cx),
            "kinds" => self.kinds(shown, window, cx),
            "commands" => self.commands(shown, window, cx),
            "calls" => self.calls(shown, room, window, cx),
            _ => Some(self.hero(shown, window, cx)),
        };
        let section = section.unwrap_or_else(|| div().into_any_element());
        measured(format!("part/{name}"), section).into_any_element()
    }
}
