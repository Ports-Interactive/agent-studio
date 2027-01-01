//! The lines of the list as they are drawn: only those near the screen, what is dragged over the others.
use super::{List, Shown, keyboard::card_focus};
use crate::{
    kit::{El, el, standing, tells_shown},
    look::HasLook,
    model::HasModel,
    motion::moving,
    sidebar::{
        flights::{Laid, Shared},
        headings::{self, Heading},
        lines::{BACKS, Empty, Line, Placed},
        rows::{self, Drawing},
        state::{folder_key, lists, section_key},
        watch::watch,
    },
    ui::{Pass, faded, made_of, sliding_but_for},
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

/// Where a group's box ends by now, given where its own last line ends, with what it still has to move,
/// and what (if anything) follows it: its top, how far that still has to move, and the gap the two were
/// given. It never goes past what has yet to clear, however much blank room lies beyond that gap.
fn box_end(own_end: f32, following: Option<(f32, f32, f32)>) -> f32 {
    match following {
        Some((top, by, gap)) => own_end.min(top + by - gap),
        None => own_end,
    }
}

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

/// Has the line that is drawn now made again as anything changes that the list is laid out for, but as its reader
/// hovers it: what it tells it reads of the board and of lights as well, which tell nobody that they changed.
fn goes_by_all(cx: &mut App) {
    let (model, known, watch) = (cx.model().clone(), lists(cx), watch(cx));
    let (_, _) = (known.read(cx), watch.read(cx));
    let _ = (model.workspace.read(cx), model.background.read(cx));
    let _ = (model.accounts.read(cx), model.nav.read(cx));
    let _ = (model.next.read(cx), model.flows.read(cx));
    let _ = (model.reservations.read(cx), model.clock.read(cx));
    let _ = model.computer.read(cx);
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
        Line::Started(id) => rows::started_chat(id, &held, &of, window, cx),
        Line::Worker(id) => rows::worker(id, &held, &of, window, cx),
        Line::Waiting(id) => {
            let run = shown.board.borrow().listed.get(id).cloned();
            match run {
                Some(run) => rows::waiting_run(&run, &held, cx),
                None => el("div.row.sub"),
            }
        }
    }
}

