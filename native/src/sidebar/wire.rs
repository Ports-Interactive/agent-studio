//! How a message one chat sends another travels in the sidebar (src/lib/sidebar-motion.ts): a wire
//! drawn from its sender's row along a rail left of the rows and into its reader's, led by a point;
//! once in, it holds a moment and then runs into its reader. This says where it lies and how much of
//! it shows when; flights.rs draws it.
use crate::format::Millis;
use std::f32::consts::{FRAC_PI_2, PI};

/// How long after it was sent a message still travels when the window first hears of it.
pub const FRESH: Millis = 4_000;
/// How long the leading point takes to fade once it plugs in.
pub const SETTLE: f32 = 180.;
/// How thick the line is, before it takes whole device pixels.
const LINE: f32 = 1.5;
/// How round its corners are.
const CORNER: f32 = 4.;
/// How long it holds once in, before it runs into its reader.
const HOLD: f32 = 240.;
/// How far left of the rows it joins its rail runs, clear of the bar that marks the open chat's row.
pub const RAIL_GAP: f32 = 6.;
/// The rail never runs further left than this.
const EDGE: f32 = 2.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// An end of a wire, and whether its row is on screen: past the list's edge is where the wire enters
/// or leaves, faded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    pub at: Point,
    pub shown: bool,
}

/// Where the rail runs for rows whose left edges are given.
pub fn rail(lefts: &[f32]) -> f32 {
    let least = lefts.iter().copied().reduce(f32::min);
    least.map_or(EDGE, |least| (least - RAIL_GAP).max(EDGE))
}

/// Where an end lies: `at` while its row, from `top` to `bottom`, is on screen between `list`'s
/// edges, else that point moved to the nearer edge.
pub fn end(at: Point, (top, bottom): (f32, f32), list: (f32, f32)) -> End {
    let past = |y: f32| End {
        at: Point { x: at.x, y },
        shown: false,
    };
    if bottom <= list.0 + 2. {
        past(list.0)
    } else if top >= list.1 - 2. {
        past(list.1)
    } else {
        End { at, shown: true }
    }
}

/// Where a wire enters when its sender has no row: down the rail from just above its reader's.
pub fn drop_from(to: Point) -> End {
    End {
        at: Point {
            x: to.x,
            y: to.y - 34.,
        },
        shown: false,
    }
}

/// Where a wire leaves when its reader has no row: up the rail from its sender's.
pub fn lift_to(from: Point) -> End {
    End {
        at: Point {
            x: from.x,
            y: from.y - 30.,
        },
        shown: false,
    }
}

/// A stretch of the wire's way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stretch {
    Straight {
        from: Point,
        to: Point,
    },
    /// A quarter turn round `centre`, from the angle `from` by `turn`.
    Bend {
        centre: Point,
        radius: f32,
        from: f32,
        turn: f32,
    },
}

impl Stretch {
    pub fn length(&self) -> f32 {
        match self {
            Self::Straight { from, to } => (to.x - from.x).hypot(to.y - from.y),
            Self::Bend { radius, turn, .. } => turn.abs() * radius,
        }
    }

    pub fn at(&self, along: f32) -> Point {
        let length = self.length();
        let share = if length > 0. { along / length } else { 0. };
        match *self {
            Self::Straight { from, to } => Point {
                x: from.x + (to.x - from.x) * share,
                y: from.y + (to.y - from.y) * share,
            },
            Self::Bend {
                centre,
                radius,
                from,
                turn,
            } => {
                let angle = from + turn * share;
                Point {
                    x: centre.x + radius * angle.cos(),
                    y: centre.y + radius * angle.sin(),
                }
            }
        }
    }
}

/// The device's pixels under the sidebar, which the wire keeps its straight parts on: how many there
/// are to a pixel.
fn on_edge(value: f32, ratio: f32) -> f32 {
    (value * ratio).round() / ratio
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wire {
    pub stretches: Vec<Stretch>,
    /// How thick it is: whole device pixels, so its straight parts show sharp.
    pub line: f32,
    length: f32,
    /// When it reaches its reader's row, whose envelope then shows, from its start in milliseconds.
    pub arrives: f32,
    /// When the last of it has gone.
    pub total: f32,
    /// How fast it fades in, and whether it fades out as it reaches the list's edge.
    rise: f32,
    leaves: bool,
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4. * t.powi(3)
    } else {
        1. - (-2. * t + 2.).powi(3) / 2.
    }
}

