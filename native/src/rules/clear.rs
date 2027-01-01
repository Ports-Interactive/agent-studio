//! Nothing covers or spills: what shows is whole, in its own box, and nothing lies on it. The same tells whether a
//! window of another size has room for what is in it.
use super::{
    Breaks,
    named::is_control,
    seen::{Letter, Look, holds, shared, told},
    tour::sign,
};
use agent_studio_markup::rules::Part;
use gpui_kit::{Bounds, Overflow, Pixels, Point, accesskit::Role, point, px};

/// How far a letter reaches out of its own room by its shape, as the foot of a `j` does.
const SHAPE: Pixels = px(2.5);

/// How much room a row has at its edges around what fills it.
const EDGE: Pixels = px(3.);

/// Whether `part` is what is moved by its own ground.
pub fn pans(part: &Part) -> bool {
    ["div.w-canvas", "div.cx-web", "div.scene"]
        .iter()
        .any(|one| part.sign.starts_with(one))
}

/// Whether `part` lies on such a ground.
fn is_panned(look: &Look, part: &Part) -> bool {
    look.stands(part).skip(1).any(pans)
}

/// Whether its reader can bring what is out of sight of `bounds` in `part` into it, across or down.
fn scrolls(look: &Look, part: &Part, bounds: &Bounds<Pixels>) -> [bool; 2] {
    if is_panned(look, part) {
        return [true; 2];
    }
    let mut both = look.scrolls_on(bounds);
    for own in look.stands(part) {
        let Some(looks) = &own.looks else { continue };
        both[0] |= looks.scrolls[0];
        both[1] |= looks.scrolls[1] || own.scrolls;
        let over = &looks.style.overflow;
        both[0] |= over.x == Some(Overflow::Scroll);
        both[1] |= over.y == Some(Overflow::Scroll);
    }
    both
}

/// Whether it stands where it is by an edge of what it is in, over the others there.
fn floats(part: &Part) -> bool {
    part.looks.as_ref().is_some_and(|looks| looks.absolute)
}

/// Whether it has a ground or an edge of its own that one sees.
pub fn is_box(part: &Part) -> bool {
    let Some(looks) = &part.looks else {
        return false;
    };
    let widths = &looks.style.border_widths;
    let edge = [&widths.top, &widths.right, &widths.bottom, &widths.left]
        .into_iter()
        .any(Option::is_some);
    !looks.layers.is_empty() || looks.border.is_some_and(|color| color.a > 0.) && edge
}

pub fn is_in_sight(look: &Look, part: &Part) -> Option<Bounds<Pixels>> {
    let bounds = part.bounds?;
    let seen = bounds.intersect(&part.shows);
    let shows = |own: &Part| own.looks.as_ref().is_some_and(|looks| looks.opacity > 0.);
    let is_visible = part.looks.as_ref()?.letters.visible && look.stands(part).all(shows);
    // A hair of what stands in the next line out of sight is not to be seen.
    (is_visible && seen.size.width > px(1.) && seen.size.height > px(1.)).then_some(bounds)
}

/// Something that lies on something else.
pub struct Covers<'a> {
    pub over: &'a Part,
    /// What is under it, where that is known.
    pub under: Option<&'a Part>,
    pub breaks: Breaks,
}

/// What has no room: it is cut, or leaves its box or the window.
pub fn cramped(look: &Look) -> Vec<(&Part, Breaks)> {
    let mut found = Vec::new();
    cut(look, &mut found);
    leaves(look, &mut found);
    found
}

