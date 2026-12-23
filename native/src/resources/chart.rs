//! The last ten minutes of a resource as a chart (`chartPaths` in src/lib/resource-usage.ts): Agent
//! Studio's part under the rest, with a gap where nothing was read since the window was not seen.
use crate::{
    format::Millis,
    look::Tokens,
    model::resources::{Point, SPAN, Split},
};
use gpui_kit::{
    App, Bounds, IntoElement, PathBuilder, Pixels, Point as Place, Styled, Window, canvas, point,
    px,
};
use std::rc::Rc;

/// Readings further apart than this have a gap between them.
const GAP: Millis = 10_000;

/// A stretch without a gap: how far along the chart each reading is, all that was used then and
/// Agent Studio's part, each of one.
type Run = Vec<(f32, Split)>;

/// The stretches of `history` in the ten minutes before `now`. `share` answers what of a reading the
/// chart is of, of one, where that was read.
pub fn runs(history: &[Point], now: Millis, share: impl Fn(&Point) -> Option<Split>) -> Vec<Run> {
    let start = now - SPAN;
    let mut runs: Vec<Run> = Vec::new();
    let mut before = None;
    for reading in history.iter().filter(|reading| reading.at >= start) {
        let Some(split) = share(reading) else {
            before = None;
            continue;
        };
        let along = (reading.at - start) as f32 / SPAN as f32;
        let total = split.total.clamp(0., 1.);
        let split = Split {
            total,
            studio: split.studio.clamp(0., total),
        };
        match runs.last_mut() {
            Some(run) if before.is_some_and(|at| reading.at - at <= GAP) => {
                run.push((along, split))
            }
            _ => runs.push(vec![(along, split)]),
        }
        before = Some(reading.at);
    }
    // One reading alone is no line.
    runs.retain(|run| run.len() > 1);
    runs
}

/// How far within a corner of `radius` the side of a box is at `along` its width.
fn cut(along: Pixels, wide: Pixels, radius: Pixels) -> Pixels {
    let within = along.min(wide - along).max(px(0.));
    if within >= radius {
        return px(0.);
    }
    let (radius, across) = (radius.as_f32(), (radius - within).as_f32());
    px(radius - (radius * radius - across * across).max(0.).sqrt())
}

/// Where a chart's edges are drawn between two readings, so that its round corners show.
const CORNER: usize = 8;

/// The places along `run` where something is drawn: its readings, and more of them in the corners.
fn places(run: &Run, wide: Pixels, radius: Pixels) -> Vec<(Pixels, Split)> {
    let at = |along: f32| wide * along;
    let mut places = Vec::with_capacity(run.len() + CORNER * 2);
    for pair in run.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        places.push((at(from.0), from.1));
        let steps = (0..=CORNER).map(|step| radius * (step as f32 / CORNER as f32));
        let ends = steps.clone().chain(steps.map(|step| wide - step));
        let mut ends: Vec<Pixels> = ends
            .filter(|place| *place > at(from.0) && *place < at(to.0))
            .collect();
        ends.sort_by(|one, other| one.as_f32().total_cmp(&other.as_f32()));
        for place in ends {
            let share = f64::from((place - at(from.0)) / (at(to.0) - at(from.0)));
            let between = |from: f64, to: f64| from + (to - from) * share;
            let split = Split {
                total: between(from.1.total, to.1.total),
                studio: between(from.1.studio, to.1.studio),
            };
            places.push((place, split));
        }
    }
    places.extend(run.last().map(|last| (at(last.0), last.1)));
    places
}

fn draw(runs: &[Run], bounds: Bounds<Pixels>, look: &Tokens, window: &mut Window) {
    let (wide, high) = (bounds.size.width, bounds.size.height);
    let radius = look.radius_sm;
    let place = |along: Pixels, down: Pixels| bounds.origin + point(along, down);
    let down = |share: f64| high * (1. - share as f32);
    for run in runs {
        let places = places(run, wide, radius);
        let mut area = |share: fn(&Split) -> f64, color| {
            let mut path = PathBuilder::fill();
            let top = |(along, split): &(Pixels, Split)| {
                let within = cut(*along, wide, radius);
                place(*along, down(share(split)).max(within).min(high - within))
            };
            path.move_to(top(&places[0]));
            for at in &places[1..] {
                path.line_to(top(at));
            }
            for (along, _) in places.iter().rev() {
                path.line_to(place(*along, high - cut(*along, wide, radius)));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        area(|split| split.total, look.chart_rest);
        area(|split| split.studio, look.accent_strong);
        let line: Vec<Place<Pixels>> = run
            .iter()
            .map(|(along, split)| place(wide * *along, down(split.total)))
            .collect();
        let mut path = PathBuilder::stroke(px(1.));
        path.move_to(line[0]);
        for at in &line[1..] {
            path.line_to(*at);
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, look.text_muted);
        }
    }
}

/// `runs` over all of what holds it, within its round corners.
pub fn chart(runs: Vec<Run>, look: &Rc<Tokens>) -> impl IntoElement + use<> {
    let look = look.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window: &mut Window, _: &mut App| draw(&runs, bounds, &look, window),
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(at: Millis, total: f64, studio: f64) -> Point {
        let split = Split { total, studio };
        Point {
            at,
            cpu: split,
            memory: split,
            gpu: None,
        }
    }

    #[test]
    fn a_gap_parts_what_was_read_before_and_after() {
        let now = SPAN;
        let history = [
            // Older than the chart.
            reading(-2_000, 0.9, 0.9),
            reading(now - 30_000, 0.5, 0.1),
            reading(now - 28_000, 1., 0.2),
            // Twenty-six seconds without a reading.
            reading(now - 2_000, 0., 0.),
            reading(now, 0.2, 0.4),
        ];
        let runs = runs(&history, now, |point| Some(point.cpu));
        let split = |total, studio| Split { total, studio };
        assert_eq!(
            runs,
            [
                vec![(0.95, split(0.5, 0.1)), (0.953_333_3, split(1., 0.2))],
                // Agent Studio's part is never above the whole.
                vec![(0.996_666_67, split(0., 0.)), (1., split(0.2, 0.2))],
            ]
        );
        // Nothing read of a kind, nothing drawn, nor of one reading alone.
        assert!(super::runs(&history, now, |point| point.gpu).is_empty());
        assert!(super::runs(&history[4..], now, |point| Some(point.cpu)).is_empty());
    }

    #[test]
    fn a_chart_keeps_within_its_round_corners() {
        let wide = px(100.);
        let cut = |along: f32| cut(px(along), wide, px(6.)).as_f32();
        assert_eq!((cut(0.), cut(6.), cut(50.), cut(100.)), (6., 0., 0., 6.));
        assert!(cut(3.) > 0.7 && cut(3.) < 0.9);
        let split = Split {
            total: 1.,
            studio: 0.,
        };
        let run = vec![(0., split), (1., split)];
        let places = places(&run, wide, px(6.));
        let along: Vec<f32> = places.iter().map(|place| place.0.as_f32()).collect();
        assert!(along.is_sorted(), "{along:?}");
        assert!(along.contains(&3.) && along.contains(&97.));
    }
}