impl Wire {
    /// The wire from `from` out to `rail`, round a corner, along it, and round another into `to`:
    /// none where neither row is on screen, or both ends meet.
    pub fn new(from: End, to: End, rail: f32, ratio: f32) -> Option<Self> {
        if !from.shown && !to.shown {
            return None;
        }
        let dots = (LINE * ratio).round().max(1.);
        // The middle of a straight stroke whose edges fall between two pixels.
        let middle = |value: f32| ((value * ratio - dots / 2.).round() + dots / 2.) / ratio;
        let height = |end: End| {
            if end.shown {
                middle(end.at.y)
            } else {
                on_edge(end.at.y, ratio)
            }
        };
        let x = middle(rail);
        let (start, stop) = (on_edge(from.at.x, ratio), on_edge(to.at.x, ratio));
        let (top, bottom) = (height(from), height(to));
        let rise = bottom - top;
        if rise.abs() < 1. {
            return None;
        }
        let down = rise.signum();
        let corner = |end: f32| CORNER.min(end - x).min(rise.abs() / 2.).max(0.);
        let first = if from.shown { corner(start) } else { 0. };
        let last = if to.shown { corner(stop) } else { 0. };
        let mut stretches = Vec::new();
        if from.shown {
            stretches.push(Stretch::Straight {
                from: Point { x: start, y: top },
                to: Point {
                    x: x + first,
                    y: top,
                },
            });
            if first > 0. {
                stretches.push(Stretch::Bend {
                    centre: Point {
                        x: x + first,
                        y: top + down * first,
                    },
                    radius: first,
                    from: -down * FRAC_PI_2,
                    turn: -down * FRAC_PI_2,
                });
            }
        }
        stretches.push(Stretch::Straight {
            from: Point {
                x,
                y: top + down * first,
            },
            to: Point {
                x,
                y: bottom - down * last,
            },
        });
        if to.shown {
            if last > 0. {
                stretches.push(Stretch::Bend {
                    centre: Point {
                        x: x + last,
                        y: bottom - down * last,
                    },
                    radius: last,
                    from: PI,
                    turn: -down * FRAC_PI_2,
                });
            }
            stretches.push(Stretch::Straight {
                from: Point {
                    x: x + last,
                    y: bottom,
                },
                to: Point { x: stop, y: bottom },
            });
        }
        let length: f32 = stretches.iter().map(Stretch::length).sum();
        if length < 1. {
            return None;
        }
        let arrives = (260. + length * 0.9).clamp(340., 820.).round();
        let retract = (200. + length * 0.4).clamp(240., 480.).round();
        Some(Self {
            stretches,
            line: dots / ratio,
            length,
            arrives,
            total: arrives + HOLD + retract,
            rise: if from.shown { 0.1 } else { 0.3 },
            leaves: !to.shown,
        })
    }

    /// The part of it that shows `ms` after its start, from its tail to its point, along its way.
    pub fn shown(&self, ms: f32) -> (f32, f32) {
        let out = self.arrives + HOLD;
        let gone = ((ms - out) / (self.total - out)).clamp(0., 1.).powi(2);
        let drawn = ease_in_out((ms / self.arrives).clamp(0., 1.));
        (self.length * gone, self.length * drawn)
    }

    pub fn at(&self, along: f32) -> Point {
        let mut along = along.clamp(0., self.length);
        for stretch in &self.stretches {
            let length = stretch.length();
            if along <= length {
                return stretch.at(along);
            }
            along -= length;
        }
        let last = self.stretches.last().expect("a wire has a way");
        last.at(last.length())
    }

