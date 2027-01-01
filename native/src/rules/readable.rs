//! Easy to read: each text reaches 4.5 to 1 on what lies behind it, as the two come out on the screen.
use super::{
    Breaks,
    clear::is_in_sight,
    named::is_control,
    seen::{Letter, Look},
    stand::NO_PAGES,
    tour::{kind, sign},
};
use crate::look::colors::{Rgb, contrast};
use agent_studio_markup::rules::Part;
use gpui_kit::{Bounds, Hsla, Pixels, point};
use std::collections::BTreeSet;

const LEAST: f64 = 4.5;

fn of(color: [f32; 3]) -> Rgb {
    let [r, g, b] = color.map(|own| f64::from(own) * 255.);
    Rgb::new(r, g, b)
}

/// Where the texts and the controls of `look` stand, and in which colors what stands there is written, by which one that is
/// set as another is known: the words of a program have several in one line.
pub fn kinds(look: &Look) -> BTreeSet<String> {
    let texts = look
        .texts
        .iter()
        .filter(|(text, _)| text.contains(char::is_alphanumeric));
    let texts = texts.filter_map(|(_, at)| Some(sign(look, look.holds(at.center())?)));
    let controls = look
        .parts
        .iter()
        .filter(|part| is_control(part) && is_in_sight(look, part).is_some());
    let written = written(look);
    let written = written.iter().filter_map(|(_, own)| {
        let (part, color) = (look.writes(middle(&own.bounds))?, own.color);
        let [h, s, l, a] = [color.h, color.s, color.l, color.a];
        Some(format!("{} in {h:.3} {s:.2} {l:.2} {a:.2}", kind(part)))
    });
    let controls = controls.map(|part| sign(look, part));
    texts.chain(controls).chain(written).collect()
}

/// A letter of each color in each text of `look` that is there to be read.
fn written(look: &Look) -> Vec<(&str, &Letter)> {
    let dimmed = look.dimmed();
    // From the top down, so that those of a text are near each other.
    let mut letters: Vec<&Letter> = look.letters.iter().collect();
    letters.retain(|own| own.order > dimmed && own.mask.contains(&own.bounds.center()));
    letters.sort_by(|one, other| one.bounds.top().partial_cmp(&other.bounds.top()).unwrap());
    let tops: Vec<f32> = letters
        .iter()
        .map(|own| own.bounds.top().as_f32())
        .collect();
    let mut found = Vec::new();
    for (text, at) in &look.texts {
        if !text.contains(char::is_alphanumeric) || text == NO_PAGES {
            continue;
        }
        let from = tops.partition_point(|top| *top < at.top().as_f32() - 4.);
        let to = tops.partition_point(|top| *top < at.bottom().as_f32() + 1.);
        let mut seen = Vec::new();
        for own in &letters[from..to] {
            let color = [own.color.h, own.color.s, own.color.l, own.color.a];
            // Of what lies under a menu nobody reads, and the menu of a field is none of the sheets'.
            if !at.contains(&own.bounds.center())
                || seen.contains(&color)
                || look.covers(own).is_some()
                || look.is_pointed_out(own.bounds.center())
            {
                continue;
            }
            seen.push(color);
            found.push((&**text, *own));
        }
    }
    found
}

/// What makes a text of `letter` in `part` faint: what it stands in that is drawn faint, or its color, by the name the
/// sheets have for it in `colors`, with whose ground it is on: the same color may read elsewhere. Where it is neither it
/// is told of by itself.
fn why(look: &Look, part: &Part, letter: Hsla, colors: &[(&str, Hsla)]) -> String {
    let near = |one: f32, other: f32| (one - other).abs() < 0.004;
    let is = |own: &Hsla| {
        near(letter.h, own.h)
            && near(letter.s, own.s)
            && near(letter.l, own.l)
            && near(letter.a, own.a)
    };
    let dims = look
        .stands(part)
        .find(|own| own.looks.as_ref().is_some_and(|looks| looks.opacity < 1.));
    match (dims, colors.iter().find(|(_, own)| is(own))) {
        (Some(dims), _) => format!("drawn faint in {}, {}", kind(dims), sign(look, dims)),
        (_, Some((name, _))) => {
            let has_one = |own: &&Part| {
                own.looks
                    .as_ref()
                    .is_some_and(|looks| !looks.layers.is_empty())
            };
            let ground = look.stands(part).find(has_one);
            let on = ground.map_or("the window".to_owned(), kind);
            format!("written in {name} on {on}")
        }
        _ => format!("a color of its own in {}, {}", kind(part), sign(look, part)),
    }
}

/// Each is as bad as its text stands out little.
pub fn breaks<'a>(look: &'a Look, theme: &str, colors: &[(&str, Hsla)]) -> Vec<(&'a Part, Breaks)> {
    let mut found = Vec::new();
    for (text, own) in written(look) {
        let color_of = own.color;
        let Some((ground, letter)) = look.grounds(own.bounds.center(), own.order, own.color) else {
            continue;
        };
        let ratio = contrast(of(ground), of(letter));
        // As it is written: 4.5 is reached by 4.496.
        if (ratio * 100.).round() / 100. >= LEAST {
            continue;
        }
        let Some(part) = look.writes(middle(&own.bounds)) else {
            continue;
        };
        // What cannot be used now shows that by being faint.
        if look.stands(part).any(|own| own.disabled) {
            continue;
        }
        let own = sign(look, part);
        let short: String = text.chars().take(40).collect();
        let (letter, ground) = (of(letter).hex(), of(ground).hex());
        let what = format!(
            "\"{short}\" in {own} reaches {ratio:.2} to 1 in {theme}: {letter} on {ground}"
        );
        found.push((
            part,
            Breaks {
                alike: why(look, part, color_of, colors),
                what,
                by: ratio,
            },
        ));
    }
    found
}

fn middle(bounds: &Bounds<Pixels>) -> gpui_kit::Point<Pixels> {
    point(bounds.center().x, bounds.center().y)
}
