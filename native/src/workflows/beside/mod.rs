//! What stands beside a workflow's graph (steps.js of the design's page): how a step is set up, made of
//! a few parts used by every kind, with what came of it and where it leads; the workflow as a whole; its
//! runs and what one of them did; and the chat that makes it.
mod engine;
mod kinds;
mod last;
mod notes;
mod parts;
mod runs;
mod say;
mod starts;
mod step;
mod times;
mod waiting;
mod whole;

pub use times::{next_says, next_times};

pub use last::can_try;
pub use runs::{bars, now, word_of};
pub use say::finder;
pub use whole::driver as driver_fields;

use super::{
    flows::{Following, Tab},
    going,
    graph::{family, values},
    page::{Editor, menus},
    replies::{fetch, replies},
    steps::{kind, step_icon},
};
use crate::{
    frame,
    kit::{self, Child, El, el, grip, ib, icon, scrolled_by, tabs_within},
    look,
    model::HasModel,
};
use agent_studio_core::workflows::model::{Definition, StartConfig, config};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, InteractiveElement as _,
    IntoElement as _, Pixels, ScrollHandle, SharedString, Subscription, Window, px,
};
use std::collections::HashSet;
use step::Step;

/// The room at each side of what the panel holds.
const SIDES: f32 = 16.;

pub struct Side {
    /// The workflow, or the run that has none.
    id: SharedString,
    editor: Option<Entity<Editor>>,
    /// The run that shows, and the card chosen on its graph.
    run: Option<SharedString>,
    selected: Option<SharedString>,
    /// What one opened: More, a secret, an entry of what a run did, a long text.
    open: HashSet<SharedString>,
    /// The runs whose values it reads, and how far back it looks for one.
    held: Vec<(SharedString, Following)>,
    back: usize,
    /// The other workflows whose questions show.
    asked: Vec<(SharedString, Following)>,
    log: Option<runs::Log>,
    /// The entry that is to be brought into view.
    wants: Option<SharedString>,
    /// The step just added that has had the keyboard.
    began: Option<SharedString>,
    deciding: Entity<waiting::Deciding>,
    editing: Option<notes::Editing>,
    scroll: ScrollHandle,
    _hears: [Subscription; 3],
}

/// What stays of one that is let go of (`page/left.rs`): what is chosen and open, how far it is scrolled, a note that is
/// being written, and an approval that is being answered.
pub struct Kept {
    deciding: Option<Entity<waiting::Deciding>>,
    run: Option<SharedString>,
    selected: Option<SharedString>,
    open: HashSet<SharedString>,
    back: usize,
    editing: Option<notes::Editing>,
    scroll: ScrollHandle,
}

/// A question another workflow asks for: its key, its name, and what it is filled in with at first.
type Asks = Vec<(String, SharedString, SharedString)>;

fn asks_in(definition: &Definition) -> Asks {
    let named = values::inputs(&definition.graph);
    let starts = definition
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind == "start");
    let inputs = starts.flat_map(|node| config::<StartConfig>(node, "start").inputs);
    let first: Vec<(String, String)> = inputs.map(|own| (own.name, own.default)).collect();
    let named = named.into_iter().map(|(name, label)| {
        let own = first.iter().find(|(own, _)| *own == name);
        let own = own.map(|(_, first)| first.clone()).unwrap_or_default();
        (name, SharedString::from(label), SharedString::from(own))
    });
    named.collect()
}

impl Side {
    /// That of the workflow or run `id`, with what was `kept` of it.
    pub fn new(id: &SharedString, kept: Option<Kept>, cx: &mut App) -> Entity<Self> {
        let flows = cx.model().flows.clone();
        let replies = replies(cx);
        let kept = kept.unwrap_or_else(|| Kept {
            deciding: None,
            run: None,
            selected: None,
            open: HashSet::new(),
            back: 0,
            editing: None,
            scroll: ScrollHandle::new(),
        });
        let deciding = kept.deciding;
        let deciding = deciding.unwrap_or_else(|| cx.new(|_| waiting::Deciding::default()));
        cx.new(|cx| Self {
            id: id.clone(),
            editor: None,
            run: kept.run,
            selected: kept.selected,
            open: kept.open,
            held: Vec::new(),
            back: kept.back,
            asked: Vec::new(),
            log: None,
            wants: None,
            began: None,
            _hears: [
                cx.observe(&flows, |_, _, cx| cx.notify()),
                cx.observe(&replies, |_, _, cx| cx.notify()),
                cx.observe(&deciding, |_, _, cx| cx.notify()),
            ],
            deciding,
            editing: kept.editing,
            scroll: kept.scroll,
        })
    }