    /// The point that leads it, and how strongly it shows: it fades in as it leaves its sender,
    /// more slowly from the list's edge, and out at the edge or as it plugs in.
    pub fn head(&self, ms: f32) -> Option<(Point, f32)> {
        let at = self.at(self.shown(ms).1);
        if ms >= self.arrives {
            let left = 1. - (ms - self.arrives) / SETTLE;
            let left = if self.leaves { 0. } else { left };
            return (left > 0.).then_some((at, left));
        }
        let share = ms / self.arrives;
        let out = if self.leaves { (1. - share) / 0.3 } else { 1. };
        Some((at, (share / self.rise).min(out).clamp(0., 1.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(x: f32, y: f32) -> End {
        End {
            at: Point { x, y },
            shown: true,
        }
    }

    fn hidden(x: f32, y: f32) -> End {
        End {
            shown: false,
            ..shown(x, y)
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn a_wire_is_one_stroke_with_rounded_corners() {
        let wire = Wire::new(shown(49., 300.), shown(49., 120.), 37., 2.).unwrap();
        // Out of its sender's row, round a corner, up the rail, round another and into its reader.
        let length = 15.5 + 4. * PI + 172.;
        assert!(near(wire.length, length));
        assert_eq!(wire.line, 1.5);
        assert_eq!(wire.arrives, (260. + length * 0.9).round());
        assert_eq!(
            wire.total,
            wire.arrives + HOLD + (200. + length * 0.4).round()
        );
        let on_it = |at: Point| {
            let round = |y: f32| near((at.x - 41.25).hypot(at.y - y), 4.);
            near(at.y, 300.25)
                || near(at.y, 120.25)
                || near(at.x, 37.25)
                || round(296.25)
                || round(124.25)
        };
        for step in 0..=100 {
            let (tail, head) = wire.shown(wire.total * step as f32 / 100.);
            assert!(tail <= head);
            assert!(on_it(wire.at(head)), "{:?}", wire.at(head));
        }
        assert_eq!(wire.shown(0.), (0., 0.));
        assert_eq!(wire.shown(wire.arrives), (0., wire.length));
        // Nothing moves while it holds, and then it runs in from its tail.
        assert_eq!(wire.shown(wire.arrives + HOLD), (0., wire.length));
        assert_eq!(wire.shown(wire.total), (wire.length, wire.length));
        // The point fades in, leads it, and fades once in.
        assert_eq!(wire.head(0.).unwrap().1, 0.);
        assert_eq!(wire.head(wire.arrives / 2.).unwrap().1, 1.);
        assert_eq!(wire.head(wire.arrives).unwrap().1, 1.);
        assert!(near(wire.head(wire.arrives + SETTLE / 2.).unwrap().1, 0.5));
        assert_eq!(wire.head(wire.arrives + SETTLE), None);
        let short = Wire::new(shown(49., 300.), shown(49., 270.), 37., 2.).unwrap();
        assert_eq!(short.arrives, 340.);
    }

    #[test]
    fn an_end_off_screen_is_where_the_rail_meets_the_edge() {
        let entering = Wire::new(hidden(49., 40.), shown(49., 120.), 37., 1.).unwrap();
        assert_eq!(entering.stretches.len(), 3);
        assert_eq!(entering.at(0.).y, 40.);
        assert_eq!(entering.head(0.).unwrap().1, 0.);
        let leaving = Wire::new(shown(49., 300.), hidden(49., 40.), 37., 1.).unwrap();
        assert_eq!(leaving.stretches.len(), 3);
        assert_eq!(leaving.head(leaving.arrives), None);
        assert!(leaving.head(leaving.arrives - 1.).unwrap().1 < 0.02);
        assert_eq!(
            Wire::new(hidden(49., 300.), hidden(49., 40.), 37., 1.),
            None
        );
        assert_eq!(
            Wire::new(shown(49., 300.), shown(49., 300.5), 37., 2.),
            None
        );
    }

    #[test]
    fn its_straight_parts_fall_on_the_device_s_pixels() {
        let wire = Wire::new(shown(49.2, 300.4), shown(49.1, 120.3), 37.1, 1.5).unwrap();
        assert!(near(wire.line, 4. / 3.));
        let whole = |value: f32| near(value * 1.5, (value * 1.5).round());
        for stretch in &wire.stretches {
            let Stretch::Straight { from, to } = stretch else {
                continue;
            };
            let edge = wire.line / 2.;
            if from.x == to.x {
                assert!(whole(from.x - edge) && whole(from.x + edge));
            } else {
                assert!(whole(from.y - edge) && whole(from.y + edge));
            }
        }
    }

    #[test]
    fn an_end_lies_on_screen_or_at_the_list_s_edge() {
        let at = Point { x: 200., y: 250. };
        let list = (100., 400.);
        assert_eq!(end(at, (240., 260.), list), shown(200., 250.));
        assert_eq!(end(at, (40., 60.), list), hidden(200., 100.));
        assert_eq!(end(at, (440., 460.), list), hidden(200., 400.));
        assert_eq!(drop_from(at), hidden(200., 216.));
        assert_eq!(lift_to(at), hidden(200., 220.));
        // The rail runs left of both rows, never past the edge.
        assert_eq!(rail(&[43., 43.]), 37.);
        assert_eq!(rail(&[43., 10.]), 4.);
        assert_eq!(rail(&[5.]), 2.);
        assert_eq!(rail(&[]), 2.);
    }
}
