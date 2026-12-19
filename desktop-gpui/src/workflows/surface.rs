//! A real GPUI graph. Edges and grid paint in graph coordinates. Cards stay
//! ordinary focusable GPUI elements, with a single pointer transform shared
//! by mouse, touch, keyboard movement, connection editing and the minimap.
use super::{
    cards::{Card, Destination, Graph, State},
    editor::Outlet,
    layout::{Pos, Rect, Viewport, pos},
    routes::{Obstacles, Route, Segment},
    ui::{Item, Menu, glyph, status_mark},
};
use crate::{
    appearance::*,
    controls::{self, ButtonKind, glyph_button},
};
use gpui_kit::{prelude::FluentBuilder as _, *};
#[cfg(not(target_family = "wasm"))]
use std::time::Instant;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
};
use studio_workflow::node_catalog;
#[cfg(target_family = "wasm")]
use web_time::Instant;
mod card;
mod paint;
mod touch;
use paint::Scene;

fn unit() -> f64 {
    f32::from(ui_px(1.)) as f64
}
fn control() -> f64 {
    f32::from(control_px(1.)) as f64
}
fn screen(p: Pos) -> Point<Pixels> {
    point(px(p.x as f32), px(p.y as f32))
}
fn pixels(p: Point<Pixels>) -> Pos {
    pos(f32::from(p.x) as f64, f32::from(p.y) as f64)
}
fn extent(b: Bounds<Pixels>) -> Pos {
    pixels(point(b.size.width, b.size.height))
}