    /// Lets go of it, with what stays of it.
    pub fn leaves(&mut self) -> Kept {
        Kept {
            deciding: Some(self.deciding.clone()),
            run: self.run.take(),
            selected: self.selected.take(),
            open: std::mem::take(&mut self.open),
            back: self.back,
            editing: self.editing.take(),
            scroll: self.scroll.clone(),
        }
    }

    pub fn id(&self) -> &SharedString {
        &self.id
    }

    pub fn editor(&self) -> Option<&Entity<Editor>> {
        self.editor.as_ref()
    }

    /// Shows the workflow `editor` edits, or the run `run` in its place.
    pub fn show(
        &mut self,
        editor: Option<&Entity<Editor>>,
        run: Option<&SharedString>,
        cx: &mut Context<Self>,
    ) {
        if self.editor.as_ref() != editor {
            self.editor = editor.cloned();
            cx.notify();
        }
        if self.run.as_ref() != run {
            self.run = run.cloned();
            self.selected = None;
            self.log = None;
            self.editing = None;
            self.wants = None;
            cx.notify();
        }
    }

    /// The card chosen on the graph of the run that shows.
    pub fn selected(&self) -> Option<&SharedString> {
        self.selected.as_ref()
    }

    /// Chooses a card of that graph, whose newest entry opens.
    pub fn choose(&mut self, card: Option<SharedString>, cx: &mut Context<Self>) {
        self.selected = card;
        if let Some(run) = self.run.clone() {
            let _ = self.read_log(&run, cx);
        }
        if let Some(card) = self.selected.clone() {
            self.open_card(&card);
        }
        cx.notify();
    }

    pub fn is_open(&self, key: &str) -> bool {
        self.open.contains(key)
    }

    fn set_open(&mut self, key: &str, on: bool) {
        match on {
            true => _ = self.open.insert(key.to_owned().into()),
            false => _ = self.open.remove(key),
        }
    }

    pub fn open(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        self.set_open(key, on);
        cx.notify();
    }

    /// Opens an entry of what a run did, or closes it. Its card stands out on the graph.
    fn open_entry(
        &mut self,
        key: &str,
        on: bool,
        card: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.set_open(key, on);
        self.selected = card;
        cx.notify();
    }

    /// Scrolls so that what lies at `bounds`, which was asked for, can be seen.
    fn bring(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.wants = None;
        let seen = self.scroll.bounds();
        let by = if bounds.top() < seen.top() {
            seen.top() - bounds.top() + px(8.)
        } else if bounds.bottom() > seen.bottom() {
            // Its beginning stays to be seen, however long it is.
            (seen.bottom() - bounds.bottom() - px(8.)).max(seen.top() - bounds.top() + px(8.))
        } else {
            return;
        };
        let mut offset = self.scroll.offset();
        offset.y = (offset.y + by).min(px(0.));
        self.scroll.set_offset(offset);
        window.refresh();
        cx.notify();
    }

    /// What the workflow `id` asks for, once it was read.
    fn asks_of(&mut self, id: &SharedString, cx: &mut Context<Self>) -> Asks {
        if id.is_empty() {
            return Asks::new();
        }
        if !self.asked.iter().any(|(own, _)| own == id) {
            let flows = cx.model().flows.clone();
            let following = flows.update(cx, |flows, cx| flows.follow(id, cx));
            self.asked.push((id.clone(), following));
        }
        let doc = cx.model().flows.read(cx).doc(id);
        doc.and_then(|doc| doc.body.definition())
            .map(|own| asks_in(own))
            .unwrap_or_default()
    }
}

/// What the panel stands beside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stands {
    /// Beside the graph, else over it.
    pub wide: bool,
    /// Which of its tabs shows.
    pub tab: Tab,
    /// The workflow pursues a goal.
    pub dynamic: bool,
    /// It has a chat, or can have one.
    pub chat: bool,
    /// It is yet to be made, by the chat that shows.
    pub new: bool,
}

/// How wide the panel is: beside the graph as its edge was left, and over it, in a window with no room for both,
/// as the page.
pub fn panel_wide(window: &Window, cx: &App) -> f32 {
    let lay = frame::lay(window, cx);
    match frame::Fit::of(window).slim() {
        true => lay.page,
        false => lay.right,
    }
}

/// Whether over the graph it takes all of a low page. It leaves the head of that in sight, which ends with the
/// window's own buttons, for as long as it has room for what one writes in it beside that.
fn covers(window: &Window, cx: &App) -> bool {
    const HEAD: f32 = 52.;
    const LEAST: f32 = 320.;
    frame::page_high(window, cx) < HEAD + LEAST
}

