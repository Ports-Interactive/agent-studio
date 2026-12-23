//! What the tokens of Codex and Gemini replies cost, by the providers' published rates
//! (src/lib/limit-replies.ts: change both together).

/// What a million tokens of fresh input, of cached input and of output cost.
pub type Rates = [f64; 3];

/// Codex's credits per million tokens, by model, from its rate card
/// (https://help.openai.com/en/articles/20001106-codex-rate-card, read 2026-12-06), which charges
/// nothing for cache writes.
const CODEX: [(&str, Rates); 12] = [
    ("6.2-astra", [200., 10., 1000.]),
    ("6.2-sol", [50., 2.5, 250.]),
    ("6.1-sol", [50., 2.5, 250.]),
    ("6.1-terra", [25., 1.25, 125.]),
    ("6-astra", [250., 25., 1250.]),
    ("6-sol", [50., 5., 250.]),
    ("6-luna", [2.5, 0.25, 12.5]),
    ("5.6-sol", [125., 12.5, 750.]),
    ("5.6-terra", [50., 5., 300.]),
    ("5.6-luna", [5., 0.5, 30.]),
    ("5.3-codex", [43.75, 4.375, 350.]),
    ("5.2", [43.75, 4.375, 350.]),
];
/// What a model of no known line is taken to cost.
const CODEX_USUAL: Rates = CODEX[1].1;
/// Fast mode spends twice as much.
pub const CODEX_FAST: f64 = 2.;

/// Gemini's USD per million tokens, its thinking counted as output, by model, from the Gemini API's
/// paid Standard tier (https://aistudio.google.com/docs/pricing, read 2026-12-10). Gemini 4 Argon is
/// deprecated and routes to Carbon from 2026-12-15. The two Flash models cost these through
/// 2026-12-31 and $1.50, $0.15 and $7.50 from 2027-01-01.
const GEMINI: [(&str, Rates); 7] = [
    ("4-carbon", [4., 0.2, 20.]),
    ("4-neon", [3., 0.15, 15.]),
    ("4-hydrogen", [1.5, 0.075, 7.5]),
    ("4-argon", [4., 0.2, 20.]),
    ("3.8-flash", [0.75, 0.075, 3.75]),
    ("3.6-flash", [0.75, 0.075, 3.75]),
    ("3.5-flash-lite", [0.3, 0.03, 2.5]),
];

/// A model's name as the lists write it: `6.2-astra` for `GPT-6.2 Astra`.
fn named(model: &str, maker: &str) -> String {
    let model = model.trim().to_lowercase();
    let mut name = String::with_capacity(model.len());
    for letter in model.chars() {
        if letter.is_whitespace() || letter == '_' {
            if !name.ends_with('\u{0}') {
                name.push('\u{0}');
            }
        } else {
            name.push(letter);
        }
    }
    let name = name.replace('\u{0}', "-");
    name.strip_prefix(maker).unwrap_or(&name).to_owned()
}

/// The rates of the longest listed name that `name` is or starts with.
fn listed(list: &[(&str, Rates)], name: &str) -> Option<Rates> {
    let is_of = |known: &str| {
        let rest = name.strip_prefix(known);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    };
    let known = list.iter().filter(|(known, _)| is_of(known));
    // The first of names as long as each other.
    let longest = known.fold(None, |best: Option<&(&str, Rates)>, item| match best {
        Some(best) if best.0.len() >= item.0.len() => Some(best),
        _ => Some(item),
    });
    longest.map(|(_, rates)| *rates)
}

/// A name's version and what follows it: 6.2 and `astra-law` of `6.2-astra-law`.
fn version(name: &str) -> Option<(f64, &str)> {
    let (version, line) = name.split_once('-')?;
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let mut parts = version.splitn(2, '.');
    if !parts.next().is_some_and(is_number) || !parts.next().is_none_or(is_number) {
        return None;
    }
    Some((version.parse().ok()?, line))
}

/// The rates of the version of a line nearest to `version`, the later of two as near.
fn nearest(list: &[(&str, Rates)], wanted: f64, is_line: impl Fn(&str) -> bool) -> Option<Rates> {
    let of_line = list.iter().filter_map(|(name, rates)| {
        let (known, line) = version(name)?;
        is_line(line).then_some((known, *rates))
    });
    let near = of_line.reduce(|best, item| {
        let (off, other) = ((best.0 - wanted).abs(), (item.0 - wanted).abs());
        match other < off || (other == off && item.0 > best.0) {
            true => item,
            false => best,
        }
    });
    near.map(|(_, rates)| rates)
}

/// A Codex model's rates, named as its replies save it (`gpt-6.2-astra`, `GPT-6.1 Terra`): those of
/// the longest name it starts with, else of its line's nearest version for a model the card does
/// not list yet, else GPT-6.2 Sol's (`codexRates`).
pub fn codex(model: Option<&str>) -> Rates {
    let name = named(model.unwrap_or(""), "gpt-");
    if let Some(rates) = listed(&CODEX, &name) {
        return rates;
    }
    let Some((wanted, rest)) = version(&name) else {
        return CODEX_USUAL;
    };
    let letters = rest.bytes().take_while(u8::is_ascii_lowercase).count();
    let line = &rest[..letters];
    let near = nearest(&CODEX, wanted, |known| !line.is_empty() && known == line);
    near.unwrap_or(CODEX_USUAL)
}

/// A Gemini model's rates (`gemini-4-neon`, `gemini-4-neon-high`, `Gemini 4 Neon`): those of its
/// listed model, else of its line's nearest version, else none, since a line the list lacks has no
/// price to borrow (`geminiRates`).
pub fn gemini(model: Option<&str>) -> Option<Rates> {
    let name = named(model.unwrap_or(""), "gemini-");
    let levels = ["-low", "-medium", "-xhigh", "-high", "-max"];
    let name = levels
        .iter()
        .find_map(|level| name.strip_suffix(level))
        .unwrap_or(&name);
    if let Some(rates) = listed(&GEMINI, name) {
        return Some(rates);
    }
    let (wanted, line) = version(name)?;
    nearest(&GEMINI, wanted, |known| !line.is_empty() && known == line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_models_take_their_own_rates_or_their_lines_nearest() {
        let rates = |model: &str| codex(Some(model))[0];
        assert_eq!(rates("gpt-6.2-astra"), 200.);
        assert_eq!(rates("gpt-6.2-astra-law"), 200.);
        assert_eq!(rates("GPT-6.1 Terra"), 25.);
        assert_eq!(rates("gpt-5.2"), 43.75);
        // Not listed yet: the nearest version of its line.
        assert_eq!(rates("gpt-6.3-astra"), 200.);
        assert_eq!(rates("gpt-6.4-terra"), 25.);
        assert_eq!(rates("gpt-5.8-luna"), 2.5);
        assert_eq!(rates("gpt-9-comet"), 50.);
        assert_eq!(codex(None), CODEX_USUAL);
    }

    #[test]
    fn gemini_models_of_no_listed_line_have_no_price() {
        let rates = |model: &str| gemini(Some(model)).map(|rates| rates[0]);
        assert_eq!(rates("gemini-4-neon"), Some(3.));
        assert_eq!(rates("Gemini 4 Neon"), Some(3.));
        assert_eq!(rates("gemini-4-neon-high"), Some(3.));
        assert_eq!(rates("gemini-3.7-flash"), Some(0.75));
        assert_eq!(rates("gemini-3.4-flash-lite"), Some(0.3));
        assert_eq!(rates("gemini-4-ultra"), None);
        assert_eq!(gemini(None), None);
    }
}
