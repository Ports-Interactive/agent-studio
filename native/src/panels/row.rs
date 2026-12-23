//! The chat's card with what is docked beside it. How wide each is follows from the room the two have,
//! which is known only once they are laid out, so both are made then; without that room a panel lies
//! over the chat as a drawer.
use super::{
    SidePanels, artifact, file,
    frame::{Named, Room, border, docked},
    page,
    side_panels::Viewer,
    sides::{Artifact, Mode, Subagent, docks},
    subagent::{self, Conversation},
};
use crate::{
    look::HasLook,
    ui::{PanelWidth, SheetAt, divider, sheet},
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Context, Div, Element, ElementId, Entity, FocusHandle,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels,
    SharedString, Style, Styled, Window, div, px, relative, size,
};

/// The gap between a chat and the panel beside it, which resizes the panel.
const GAP: Pixels = px(12.);

type OnClose = Box<dyn Fn(&mut Window, &mut App)>;

/// What stands beside the chat the window shows, or lies over it.
pub struct Panels {
    artifact: Entity<PanelWidth>,
    subagent: Entity<PanelWidth>,
    /// The docked panel's place for the keyboard, and what had that before the reader came into it.
    focus: FocusHandle,
    before: Option<FocusHandle>,
    /// The chat a panel was docked beside in the last frame.
    docked: Option<SharedString>,
}

impl Panels {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        SidePanels::of(cx);
        Self {
            artifact: PanelWidth::new("agent-studio.artifact-panel-width", cx),
            subagent: PanelWidth::new("agent-studio.subagent-panel-width", cx),
            focus: cx.focus_handle(),
            before: None,
            docked: None,
        }
    }

    /// Whether something else fills the chat's place, as a comparison's runs or a workflow's graph
    /// do: what a reply opens by itself waits meanwhile.
    pub fn fill(&mut self, filled: bool, cx: &mut Context<Self>) {
        let sides = SidePanels::of(cx);
        if sides.read(cx).filled != filled {
            sides.update(cx, |sides, cx| {
                sides.filled = filled;
                cx.notify();
            });
        }
    }

    /// Notes what has the keyboard while that is not in the docked panel.
    fn note_keyboard(&mut self, window: &Window, cx: &App) {
        if !self.focus.contains_focused(window, cx) {
            self.before = window.focused(cx);
        }
    }

    /// Notes that `chat` shows, with a panel `docked` beside it or without one. Where that closed
    /// under the keyboard, whatever closed it, what had the keyboard before the reader came into the
    /// panel has it again.
    fn follow_dock(
        &mut self,
        chat: &SharedString,
        docked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was = std::mem::replace(&mut self.docked, docked.then(|| chat.clone()));
        if docked || was.as_ref() != Some(chat) || !self.focus.contains_focused(window, cx) {
            return;
        }
        if let Some(before) = self.before.take() {
            window.defer(cx, move |window, cx| before.focus(window, cx));
        }
    }
}

/// `card`, the chat's own, with what is docked beside it, over all the room there is, and what lies
/// over the window instead.
pub fn beside(
    panels: &Entity<Panels>,
    card: impl IntoElement,
    _: &mut Window,
    _: &mut App,
) -> AnyElement {
    Row {
        panels: panels.clone(),
        card: Some(card.into_any_element()),
        row: None,
    }
    .into_any_element()
}

struct Row {
    panels: Entity<Panels>,
    card: Option<AnyElement>,
    /// The card with what is beside it and what lies over the window, once they are laid out.
    row: Option<AnyElement>,
}

/// Draws what a panel holds in the room it has, unless that is gone.
type Draws = Box<dyn FnOnce(Room, &mut Window, &mut App) -> Option<AnyElement>>;

/// A panel as it is about to be drawn.
struct Panel {
    named: Named,
    /// Its width is kept by this.
    width: Entity<PanelWidth>,
    /// What the divider says it resizes.
    label: &'static str,
    mode: Mode,
    takes_keyboard: bool,
    close: FocusHandle,
    on_close: OnClose,
    draw: Draws,
}

impl Panel {
    fn of_artifact(
        shown: Artifact<Viewer>,
        chat: &SharedString,
        panels: &Panels,
        cx: &App,
    ) -> Self {
        let key = format!("{chat}/{}", shown.id).into();
        let (id, title, close) = match &shown.what {
            Viewer::Artifact(viewer) => {
                let viewer = viewer.read(cx);
                (artifact::ID, viewer.title().clone(), viewer.close.clone())
            }
            Viewer::Page(viewer) => {
                let viewer = viewer.read(cx);
                (page::ID, viewer.page.title.clone(), viewer.close.clone())
            }
            Viewer::File(viewer) => {
                let viewer = viewer.read(cx);
                (file::ID, viewer.title.clone(), viewer.close.clone())
            }
        };
        let chat = chat.clone();
        Self {
            named: Named { id, key, title },
            width: panels.artifact.clone(),
            label: "Resize artifact panel",
            mode: shown.mode,
            takes_keyboard: shown.focus,
            close,
            on_close: Box::new(move |_, cx| artifact::close(&chat, cx)),
            draw: Box::new(move |room, window, cx| {
                Some(match &shown.what {
                    Viewer::Artifact(viewer) => artifact::draw(viewer, room, window, cx),
                    Viewer::Page(viewer) => page::draw(viewer, room, window, cx),
                    Viewer::File(viewer) => file::draw(viewer, room, cx),
                })
            }),
        }
    }

