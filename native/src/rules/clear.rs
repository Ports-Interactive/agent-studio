//! Nothing covers or spills: what shows is whole, in its own box, and nothing lies on it. The same tells whether a
//! window of another size has room for what is in it.
use super::{
    Breaks,
    named::is_control,
    seen::{Letter, Look, holds, shared, told},
    tour::sign,
};
use agent_studio_markup::rules::{Part, Rule};
use gpui_kit::{Bounds, Overflow, Pixels, Point, accesskit::Role, point, px};

/// How far a letter reaches out of its own room by its shape, as the foot of a `j` does.
const SHAPE: Pixels = px(2.5);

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

pub fn breaks(look: &Look) -> Vec<(&Part, Breaks)> {
    let mut found = Vec::new();
    cut(look, &mut found);
    leaves(look, &mut found);
    lies_on(look, &mut found);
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
                },
            ));
        }
    }
}

/// What lies on text, as one sees it: other letters, an icon, or something filled. And a control that lies on a part of
/// another; one that is whole in it, as the button at the end of a row, is a part of that.
fn lies_on<'a>(look: &'a Look, found: &mut Vec<(&'a Part, Breaks)>) {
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
        // A dialog, a menu and what was opened over the page cover that, each a layer of its own.
        if look.lies_over(over) {
            continue;
        }
        let own = sign(look, over);
        let what = format!(
            "{own}, {}, covers \"{}\"",
            told(&over.bounds.unwrap_or_default()),
            text_at(at)
        );
        found.push((
            over,
            Breaks {
                alike: format!("covers {own}"),
                what,
            },
        ));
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
            let (one, other) = (told(&one.bounds), told(&other.bounds));
            let what = format!(
                "letters lie on one another in {own}, {one} and {other}, at \"{}\"",
                text_at(at)
            );
            found.push((
                part,
                Breaks {
                    alike: format!("letters {own}"),
                    what,
                },
            ));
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
            found.push((
                icon,
                Breaks {
                    alike: format!("icon {own}"),
                    what,
                },
            ));
        }
    }
    let mut controls: Vec<(&Part, Bounds<Pixels>, u64)> = Vec::new();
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
            if on.width <= px(2.) || on.height <= px(2.) || holds(under, over) || holds(over, under)
            {
                continue;
            }
            if look.lies_over(other) {
                continue;
            }
            let (own, on_it) = (sign(look, one), sign(look, other));
            // Either may say that it has to be so.
            let part = if look.excepted(Rule::Clear, one).is_some() {
                one
            } else {
                other
            };
            let what = format!(
                "{on_it}, {}, lies on {own}, {}, by {:.0} x {:.0}",
                told(over),
                told(under),
                on.width.as_f32(),
                on.height.as_f32()
            );
            found.push((
                *part,
                Breaks {
                    alike: format!("on {own} {on_it}"),
                    what,
                },
            ));
        }
    }
}
