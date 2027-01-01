//! What the window's own sheets write on a color of their own, so that it reads in every theme: the values in the steps of
//! a workflow, each on a wash of its family, and the tiles of the map of the context. The sheets have how it should look
//! (`flows.css`, `holds.css`), and here each goes from there by the smallest step that reaches 4.5 to 1.
use super::{
    colors::{Rgb, contrast, readable},
    sheet::{Mode, Values},
};
use std::sync::LazyLock;

const READS: f64 = 4.5;

static FLOWS: &str = include_str!("../../look/flows.css");
static HOLDS: &str = include_str!("../../look/holds.css");

/// What a context holds, as `holds.css` names the colors of its tiles.
const KINDS: [&str; 7] = [
    "--c-agent",
    "--c-instructions",
    "--c-skills",
    "--c-memory",
    "--c-files",
    "--c-commands",
    "--c-talk",
];

/// What the sheets have of them, read from there: each color in the dark and in the light.
struct Said {
    /// The families of steps whose color no theme names.
    order: [Rgb; 2],
    computer: [Rgb; 2],
    /// How much of its family a value's letters have, and the ground they are on.
    letters: f64,
    ground: f64,
    kinds: [[Rgb; 2]; KINDS.len()],
    /// How much of its kind a tile has at most, in hundredths.
    tile: u8,
}

static SAID: LazyLock<Said> = LazyLock::new(|| Said {
    order: color(FLOWS, "--fam-order"),
    computer: color(FLOWS, "--fam-computer"),
    letters: of_value("color: var(--ink, color-mix(in srgb, var(--fam) "),
    ground: of_value("background: color-mix(in srgb, var(--fam) "),
    kinds: KINDS.map(|name| color(HOLDS, name)),
    tile: share(HOLDS, "var(--c-share, "),
});

/// How much of its family a value has where its own rule writes `before`.
fn of_value(before: &str) -> f64 {
    const RULE: &str = ".as .w-val {";
    let (_, rule) = FLOWS.split_once(RULE).expect("a value has a rule");
    f64::from(share(rule.split('}').next().unwrap_or_default(), before)) / 100.
}

/// The color `sheet` gives `name` in the dark and in the light.
fn color(sheet: &str, name: &str) -> [Rgb; 2] {
    [".as", ".as[data-base='light']"].map(|of| {
        let mut rules = sheet.split('}').filter_map(|rule| {
            let (selector, body) = rule.split_once('{')?;
            let selector = selector.rsplit("*/").next()?.trim();
            (selector == of).then_some(body)
        });
        let value = rules.find_map(|rule| {
            let mut own = rule
                .split(';')
                .filter_map(|own| own.trim().split_once(": "));
            own.find(|(own, _)| *own == name)
        });
        value
            .and_then(|(_, value)| Rgb::parse(value))
            .unwrap_or_else(|| panic!("{name} has no color in {of}"))
    })
}

/// How much, in hundredths, `sheet` writes right after `before`.
fn share(sheet: &str, before: &str) -> u8 {
    let rest = sheet.split_once(before).map(|(_, rest)| rest);
    let share = rest.and_then(|rest| rest.split_once('%')?.0.parse().ok());
    share.unwrap_or_else(|| panic!("no share follows {before}"))
}

pub fn inks(values: &Values, base: Mode) -> Vec<(&'static str, String)> {
    let of = |name: &str| values.get(name).and_then(|own| Rgb::parse(own));
    let (Some(ground), Some(text), Some(quiet)) =
        (of("--bg"), of("--text"), of("--text-secondary"))
    else {
        return Vec::new();
    };
    let at = usize::from(base == Mode::Light);
    let said = &*SAID;
    let pages: Vec<Rgb> = ["--surface-1", "--surface-2"]
        .into_iter()
        .filter_map(of)
        .collect();
    let families = [
        ("--ink-agents", of("--info")),
        ("--ink-you", of("--warning")),
        ("--ink-order", Some(said.order[at])),
        ("--ink-computer", Some(said.computer[at])),
        ("--ink-start", of("--accent-strong")),
    ];
    let inks = families.into_iter().filter_map(|(name, family)| {
        let family = family?;
        let grounds = pages.iter().map(|page| page.mix(family, said.ground));
        let grounds: Vec<Rgb> = grounds.collect();
        let ink = readable(text.mix(family, said.letters), &grounds, READS);
        Some((name, ink.hex()))
    });
    let mut inks: Vec<(&str, String)> = inks.collect();
    let tiles = |share: u8| {
        let share = f64::from(share) / 100.;
        said.kinds.map(|kind| ground.mix(kind[at], share))
    };
    let reads = |share: &u8| {
        tiles(*share)
            .iter()
            .all(|tile| contrast(text, *tile) >= READS)
    };
    let share = (10..=said.tile).rev().find(reads).unwrap_or(10);
    inks.push(("--c-share", format!("{share}%")));
    inks.push(("--c-quiet", readable(quiet, &tiles(share), READS).hex()));
    inks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{appearance, themes::PRESETS};

    #[test]
    fn each_is_read_by_its_own_name_and_for_its_own_light() {
        let sheet = "/* Two. */ .as { --a: #111111; --b: #222222; } .as[data-base='light'] { --b: #dddddd; --a: #eeeeee; }";
        let of = |name| color(sheet, name).map(|own| own.hex());
        assert_eq!(of("--a"), ["#111111", "#eeeeee"]);
        assert_eq!(of("--b"), ["#222222", "#dddddd"]);
        assert_eq!(
            share(
                "a: mix(var(--a) 12%, b); c: mix(var(--b) 34%, d)",
                "var(--b) "
            ),
            34
        );
        // Every family has as much of itself in its letters.
        let mixed = FLOWS.split(", color-mix(in srgb, var(--fam-").skip(1);
        let shares = mixed.map(|own| f64::from(share(own, ") ")) / 100.);
        assert_eq!(shares.collect::<Vec<_>>(), [SAID.letters; 5]);
    }

    #[test]
    fn they_read_in_every_theme() {
        for theme in PRESETS.iter() {
            let look = theme.look();
            let values = appearance::tokens(&look);
            let inks = inks(&values, look.base);
            let of = |name: &str| inks.iter().find(|own| own.0 == name).unwrap().1.clone();
            let at = usize::from(look.base == Mode::Light);
            let families = [
                ("--ink-agents", Rgb::parse(&values["--info"]).unwrap()),
                ("--ink-you", Rgb::parse(&values["--warning"]).unwrap()),
                ("--ink-order", SAID.order[at]),
                ("--ink-computer", SAID.computer[at]),
                (
                    "--ink-start",
                    Rgb::parse(&values["--accent-strong"]).unwrap(),
                ),
            ];
            for (name, family) in families {
                let ink = Rgb::parse(&of(name)).unwrap();
                for page in ["--surface-1", "--surface-2"] {
                    let ground = Rgb::parse(&values[page]).unwrap().mix(family, 0.17);
                    let ratio = contrast(ink, ground);
                    assert!(ratio >= 4.45, "{}: {name} on {page}, {ratio}", theme.name);
                }
            }
            let share: f64 = of("--c-share").trim_end_matches('%').parse().unwrap();
            for kind in SAID.kinds {
                let kind = kind[at];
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
