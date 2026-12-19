//! WorkMark, GaugeMark and HourglassMark use the paths from 1.x, at fixed
//! layout bounds. Only live work animates. No SVG document contains animation.
use super::*;
use pc::{Kind, MarkKind};

fn tween(t: f32, keys: &[(f32, f32)]) -> f32 {
    for pair in keys.windows(2) {
        let ((a, x), (b, y)) = (pair[0], pair[1]);
        if t <= b {
            let u = ((t - a) / (b - a)).clamp(0., 1.);
            return x + (y - x) * u * u * (3. - 2. * u);
        }
    }
    keys.last().map_or(0., |k| k.1)
}
fn shifted(x: f32, y: f32, sz: f32) -> Transformation {
    Transformation::translate(point(control_px(sz * x / 24.), control_px(sz * y / 24.)))
}
fn pivot(deg: f32, x: f32, y: f32, sz: f32) -> Transformation {
    let angle = deg.to_radians();
    let (s, c) = angle.sin_cos();
    let (x, y) = (x - 12., y - 12.);
    shifted(x - c * x + s * y, y - s * x - c * y, sz).with_rotation(radians(angle))
}
fn glass(d: Div, sz: f32, tint: u32, step: Option<f32>) -> Div {
    let t = step.unwrap_or(0.35);
    let angle = tween(t, &[(0.72, 0.), (0.92, 180.)]).to_radians();
    let drain = (t / 0.7).clamp(0., 1.);
    let pile = tween(t, &[(0.82, 0.), (0.92, -3.8)]);
    let stream = tween(t, &[(0., 0.), (0.03, 1.), (0.64, 1.), (0.7, 0.)]);
    let mut d = d;
    for (part, scale, base, dy, alpha) in [
        ("pc-glass", 1., 0., 0., 1.),
        ("pc-top", (1. - drain).sqrt(), -2., 0., 1.),
        ("pc-pile", drain.sqrt(), 8.6, pile, 1.),
        ("pc-stream", 1., 0., 0., stream),
    ] {
        if scale == 0. || alpha == 0. {
            continue;
        }
        let offset = base * (1. - scale) + dy;
        let transform = shifted(-angle.sin() * offset, angle.cos() * offset, sz)
            .with_scaling(size(scale, scale))
            .with_rotation(radians(angle))
            .with_alpha(alpha);
        d = d.child(layer(part, sz, tint, transform))
    }
    d
}
fn layer(part: &str, sz: f32, tint: u32, transform: Transformation) -> Div {
    div()
        .absolute()
        .inset_0()
        .child(icon(part, sz, tint).with_transformation(transform))
}
fn paint(
    mut d: Div,
    kind: MarkKind,
    measuring: Option<bool>,
    sz: f32,
    tint: u32,
    step: Option<f32>,
) -> Div {
    let t = step.unwrap_or_default();
    let still = Transformation::default();
    let put = |part, transform| layer(part, sz, tint, transform);
    match kind {
        MarkKind::Waiting => return glass(d, sz, tint, step),
        MarkKind::Reserving => {
            let angle = match (measuring, step) {
                (Some(true), Some(_)) => tween(
                    t,
                    &[
                        (0., 0.),
                        (0.14, 12.),
                        (0.3, -10.),
                        (0.46, 7.),
                        (0.62, -7.),
                        (0.8, 14.),
                        (1., 0.),
                    ],
                ),
                (Some(false), Some(_)) => tween(t, &[(0., -128.), (0.5, -108.), (1., -128.)]),
                (Some(false), None) => -120.,
                _ => 0.,
            };
            d = d
                .child(put("pc-dial", still))
                .child(put("pc-hand", pivot(angle, 12., 14., sz)))
        }
        MarkKind::Build => {
            let angle = tween(
                t,
                &[
                    (0., 0.),
                    (0.14, -24.),
                    (0.22, 9.),
                    (0.36, -20.),
                    (0.44, 9.),
                    (0.56, 0.),
                ],
            );
            d = d.child(put("pc-hammer", pivot(angle, 3.84, 20.16, sz)))
        }
        MarkKind::Tests => {
            let angle = if step.is_some() {
                tween((t * 17.).fract(), &[(0., -7.), (0.5, 7.), (1., -7.)])
            } else {
                0.
            };
            let bubble = (t * 30.).fract();
            let alpha = tween(bubble, &[(0., 0.), (0.18, 1.), (0.62, 1.), (0.88, 0.)]);
            let rise =
                shifted(0., 24. * (0.26 - 0.44 * (bubble / 0.88).min(1.)), sz).with_alpha(alpha);
            d = d
                .child(put("pc-flask", still))
                .child(put("pc-surface", pivot(angle, 12., 15., sz)))
                .child(put("pc-bubble", if step.is_none() { still } else { rise }))
        }
        MarkKind::Game => {
            let angle = tween(
                t,
                &[(0., 0.), (0.12, -9.), (0.28, 8.), (0.44, -5.), (0.64, 0.)],
            );
            d = d.child(put("pc-pad", pivot(angle, 12., 13.92, sz)))
        }
        MarkKind::Train => {
            let dy = tween(
                t,
                &[
                    (0., 0.),
                    (0.12, -1.2),
                    (0.24, 0.24),
                    (0.34, -0.72),
                    (0.46, 0.),
                ],
            );
            d = d
                .child(put("pc-rails", still))
                .child(put("pc-car", shifted(0., dy, sz)))
        }
        MarkKind::Turn => d = d.child(put("flag", still)),
    }
    d
}

pub(super) fn mark(
    kind: MarkKind,
    measuring: Option<bool>,
    sz: f32,
    tint: u32,
    motion: bool,
) -> AnyElement {
    let d = div().flex_none().relative().size(control_px(sz));
    let period = match kind {
        MarkKind::Waiting => 3000,
        MarkKind::Reserving if measuring == Some(false) => 5200,
        MarkKind::Reserving if measuring == Some(true) => 1900,
        MarkKind::Build => 2400,
        MarkKind::Tests => 51000,
        MarkKind::Game => 2600,
        MarkKind::Train => 1100,
        _ => 0,
    };
    if !motion || period == 0 {
        return paint(d, kind, measuring, sz, tint, None).into_any_element();
    }
    d.with_animation(
        ("pc-live", period as usize),
        Animation::new(Duration::from_millis(period)).repeat_synced(),
        move |d, t| paint(d, kind, measuring, sz, tint, Some(t)),
    )
    .into_any_element()
}

pub(super) fn work(kind: Kind, sz: f32, tint: u32) -> AnyElement {
    mark(
        match kind {
            Kind::Measuring => MarkKind::Reserving,
            Kind::Build => MarkKind::Build,
            Kind::Tests => MarkKind::Tests,
            Kind::Game => MarkKind::Game,
            Kind::Turn => MarkKind::Turn,
            Kind::Train => MarkKind::Train,
        },
        None,
        sz,
        tint,
        false,
    )
}