/// The panel, with `chat` in it where that tab shows.
pub fn draw(
    side: &Entity<Side>,
    stands: Stands,
    chat: Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let lay = frame::lay(window, cx);
    let whole = el("aside.w-side")
        .key("workflow-side")
        .role("complementary")
        .says("Settings");
    let whole = match stands.wide {
        true => whole
            .attr("data-wide", "")
            .own("--panel-w", format!("{}px", lay.right))
            .child(edge(lay.right, lay.most_right, window, cx)),
        false => whole
            .class("over")
            .class_if(covers(window, cx), "whole")
            .occlude(),
    };
    let head = head(side, stands, window, cx);
    if let Some(chat) = chat {
        return whole
            .child(head)
            .child(el("div.w-chat-in").key("chat").child(Child::Any(chat)));
    }
    let width = px(panel_wide(window, cx) - 2. * SIDES);
    let own = side.read(cx);
    let step = own
        .editor
        .as_ref()
        .filter(|_| own.run.is_none() && !stands.dynamic);
    let step = step.and_then(|editor| editor.read(cx).selected().cloned());
    let shows = (stands.tab, stands.dynamic, own.run.clone(), step.clone());
    // Each of what it shows begins at its top.
    let key = SharedString::from(format!("{shows:?}"));
    let scroll = own.scroll.clone();
    let of = side.clone();
    let body = kit::kept(
        "flow-side",
        SharedString::from(format!("beside/{key}")),
        width,
        shows,
        move |window, cx| {
            let all = body(&of, stands, step.as_deref(), width, window, cx);
            // What its texts name of chats that nothing holds is read once it was drawn.
            window.defer(cx, |_, cx| fetch(cx));
            el("div.w-whole").children(all).into_any_element()
        },
        window,
        cx,
    );
    let own = el("div.scroll.panel-in.w-set").child(body);
    let own = scrolled_by(
        SharedString::from(format!("side/{key}")),
        &scroll,
        own,
        window,
        cx,
    );
    whole.child(head).child(own)
}

/// Its edge, which makes it wider and shuts it.
fn edge(at: f32, most: f32, window: &mut Window, cx: &mut App) -> El {
    let first = look::arranged::Arranged::default().panel.width;
    let bounds = [frame::panel_least(window, cx), most];
    grip("side panel", at, bounds, first, |width, cx| {
        look::drift(cx, |own| own.panel.width = width);
    })
    .flip(true)
    .shut(|width, cx| {
        let out = width < 190.;
        going::show_beside_wide(!out, cx);
        out
    })
    .draw(window, cx)
}

fn head(side: &Entity<Side>, stands: Stands, window: &mut Window, cx: &mut App) -> El {
    // It ends with the window's own buttons where it stands atop the page.
    let atop = stands.wide || covers(window, cx);
    let keys = atop && !frame::tabbed(window, cx);
    let whole = el("header.head").key("side-head");
    let whole = match keys {
        true => {
            let whole = frame::clear_over(whole, panel_wide(window, cx), window, cx);
            crate::ui::Drags::drags_window(whole)
        }
        false => whole,
    };
    let keys = keys.then(|| frame::window_keys(window)).flatten();
    if stands.new {
        let name = el("div.title").child(el("b.named").child("Its chat"));
        return whole.child(name).children(keys);
    }
    let own = side.read(cx);
    let id = own.id.clone();
    let editor = own.editor.clone().filter(|_| own.run.is_none());
    let step = editor
        .as_ref()
        .and_then(|editor| editor.read(cx).step().cloned());
    let step = step.filter(|_| stands.tab == Tab::Step && !stands.dynamic);
    let first: SharedString = match (&own.run, &step) {
        _ if stands.dynamic => "Goal".into(),
        (Some(_), _) => "This run".into(),
        (None, Some(node)) => kind(&node.kind).map_or("Step", |kind| kind.label).into(),
        (None, None) => "Workflow".into(),
    };
    let count = cx
        .model()
        .flows
        .read(cx)
        .runs_of(&id)
        .map_or(0, |runs| runs.len());
    let mut list = vec![(Tab::Step, first, None)];
    // A run whose workflow is gone stands alone.
    if !stands.dynamic && own.editor.is_some() {
        let count = (count > 0).then(|| SharedString::from(count.to_string()));
        list.push((Tab::Runs, "Runs".into(), count));
    }
    if stands.chat {
        list.push((Tab::Chat, "Chat".into(), None));
    }
    let list = list.into_iter().map(kit::Tab::from).collect();
    let (of, now) = (id.clone(), stands.tab);
    let show = move |tab, _: &mut Window, cx: &mut App| going::show_tab(&of, tab, cx);
    let list = tabs_within(
        "side/tabs",
        "Beside the graph",
        &now,
        list,
        show,
        window,
        cx,
    );
    let back = step.and(editor).map(|editor| {
        ib("arrow-left", "Back to the workflow")
            .key("back")
            .press(move |_, _, cx| {
                editor.update(cx, |editor, cx| editor.select(None, cx));
            })
    });
    let close = ib("x", "Close").key("side/close").press(|_, window, cx| {
        going::show_beside(false, window, cx);
    });
    whole
        .children(back.map(El::occlude))
        .child(list.occlude())
        .child(el("span.gap"))
        .child(close.occlude())
        .children(keys)
}

