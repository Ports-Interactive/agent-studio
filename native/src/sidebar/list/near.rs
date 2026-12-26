//! The lines of the list as they are drawn: only those near the screen, what is dragged over the others.
use super::{List, Shown, keyboard::card_focus};
use crate::{
    kit::{El, el, standing},
    look::HasLook,
    model::HasModel,
    motion::moving,
    sidebar::{
        flights::{Laid, Shared},
        headings::{self, Heading},
        lines::{Empty, Line},
        rows::{self, Drawing},
        state::{folder_key, lists, section_key},
    },
    ui::{Pass, faded, kept},
};
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, CursorStyle, Element, ElementId, Entity,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, SharedString, Style, Styled, Window, div, point, prelude::*, px,
    relative, size,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// The lines, of which only those near the screen are drawn.
pub(super) struct Lines {
    pub list: Entity<List>,
    pub shown: Rc<Shown>,
    pub stage: Shared,
}

/// What was drawn of them, in the order it is painted.
pub(super) struct Drawn(Vec<AnyElement>);

impl Lines {
    /// The lines to draw: those in sight, and those next to the one with the keyboard, so that it can
    /// go on from there wherever the list was scrolled.
    fn near(&self, top: f32, bottom: f32, cx: &App) -> Vec<usize> {
        let lines = &self.shown.lines;
        let first = lines.partition_point(|placed| placed.bottom() < top);
        let last = lines.partition_point(|placed| placed.top <= bottom);
        // One more at each end, for the keyboard to reach.
        let mut near: Vec<usize> = (first.saturating_sub(1)..(last + 1).min(lines.len())).collect();
        let list = self.list.read(cx);
        let focused = list.focused.as_ref().and_then(|key| self.shown.find(key));
        if let Some(at) = focused {
            let around = at.saturating_sub(1)..(at + 2).min(lines.len());
            near.extend(around.filter(|at| !(first..last).contains(at)));
            near.sort_unstable();
            near.dedup();
        }
        if let Some(drag) = &list.drag {
            // All of what is held moves, wherever the rest of it is.
            let held = drag.items[drag.index].lines.clone();
            near.extend(held);
            near.sort_unstable();
            near.dedup();
        }
        near
    }
}

