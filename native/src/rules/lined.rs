//! Lined up: controls side by side stand on one line, those with an edge or a ground of their own have one height, and
//! rows of one kind below one another begin at one edge.
use super::{
    Breaks,
    clear::{is_box, is_in_sight},
    named::is_control,
    seen::{Look, told},
    tour::{kind, sign},
};
use agent_studio_markup::rules::Part;
use gpui_kit::{Bounds, Pixels, px};
use std::collections::HashMap;

/// Less than this nobody sees: a third of a pixel of the display.
const HAIR: Pixels = px(0.34);

pub fn breaks(look: &Look) -> Vec<(&Part, Breaks)> {
    let mut found = Vec::new();
    let mut within: HashMap<u64, Vec<(&Part, Bounds<Pixels>)>> = HashMap::new();
    for part in &look.parts {
        let (Some(around), Some(bounds)) = (part.around, is_in_sight(look, part)) else {
            continue;
        };
        // What the sheet puts somewhere by itself is in no row, and a word stands where the one before it ends.
        if part.flows || part.looks.as_ref().is_some_and(|looks| looks.absolute) {
            continue;
        }
        within.entry(around).or_default().push((part, bounds));
    }
    let mut boxes: Vec<_> = within.into_values().collect();
    boxes.sort_by_key(|own| look.at[&own[0].0.path]);
    for own in &boxes {
        for row in own.windows(2) {
            let [(one, bounds), (other, next)] = row else {
                continue;
            };
            let beside = next.left() >= bounds.right() - px(1.)
                && next.top() < bounds.bottom()
                && bounds.top() < next.bottom();
            // What the pointer is on has a ground for as long.
            let is_lit = bounds.contains(&look.pointer) || next.contains(&look.pointer);
            if !beside || is_lit || !is_control(one) || !is_control(other) {
                continue;
            }
            let high = (bounds.size.height - next.size.height).abs();
            let off = (bounds.center().y - next.center().y).abs();
            let differs = high > HAIR && is_box(one) && is_box(other);
            if differs || off > HAIR {
                let (own, after) = (sign(look, one), sign(look, other));
                let why = if off > HAIR {
                    "stand on one line"
                } else {
                    "are as high as one another"
                };
                let what = format!(
                    "{own}, {}, and {after} beside it, {}, do not {why}",
                    told(bounds),
                    told(next)
                );
                let alike = format!("row {} {}", kind(one), kind(other));
                found.push((
                    *other,
                    Breaks {
                        alike,
                        what: what.replace("do not are", "are not"),
                        by: f64::from(off.max(high).as_f32()),
                    },
                ));
            }
        }
        // The first of each row, by which the rows begin.
        let mut firsts: Vec<&(&Part, Bounds<Pixels>)> = Vec::new();
        let mut foot = px(f32::MIN);
        for one in own {
            if one.1.top() >= foot - px(1.) {
                firsts.push(one);
            }
            foot = foot.max(one.1.bottom());
        }
        for pair in firsts.windows(2) {
            let [(above, bounds), (below, next)] = pair else {
                continue;
            };
            // What belongs under another begins further in.
            let is_under = |part: &Part| part.sign.split(['.', '[']).any(|class| class == "sub");
            let is_alike = kind(above) == kind(below) && is_under(above) == is_under(below);
            if is_alike && (bounds.left() - next.left()).abs() > HAIR {
                let own = sign(look, below);
                let what = format!(
                    "{own}, {}, does not begin where the one above it does, {}",
                    told(next),
                    told(bounds)
                );
                found.push((
                    *below,
                    Breaks {
                        alike: format!("column {}", kind(above)),
                        what,
                        by: f64::from((bounds.left() - next.left()).abs().as_f32()),
                    },
                ));
            }
        }
    }
    found
}

/// In a dialog as anywhere else.
#[gpui_kit::test]
fn what_is_less_high_than_what_is_beside_it_is_seen(cx: &mut gpui_kit::TestAppContext) {
    use crate::kit::el;
    for (high, count) in [(28, 1), (32, 0)] {
        let look = super::seen::look_of(
            move || {
                let button = |sign: &'static str, name: &'static str, high: u32| {
                    let own = format!("width:60px;height:{high}px;background:#338844");
                    el(sign).key(name).says(name).style(own).press(|_, _, _| {})
                };
                let row = el("div").style("display:flex;align-items:center;gap:8px;margin:40px");
                let row = row.child(button("button.go", "Go", 32));
                let row = row.child(button("button.ib", "More", high));
                vec![el("section.dialog").key("asks").child(row)]
            },
            cx,
        );
        assert_eq!(breaks(&look).len(), count, "{high} beside 32");
    }
}