/// Text that ends in the middle of a letter, or of the height of a line.
fn cut<'a>(look: &'a Look, found: &mut Vec<(&'a Part, Breaks)>) {
    let dimmed = look.dimmed();
    for Letter { bounds, mask, .. } in look.letters.iter().filter(|own| own.order > dimmed) {
        let seen = shared(bounds, mask);
        // A hair of a letter is not to be seen.
        if seen.width <= px(1.) || seen.height <= px(1.) {
            continue;
        }
        let across = bounds.size.width - seen.width;
        let down = bounds.size.height - seen.height;
        if across <= SHAPE && down <= SHAPE {
            continue;
        }
        let at = bounds.intersect(mask).center();
        let Some(part) = look.holds(at) else { continue };
        let is_on_ground =
            |own: &Part| pans(own) && own.bounds.is_some_and(|own| own.contains(&at));
        let [sideways, along] = match look.parts.iter().any(is_on_ground) {
            true => [true; 2],
            false => scrolls(look, part, bounds),
        };
        let is_cut = across > SHAPE && !sideways || down > SHAPE && !along;
        if !is_cut {
            continue;
        }
        let own = sign(look, part);
        let mut texts = look.texts.iter().filter(|(_, own)| own.contains(&at));
        let text: String = texts
            .next()
            .map(|(text, _)| text.chars().take(50).collect())
            .unwrap_or_default();
        let what = format!(
            "\"{text}\" in {own} is cut in the middle of a letter, by {:.1} across and {:.1} down, at {}",
            across.as_f32(),
            down.as_f32(),
            told(mask)
        );
        found.push((
            part,
            Breaks {
                alike: format!("cut {own}"),
                what,
                by: f64::from(across.max(down).as_f32()),
            },
        ));
    }
}

/// What leaves the window, or the box it is in.
fn leaves<'a>(look: &'a Look, found: &mut Vec<(&'a Part, Breaks)>) {
    let room = Bounds::new(point(px(0.), px(0.)), look.room);
    for part in &look.parts {
        let Some(bounds) = is_in_sight(look, part) else {
            continue;
        };
        let is_thing = is_control(part) || is_box(part) || !part.text.is_empty();
        if !is_thing || part.draws {
            continue;
        }
        let [sideways, along] = scrolls(look, part, &bounds);
        let beyond = |outer: &Bounds<Pixels>| -> [Pixels; 2] {
            let across = (outer.left() - bounds.left()).max(bounds.right() - outer.right());
            let down = (outer.top() - bounds.top()).max(bounds.bottom() - outer.bottom());
            [across, down]
        };
        let [across, down] = beyond(&room);
        let own = sign(look, part);
        if across > px(1.) && !sideways || down > px(1.) && !along {
            let what = format!("{own} leaves the window: {}", told(&bounds));
            found.push((
                part,
                Breaks {
                    alike: format!("window {own}"),
                    what,
                    by: f64::from(across.max(down).as_f32()),
                },
            ));
            continue;
        }
        if floats(part) || is_panned(look, part) {
            continue;
        }
        // The nearest one around it whose edges one sees.
        let mut around = look
            .stands(part)
            .skip(1)
            .take_while(|own| !floats(own) || is_box(own));
        let Some(outer) = around.find(|own| is_box(own)) else {
            continue;
        };
        let Some(edges) = outer.bounds else { continue };
        let [sideways, along] = {
            let mut both = look.scrolls_on(&bounds);
            for own in look.stands(part).skip(1) {
                let one = own.looks.as_ref().map_or([false; 2], |own| own.scrolls);
                both = [both[0] || one[0], both[1] || one[1] || own.scrolls];
                if own.path == outer.path {
                    break;
                }
            }
            both
        };
        let [across, down] = beyond(&edges);
        if across > px(1.) && !sideways || down > px(1.) && !along {
            let what = format!(
                "{own}, {}, spills out of {}, {}",
                told(&bounds),
                sign(look, outer),
                told(&edges)
            );
            found.push((
                part,
                Breaks {
                    alike: format!("box {own}"),
                    what,
                    by: f64::from(across.max(down).as_f32()),
                },
            ));
        }
    }
}

/// How far two lie on one another: the smaller of across and down, since that is what one would have to go.
fn depth(on: gpui_kit::Size<Pixels>) -> f64 {
    f64::from(on.width.min(on.height).as_f32())
}