#[derive(Clone)]
pub(super) enum Action {
    Select(Option<String>),
    Open(Destination),
    Duplicate(String),
    Move(HashMap<String, Pos>),
    Connect(Outlet, String),
    Add {
        kind: &'static str,
        at: Option<Pos>,
        from: Option<Outlet>,
    },
    Arrange,
    Delete {
        nodes: Vec<String>,
        edges: Vec<String>,
    },
    Fit,
}
enum Motion {
    PendingTouch(Instant),
    Pan(Pos),
    Move(HashMap<String, Pos>),
    Box,
    Link(Outlet),
    Map(Viewport),
    Edge(String),
}
struct Drag {
    start: Pos,
    motion: Motion,
    moved: bool,
    multi: bool,
    touch: Option<(Point<Pixels>, Viewport, bool)>,
}
pub(super) struct Surface {
    pub(super) marks: super::probe::Marks,
    owner: String,
    scene: Rc<Scene>,
    view: Viewport,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    measured: Pos,
    family: SharedString,
    normal: f64,
    focus: FocusHandle,
    editable: bool,
    fit: bool,
    panned: bool,
    selected: HashSet<String>,
    edge: Option<String>,
    hovered: Option<String>,
    drag: Option<Drag>,
    link: Option<Outlet>,
    pointer: Pos,
    local: HashMap<String, Pos>,
    menu: Option<Menu<Action>>,
    menu_title: &'static str,
    started: Instant,
    tween: Option<(Instant, Viewport, Viewport)>,
}
impl EventEmitter<Action> for Surface {}
impl Surface {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            marks: super::probe::Marks::default(),
            owner: String::new(),
            scene: Rc::default(),
            view: Viewport::default(),
            bounds: Rc::default(),
            measured: Pos::default(),
            family: interface_font(),
            normal: unit(),
            focus: cx.focus_handle(),
            editable: false,
            fit: true,
            panned: false,
            selected: HashSet::new(),
            edge: None,
            hovered: None,
            drag: None,
            link: None,
            pointer: Pos::default(),
            local: HashMap::new(),
            menu: None,
            menu_title: "Graph",
            started: Instant::now(),
            tween: None,
        }
    }
    pub fn replace(
        &mut self,
        owner: &str,
        mut graph: Graph,
        editable: bool,
        selected: Option<&str>,
        refit: bool,
        cx: &mut Context<Self>,
    ) {
        let changed = self.owner != owner;
        if changed {
            self.owner = owner.to_owned();
            self.local.clear();
            self.edge = None;
            self.hovered = None;
            self.tween = None;
            self.selected.clear();
            self.dismiss();
        } else if !editable {
            for c in &mut graph.cards {
                if let Some(at) = self.local.get(&c.id) {
                    c.at = *at;
                }
            }
        }
        if changed
            || refit
            || !self.panned && !editable && graph.cards.len() > self.scene.graph.cards.len()
        {
            self.fit = true;
            self.panned = false;
        }
        if self.selected.len() <= 1 || changed {
            self.selected = selected.into_iter().map(str::to_string).collect();
        } else {
            self.selected.retain(|id| graph.lookup.contains_key(id));
        }
        self.editable = editable;
        self.measure(graph, cx);
        cx.notify()
    }
    fn measure(&mut self, mut graph: Graph, cx: &App) {
        self.family = interface_font();
        // The 12-unit subtitle has two lines at most. Measure with the
        // selected font before routing edges so the port and text agree,
        // including wide scripts and user-selected monospaced fonts.
        let mut wrapper = cx
            .text_system()
            .line_wrapper(font(self.family.clone()), px(12.));
        for card in &mut graph.cards {
            let width = super::layout::WIDTH as f32 - 26. - if card.issue { 17. } else { 0. };
            let fragments = [LineFragment::text(&card.subtitle)];
            card.wrapped = !card.subtitle.is_empty()
                && wrapper
                    .wrap_line(&fragments, px(width), IndentAdjustment::NoIndent)
                    .next()
                    .is_some();
        }
        self.scene = Rc::new(Scene::new(graph));
    }
    pub fn dismiss(&mut self) {
        self.menu = None;
        self.drag = None;
        self.link = None;
    }
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.replace("", Graph::default(), false, None, true, cx);
    }
    pub fn highlight(&mut self, id: Option<&str>, center: bool, cx: &mut Context<Self>) {
        self.selected = id.into_iter().map(str::to_owned).collect();
        if center && let Some(card) = id.and_then(|id| self.scene.graph.card(id)) {
            let target = Viewport {
                offset: self.area() * 0.5 - card.bounds().center() * self.view.zoom,
                zoom: self.view.zoom,
            };
            self.panned = true;
            self.smooth(target, cx);
        }
        cx.notify();
    }
    fn area(&self) -> Pos {
        extent(self.bounds.get())
    }
    fn point(&self, screen: Point<Pixels>) -> Pos {
        pixels(screen - self.bounds.get().origin)
    }
    fn smooth(&mut self, target: Viewport, cx: &mut Context<Self>) {
        if cx.reduce_motion() || self.scene.graph.cards.is_empty() {
            self.tween = None;
            self.view = target;
        } else {
            self.tween = Some((Instant::now(), self.view, target))
        }
        cx.notify();
    }
    fn animate(&mut self, w: &mut Window) {
        if let Some((start, from, to)) = self.tween {
            let t = (start.elapsed().as_secs_f64() / 0.2).min(1.);
            self.view = from.mix(to, 1. - (1. - t).powi(3));
            if t >= 1. {
                self.tween = None
            } else {
                w.request_animation_frame()
            }
        }
    }
    fn fit(&mut self, cx: &mut Context<Self>) {
        self.panned = false;
        self.smooth(self.scene.fit_all(self.area(), unit(), control()), cx);
    }
    fn zoom(&mut self, n: f64, cx: &mut Context<Self>) {
        let mut target = self.view;
        target.zoom_at(self.area() * 0.5, n, unit());
        self.panned = true;
        self.smooth(target, cx)
    }
    fn port(&self, p: Pos, touch: bool) -> Option<Outlet> {
        if !self.editable {
            return None;
        }
        let margin = (if touch { 16. } else { 9. }) / self.view.zoom;
        self.scene.graph.cards.iter().rev().find_map(|c| {
            if !c.bounds().pad(margin).covers(p) {
                return None;
            }
            c.ports
                .iter()
                .find(|&&port| {
                    (port != "error"
                        || c.error_used
                        || self.selected.contains(&c.id)
                        || self.hovered.as_ref() == Some(&c.id))
                        && (c.outgoing(port) - p).len() < margin
                })
                .map(|&port| Outlet {
                    node: c.id.clone(),
                    port: port.to_owned(),
                })
        })
    }
    fn select_one(&mut self, id: &str, cx: &mut Context<Self>) {
        self.selected.clear();
        self.selected.insert(id.into());
        self.edge = None;
        self.link = None;
        cx.emit(Action::Select(Some(id.into())));
        cx.notify()
    }
    fn select_none(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        self.link = None;
        self.edge = None;
        cx.emit(Action::Select(None));
        cx.notify()
    }
    fn down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        self.tween = None;
        self.menu = None;
        let start = self.point(e.position);
        self.pointer = self.view.to_graph(start);
        let p = self.pointer;
        let multi = e.modifiers.control || e.modifiers.platform;
        let motion = if let Some((map, area)) = self.map(w)
            && area.covers(start)
        {
            self.view.offset = self.area() * 0.5 - map.to_graph(start) * self.view.zoom;
            self.panned = true;
            Motion::Map(map)
        } else if let Some(port) = self.port(p, false) {
            self.link = Some(port.clone());
            Motion::Link(port)
        } else if let Some(out) = self.link.take() {
            self.finish_link(out, e.position, w, cx);
            return;
        } else if let Some(c) = self.scene.hit_card(p) {
            self.card_motion(c.id.clone(), multi)
        } else if let Some(edge) = self.scene.hit_edge(p, 7. / self.view.zoom) {
            Motion::Edge(edge.into())
        } else if e.modifiers.shift {
            Motion::Box
        } else {
            Motion::Pan(self.view.offset)
        };
        self.drag = Some(Drag {
            start,
            motion,
            moved: false,
            multi,
            touch: None,
        });
        cx.notify()
    }
    fn card_motion(&mut self, id: String, multi: bool) -> Motion {
        if multi {
            if !self.selected.remove(&id) {
                self.selected.insert(id.clone());
            }
        } else if !self.selected.contains(&id) {
            self.selected.clear();
            self.selected.insert(id.clone());
        }
        self.edge = None;
        Motion::Move(
            self.selected
                .iter()
                .filter_map(|id| self.scene.graph.card(id).map(|c| (id.clone(), c.at)))
                .collect(),
        )
    }
    fn map(&self, w: &Window) -> Option<(Viewport, Rect)> {
        if w.viewport_size().width <= px(700.) {
            return None;
        }
        self.scene
            .mini(self.area(), self.view.visible(self.area()), unit())
    }
    fn moved(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|d| d.touch.is_some()) {
            return;
        }
        if e.pressed_button.is_none() && self.drag.is_some() {
            self.abort_drag(cx);
            return;
        }
        self.drag_to(e.position, cx);
    }
    fn drag_to(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) {
        let at = self.point(point);
        self.pointer = self.view.to_graph(at);
        let area = self.area();
        let Some(drag) = &mut self.drag else {
            if self.link.is_some() {
                cx.notify()
            }
            return;
        };
        let delta = at - drag.start;
        if !drag.moved && delta.len() < 3. {
            return;
        }
        drag.moved = true;
        match &drag.motion {
            Motion::Pan(original) => {
                self.view.offset = *original + delta;
                self.panned = true;
            }
            Motion::Move(saved) => {
                let offset = delta * (1. / self.view.zoom);
                let points = saved
                    .iter()
                    .map(|(id, pos)| (id.clone(), *pos + offset))
                    .collect();
                Rc::make_mut(&mut self.scene).move_to(&points, false);
                self.panned = true;
            }
            Motion::Map(map) => {
                self.view.offset = area * 0.5 - map.to_graph(at) * self.view.zoom;
                self.panned = true;
            }
            _ => {}
        }
        cx.notify();
    }
    fn abort_drag(&mut self, cx: &mut Context<Self>) {
        if let Some((_, view, panned)) = self.drag.as_ref().and_then(|d| d.touch) {
            self.view = view;
            self.panned = panned;
        }
        if let Some(Drag {
            motion: Motion::Move(previous),
            ..
        }) = self.drag.take()
        {
            Rc::make_mut(&mut self.scene).move_to(&previous, true);
        }
        self.link = None;
        cx.notify()
    }
    fn finish_link(
        &mut self,
        out: Outlet,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.link = None;
        let p = self.view.to_graph(self.point(at));
        if let Some(to) = self.scene.input(p, 15. / self.view.zoom) {
            if to != out.node {
                cx.emit(Action::Connect(out, to.to_owned()));
            }
        } else if self.scene.hit_card(p).is_none() && self.bounds.get().contains(&at) {
            self.add_menu(at, Some(p), Some(out), false, w, cx);
        }
        cx.notify()
    }
    fn moved_cards(&mut self, points: HashMap<String, Pos>, cx: &mut Context<Self>) {
        Rc::make_mut(&mut self.scene).move_to(&points, true);
        if self.editable {
            cx.emit(Action::Move(points));
        } else {
            self.local.extend(points);
        }
        cx.notify()
    }
    fn released(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|d| d.touch.is_some()) {
            return;
        }
        self.release_at(e.position, e.click_count > 1, w, cx);
    }
    fn release_at(
        &mut self,
        position: Point<Pixels>,
        double: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.drag.take() else { return };
        let p = self.view.to_graph(self.point(position));
        match drag.motion {
            Motion::Link(out) => {
                if drag.moved || self.port(p, false).as_ref() != Some(&out) {
                    self.finish_link(out, position, w, cx)
                }
            }
            Motion::Move(saved) => {
                if drag.moved {
                    let offset = p - self.view.to_graph(drag.start);
                    self.moved_cards(
                        saved
                            .into_iter()
                            .map(|(id, pos)| (id, pos + offset))
                            .collect(),
                        cx,
                    );
                } else if !drag.multi
                    && let Some(c) = self.scene.hit_card(p)
                {
                    self.select_one(&c.id.clone(), cx);
                }
            }
            Motion::Box => {
                let rect = Rect::new(p, Pos::default())
                    .union(Rect::new(self.view.to_graph(drag.start), Pos::default()));
                self.selected = self
                    .scene
                    .graph
                    .cards
                    .iter()
                    .filter(|c| rect.intersects(c.bounds()))
                    .map(|c| c.id.clone())
                    .collect();
                self.edge = None;
            }
            Motion::Pan(_) if !drag.moved => {
                if double {
                    self.zoom(1.25, cx)
                } else {
                    self.select_none(cx);
                }
            }
            Motion::Edge(id) => {
                self.edge = Some(id);
                self.selected.clear();
            }
            _ => {}
        }
        cx.notify();
    }
    fn tapped(&mut self, at: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        let point = self.point(at);
        if let Some((map, area)) = self.map(w)
            && area.covers(point)
        {
            // Touch taps bypass mouse-down. The minimap is above the
            // underlying cards and its first tap must not open a task.
            self.view.offset = self.area() * 0.5 - map.to_graph(point) * self.view.zoom;
            self.panned = true;
            self.tween = None;
            self.menu = None;
            self.link = None;
            cx.notify();
            return;
        }
        let p = self.view.to_graph(point);
        self.pointer = p;
        if let Some(out) = self.link.take() {
            self.finish_link(out, at, w, cx);
        } else if let Some(out) = self.port(p, true) {
            self.link = Some(out);
        } else if let Some(c) = self.scene.hit_card(p) {
            self.select_one(&c.id.clone(), cx)
        } else if let Some(edge) = self.scene.hit_edge(p, 10. / self.view.zoom) {
            self.edge = Some(edge.into());
        } else {
            self.select_none(cx)
        }
        cx.notify()
    }
    fn wheel(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        let delta = pixels(e.delta.pixel_delta(px(18.)));
        let here = self.point(e.position);
        if let Some((map, r)) = self.map(w)
            && r.covers(here)
        {
            if e.source == ScrollSource::Touch {
                // A dragged finger moves the viewport over the small graph.
                self.view.offset = self.view.offset - delta * (self.view.zoom / map.zoom);
            } else {
                self.view.zoom_at(
                    self.view.to_screen(map.to_graph(here)),
                    (delta.y / 420.).exp(),
                    unit(),
                );
            }
        } else if e.source == ScrollSource::Touch || e.modifiers.shift {
            self.view.offset = self.view.offset + delta;
        } else {
            self.view.zoom_at(here, (delta.y / 420.).exp(), unit());
        }
        self.tween = None;
        self.panned = true;
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
    fn card_key(&mut self, id: &str, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.scene.graph.card(id) else {
            return;
        };
        let key = e.keystroke.key.as_str();
        let by = if e.keystroke.modifiers.shift { 25. } else { 5. };
        let delta = match key {
            "right" => pos(by, 0.),
            "left" => pos(-by, 0.),
            "down" => pos(0., by),
            "up" => pos(0., -by),
            "f10" if e.keystroke.modifiers.shift => {
                let at =
                    self.bounds.get().origin + screen(self.view.to_screen(card.bounds().center()));
                self.context(at, w, cx);
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            "delete" | "backspace" if self.editable => {
                if !self.selected.contains(id) {
                    self.selected.clear();
                    self.selected.insert(id.to_owned());
                }
                self.key(e, w, cx);
                return;
            }
            _ => return,
        };
        self.moved_cards(HashMap::from([(id.into(), card.at + delta)]), cx);
        w.prevent_default();
        cx.stop_propagation();
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            return;
        }
        let key = e.keystroke.key.as_str();
        match key {
            "escape" if self.drag.is_some() || self.link.is_some() => self.abort_drag(cx),
            "escape" => self.select_none(cx),
            "delete" | "backspace" if self.editable => {
                cx.emit(Action::Delete {
                    nodes: self.selected.drain().collect(),
                    edges: self.edge.take().into_iter().collect(),
                });
                cx.notify()
            }
            "f10" if e.keystroke.modifiers.shift => self.context(self.bounds.get().center(), w, cx),
            "f" if !e.keystroke.modifiers.control => self.fit(cx),
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
    fn add_menu(
        &mut self,
        screen: Point<Pixels>,
        at: Option<Pos>,
        from: Option<Outlet>,
        extras: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut entries = node_catalog()
            .iter()
            .filter(|n| from.is_none() || n.input)
            .map(|spec| {
                Item::new(
                    spec.label,
                    glyph(spec.kind),
                    Action::Add {
                        kind: spec.kind,
                        at,
                        from: from.clone(),
                    },
                )
            })
            .collect::<Vec<_>>();
        if extras {
            entries.push(Item::new("Arrange", "wand-sparkles", Action::Arrange).divided());
            entries.push(Item::new("Fit to view", "maximize-2", Action::Fit));
        }
        self.menu_title = if extras { "Graph" } else { "Add step" };
        self.menu = Some(Menu::new(screen, entries, w, cx));
        cx.notify();
    }
    fn context(&mut self, screen: Point<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let at = self.view.to_graph(self.point(screen));
        self.link = None;
        self.drag = None;
        let mut items = Vec::new();
        if let Some(c) = self.scene.hit_card(at) {
            self.menu_title = "Step";
            let id = c.id.clone();
            if self.editable {
                items.push(Item::new(
                    "Settings",
                    "settings-2",
                    Action::Select(Some(id.clone())),
                ));
                items.push(Item::new(
                    "Duplicate",
                    "copy",
                    Action::Duplicate(id.clone()),
                ));
                items.push(
                    Item::new(
                        "Delete",
                        "trash",
                        Action::Delete {
                            nodes: vec![id],
                            edges: vec![],
                        },
                    )
                    .danger()
                    .disabled(c.kind == "start" && self.scene.triggers < 2),
                );
            } else {
                let dest = c
                    .open
                    .iter()
                    .chain(c.rows.iter().rev().filter_map(|r| r.open.as_ref()));
                if let Some(chat) = dest.clone().find(|d| matches!(d, Destination::Chat(_))) {
                    items.push(Item::new(
                        "Open chat",
                        "message-square",
                        Action::Open(chat.clone()),
                    ))
                }
                items.push(Item::new(
                    "Show its history",
                    "clock",
                    Action::Select(Some(id)),
                ));
                if let Some(run) = dest.clone().find(|d| matches!(d, Destination::Run(_))) {
                    items.push(Item::new(
                        "Open run",
                        "square-arrow-out-up-right",
                        Action::Open(run.clone()),
                    ))
                }
            }
        } else if self.editable {
            if let Some(edge) = self.scene.hit_edge(at, 8. / self.view.zoom) {
                self.menu_title = "Connection";
                items.push(
                    Item::new(
                        "Delete connection",
                        "trash",
                        Action::Delete {
                            nodes: vec![],
                            edges: vec![edge.into()],
                        },
                    )
                    .danger(),
                );
            } else {
                self.add_menu(screen, Some(at), None, true, w, cx);
                return;
            }
        } else {
            self.menu_title = "Graph";
            items.push(Item::new("Fit to view", "maximize-2", Action::Fit));
        }
        self.menu = Some(Menu::new(screen, items, w, cx));
        cx.notify()
    }
    fn menu_action(&mut self, item: Option<Action>, _: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match item {
            Some(Action::Fit) => self.fit(cx),
            Some(Action::Select(Some(id))) => self.select_one(&id, cx),
            Some(action) => cx.emit(action),
            None => {}
        }
        cx.notify()
    }
    fn tools(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        let mut controls = col()
            .absolute()
            .bottom(zoom_px(12.))
            .left(zoom_px(12.))
            .rounded(radius(7.))
            .border_1()
            .border_color(rgb(p.line))
            .shadow_sm()
            .bg(rgb(p.overlay))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (i, (glyph, title, ratio)) in [
            ("plus", "Zoom in", 1.25),
            ("minus", "Zoom out", 0.8),
            ("scan", "Fit to view", 0.),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                controls = controls.child(rule());
            }
            controls = controls.child(
                glyph_button(("zoom", i), title, glyph)
                    .children(self.marks.item("zoom", i))
                    .when(!touch_controls(), |d| d.size(control_px(26.)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if ratio == 0. {
                            s.fit(cx)
                        } else {
                            s.zoom(ratio, cx)
                        }
                        cx.stop_propagation()
                    })),
            );
        }
        controls
    }
    fn actions(&self, cx: &Context<Self>) -> Div {
        let p = palette();
        row()
            .absolute()
            .top(zoom_px(12.))
            .left(zoom_px(12.))
            .gap(zoom_px(6.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                controls::command("add-step", "Add step", ButtonKind::Secondary)
                    .gap(zoom_px(6.))
                    .min_h(controls::button_height())
                    .px(zoom_px(11.))
                    .child(icon("plus", 15., p.txt))
                    .child("Add step")
                    .on_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                        s.add_menu(e.position(), None, None, false, w, cx);
                        cx.stop_propagation()
                    })),
            )
            .child(
                controls::command("arrange", "Arrange", ButtonKind::Secondary)
                    .gap(zoom_px(6.))
                    .min_h(controls::button_height())
                    .px(zoom_px(11.))
                    .child(icon("wand-sparkles", 15., p.txt))
                    .child("Arrange")
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(Action::Arrange);
                        cx.stop_propagation()
                    })),
            )
    }
}
impl Render for Surface {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.area();
        let normal = unit();
        if self.family != interface_font() {
            self.measure(self.scene.graph.clone(), cx);
            self.fit = !self.panned;
        }
        if area.x > 0. && area.y > 0. {
            if self.fit || (!self.panned && self.measured != area) || normal != self.normal {
                self.view = Viewport::fit(&self.scene.boxes, area, normal, control());
                self.fit = false;
                self.tween = None;
                self.normal = normal;
            } else if self.measured != area {
                self.view.offset = self.view.offset + (area - self.measured) * 0.5;
            }
            self.measured = area;
        }
        self.animate(w);
        let p = palette();
        let mut graph = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .rounded(radius(14.))
            .bg(rgb(p.sunken))
            .border_1()
            .border_color(rgb(p.line))
            .id("workflow-canvas")
            .children(self.marks.at("canvas"))
            .track_focus(&self.focus)
            .role(Role::Application)
            .aria_label(if self.editable {
                "Workflow steps"
            } else {
                "Workflow graph"
            })
            .tab_index(0)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::released))
            .on_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                if let ClickEvent::Touch(tap) = e {
                    s.tapped(tap.position, w, cx)
                }
            }))
            .on_aux_click(cx.listener(|s, e: &ClickEvent, w, cx| {
                if e.is_secondary() {
                    s.context(e.position(), w, cx);
                    cx.stop_propagation()
                }
            }))
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(Self::wheel))
            .on_pinch(cx.listener(|s, e: &PinchEvent, w, cx| {
                s.tween = None;
                s.panned = true;
                s.view
                    .zoom_at(s.point(e.position), (1. + e.delta as f64).max(0.05), unit());
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }))
            .child(self.lines(cx))
            .child(self.gestures(cx));
        if area.x > 0. && area.y > 0. {
            let visible = self.view.visible(area).pad(36.);
            graph = graph.children(
                self.scene
                    .graph
                    .cards
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| visible.intersects(c.bounds()))
                    .map(|(i, card)| {
                        self.card_view(card, i, visible, cx)
                            .children(self.marks.item("card", i))
                    }),
            );
            if self.editable
                && let Some(id) = self.edge.as_ref()
                && let Some(i) = self.scene.graph.edges.iter().position(|e| e.id == *id)
                && let Some(route) = self.scene.routes.get(i)
                && visible.covers(route.anchor)
            {
                let id = id.clone();
                let anchor = self.view.to_screen(route.anchor);
                let half = controls::button_height() / 2.;
                graph = graph.child(
                    glyph_button("delete-selected-edge", "Delete connection", "x")
                        .absolute()
                        .left(px(anchor.x as f32) - half)
                        .top(px(anchor.y as f32) - half)
                        .bg(rgb(p.overlay))
                        .border_1()
                        .border_color(rgb(p.accent_strong))
                        .rounded_full()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.edge = None;
                            cx.emit(Action::Delete {
                                nodes: vec![],
                                edges: vec![id.clone()],
                            });
                            cx.stop_propagation();
                        })),
                );
            }
            if let Some(Drag {
                motion: Motion::Box,
                start,
                ..
            }) = &self.drag
            {
                let end = self.view.to_screen(self.pointer);
                graph = graph.child(
                    div()
                        .absolute()
                        .left(px(start.x.min(end.x) as f32))
                        .top(px(start.y.min(end.y) as f32))
                        .w(px((end.x - start.x).abs() as f32))
                        .h(px((end.y - start.y).abs() as f32))
                        .bg(rgba(token_rgba("accent-soft")))
                        .border_1()
                        .border_color(rgba(token_rgba("accent-border"))),
                );
            }
        }
        graph
            .child(self.tools(cx))
            .when(self.editable, |d| d.child(self.actions(cx)))
            .children(self.miniature(w))
            .when_some(self.menu.as_ref(), |d, m| {
                d.child(m.draw(self.menu_title, &self.marks, Self::menu_action, w, cx))
            })
    }
}
