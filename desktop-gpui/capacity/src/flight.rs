//! Device-aligned chat-message wire. The window paints the visible stretch at
//! each frame instead of preparing the HTML client's mask keyframes.
use serde::Serialize;
use std::f64::consts::{FRAC_PI_2, PI};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct End {
    pub point: Point,
    pub left: f64,
    pub shown: bool,
}
impl End {
    pub fn row(x: f64, left: f64, top: f64, height: f64, min: f64, max: f64) -> Self {
        let (y, shown) = if top + height <= min + 2. {
            (min, false)
        } else if top >= max - 2. {
            (max, false)
        } else {
            (top + height / 2., true)
        };
        Self {
            point: Point { x, y },
            left,
            shown,
        }
    }
    fn above(self, offset: f64) -> Self {
        Self {
            point: Point {
                x: self.point.x,
                y: self.point.y - offset,
            },
            shown: false,
            ..self
        }
    }
}
const LINE: f64 = 1.5;
const CORNER: f64 = 4.;
const HOLD: f64 = 240.;
const SETTLE: f64 = 180.;
const GAP: f64 = 6.;

#[derive(Debug)]
enum Stretch {
    Line(Point, Point),
    Corner {
        centre: Point,
        radius: f64,
        start: f64,
        turn: f64,
    },
}
impl Stretch {
    fn length(&self) -> f64 {
        match *self {
            Self::Line(a, b) => (a.x - b.x).hypot(a.y - b.y),
            Self::Corner { radius, turn, .. } => radius * turn.abs(),
        }
    }
    fn at(&self, along: f64) -> Point {
        let length = self.length();
        let u = if length > 0. {
            (along / length).clamp(0., 1.)
        } else {
            0.
        };
        match *self {
            Self::Line(a, b) => Point {
                x: a.x + u * (b.x - a.x),
                y: a.y + u * (b.y - a.y),
            },
            Self::Corner {
                centre,
                radius,
                start,
                turn,
            } => {
                let theta = start + u * turn;
                Point {
                    x: centre.x + radius * theta.cos(),
                    y: centre.y + radius * theta.sin(),
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct Flight {
    stretches: Vec<Stretch>,
    length: f64,
    starts: bool,
    pub lands: bool,
    pub line: f64,
    pub arrives: u64,
    pub total: u64,
}
pub struct Frame {
    pub points: Vec<Point>,
    pub head: Point,
    pub opacity: f64,
}
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}
fn ease(t: f64) -> f64 {
    if t < 0.5 {
        4. * t.powi(3)
    } else {
        1. - (-2. * t + 2.).powi(3) / 2.
    }
}
impl Flight {
    /// Coordinates are logical viewport pixels, including the layer offset.
    pub fn new(sender: Option<End>, reader: Option<End>, ratio: f64, edge: f64) -> Option<Self> {
        let from = sender.or_else(|| reader.filter(|e| e.shown).map(|e| e.above(34.)))?;
        let to = reader.or_else(|| sender.filter(|e| e.shown).map(|e| e.above(30.)))?;
        if !from.shown && !to.shown {
            return None;
        }
        let dots = round(LINE * ratio).max(1.);
        let line = if ratio > 0. { dots / ratio } else { LINE };
        let edge_at = |v: f64| {
            if ratio > 0. {
                round(v * ratio) / ratio
            } else {
                v
            }
        };
        let centre = |v: f64| {
            if ratio > 0. {
                (round(v * ratio - dots / 2.) + dots / 2.) / ratio
            } else {
                v
            }
        };
        let x = centre((from.left.min(to.left) - GAP).max(edge));
        let sx = edge_at(from.point.x);
        let ex = edge_at(to.point.x);
        let sy = if from.shown {
            centre(from.point.y)
        } else {
            edge_at(from.point.y)
        };
        let ey = if to.shown {
            centre(to.point.y)
        } else {
            edge_at(to.point.y)
        };
        let rise = ey - sy;
        if !rise.is_finite() || rise.abs() < 1. {
            return None;
        }
        let dir = rise.signum();
        let radius = |end: f64| CORNER.min(end - x).min(rise.abs() / 2.).max(0.);
        let r1 = if from.shown { radius(sx) } else { 0. };
        let r2 = if to.shown { radius(ex) } else { 0. };
        let top = sy + dir * r1;
        let bottom = ey - dir * r2;
        let mut stretches = Vec::with_capacity(5);
        if from.shown {
            stretches.push(Stretch::Line(
                Point { x: sx, y: sy },
                Point { x: x + r1, y: sy },
            ));
            if r1 > 0. {
                stretches.push(Stretch::Corner {
                    centre: Point { x: x + r1, y: top },
                    radius: r1,
                    start: -dir * FRAC_PI_2,
                    turn: -dir * FRAC_PI_2,
                });
            }
        }
        let pad = line / 2. + 1.;
        let upper = if from.shown {
            edge_at(sy + dir * r1.max(pad))
        } else {
            sy
        };
        let lower = if to.shown {
            edge_at(ey - dir * r2.max(pad))
        } else {
            ey
        };
        if dir * (lower - upper) > 0. {
            stretches.push(Stretch::Line(Point { x, y: top }, Point { x, y: bottom }));
        }
        if to.shown {
            if r2 > 0. {
                stretches.push(Stretch::Corner {
                    centre: Point {
                        x: x + r2,
                        y: bottom,
                    },
                    radius: r2,
                    start: PI,
                    turn: -dir * FRAC_PI_2,
                });
            }
            stretches.push(Stretch::Line(
                Point { x: x + r2, y: ey },
                Point { x: ex, y: ey },
            ));
        }
        let length = stretches.iter().map(Stretch::length).sum::<f64>();
        if !length.is_finite() || length < 1. {
            return None;
        }
        let arrives = round((260. + length * 0.9).clamp(340., 820.)) as u64;
        let retract = round((200. + length * 0.4).clamp(240., 480.)) as u64;
        Some(Self {
            stretches,
            length,
            starts: from.shown,
            lands: to.shown,
            line,
            arrives,
            total: arrives + HOLD as u64 + retract,
        })
    }
    fn at(&self, offset: f64) -> Point {
        let mut along = offset.clamp(0., self.length);
        for stretch in &self.stretches {
            let length = stretch.length();
            if along <= length {
                return stretch.at(along);
            }
            along -= length;
        }
        self.stretches
            .last()
            .expect("nonempty flight")
            .at(self.length)
    }
    pub fn frame(&self, ms: f64) -> Frame {
        let arrival = self.arrives as f64;
        let t = (ms / arrival).clamp(0., 1.);
        let until = ease(t) * self.length;
        let start = arrival + HOLD;
        let gone = ((ms - start) / (self.total as f64 - start))
            .clamp(0., 1.)
            .powi(2)
            * self.length;
        let head = self.at(until);
        let opacity = if ms > arrival {
            if self.lands {
                (1. - (ms - arrival) / SETTLE).max(0.)
            } else {
                0.
            }
        } else {
            let fade_in = (t / if self.starts { 0.1 } else { 0.3 }).clamp(0., 1.);
            if self.lands {
                fade_in
            } else {
                fade_in.min((1. - t) / 0.3)
            }
        };
        let mut points = Vec::with_capacity(22);
        let mut offset = 0.;
        if until > gone {
            points.push(self.at(gone));
            for stretch in &self.stretches {
                let length = stretch.length();
                let n = if matches!(stretch, Stretch::Line(..)) {
                    1
                } else {
                    8
                };
                for i in 1..=n {
                    let distance = length * i as f64 / n as f64;
                    if offset + distance > gone && offset + distance < until {
                        points.push(stretch.at(distance));
                    }
                }
                offset += length;
                if offset >= until {
                    break;
                }
            }
            points.push(head);
        }
        Frame {
            points,
            head,
            opacity,
        }
    }
}