/// What lies on text, as one sees it: other letters, an icon, or something filled. And a control that lies on another,
/// but for one that is a part of that: it stands in it, or in the row that one fills, as the button at its end.
pub fn covers(look: &Look) -> Vec<Covers<'_>> {
    let mut found = Vec::new();
    let found = &mut found;
    let text_at = |at: Point<Pixels>| -> String {
        let mut texts = look.texts.iter().filter(|(_, own)| own.contains(&at));
        texts
            .next()
            .map(|(text, _)| text.chars().take(50).collect())
            .unwrap_or_default()
    };
    let mut seen: Vec<&Letter> = Vec::new();
    for letter in look.letters.iter().filter(|own| own.is_in_sight()) {
        let at = letter.bounds.center();
        if look.is_pointed_out(at) {
            continue;
        }
        let Some(ground) = look.covers(letter) else {
            seen.push(letter);
            continue;
        };
        // What no element of the sheets is, as the menu of a field, lies over all of them.
        let Some(over) = look.grounded(&ground) else {
            continue;
        };
        // A dialog, a menu and what was opened over the page cover what is no part of them.
        let under = look
            .parts
            .iter()
            .rev()
            .skip_while(|own| own.path != over.path)
            .skip(1)
            .find(|own| !own.text.is_empty() && own.bounds.is_some_and(|own| own.contains(&at)));
        let layer = look.layer(over);
        if layer.is_some() && under.is_none_or(|under| look.layer(under) != layer) {
            continue;
        }
        let own = sign(look, over);
        let on = shared(&ground, &letter.bounds);
        let what = format!(
            "{own}, {}, covers \"{}\"",
            told(&over.bounds.unwrap_or_default()),
            text_at(at)
        );
        found.push(Covers {
            over,
            under,
            breaks: Breaks {
                alike: format!("covers {own}"),
                what,
                by: depth(on),
            },
        });
    }
    seen.sort_by(|one, other| one.bounds.top().partial_cmp(&other.bounds.top()).unwrap());
    let is_on = |one: &Bounds<Pixels>, other: &Bounds<Pixels>, part: f32| {
        let on = shared(one, other);
        let area = |own: gpui_kit::Size<Pixels>| own.width.as_f32() * own.height.as_f32();
        on.width > px(2.)
            && on.height > px(2.)
            && area(on) > part * area(one.size).min(area(other.size))
    };
    for (at, one) in seen.iter().enumerate() {
        let near = seen[at + 1..]
            .iter()
            .take_while(|own| own.bounds.top() < one.bounds.bottom());
        // Some reach under the one beside them, as a comma does under a T.
        for other in near.filter(|other| is_on(&one.bounds, &other.bounds, 0.7)) {
            let at = other.bounds.center();
            let Some(part) = look.holds(at) else { continue };
            let own = sign(look, part);
            let on = shared(&one.bounds, &other.bounds);
            let (one, other) = (told(&one.bounds), told(&other.bounds));
            let what = format!(
                "letters lie on one another in {own}, {one} and {other}, at \"{}\"",
                text_at(at)
            );
            found.push(Covers {
                over: part,
                under: None,
                breaks: Breaks {
                    alike: format!("letters {own}"),
                    what,
                    by: depth(on),
                },
            });
        }
    }
    let icons = look
        .parts
        .iter()
        .filter(|part| part.draws && part.sign.starts_with("svg.ic"));
    for icon in icons {
        let Some(bounds) = is_in_sight(look, icon) else {
            continue;
        };
        let mut on = seen.iter().filter(|own| is_on(&bounds, &own.bounds, 0.4));
        if let Some(letter) = on.next().filter(|own| {
            look.holds(own.bounds.center())
                .is_some_and(|top| top.path == icon.path)
        }) {
            let own = sign(look, icon);
            let what = format!(
                "an icon, {own}, {}, lies on \"{}\"",
                told(&bounds),
                text_at(letter.bounds.center())
            );
            let on = shared(&bounds, &letter.bounds);
            found.push(Covers {
                over: icon,
                under: None,
                breaks: Breaks {
                    alike: format!("icon {own}"),
                    what,
                    by: depth(on),
                },
            });
        }
    }
    let mut controls: Vec<(&Part, Bounds<Pixels>, Option<u64>)> = Vec::new();
    // An edge that is dragged is seen only as the pointer is on it.
    let own = look
        .parts
        .iter()
        .filter(|part| is_control(part) && part.role != Some(Role::Splitter));
    for part in own {
        if let Some(bounds) = is_in_sight(look, part) {
            controls.push((part, bounds.intersect(&part.shows), look.layer(part)));
        }
    }
    for (at, (one, under, layer)) in controls.iter().enumerate() {
        for (other, over, _) in controls[at + 1..].iter().filter(|own| own.2 == *layer) {
            let on = shared(under, over);
            if on.width <= px(2.) || on.height <= px(2.) || is_part(look, one, other) {
                continue;
            }
            let (own, on_it) = (sign(look, one), sign(look, other));
            let what = format!(
                "{on_it}, {}, lies on {own}, {}, by {:.0} x {:.0}",
                told(over),
                told(under),
                on.width.as_f32(),
                on.height.as_f32()
            );
            found.push(Covers {
                over: other,
                under: Some(one),
                breaks: Breaks {
                    alike: format!("on {own} {on_it}"),
                    what,
                    by: depth(on),
                },
            });
        }
    }
    std::mem::take(found)
}

