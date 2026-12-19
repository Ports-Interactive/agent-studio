//! Cache paths in workflow coordinates. Only visible steps and connections
//! turn into draw commands. The minimap has its own uniform transform.
use super::*;

#[derive(Clone, Default)]
pub(super) struct Scene {
    pub graph: Graph,
    pub routes: Vec<Route>,
    pub boxes: Vec<Rect>,
    pub all: Rect,
    pub triggers: usize,
}
impl Scene {
    pub fn new(graph: Graph) -> Self {
        let boxes: Vec<_> = graph.cards.iter().map(Card::bounds).collect();
        let all = boxes
            .iter()
            .copied()
            .reduce(Rect::union)
            .unwrap_or_default();
        let obstacles = Obstacles::new(&boxes);
        let routes = graph
            .edges
            .iter()
            .map(|edge| {
                Route::between(
                    graph.cards[edge.from].outgoing(&edge.port),
                    graph.cards[edge.to].incoming(),
                    edge.port == "error",
                    edge.from,
                    edge.to,
                    &boxes,
                    &obstacles,
                )
            })
            .collect();
        let triggers = graph.cards.iter().filter(|c| c.kind == "start").count();
        Self {
            graph,
            routes,
            boxes,
            all,
            triggers,
        }
    }
    /// Opening a large graph keeps its first step readable. An explicit
    /// Fit also has to expose return paths that extend past the cards.
    pub fn fit_all(&self, area: Pos, normal: f64, control: f64) -> Viewport {
        let initial = Viewport::fit(&self.boxes, area, normal, control);
        let all = self
            .routes
            .iter()
            .fold(self.all, |bounds, path| bounds.union(path.bounds));
        let bounds = initial.screen_rect(all);
        if bounds.at.x >= 0.
            && bounds.at.y >= 0.
            && bounds.right() <= area.x
            && bounds.bottom() <= area.y
        {
            return initial;
        }
        let zoom = normal
            .min(area.x * 0.85 / all.size.x.max(1.))
            .min(area.y * 0.85 / all.size.y.max(1.))
            .max(0.15);
        Viewport {
            offset: area * 0.5 - all.center() * zoom,
            zoom,
        }
    }

    pub fn hit_edge(&self, p: Pos, radius: f64) -> Option<&str> {
        self.routes
            .iter()
            .zip(&self.graph.edges)
            .rev()
            .find(|(route, _)| route.hit(p, radius))
            .map(|(_, link)| link.id.as_str())
    }
    pub fn move_to(&mut self, points: &HashMap<String, Pos>, settled: bool) {
        for (id, at) in points {
            if let Some(i) = self.graph.lookup.get(id).copied() {
                self.graph.cards[i].at = *at;
                self.boxes[i].at = *at;
            }
        }
        let obstacles = Obstacles::new(&self.boxes);
        for (edge, route) in self.graph.edges.iter().zip(&mut self.routes) {
            let source = &self.graph.cards[edge.from];
            let target = &self.graph.cards[edge.to];
            if settled || points.contains_key(&source.id) || points.contains_key(&target.id) {
                *route = Route::between(
                    source.outgoing(&edge.port),
                    target.incoming(),
                    edge.port == "error",
                    edge.from,
                    edge.to,
                    &self.boxes,
                    &obstacles,
                );
            }
        }
        self.all = self
            .boxes
            .iter()
            .copied()
            .reduce(Rect::union)
            .unwrap_or_default();
    }
    pub fn hit_card(&self, p: Pos) -> Option<&Card> {
        self.graph
            .cards
            .iter()
            .rev()
            .find(|card| card.bounds().covers(p))
    }
    pub fn input(&self, p: Pos, margin: f64) -> Option<&str> {
        self.graph
            .cards
            .iter()
            .rev()
            .find(|c| c.input && ((c.incoming() - p).len() < margin || c.bounds().covers(p)))
            .map(|c| c.id.as_str())
    }
    pub fn mini(&self, area: Pos, visible: Rect, normal: f64) -> Option<(Viewport, Rect)> {
        if self.boxes.len() <= 8 || area.x < 280. * normal || area.y < 180. * normal {
            return None;
        }
        let pad = pos(12., 12.) * normal;
        let size = pos(175., 106.) * normal;
        let rect = Rect::new(area - size - pad, size);
        let all = self.all.union(visible);
        let scale =
            ((size.x - pad.x) / all.size.x.max(1.)).min((size.y - pad.y) / all.size.y.max(1.));
        Some((
            Viewport {
                offset: rect.center() - all.center() * scale,
                zoom: scale,
            },
            rect,
        ))
    }
}