    fn of_subagent(
        shown: Subagent<Entity<Conversation>>,
        chat: &SharedString,
        panels: &Panels,
        cx: &App,
    ) -> Self {
        let conversation = shown.what;
        let own = conversation.read(cx);
        // One conversation after another in the same panel does not come in anew.
        let key = format!("{chat}/subagent").into();
        let title = own.name(cx);
        let close = own.close.clone();
        let chat = chat.clone();
        Self {
            named: Named {
                id: subagent::ID,
                key,
                title,
            },
            width: panels.subagent.clone(),
            label: "Resize sub-agent panel",
            mode: Mode::Panel,
            takes_keyboard: shown.focus,
            close,
            on_close: Box::new(move |_, cx| subagent::close(&chat, cx)),
            draw: Box::new(move |room, window, cx| subagent::draw(&conversation, room, window, cx)),
        }
    }

    /// It over the window, which has the keyboard while it is there.
    fn over(self, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let look = cx.look();
        let view = window.viewport_size();
        let edge = border(window);
        // A drawer has a border at its left alone, and no corners.
        let (at, whole, edges, radius) = match self.mode {
            Mode::Large => {
                let whole = px(1100.).min(view.width - px(32.));
                (SheetAt::Middle, whole, edge * 2., look.radius_2xl - edge)
            }
            Mode::Panel => (SheetAt::Right, px(620.).min(view.width), edge, px(0.)),
        };
        let room = Room {
            mode: self.mode,
            docked: false,
            width: whole - edges,
            radius: radius.max(px(0.)),
        };
        let content = (self.draw)(room, window, cx)?;
        let panel = sheet(self.named.id, self.named.title, at, self.on_close);
        Some(panel.first(&self.close).child(content).into_any_element())
    }
}

/// `element` from `left` on, `width` wide and as high as the row.
fn placed(element: AnyElement, left: Pixels, width: Pixels) -> Div {
    let place = div().absolute().top_0().h_full().left(left).w(width);
    place.child(element)
}

impl Row {
    /// The panel beside the card, and how wide it is.
    fn dock(
        &self,
        panel: Panel,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Pixels, AnyElement, AnyElement)> {
        let look = cx.look();
        let room = bounds.size.width;
        let within = f64::from((room - GAP).as_f32());
        let width = px(panel.width.read(cx).within(within) as f32);
        let within = Room {
            mode: panel.mode,
            docked: true,
            width: width - border(window) * 2.,
            radius: (look.radius_xl - border(window)).max(px(0.)),
        };
        let content = (panel.draw)(within, window, cx)?;
        let focus = self.panels.update(cx, |panels, cx| {
            panels.note_keyboard(window, cx);
            panels.focus.clone()
        });
        if panel.takes_keyboard {
            let first = panel.close.clone();
            window.defer(cx, move |window, cx| {
                first.focus(window, cx);
                SidePanels::of(cx).update(cx, |sides, _| sides.took_keyboard());
            });
        }
        let id = SharedString::from(format!("{}/divider", panel.named.id));
        let divider = divider(id, panel.label, &panel.width, room - GAP).into_any_element();
        let panel = docked(panel.named, &focus, panel.on_close, content, window, cx);
        Some((width, divider, panel))
    }
}

impl Element for Row {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("chat-and-panel".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            flex_grow: 1.,
            flex_shrink: 1.,
            flex_basis: relative(0.).into(),
            ..Style::default()
        };
        style.min_size = size(px(0.).into(), px(0.).into());
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (view, room) = (window.viewport_size().width, bounds.size.width);
        let sides = SidePanels::of(cx);
        sides.update(cx, |sides, _| sides.lay_out(view, room));
        let (artifact, subagent) = sides.read(cx).shown(cx);
        let chat = sides.read(cx).chat().cloned().unwrap_or_default();
        let panels = self.panels.read(cx);
        let artifact = artifact.map(|shown| Panel::of_artifact(shown, &chat, panels, cx));
        let subagent = subagent.map(|shown| Panel::of_subagent(shown, &chat, panels, cx));
        let docks = docks(view, room);
        let mut beside = None;
        let mut over = Vec::new();
        for panel in [subagent, artifact].into_iter().flatten() {
            if docks && panel.mode == Mode::Panel {
                beside = self.dock(panel, bounds, window, cx);
            } else {
                over.extend(panel.over(window, cx));
            }
        }
        // One that turned into a drawer has the keyboard still.
        let stands = beside.is_some() || !over.is_empty();
        self.panels.update(cx, |panels, cx| {
            panels.follow_dock(&chat, stands, window, cx);
        });
        let taken = beside.as_ref().map_or(px(0.), |(width, ..)| *width + GAP);
        let card = self.card.take();
        let row = div()
            .relative()
            .w(room)
            .h(bounds.size.height)
            .children(card.map(|card| placed(card, px(0.), room - taken)));
        let row = match beside {
            Some((width, divider, panel)) => row
                .child(placed(divider, room - taken, GAP))
                .child(placed(panel, room - width, width)),
            None => row,
        };
        let mut row = row.children(over).into_any_element();
        let within = bounds.size.map(AvailableSpace::Definite);
        row.prepaint_as_root(bounds.origin, within, window, cx);
        self.row = Some(row);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(row) = &mut self.row {
            row.paint(window, cx);
        }
    }
}
