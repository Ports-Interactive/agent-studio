//! What the window's own sheets write on a color of their own, so that it reads in every theme: the values in the steps of
//! a workflow, each on a wash of its family, and the tiles of the map of the context. The sheets have how it should look
//! (`flows.css`, `holds.css`), and here each goes from there by the smallest step that reaches 4.5 to 1.
use super::{
    colors::{Rgb, contrast, readable},
    sheet::{Mode, Values},
};

const READS: f64 = 4.5;

/// The families of steps whose color no theme names, in the dark and in the light, as `flows.css` has them.
const ORDER: [&str; 2] = ["#aa94fd", "#6d4fd0"];
const COMPUTER: [&str; 2] = ["#5fd3cf", "#0c8a86"];
/// How much of its family a value's letters have, and the ground they are on.
const LETTERS: f64 = 0.62;
const GROUND: f64 = 0.17;

/// The kinds of what a context holds, as `holds.css` has them.
const KINDS: [[&str; 2]; 7] = [
    ["#787985", "#767580"],
    ["#82ae43", "#548310"],
    ["#4a94e6", "#2b78cc"],
    ["#cc8f1f", "#a26b00"],
    ["#9480ea", "#7763dc"],
    ["#12a08c", "#008674"],
    ["#a6a6b1", "#6f6f7b"],
];
/// How much of its kind a tile has at most, in hundredths.
const TILE: u8 = 34;

pub fn inks(values: &Values, base: Mode) -> Vec<(&'static str, String)> {
    let of = |name: &str| values.get(name).and_then(|own| Rgb::parse(own));
    let (Some(ground), Some(text), Some(quiet)) =
        (of("--bg"), of("--text"), of("--text-secondary"))
    else {
        return Vec::new();
    };
    let at = usize::from(base == Mode::Light);
    let own = |each: [&str; 2]| Rgb::parse(each[at]).unwrap_or(text);
    let pages: Vec<Rgb> = ["--surface-1", "--surface-2"]
        .into_iter()
        .filter_map(of)
        .collect();
    let families = [
        ("--ink-agents", of("--info")),
        ("--ink-you", of("--warning")),
        ("--ink-order", Some(own(ORDER))),
        ("--ink-computer", Some(own(COMPUTER))),
        ("--ink-start", of("--accent-strong")),
    ];
    let inks = families.into_iter().filter_map(|(name, family)| {
        let family = family?;
        let grounds: Vec<Rgb> = pages.iter().map(|page| page.mix(family, GROUND)).collect();
        let ink = readable(text.mix(family, LETTERS), &grounds, READS);
        Some((name, ink.hex()))
    });
    let mut inks: Vec<(&str, String)> = inks.collect();
    let tiles = |share: u8| KINDS.map(|kind| ground.mix(own(kind), f64::from(share) / 100.));
    let reads = |share: &u8| {
        tiles(*share)
            .iter()
            .all(|tile| contrast(text, *tile) >= READS)
    };
    let share = (10..=TILE).rev().find(reads).unwrap_or(10);
    inks.push(("--c-share", format!("{share}%")));
    inks.push(("--c-quiet", readable(quiet, &tiles(share), READS).hex()));
    inks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{appearance, themes::PRESETS};

    #[test]
    fn the_sheets_have_these_colors() {
        let (flows, holds) = (
            include_str!("../../look/flows.css"),
            include_str!("../../look/holds.css"),
        );
        for color in ORDER.iter().chain(&COMPUTER) {
            assert!(flows.contains(color), "{color}");
        }
        for color in KINDS.as_flattened() {
            assert!(holds.contains(color), "{color}");
        }
    }

    #[test]
    fn they_read_in_every_theme() {
        for theme in PRESETS.iter() {
            let look = theme.look();
            let values = appearance::tokens(&look);
            let inks = inks(&values, look.base);
            let of = |name: &str| inks.iter().find(|own| own.0 == name).unwrap().1.clone();
            let at = usize::from(look.base == Mode::Light);
            let share: f64 = of("--c-share").trim_end_matches('%').parse().unwrap();
            for kind in KINDS {
                let kind = Rgb::parse(kind[at]).unwrap();
                let tile = Rgb::parse(&values["--bg"]).unwrap().mix(kind, share / 100.);
                for ink in [&of("--c-quiet"), &values["--text"]] {
                    let ratio = contrast(Rgb::parse(ink).unwrap(), tile);
                    assert!(
                        ratio >= 4.45,
                        "{}: {ink} on {}, {ratio}",
                        theme.name,
                        tile.hex()
                    );
                }
                // One that is lit has its letters on the kind itself.
                let on = Rgb::parse(["#0d0d10", "#ffffff"][at]).unwrap();
                assert!(contrast(on, kind) >= 4.45, "{} on {}", on.hex(), kind.hex());
            }
        }
        // What reads already stays as the sheets have it.
        let look = PRESETS
            .iter()
            .find(|own| own.id == "graphite")
            .unwrap()
            .look();
        let inks = inks(&appearance::tokens(&look), look.base);
        assert!(inks.contains(&("--c-share", "34%".into())), "{inks:?}");
    }
}