fn route_path(
    w: &mut Window,
    origin: Point<Pixels>,
    v: Viewport,
    route: &Route,
    tint: u32,
    phase: Option<f64>,
    clip: Rect,
) {
    let mut path = PathBuilder::stroke(px((1.5 * v.zoom).max(0.75) as f32));
    let point = |p: Pos| origin + screen(v.to_screen(p));
    if let Some(mut phase) = phase {
        // A very long active path can cross the viewport without showing
        // either endpoint. Never allocate a dash for every offscreen pixel.
        route.walk(|a, b| {
            let delta = b - a;
            let length = delta.len();
            if length < f64::EPSILON {
                return;
            }
            let mut from = 0_f64;
            let mut until = length;
            for (offset, step, start, stop) in [
                (a.x, delta.x, clip.at.x, clip.right()),
                (a.y, delta.y, clip.at.y, clip.bottom()),
            ] {
                if step.abs() < f64::EPSILON {
                    if offset < start || offset > stop {
                        until = 0.;
                    }
                } else {
                    let first = (start - offset) * length / step;
                    let last = (stop - offset) * length / step;
                    from = from.max(first.min(last));
                    until = until.min(first.max(last));
                }
            }
            let mut d = from - (from + phase).rem_euclid(10.);
            while d < until {
                let start = from.max(d);
                let end = until.min(d + 5.);
                if end > start {
                    path.move_to(point(a + delta * (start / length)));
                    path.line_to(point(a + delta * (end / length)));
                }
                d += 10.;
            }
            phase = (phase + length).rem_euclid(10.);
        })
    } else {
        path.move_to(point(route.start));
        for segment in &route.segments {
            match *segment {
                Segment::Line(p) => path.line_to(point(p)),
                Segment::Corner(ctrl, p) => path.curve_to(point(p), point(ctrl)),
            }
        }
    }
    if let Ok(line) = path.build() {
        w.paint_path(line, rgb(tint));
    }
}