/// Draws the line `at`.
fn draw(
    list: &Entity<List>,
    shown: &Rc<Shown>,
    stage: &Shared,
    at: usize,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let placed = &shown.lines[at];
    let key = shown.key(at);
    let held = list.update(cx, |list, cx| list.handle(&key, cx));
    let of = Drawing { list, shown, stage };
    let scope = shown.scope;
    let is_folded = |key: &str, cx: &mut App| lists(cx).read(cx).is_folded(key);
    match &placed.line {
        Line::Seek => {
            let field = list.read(cx).seek().clone();
            headings::seek(&field)
        }
        Line::Empty(what) => {
            // Nothing is known of them until they were read.
            let model = cx.model().clone();
            let read = match what {
                Empty::Workflows => model.flows.read(cx).settled(),
                _ => model.workspace.read(cx).is_ready(),
            };
            match read {
                true => headings::empty(*what),
                false => el("div.empty").key("empty"),
            }
        }
        Line::Backs(projects) => {
            let list = list.clone();
            let place = move |id: &SharedString, cx: &mut App| {
                let key = card_focus(&format!("card:{id}"));
                list.update(cx, |list, cx| list.handle(&key, cx))
            };
            rows::backs(projects, place, &of, cx)
        }
        Line::Snoozed => {
            let count = {
                let board = shown.board.borrow();
                board.group_of(scope).snoozed.iter().flatten().count()
            };
            let heading = Heading::new("Snoozed", is_folded("snoozed", cx)).icon("alarm-clock");
            let heading = heading.note(count.to_string());
            headings::group(heading.draw(&key, &held, headings::folds("snoozed".into())))
        }
        Line::Pins => {
            let heading = Heading::new("Pinned", is_folded("pinned", cx)).icon("pin");
            headings::group(heading.draw(&key, &held, headings::folds("pinned".into())))
        }
        Line::All => {
            let heading = Heading::new("Chats", is_folded("all", cx)).icon("message-circle");
            headings::group(heading.draw(&key, &held, headings::folds("all".into())))
        }
        Line::Doing(what) => {
            let own = SharedString::from(format!("doing/{what:?}"));
            let (glyph, name) = headings::doing(*what);
            let heading = Heading::new(name, is_folded(&own, cx)).icon(glyph);
            headings::group(heading.draw(&key, &held, headings::folds(own)))
        }
        Line::Section(at) => {
            let at = *at;
            let section = {
                let board = shown.board.borrow();
                board.group_of(scope).sections[at].clone()
            };
            let own = section_key(scope, &section.id);
            let folded = lists(cx).read(cx).is_away(&own, at);
            let count = headings::count(&section).to_string();
            let heading = Heading::new(section.name.clone(), folded).note(count);
            let heading = heading.detail(section.detail.clone());
            let heading = heading.draw(&key, &held, move |folded, cx| {
                let own = own.clone();
                lists(cx).update(cx, |lists, cx| lists.fold_day(&own, at, folded, cx));
            });
            headings::day(at == 0, heading)
        }
        Line::Folder(section, folder) => {
            let (section, folder) = {
                let board = shown.board.borrow();
                let section = &board.group_of(scope).sections[*section];
                (section.id.clone(), section.folders[*folder].clone())
            };
            let own = folder_key(&section_key(scope, &section), &folder.id);
            let folded = is_folded(&own, cx);
            let heading = headings::folder(&folder, folded, &of, None, cx);
            // The click that ends a drag folds nothing.
            let (fold, dragged) = (headings::folds(own), list.clone());
            let heading = heading.draw(&key, &held, move |folded, cx| {
                if !dragged.read(cx).was_dragged() {
                    fold(folded, cx);
                }
            });
            headings::group(headings::moves(heading, &key, list))
        }
        Line::Whole(at) => {
            let folder = shown.board.borrow().past[*at].clone();
            let own = folder_key("past", &folder.id);
            let count = Some(folder.chats.len());
            let heading = headings::folder(&folder, is_folded(&own, cx), &of, count, cx);
            let (fold, dragged) = (headings::folds(own), list.clone());
            let heading = heading.draw(&key, &held, move |folded, cx| {
                if !dragged.read(cx).was_dragged() {
                    fold(folded, cx);
                }
            });
            headings::group(headings::moves(heading, &key, list))
        }
        Line::Draft(id) => rows::draft(id, &held, &of, cx),
        Line::Chat { id, .. } => rows::chat(id, &held, &of, window, cx),
        Line::Workflow(at) => {
            let (workflow, run) = shown.board.borrow().workflows[*at].clone();
            rows::workflow(&workflow, run.as_ref(), &held, cx)
        }
        Line::NewWorkflow => rows::new_workflow(&held),
        Line::Agent {
            chat,
            message,
            agent,
        } => rows::agent(chat, [message, agent], &held, &of, cx),
        Line::Started(id) => rows::started_chat(id, &held, &of, cx),
        Line::Worker(id) => rows::worker(id, &held, &of, cx),
        Line::Waiting(id) => {
            let run = shown.board.borrow().listed.get(id).cloned();
            match run {
                Some(run) => rows::waiting_run(&run, &held, cx),
                None => el("div.row.sub"),
            }
        }
    }
}

impl Element for Lines {
    type RequestLayoutState = ();
    type PrepaintState = Drawn;

