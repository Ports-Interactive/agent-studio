//! A visual-only example. The playhead is the only source of activity.
//! Nothing here can call a provider, run a command or modify a workspace.
use super::*;

pub(super) const NAME: &str = "Desktop review";
const END: f32 = 26.;
struct Step {
    name: &'static str,
    icon: &'static str,
    color: &'static str,
    actor: &'static str,
    start: f32,
    end: f32,
    activity: [&'static str; 3],
    result: &'static str,
}
const STEPS: [Step; 6] = [
    Step {
        name: "Read changes",
        icon: "git-compare",
        color: "info",
        actor: "Codex",
        start: 0.,
        end: 3.5,
        activity: [
            "Reading the diff",
            "Grouping changed files",
            "Planning checks",
        ],
        result: "8 files changed",
    },
    Step {
        name: "Rust checks",
        icon: "square-terminal",
        color: "warning",
        actor: "Command",
        start: 3.5,
        end: 12.,
        activity: [
            "Checking formatting",
            "Checking types",
            "Running unit tests",
        ],
        result: "Tests passed",
    },
    Step {
        name: "Chat behavior",
        icon: "message-square-text",
        color: "success",
        actor: "Codex",
        start: 3.5,
        end: 16.,
        activity: [
            "Opening a long thread",
            "Scrolling during a reply",
            "Checking saved drafts",
        ],
        result: "3 scenarios passed",
    },
    Step {
        name: "Visual review",
        icon: "panels-top-left",
        color: "syntax-keyword",
        actor: "Claude",
        start: 3.5,
        end: 14.,
        activity: [
            "Opening the preview",
            "Checking the backdrop",
            "Comparing window sizes",
        ],
        result: "2 layouts checked",
    },
    Step {
        name: "Review results",
        icon: "list-checks",
        color: "info",
        actor: "Codex",
        start: 16.,
        end: 22.,
        activity: [
            "Collecting results",
            "Reviewing screenshots",
            "Checking open issues",
        ],
        result: "No blockers",
    },
    Step {
        name: "Write summary",
        icon: "file-text",
        color: "success",
        actor: "Claude",
        start: 22.,
        end: END,
        activity: [
            "Grouping findings",
            "Adding evidence",
            "Finishing the report",
        ],
        result: "Summary ready",
    },
];
const LINKS: [(usize, usize); 7] = [(0, 1), (0, 2), (0, 3), (1, 4), (2, 4), (3, 4), (4, 5)];
impl Step {
    fn portion(&self, t: f32) -> f32 {
        ((t - self.start) / (self.end - self.start)).clamp(0., 1.)
    }
    fn active(&self, t: f32) -> bool {
        t >= self.start && t < self.end
    }
    fn status(&self, t: f32) -> &'static str {
        if t < self.start {
            "Waiting"
        } else if t >= self.end {
            self.result
        } else {
            self.activity[((self.portion(t) * 3.) as usize).min(2)]
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Toggle,
    Stop,
    Replay,
    Select(usize),
    Zoom(i8),
}
pub(super) struct Flow {
    base: f32,
    start: Option<Instant>,
    stopped: bool,
    selected: Option<usize>,
    zoom: f32,
    pan: Point<Pixels>,
    drag: Option<Point<Pixels>>,
}
impl Default for Flow {
    fn default() -> Self {
        Self {
            base: 0.,
            start: None,
            stopped: false,
            selected: None,
            zoom: 1.,
            pan: Point::default(),
            drag: None,
        }
    }
}
impl Flow {
    fn time(&self) -> f32 {
        (self.base + self.start.map_or(0., |i| i.elapsed().as_secs_f32())).min(END)
    }
    fn running(&self, t: f32) -> bool {
        self.start.is_some() && t < END
    }
    pub fn enter(&mut self) {
        if self.start.is_none() && self.base == 0. && !self.stopped {
            self.start = Some(Instant::now());
        }
    }
    fn label(&self, t: f32) -> &'static str {
        if self.stopped {
            "Stopped"
        } else if t >= END {
            "Completed"
        } else if self.running(t) {
            "Running"
        } else {
            "Paused"
        }
    }
    fn change(&mut self, action: Action) {
        let t = self.time();
        match action {
            Action::Toggle if t == END || self.stopped => self.change(Action::Replay),
            Action::Toggle => {
                self.base = t;
                self.start = if self.start.is_some() {
                    None
                } else {
                    Some(Instant::now())
                };
            }
            Action::Stop => {
                self.base = t;
                self.start = None;
                self.stopped = true;
            }
            Action::Replay => {
                self.base = 0.;
                self.start = Some(Instant::now());
                self.stopped = false;
                self.selected = None;
            }
            Action::Select(i) => self.selected = (self.selected != Some(i)).then_some(i),
            Action::Zoom(0) => {
                self.zoom = 1.;
                self.pan = Point::default();
            }
            Action::Zoom(delta) => self.zoom = (self.zoom + delta as f32 * 0.1).clamp(0.65, 1.65),
        }
    }
}
#[derive(Clone, Copy)]
struct Layout {
    width: f32,
    height: f32,
    points: [(f32, f32); 6],
}
impl Layout {
    fn new(area: f32, h: f32, flow: &Flow) -> Self {
        let z = flow.zoom;
        let width = if area < 430. {
            ((area - 32.) / 3. * z).max(64.)
        } else {
            (((area - 40.) / 3.).min(((area - 96.) / 3.).clamp(133., 246.)) * z).max(123.)
        };
        let height = (((h - 101.) / 4.).clamp(63., 100.) * z).max(58.);
        let dx = (width
            + ((area - 3. * width) / 4.).clamp(if area < 430. { 6. } else { 14. }, 64.) * z)
            .min(336. * z);
        let dy = (((h - 54. - height / z) / 3.).clamp(83., 175.) * z).max(height + 14.);
        let cx = area / 2. + f32::from(flow.pan.x);
        let cy = h / 2. + f32::from(flow.pan.y);
        Self {
            width,
            height,
            points: [
                (cx, cy - 1.5 * dy),
                (cx - dx, cy - 0.5 * dy),
                (cx, cy - 0.5 * dy),
                (cx + dx, cy - 0.5 * dy),
                (cx, cy + 0.5 * dy),
                (cx, cy + 1.5 * dy),
            ],
        }
    }
}

fn canvas_grid(layout: Layout, t: f32, accent: u32, animate: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let coord = |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
            let dot = |w: &mut Window, x: f32, y: f32, r: f32, c: u32| {
                w.paint_quad(
                    fill(
                        Bounds::new(coord(x - r, y - r), size(px(2. * r), px(2. * r))),
                        rgb(c),
                    )
                    .corner_radii(px(r)),
                );
            };
            for y in (11..f32::from(bounds.size.height) as i32).step_by(21) {
                for x in (11..f32::from(bounds.size.width) as i32).step_by(21) {
                    dot(w, x as f32, y as f32, 0.86, palette().line);
                }
            }
            for (from, to) in LINKS {
                let (x, y) = layout.points[from];
                let (u, v) = layout.points[to];
                let y = y + layout.height / 2.;
                let v = v - layout.height / 2.;
                let center = (y + v) / 2.;
                let active = STEPS[to].active(t);
                let done = t >= STEPS[to].end;
                let color = if active {
                    accent
                } else if done {
                    palette().green
                } else {
                    palette().strong
                };
                let mut path = PathBuilder::stroke(px(if active { 1.8 } else { 1.4 }));
                path.move_to(coord(x, y));
                path.cubic_bezier_to(coord(u, v), coord(x, center), coord(u, center));
                if let Ok(line) = path.build() {
                    w.paint_path(line, rgb(color));
                }
                for (a, b) in [(x, y), (u, v)] {
                    dot(w, a, b, 4.7, palette().sunken);
                    dot(w, a, b, 3., color);
                }
                if active && animate {
                    let f = (t * 0.72).fract();
                    let b = 1. - f;
                    let ax = x + (u - x) * f * f * (3. - 2. * f);
                    let ay = y * b * b * b + 3. * center * b * f + v * f * f * f;
                    dot(w, ax, ay, 4.3, palette().dim);
                    dot(w, ax, ay, 2.5, accent);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Studio {
    pub(super) fn flow_action(&mut self, action: Action) {
        self.workflow = true;
        self.flow.change(action);
    }
    fn flow_status(&self, i: usize, t: f32) -> AnyElement {
        let s = &STEPS[i];
        if t >= s.end {
            return icon("circle-check", 15., palette().green).into_any_element();
        }
        if !s.active(t) {
            return icon("circle-dashed", 14., palette().dim).into_any_element();
        }
        if self.flow.running(t) {
            spinning(self.motion, self.accent).into_any_element()
        } else {
            icon(
                if self.flow.stopped {
                    "circle-stop"
                } else {
                    "pause"
                },
                14.,
                palette().orange,
            )
            .into_any_element()
        }
    }
    pub(super) fn flow_list(&self, cx: &Context<Self>) -> Stateful<Div> {
        let t = self.flow.time();
        let mut list = col()
            .id("runs")
            .track_scroll(&self.panes[1].handle)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(zoom_px(18.))
            .gap(zoom_px(3.))
            .child(
                row()
                    .gap(zoom_px(6.))
                    .px(zoom_px(10.))
                    .mb(zoom_px(7.))
                    .child(icon("workflow", 14., palette().dim))
                    .child(title("Workflows", 12., palette().muted)),
            )
            .child(
                self.hit("active-run", Act::Flow(Action::Zoom(0)), cx)
                    .flex_none()
                    .h(control_px(36.))
                    .px(zoom_px(9.))
                    .gap(zoom_px(8.))
                    .bg(rgb(palette().layer))
                    .child(icon("workflow", 16., self.accent))
                    .child(title(NAME, 12.5, palette().txt))
                    .child(fill_space())
                    .child(label(format!("{t:.0}s"), 11., self.accent)),
            )
            .child(
                label("Steps", 11.5, palette().muted)
                    .mt(zoom_px(18.))
                    .mb(zoom_px(6.))
                    .pl(zoom_px(10.)),
            );
        for (i, s) in STEPS.iter().enumerate() {
            list = list.child(
                self.hit(("side-step", i), Act::Flow(Action::Select(i)), cx)
                    .flex_none()
                    .h(control_px(33.))
                    .pl(zoom_px(12.))
                    .pr(zoom_px(8.))
                    .gap(zoom_px(8.))
                    .when(self.flow.selected == Some(i), |d| {
                        d.bg(rgb(palette().layer))
                    })
                    .child(self.flow_status(i, t))
                    .child(label(
                        s.name,
                        12.5,
                        if s.active(t) {
                            palette().txt
                        } else {
                            palette().sub
                        },
                    ))
                    .child(fill_space())
                    .when(t >= s.start, |d| {
                        d.child(label(
                            format!("{:.0}s", t.min(s.end) - s.start),
                            11.,
                            palette().muted,
                        ))
                    }),
            );
        }
        list
    }
    fn step_card(&self, layout: Layout, i: usize, t: f32, cx: &Context<Self>) -> Stateful<Div> {
        let s = &STEPS[i];
        let active = s.active(t);
        let done = t >= s.end;
        let (x, y) = layout.points[i];
        let compact = layout.height < 80. || layout.width < 175.;
        let narrow = layout.width < 168.;
        let chosen = self.flow.selected == Some(i);
        let state = if self.flow.stopped && !done {
            "Stopped"
        } else if active && !self.flow.running(t) {
            "Paused"
        } else {
            s.status(t)
        };
        let line = if chosen {
            rgb(self.accent)
        } else if active {
            tint(palette().strong, self.accent, 0.58)
        } else {
            rgb(palette().strong)
        };
        let mut top = row()
            .when(layout.width < 123. && layout.height >= 80., |d| {
                d.flex_col().items_start()
            })
            .gap(px(if narrow { 5. } else { 9. }))
            .child(
                center()
                    .size(px(if narrow { 19. } else { 25. }))
                    .rounded(radius(7.))
                    .bg(rgba((token(s.color) << 8) | 31))
                    .child(icon(s.icon, if narrow { 13. } else { 15. }, token(s.color))),
            )
            .child(
                title(
                    s.name,
                    if narrow { 11. } else { 13. },
                    if active || done {
                        palette().txt
                    } else {
                        palette().sub
                    },
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            );
        if !narrow {
            top = top.child(self.flow_status(i, t));
        }
        let mut card = col()
            .absolute()
            .id(("node", i))
            .left(px(x - layout.width / 2.))
            .top(px(y - layout.height / 2.))
            .w(px(layout.width))
            .h(px(layout.height))
            .rounded(radius(12.))
            .shadow_md()
            .overflow_hidden()
            .cursor_pointer()
            .border_1()
            .border_color(line)
            .bg(rgb(if active {
                palette().layer
            } else {
                palette().sheet
            }))
            .hover(|d| d.border_color(rgb(palette().muted)))
            .px(px(if narrow { 7. } else { 13. }))
            .justify_center()
            .gap(px(if compact { 4. } else { 7. }))
            .child(top)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                s.act(Act::Flow(Action::Select(i)), e.position(), w, cx)
            }));
        if !compact {
            card = card.child(
                row()
                    .justify_between()
                    .child(label(s.actor, 11.5, palette().muted))
                    .child(label(
                        if done {
                            format!("{:.1}s", s.end - s.start)
                        } else if active {
                            format!("{:.0}%", 100. * s.portion(t))
                        } else {
                            String::new()
                        },
                        11.5,
                        if active { self.accent } else { palette().muted },
                    )),
            );
        }
        card = card.child(
            label(
                state,
                if narrow { 10.5 } else { 12. },
                if active {
                    self.accent
                } else if done {
                    palette().sub
                } else {
                    palette().muted
                },
            )
            .truncate(),
        );
        if active {
            card = card.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(zoom_px(3.))
                    .bg(rgb(palette().line))
                    .child(
                        div()
                            .w(relative(s.portion(t)))
                            .h_full()
                            .bg(rgb(self.accent)),
                    ),
            );
        }
        card
    }
    pub(super) fn flow_view(
        &self,
        area: f32,
        height: f32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.flow.time();
        let running = self.flow.running(t);
        if running && self.menu.is_none() {
            w.request_animation_frame();
        }
        let done = STEPS.iter().filter(|s| t >= s.end).count();
        let layout = Layout::new(area, height - 108., &self.flow);
        let mut header = row()
            .flex_none()
            .h(zoom_px(64.))
            .px(zoom_px(13.))
            .gap(zoom_px(9.))
            .child(icon("workflow", 21., self.accent))
            .child(
                col()
                    .gap(zoom_px(2.))
                    .min_w_0()
                    .flex_1()
                    .child(title(NAME, 16., palette().txt).truncate())
                    .child(
                        row()
                            .gap(zoom_px(8.))
                            .child(title(
                                self.flow.label(t),
                                11.5,
                                if running { self.accent } else { palette().sub },
                            ))
                            .child(label(
                                format!("{done} of 6 steps  ·  {t:.0}s"),
                                11.5,
                                palette().muted,
                            )),
                    ),
            )
            .child(
                self.hit_base("flow-toggle", Act::Flow(Action::Toggle), cx)
                    .gap(zoom_px(7.))
                    .px(zoom_px(12.))
                    .h(control_px(32.))
                    .bg(rgb(if running { palette().fill } else { self.accent }))
                    .hover(|d| d.opacity(0.85))
                    .child(icon(
                        if running { "pause" } else { "play" },
                        15.,
                        if running {
                            palette().txt
                        } else {
                            palette().accent_fg
                        },
                    ))
                    .child(title(
                        if running {
                            "Pause"
                        } else if self.flow.stopped || t >= END {
                            "Replay"
                        } else {
                            "Resume"
                        },
                        12.5,
                        if running {
                            palette().txt
                        } else {
                            palette().accent_fg
                        },
                    )),
            )
            .when(t < END && !self.flow.stopped, |d| {
                d.child(self.tool(
                    "flow-stop",
                    "circle-stop",
                    "Stop",
                    Act::Flow(Action::Stop),
                    w,
                    cx,
                ))
            })
            .child(self.tool(
                "flow-replay",
                "rotate-ccw",
                "Restart simulation",
                Act::Flow(Action::Replay),
                w,
                cx,
            ))
            .child(self.tool(
                "back-chat",
                "message-square-text",
                "Back to chat",
                Act::Workflow,
                w,
                cx,
            ));
        if area < 480. {
            header = row()
                .flex_none()
                .h(zoom_px(64.))
                .px(zoom_px(9.))
                .gap(zoom_px(6.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(title(
                            self.flow.label(t),
                            13.,
                            if running { self.accent } else { palette().txt },
                        ))
                        .child(
                            label(
                                format!("{done} of 6 steps · {t:.0}s"),
                                11.5,
                                palette().muted,
                            )
                            .truncate(),
                        ),
                )
                .child(self.tool(
                    "toggle",
                    if running { "pause" } else { "play" },
                    if running { "Pause" } else { "Play" },
                    Act::Flow(Action::Toggle),
                    w,
                    cx,
                ))
                .when(t < END && !self.flow.stopped, |d| {
                    d.child(self.tool(
                        "stop",
                        "circle-stop",
                        "Stop",
                        Act::Flow(Action::Stop),
                        w,
                        cx,
                    ))
                })
                .child(self.tool(
                    "replay",
                    "rotate-ccw",
                    "Restart simulation",
                    Act::Flow(Action::Replay),
                    w,
                    cx,
                ))
                .child(self.tool(
                    "back",
                    "message-square-text",
                    "Back to chat",
                    Act::Workflow,
                    w,
                    cx,
                ));
        }
        let mut scene = div()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .bg(rgb(palette().nav))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(palette().line))
            .rounded(radius(12.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, _| {
                    s.flow.drag = Some(e.position - s.flow.pan);
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button.is_none() {
                    s.flow.drag = None;
                } else if let Some(p) = s.flow.drag {
                    s.flow.pan = e.position - p;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.flow.drag = None),
            )
            .child(canvas_grid(layout, t, self.accent, running && self.motion));
        for i in 0..STEPS.len() {
            scene = scene.child(self.step_card(layout, i, t, cx));
        }
        scene = scene.child(
            col()
                .absolute()
                .left(px(13.))
                .bottom(px(13.))
                .bg(rgb(palette().sheet))
                .rounded(radius(8.))
                .border_1()
                .border_color(rgb(palette().strong))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(self.tool(
                    "flow-plus",
                    "plus",
                    "Zoom in",
                    Act::Flow(Action::Zoom(1)),
                    w,
                    cx,
                ))
                .child(self.tool(
                    "flow-minus",
                    "minus",
                    "Zoom out",
                    Act::Flow(Action::Zoom(-1)),
                    w,
                    cx,
                ))
                .child(self.tool(
                    "flow-fit",
                    "expand",
                    "Fit",
                    Act::Flow(Action::Zoom(0)),
                    w,
                    cx,
                )),
        );
        let i = self
            .flow
            .selected
            .unwrap_or_else(|| STEPS.iter().rposition(|s| s.active(t)).unwrap_or(5));
        let step = &STEPS[i];
        let footer = row()
            .h(control_px(44.))
            .flex_none()
            .px(zoom_px(12.))
            .gap(zoom_px(9.))
            .child(self.flow_status(i, t))
            .child(title(step.name, 12., palette().txt))
            .child(
                label(
                    if self.flow.stopped && t < step.end {
                        "Stopped"
                    } else {
                        step.status(t)
                    },
                    12.,
                    palette().muted,
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            )
            .when(area > 400., |d| {
                d.child(icon("play", 13., palette().dim)).child(label(
                    "Simulation",
                    11.5,
                    palette().muted,
                ))
            });
        col()
            .h_full()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(scene)
            .child(footer)
    }
}
#[cfg(test)]
mod tests {
    use super::{Action, END, Flow, LINKS, STEPS};
    #[test]
    fn visual_steps_wait_for_dependencies() {
        for (a, b) in LINKS {
            assert!(STEPS[a].end <= STEPS[b].start);
        }
        assert_eq!(STEPS.iter().filter(|s| s.active(7.)).count(), 3);
        assert!(STEPS.iter().all(|s| s.portion(END) == 1.));
    }
    #[test]
    fn can_pause_stop_and_replay() {
        let mut f = Flow::default();
        f.enter();
        f.change(Action::Toggle);
        assert_eq!(f.label(f.time()), "Paused");
        f.change(Action::Toggle);
        assert_eq!(f.label(f.time()), "Running");
        f.change(Action::Stop);
        assert_eq!(f.label(f.time()), "Stopped");
        f.change(Action::Replay);
        assert_eq!(f.label(f.time()), "Running");
    }
}