impl Surface {
    pub(super) fn lines(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let bounds = self.bounds.clone();
        let view = cx.weak_entity();
        let scene = self.scene.clone();
        let v = self.view;
        let selected = self.edge.clone();
        let motion = !cx.reduce_motion();
        let started = self.started;
        let guide = self.link.as_ref().and_then(|out| {
            let card = scene.graph.card(&out.node)?;
            Some(Route::guide(
                card.outgoing(&out.port),
                self.pointer,
                out.port == "error",
            ))
        });
        canvas(
            move |b, window, _| {
                if bounds.replace(b) != b {
                    window.on_next_frame(move |_, cx| {
                        let _ = view.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            move |b, _, w, _| {
                let p = palette();
                let area = extent(b);
                let visible = v.visible(area).pad(6.);
                let mut step = 18. * v.zoom;
                while step < 8. {
                    step *= 2.;
                }
                let dot = rgba((p.muted << 8) | 72);
                let radius = px((v.zoom * 0.8).max(0.55) as f32);
                let diameter = size(radius * 2., radius * 2.);
                let first_x = v.offset.x.rem_euclid(step);
                let mut y = v.offset.y.rem_euclid(step);
                while y < area.y {
                    let mut x = first_x;
                    while x < area.x {
                        let origin = b.origin + screen(pos(x, y)) - point(radius, radius);
                        w.paint_quad(fill(Bounds::new(origin, diameter), dot).corner_radii(radius));
                        x += step;
                    }
                    y += step;
                }
                let phase = (-started.elapsed().as_secs_f64() * 24.).rem_euclid(10.);
                let mut active = false;
                for (edge, route) in scene.graph.edges.iter().zip(&scene.routes) {
                    if !route.bounds.intersects(visible) {
                        continue;
                    }
                    let tint = if edge.active || selected.as_ref() == Some(&edge.id) {
                        p.accent_strong
                    } else {
                        p.strong
                    };
                    let animated = edge.active && motion;
                    active |= animated;
                    route_path(
                        w,
                        b.origin,
                        v,
                        route,
                        tint,
                        animated.then_some(phase),
                        visible,
                    );
                }
                if let Some(route) = guide {
                    route_path(w, b.origin, v, &route, p.accent_strong, None, visible);
                }
                if active {
                    w.request_animation_frame();
                }
            },
        )
        .absolute()
        .inset_0()
    }
    pub(super) fn miniature(&self, w: &Window) -> Option<AnyElement> {
        if w.viewport_size().width <= px(700.) {
            return None;
        }
        let visible = self.view.visible(self.area());
        let (v, outer) = self.scene.mini(self.area(), visible, unit())?;
        let scene = self.scene.clone();
        let p = palette();
        Some(
            div()
                .absolute()
                .left(px(outer.at.x as f32))
                .top(px(outer.at.y as f32))
                .w(px(outer.size.x as f32))
                .h(px(outer.size.y as f32))
                .overflow_hidden()
                .bg(rgb(p.sheet))
                .rounded(radius(8.))
                .border_1()
                .border_color(rgb(p.line))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, window, _| {
                            let origin = b.origin - screen(outer.at);
                            let draw = |window: &mut Window, r: Rect, color: u32| {
                                let at = origin + screen(r.at);
                                let extent = size(
                                    px(r.size.x.max(0.65) as f32),
                                    px(r.size.y.max(0.65) as f32),
                                );
                                window.paint_quad(fill(Bounds::new(at, extent), rgba(color)));
                            };
                            for rect in &scene.boxes {
                                draw(window, v.screen_rect(*rect), (p.fill << 8) | 255);
                            }
                            let mask = (p.bg << 8) | 153;
                            let cut = v.screen_rect(visible);
                            draw(
                                window,
                                Rect::new(outer.at, pos(outer.size.x, cut.at.y - outer.at.y)),
                                mask,
                            );
                            draw(
                                window,
                                Rect::new(
                                    pos(outer.at.x, cut.bottom()),
                                    pos(outer.size.x, outer.bottom() - cut.bottom()),
                                ),
                                mask,
                            );
                            draw(
                                window,
                                Rect::new(
                                    pos(outer.at.x, cut.at.y),
                                    pos(cut.at.x - outer.at.x, cut.size.y),
                                ),
                                mask,
                            );
                            draw(
                                window,
                                Rect::new(
                                    pos(cut.right(), cut.at.y),
                                    pos(outer.right() - cut.right(), cut.size.y),
                                ),
                                mask,
                            );
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Obstacles, Rect, Route, Scene, Viewport, pos};
    #[test]
    fn a_manual_fit_keeps_the_return_path_visible_after_connecting_parallel_cards() {
        let area = pos(368., 670.);
        let boxes = vec![
            Rect::new(pos(0., 0.), pos(248., 96.)),
            Rect::new(pos(288., 0.), pos(248., 96.)),
        ];
        let path = Route::between(
            pos(124., 96.),
            pos(412., 0.),
            false,
            0,
            1,
            &boxes,
            &Obstacles::new(&boxes),
        );
        let initial = Viewport::fit(&boxes, area, 1., 1.);
        assert!(initial.screen_rect(path.bounds).right() > area.x);
        let scene = Scene {
            all: boxes[0].union(boxes[1]),
            boxes,
            routes: vec![path],
            ..Default::default()
        };
        let fitted = scene.fit_all(area, 1., 1.);
        for rect in [scene.all, scene.routes[0].bounds] {
            let bounds = fitted.screen_rect(rect);
            assert!(bounds.at.x >= 0. && bounds.right() <= area.x);
            assert!(bounds.at.y >= 0. && bounds.bottom() <= area.y);
        }
    }
}