fn body(
    side: &Entity<Side>,
    stands: Stands,
    step: Option<&str>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let own = side.read(cx);
    let (id, run, editor) = (own.id.clone(), own.run.clone(), own.editor.clone());
    if stands.tab == Tab::Runs && !stands.dynamic {
        return runs::runs(side, width, window, cx);
    }
    if stands.dynamic {
        return whole::goal(side, run.as_ref().unwrap_or(&id), width, window, cx);
    }
    if let Some(run) = run {
        return runs::run(side, &run, width, window, cx);
    }
    let Some(editor) = editor else {
        return Vec::new();
    };
    let step = step.and_then(|step| Step::of(side, &editor, step, cx));
    side.update(cx, |side, cx| {
        side.look_for(step.as_ref().map(|step| &*step.id), cx)
    });
    let all = match step {
        Some(step) => step_tab(&step, window, cx),
        None => whole::whole(side, &editor, window, cx),
    };
    all.into_iter().map(Into::into).collect()
}

/// One step: its name, what it is set to, what came of it, and where it leads.
fn step_tab(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let node = step.node.clone();
    let (editor, id) = (step.editor.clone(), step.id.clone());
    let typed = move |typed: &SharedString, _: &mut Window, cx: &mut App| {
        let typed = typed.to_string();
        editor.update(cx, |editor, cx| {
            editor.write_step(&id, "title", |node| node.title = typed, cx);
        });
    };
    let hears = crate::workflows::form::follows::Hears {
        typed: Some(std::rc::Rc::new(typed)),
        ..Default::default()
    };
    let name = parts::text_of(
        step.field_id("title"),
        &node.title,
        "Name",
        hears,
        window,
        cx,
    );
    let focus = name.clone();
    let name = el("input.w-name")
        .key("name")
        .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
            gpui_kit::Focusable::focus_handle(&focus, cx).focus(window, cx);
        })
        .child(kit::typed(&name, "Name of the step"));
    let trying = step.side.read(cx).tries(&node.id, cx);
    let tries = can_try(&node).then(|| {
        let (side, id) = (step.side.clone(), step.id.clone());
        let own = el("button.soft.small").key("try").disabled(trying);
        let own = own.child(icon("play", 12.)).child("Try it");
        // A copy of a workflow has steps of the same ids.
        let of = step.side.read(cx).id.clone();
        kit::asks(own, format!("try/{of}/{id}"), cx, move |_, cx| {
            side.update(cx, |side, cx| side.try_step(&id, cx))
        })
    });
    let (side, own) = (step.side.clone(), step.id.clone());
    let more = ib("ellipsis", "More")
        .key("step-menu")
        .press(move |press, window, cx| {
            menus::of_step(&side, &own, kit::menu("flownode", press).ends(), window, cx);
        });
    let title = el("div.w-title")
        .key("title")
        .class(family(&node.kind).class())
        .child(el("span.w-ic").child(icon(step_icon(&node), 16.)))
        .child(name)
        .children(tries)
        .child(more);
    let mut all = vec![title];
    all.extend(issues(step, cx));
    if kind(&node.kind).is_none() {
        let says = format!("This version cannot set up “{}”.", node.kind);
        all.push(parts::plain("unknown").child(el("p.none").child(says)));
    }
    let (settings, first) = parts::first_of(|| kinds::settings_of(step, window, cx));
    all.extend(settings);
    // A step that was just added begins where one writes.
    let fresh = step.editor.read(cx).fresh() == Some(&step.id);
    if fresh && step.side.read(cx).began.as_ref() != Some(&step.id) {
        step.side
            .update(cx, |side, _| side.began = Some(step.id.clone()));
        if let Some(first) = first {
            window.defer(cx, move |window, cx| first.focus(window, cx));
        }
    }
    all.extend(last::last_time(step, cx));
    all.extend(last::goes_on(step, cx));
    all.push(last::more(step, window, cx));
    all
}

/// What is wrong with a step.
fn issues(step: &Step, cx: &App) -> Option<El> {
    let issues = step.editor.read(cx).issues().clone();
    let own = issues
        .iter()
        .filter(|issue| issue.node_id.as_deref() == Some(&*step.id));
    let own: Vec<El> = own
        .map(|issue| el("p.bad").child(issue.message.clone()))
        .collect();
    (!own.is_empty()).then(|| parts::plain("issues").children(own))
}