/// Whether one of two controls is a part of the other, by how they are drawn: it stands in that, or both stand in a box of
/// their own, which the one fills and the sheet puts the other into. Where they lie says nothing of it.
fn is_part(look: &Look, one: &Part, other: &Part) -> bool {
    let stands_in = |own: &Part, around: &Part| look.stands(own).any(|own| own.path == around.path);
    if stands_in(one, other) || stands_in(other, one) {
        return true;
    }
    let Some(row) = look.stands(other).find(|own| stands_in(one, own)) else {
        return false;
    };
    // All of it but the room at its edges.
    let fills = |own: &Part| match (own.bounds, row.bounds) {
        (Some(own), Some(row)) => holds(&own.dilate(EDGE), &row) && holds(&row, &own),
        _ => false,
    };
    // What puts it there may be what it stands in within that box.
    let mut around = look.stands(other).take_while(|own| own.path != row.path);
    fills(one) && around.any(floats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        kit::{El, el},
        rules::seen::look_of,
    };
    use gpui_kit::TestAppContext;

    /// What lies on what of `all`, in a window of their own.
    fn found(all: impl Fn() -> Vec<El> + 'static, cx: &mut TestAppContext) -> Vec<String> {
        let look = look_of(all, cx);
        let all = covers(&look).into_iter();
        all.map(|own| own.breaks.alike).collect()
    }

    fn button(key: &'static str, left: f32) -> El {
        let place = format!("position:absolute;left:{left}px;top:40px;width:60px;height:24px");
        el("button")
            .key(key)
            .says(key)
            .style(place)
            .press(|_, _, _| {})
    }

    #[gpui_kit::test]
    fn two_on_one_another_are_seen_wherever_they_stand(cx: &mut TestAppContext) {
        let pair = |by: f32| vec![button("one", 40.), button("other", 40. + by)];
        // Right on the page, and in a dialog and a menu alike.
        for (by, count) in [(45., 1), (0., 1), (70., 0)] {
            assert_eq!(found(move || pair(by), cx).len(), count, "by {by}");
            for over in ["div.veil", "div.menu"] {
                let room = "width:300px;height:200px";
                let within = move || vec![el(over).style(room).children(pair(by))];
                assert_eq!(found(within, cx).len(), count, "in {over} by {by}");
            }
        }
        // What is opened over the page lies on it.
        let over = || {
            vec![
                button("one", 40.),
                el("div.menu")
                    .style("width:300px;height:200px")
                    .child(button("other", 45.)),
            ]
        };
        assert_eq!(found(over, cx), [""; 0]);
        // A small one is a part of the one it lies on where both are in a row, or it is in that, and only there.
        let end = || {
            button("end", 62.).style("position:absolute;left:70px;top:42px;width:20px;height:20px")
        };
        let row = move || vec![button("row", 40.), end()];
        assert_eq!(found(row, cx).len(), 1);
        let place = "position:absolute;left:40px;top:40px;width:60px;height:24px";
        let filled = "width:60px;height:24px";
        let corner = || {
            button("end", 62.).style("position:absolute;left:38px;top:2px;width:20px;height:20px")
        };
        let open = move || el("button").key("row").says("row").press(|_, _, _| {});
        let within = move || {
            let own = el("div.row").style(place);
            vec![own.child(open().style(filled)).child(corner())]
        };
        assert_eq!(found(within, cx), [""; 0]);
        let held = move || vec![open().style(place).child(corner())];
        assert_eq!(found(held, cx), [""; 0]);
    }
}