    fn id(&self) -> Option<ElementId> {
        Some("lines".into())
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(self.shown.height).into();
        style.flex_shrink = 0.;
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
    ) -> Drawn {
        let view = window.content_mask().bounds;
        self.stage.borrow_mut().laid = Some(Laid {
            shown: self.shown.clone(),
            origin: bounds.origin,
            view,
        });
        let look = cx.look();
        let now = cx.background_executor().now();
        let top = (view.top() - bounds.top()).as_f32();
        let bottom = (view.bottom() - bounds.top()).as_f32();
        // Lines on their way to where they lie are elsewhere until they are there.
        let sliding = self.list.read(cx).keeps.slides().cloned();
        let aside = sliding.as_ref();
        let aside = aside.map_or(0., |sliding| sliding.furthest(now, &look));
        let near = self.near(top - aside, bottom + aside, cx);
        // Where the lines of a list being ordered stand meanwhile.
        let (held, offset, slides) = {
            let still = cx.reduce_motion();
            let within = if still {
                Default::default()
            } else {
                look.duration_fast
            };
            let list = self.list.read(cx);
            match &list.drag {
                None => (None, 0., HashMap::new()),
                Some(drag) => {
                    let items: HashSet<usize> =
                        near.iter().filter_map(|at| drag.item_of(*at)).collect();
                    let slides: HashMap<usize, (f32, usize)> = items
                        .into_iter()
                        .filter(|item| *item != drag.index)
                        .map(|item| (item, (drag.shift(item), drag.serial)))
                        .collect();
                    let (offset, _) = drag.place(now, within, look.ease_out);
                    let item = drag.items[drag.index].clone();
                    (Some(item), offset, slides)
                }
            }
        };
        let slides: HashMap<usize, f32> = slides
            .into_iter()
            .map(|(item, (to, serial))| {
                let id = ElementId::from(SharedString::from(format!("slide:{serial}:{item}")));
                let by = moving(&id, "slide", to, look.duration, look.ease_out, window, cx);
                (item, by)
            })
            .collect();
        let slide = |at: usize, cx: &App| {
            let drag = self.list.read(cx).drag.as_ref()?;
            slides.get(&drag.item_of(at)?).copied()
        };
        // GPUI begins what it is given at a whole pixel of the display. What a line stands beyond one
        // goes into its layout, so that its parts are rounded from where they are, as on a page.
        let scale = window.scale_factor();
        let whole = |value: Pixels| px((value.as_f32() * scale + 1. / 256.).floor() / scale);
        let place = |element: AnyElement,
                     placed: (f32, f32, f32),
                     by: f32,
                     window: &mut Window,
                     cx: &mut App| {
            let (left, top, height) = placed;
            let line = size(bounds.size.width - px(left), px(height));
            let mut at = bounds.origin + point(px(left), px(top + by));
            if by != 0. {
                // What moves goes by whole pixels, as one picture.
                at.y = whole(at.y + px(0.5 / scale));
            }
            let corner = at.map(whole);
            let beyond = (at - corner).map(|rest| rest.max(px(0.)));
            // Room for the pixel it reaches into.
            let room = line + size(px(1.), px(1.));
            let mut element = div()
                .relative()
                .size_full()
                .child(
                    div()
                        .absolute()
                        .left(beyond.x)
                        .top(beyond.y)
                        .w(line.width)
                        .h(line.height)
                        .child(element),
                )
                .into_any_element();
            element.layout_as_root(room.map(AvailableSpace::Definite), window, cx);
            element.prepaint_at(corner, window, cx);
            element
        };
        let (mut drawn, mut lifted) = (Vec::new(), Vec::new());
        if let Some(item) = &held {
            let first = &self.shown.lines[item.lines.start];
            let ring = gpui_kit::BoxShadow {
                color: look.border_strong,
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: false,
            };
            // The last lies on top, as the first does in CSS.
            let mut shadows = look.shadow_md.clone();
            shadows.push(ring);
            let surface = div()
                .size_full()
                .occlude()
                .rounded(look.radius_sm)
                .bg(look.surface_overlay)
                .shadow(shadows)
                .into_any_element();
            let at = (self.shown.left_of(first), item.top, item.bottom - item.top);
            lifted.push(place(surface, at, offset, window, cx));
        }
        for at in near {
            let placed = &self.shown.lines[at];
            let left = self.shown.left_of(placed);
            let (list, shown, stage) = (self.list.clone(), self.shown.clone(), self.stage.clone());
            let height = px(placed.height);
            // A line stays as it was drawn while the pointer passes over another.
            let line = kept(
                "sidebar/line",
                (ElementId::from(self.shown.key(at)), "line"),
                bounds.size.width - px(left),
                (self.shown.serial, at, standing(cx)),
                move |window, cx| {
                    // Each line is known by what it is of, wherever that lies.
                    let line = draw(&list, &shown, &stage, at, window, cx);
                    let line = el("div").key(shown.key(at)).child(line);
                    div().h(height).child(line).into_any_element()
                },
                window,
                cx,
            );
            let is_held = held.as_ref().is_some_and(|item| item.lines.contains(&at));
            let by = if is_held {
                offset
            } else if let Some(sliding) = &sliding {
                sliding.by(at, now, &look)
            } else {
                slide(at, cx).unwrap_or(0.)
            };
            let shows = sliding
                .as_ref()
                .map_or(1., |sliding| sliding.shows(at, now, &look));
            let line = match shows < 1. {
                true => faded(line, shows).into_any_element(),
                false => line,
            };
            let spot = (left, placed.top, placed.height);
            let line = place(line, spot, by, window, cx);
            if is_held {
                lifted.push(line);
            } else {
                drawn.push(line);
            }
        }
        drawn.extend(lifted);
        Drawn(drawn)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        for line in &mut drawn.0 {
            line.paint(window, cx);
        }
        if self.list.read(cx).drag.is_some() {
            window.set_window_cursor_style(CursorStyle::ClosedHand);
        }
        let list = self.list.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            let held = list.read(cx);
            if phase.capture() && (held.press.is_some() || held.drag.is_some()) {
                list.update(cx, |list, cx| list.pointer(event.position, window, cx));
            }
        });
        let list = self.list.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            let held = list.read(cx);
            if !phase.capture() {
                return;
            }
            if held.press.is_some() || held.drag.is_some() {
                list.update(cx, |list, cx| list.end_drag(true, cx));
            }
            // A chat is read as its row is pressed. By now the press opened it, or never will.
            cx.defer(|cx| {
                let (nav, workspace) = (cx.model().nav.clone(), cx.model().workspace.clone());
                let goes = nav.read(cx);
                let goes = goes.chat().filter(|_| goes.on_screen() != goes.place());
                let goes = goes.cloned();
                workspace.update(cx, |workspace, cx| {
                    workspace.expects_only(goes.as_deref(), cx);
                });
            });
        });
    }
}