/// The chat whose row the line is, where that can have lights beside it, and whether it stands under another's.
fn alight(line: &Line) -> Option<(SharedString, bool)> {
    match line {
        Line::Chat { id, .. } => Some((id.clone(), false)),
        Line::Started(id) | Line::Worker(id) => Some((id.clone(), true)),
        _ => None,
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
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        // What is kept of it goes with it: where the list was not there, as while that of Settings is, none of its rows
        // was in sight.
        let was_there = id.is_some_and(|id| {
            window.with_element_state(id, |known: Option<()>, _| (known.is_some(), ()))
        });
        if !was_there {
            self.stage.borrow_mut().in_sight.clear();
        }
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
        // The snoozed chats, which lead History, stand in a box, as those that are back atop Active do,
        // however many lines of theirs show and wherever some of them are on their way: one picture behind
        // them all, since each line is drawn by itself.
        let first = self.shown.lines.first();
        if first.is_some_and(|placed| placed.line == Line::Snoozed) {
            let lines = &self.shown.lines;
            let end = lines[1..]
                .iter()
                .position(|placed| placed.line.is_heading())
                .map_or(lines.len(), |at| 1 + at);
            let by = |at: usize, cx: &App| match &sliding {
                Some(sliding) => sliding.by(at, now, &look),
                None => slide(at, cx).unwrap_or(0.),
            };
            let shows = |at: usize| {
                sliding
                    .as_ref()
                    .map_or(1., |sliding| sliding.shows(at, now, &look))
            };
            let (top_by, bottom_by) = (by(0, cx), by(end - 1, cx));
            // Folded away, only its heading stands in the box.
            let extra = if end > 1 { BACKS[0] } else { 0. };
            let box_top = lines[0].top;
            let settled_bottom = lines[end - 1].bottom() + extra;
            // One that is new to the list is already where it belongs, whatever still keeps it from
            // showing whole, so it says nothing of what has yet to clear: what does is the first after
            // it that is not, on its way or not.
            let is_new = |at: usize| sliding.as_ref().is_some_and(|sliding| sliding.is_new(at));
            let following = (end..lines.len()).find(|at| !is_new(*at)).map(|at| {
                // The gap the group was given after it, as though neither had any blank room left
                // beside it: a hole under this group, left as something else went by itself, is room
                // its box may still take, and never what it has to leave between them.
                let gap = self.shown.flow[end].top - self.shown.flow[end - 1].bottom() - extra;
                (lines[at].top, by(at, cx), gap)
            });
            let box_bottom = box_end(settled_bottom + bottom_by, following);
            let height = (box_bottom - box_top - top_by).max(0.);
            if box_top + top_by < bottom + aside && box_bottom > top - aside {
                let shade = el("div.backs").style("width:100%;height:100%;margin:0;padding:0");
                // Faded first: what `place` was given is already laid out and drawn, so that nothing
                // may wrap it again after.
                let shade = match shows(0) < 1. {
                    true => faded(shade.into_any_element(), shows(0)).into_any_element(),
                    false => shade.into_any_element(),
                };
                let shade = place(shade, (0., box_top, height), top_by, window, cx);
                drawn.push(shade);
            }
        }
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
        // Where each line stands, and how much of it shows: with what is held, on its way, or where it is.
        let stands = |at: usize, cx: &App| {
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
            (is_held, by, shows)
        };
        // Those beyond an edge are drawn too, for the keyboard.
        let shows = |placed: &&Placed| placed.bottom() > top && placed.top < bottom;
        let shown = near.iter().map(|at| &self.shown.lines[*at]).filter(shows);
        let chats = shown.filter_map(|placed| alight(&placed.line));
        let in_sight: HashSet<_> = chats.map(|(id, _)| id).collect();
        // The line the pointer is on as the list rests. That one and the one it was on are drawn anew first once it does,
        // and none of them for that on its way: until then what shows with the pointer stays with the one it was on, as
        // in a browser.
        let went_to = self.stage.borrow_mut().went_to.replace(bounds.origin);
        if went_to == Some(bounds.origin) {
            let pointer = window.mouse_position();
            let at = (pointer.y - bounds.top()).as_f32();
            let lines = &self.shown.lines;
            let on = lines.partition_point(|placed| placed.bottom() <= at);
            let on = (view.contains(&pointer) && on < lines.len()).then(|| self.shown.key(on));
            self.stage.borrow_mut().pointed = on;
        }
        let pointed = self.stage.borrow().pointed.clone();
        // Nothing of a line goes by what the list tells as it scrolls, or as one of them is dragged: it moves whole.
        let own = [self.list.entity_id()];
        // Where nothing moves no place shows.
        let slants = cx.own().row.way.slants() && !cx.reduce_motion();
        // The lights of the rows lie beneath all of them: they reach out over the rows beside their own.
        let lit = !cx.own().row.way.light.is_empty();
        for at in near.iter().copied().filter(|_| lit) {
            let placed = &self.shown.lines[at];
            let Some((id, sub)) = alight(&placed.line) else {
                continue;
            };
            let (list, shown, stage) = (self.list.clone(), self.shown.clone(), self.stage.clone());
            let high = placed.height;
            let of = made_of((
                &placed.line,
                high.to_bits(),
                (self.shown.scope, self.shown.boards),
                standing(cx),
            ));
            let lights = sliding_but_for(
                "sidebar/lights-of",
                (ElementId::from(self.shown.key(at)), "lights"),
                bounds.size.width,
                (of, &own),
                move |window, cx| {
                    goes_by_all(cx);
                    let (list, shown, stage) = (&list, &shown, &stage);
                    let of = Drawing { list, shown, stage };
                    let lights = rows::alight(&id, sub, high, &of, window, cx);
                    tells_shown(&lights, window);
                    div().h(px(high)).child(lights).into_any_element()
                },
                window,
                cx,
            );
            let (is_held, by, shows) = stands(at, cx);
            let lights = match shows < 1. {
                true => faded(lights, shows).into_any_element(),
                false => lights,
            };
            let lights = place(lights, (0., placed.top, high), by, window, cx);
            match is_held {
                true => lifted.push(lights),
                false => drawn.push(lights),
            }
        }
        for at in near {
            let placed = &self.shown.lines[at];
            let left = self.shown.left_of(placed);
            let (list, shown, stage) = (self.list.clone(), self.shown.clone(), self.stage.clone());
            let height = px(placed.height);
            let is_pointed = pointed.as_ref() == Some(&self.shown.key(at));
            // A line stays as it was drawn while the pointer passes over another, and while it tells the same: each
            // is made again for whatever goes on in any chat, which takes a tenth of what drawing it does. As the list
            // scrolls it goes along as it was drawn.
            let of = made_of((
                &placed.line,
                placed.height.to_bits(),
                (self.shown.scope, self.shown.boards),
                standing(cx),
                is_pointed,
            ));
            let line = sliding_but_for(
                "sidebar/line",
                (ElementId::from(self.shown.key(at)), "line"),
                bounds.size.width - px(left),
                (of, &own),
                move |window, cx| {
                    goes_by_all(cx);
                    // Each line is known by what it is of, wherever that lies.
                    let line = draw(&list, &shown, &stage, at, window, cx);
                    // Of those that work alone: whatever is told of its place is drawn again for standing elsewhere.
                    let slants = slants && line.has_class(rows::Is::Works.class());
                    let line = el("div").key(shown.key(at)).child(line);
                    let line = match slants {
                        true => line.own("--place", at),
                        false => line,
                    };
                    tells_shown(&line, window);
                    div().h(height).child(line).into_any_element()
                },
                window,
                cx,
            );
            let (is_held, by, shows) = stands(at, cx);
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
        self.stage.borrow_mut().in_sight = in_sight;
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
            let is_held = held.press.is_some() || held.drag.is_some();
            // One that is down no more is List::points' to hear.
            if phase.capture() && is_held && event.pressed_button.is_some() {
                list.update(cx, |list, cx| list.pointer(event.position, window, cx));
            }
        });
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if !phase.capture() {
                return;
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

#[cfg(test)]
mod tests {
    use super::box_end;

    #[test]
    fn a_box_never_passes_what_has_yet_to_clear() {
        // A new last row, at once where it belongs; what follows still has 42 to go, from 117 to 159,
        // ten beyond where the box will end once it gets there.
        assert_eq!(box_end(149., Some((159., -42., 10.))), 107.);
        assert_eq!(box_end(149., Some((159., 0., 10.))), 149.);
    }

    #[test]
    fn a_hole_beneath_it_is_room_it_may_take() {
        // The last row slides up 28 to close up beneath its own row, while what follows stays, since
        // the room the row between them left is kept there rather than closed up: that is room the box
        // may still reach into, down to where its own row is by now.
        assert_eq!(box_end(135. + 28., Some((173., 0., 10.))), 163.);
        assert_eq!(box_end(135., Some((173., 0., 10.))), 135.);
    }

    #[test]
    fn with_nothing_after_it_goes_where_its_own_row_does() {
        assert_eq!(box_end(200. + 15., None), 215.);
    }
}
