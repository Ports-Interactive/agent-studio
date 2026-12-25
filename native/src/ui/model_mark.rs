//! The line a model is of, which has a print of its own (kit/drawings.rs), and the version that runs.
use super::provider_color;
use crate::{look::Tokens, model::Provider};
use gpui_kit::{Hsla, SharedString};

/// A model line with a print of its own (`assets/prints/<line>.svg`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelLine {
    Haiku,
    Sonnet,
    Opus,
    Fable,
    Mythos,
    Astra,
    Sol,
    Luna,
    Terra,
    Gpt,
    Flash,
    Pro,
    Neon,
    Carbon,
    Hydrogen,
    Argon,
    Gemini,
}

use ModelLine::*;

const CLAUDE: [ModelLine; 5] = [Opus, Sonnet, Fable, Haiku, Mythos];
const CODEX: [ModelLine; 4] = [Astra, Sol, Luna, Terra];
const GEMINI: [ModelLine; 6] = [Flash, Pro, Neon, Carbon, Hydrogen, Argon];

impl ModelLine {
    pub fn id(self) -> &'static str {
        match self {
            Haiku => "haiku",
            Sonnet => "sonnet",
            Opus => "opus",
            Fable => "fable",
            Mythos => "mythos",
            Astra => "astra",
            Sol => "sol",
            Luna => "luna",
            Terra => "terra",
            Gpt => "gpt",
            Flash => "flash",
            Pro => "pro",
            Neon => "neon",
            Carbon => "carbon",
            Hydrogen => "hydrogen",
            Argon => "argon",
            Gemini => "gemini",
        }
    }

    /// The color its mark is tinted with, `--model-<line>`, or its provider's where it has none.
    fn tint(self, look: &Tokens) -> Hsla {
        match self {
            Haiku => look.model_haiku,
            Sonnet => look.model_sonnet,
            Opus => look.model_opus,
            Fable => look.model_fable,
            Mythos => look.model_mythos,
            Astra => look.model_astra,
            Sol => look.model_sol,
            Luna => look.model_luna,
            Terra => look.model_terra,
            Flash => look.model_flash,
            Pro => look.model_pro,
            Neon => look.model_neon,
            Carbon => look.model_carbon,
            Hydrogen => look.model_hydrogen,
            Argon => look.model_argon,
            Gpt => provider_color(Provider::Codex),
            Gemini => provider_color(Provider::Gemini),
        }
    }
}

/// A model's mark (`modelMark` in src/lib/model-marks.ts): its line and the version that runs. CLI
/// default, and an alias its CLI has not resolved, have no version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelMark {
    pub provider: Provider,
    pub line: Option<ModelLine>,
    pub version: Option<SharedString>,
}

/// The first number of `name`, with its decimals: 5.6 of GPT-5.6-Sol.
fn first_number(name: &str) -> Option<&str> {
    let from = name.find(|letter: char| letter.is_ascii_digit())?;
    let rest = &name[from..];
    let whole = rest.find(|letter: char| !letter.is_ascii_digit());
    let whole = whole.unwrap_or(rest.len());
    let decimals = rest[whole..].strip_prefix('.').map_or(0, |rest| {
        let digits = rest.find(|letter: char| !letter.is_ascii_digit());
        digits.unwrap_or(rest.len())
    });
    Some(match decimals {
        0 => &rest[..whole],
        decimals => &rest[..whole + 1 + decimals],
    })
}

/// The line among `lines` that `name` has as a word of its own.
fn named(name: &str, lines: &[ModelLine]) -> Option<ModelLine> {
    let name = name.to_ascii_lowercase();
    let mut words = name.split(|letter: char| !letter.is_ascii_lowercase());
    words.find_map(|word| lines.iter().copied().find(|line| line.id() == word))
}

impl ModelMark {
    /// The mark of the model that `provider` calls `name`.
    pub fn of(provider: Provider, name: &str) -> Self {
        let mark = |line, version: Option<&str>| Self {
            provider,
            line,
            version: version.map(|version| version.to_owned().into()),
        };
        if provider == Provider::Claude {
            // Its names read Family, or Family 5.5.
            let (family, version) = match name.split_once(' ') {
                Some((family, version)) => (family, Some(version)),
                None => (name, None),
            };
            let is_family = family.len() > 1
                && family.starts_with(|letter: char| letter.is_ascii_uppercase())
                && family[1..]
                    .chars()
                    .all(|letter| letter.is_ascii_lowercase());
            let is_version = |version: &str| {
                version.split('.').all(|part| {
                    (1..=2).contains(&part.len())
                        && part.chars().all(|letter| letter.is_ascii_digit())
                })
            };
            if !is_family || !version.is_none_or(is_version) {
                return mark(None, None);
            }
            return mark(named(family, &CLAUDE), version);
        }
        let version = first_number(name).filter(|version| version.len() <= 4);
        let (lines, other, called) = match provider {
            Provider::Codex => (&CODEX[..], Gpt, "gpt"),
            _ => (&GEMINI[..], Gemini, "gemini"),
        };
        let is_other = name.to_ascii_lowercase().contains(called);
        mark(named(name, lines).or(is_other.then_some(other)), version)
    }

    /// The color it is tinted with.
    pub fn tint(&self, look: &Tokens) -> Hsla {
        match self.line {
            Some(line) => line.tint(look),
            None => provider_color(self.provider),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(provider: Provider, name: &str) -> (Option<ModelLine>, Option<String>) {
        let mark = ModelMark::of(provider, name);
        (mark.line, mark.version.map(|version| version.to_string()))
    }

    #[test]
    fn claude_lines_are_marked_beside_their_version() {
        let of = |name| mark(Provider::Claude, name);
        for (name, line, version) in [
            ("Opus 5.5", Opus, "5.5"),
            ("Opus 5", Opus, "5"),
            ("Haiku 4.5", Haiku, "4.5"),
            ("Mythos 5", Mythos, "5"),
        ] {
            assert_eq!(of(name), (Some(line), Some(version.into())), "{name}");
        }
        // An alias its CLI did not resolve, and names of no line.
        assert_eq!(of("Opus"), (Some(Opus), None));
        for name in [
            "CLI default",
            "claude-3-5-sonnet-20241022",
            "Claude-3-5-Sonnet",
        ] {
            assert_eq!(of(name), (None, None), "{name}");
        }
        assert_eq!(of("Poet 5"), (None, Some("5".into())));
    }

    #[test]
    fn named_gpt_and_gemini_lines_have_their_own_prints() {
        let codex = |name| mark(Provider::Codex, name);
        assert_eq!(codex("GPT-5.6 Sol"), (Some(Sol), Some("5.6".into())));
        assert_eq!(codex("GPT-6-Astra"), (Some(Astra), Some("6".into())));
        assert_eq!(codex("gpt-6-luna-mini"), (Some(Luna), Some("6".into())));
        // Words that merely hold a line's name.
        assert_eq!(codex("gpt-5.5-console").0, Some(Gpt));
        assert_eq!(codex("CLI default"), (None, None));
        assert_eq!(codex("build-20260927"), (None, None));
        let gemini = |name| mark(Provider::Gemini, name);
        assert_eq!(
            gemini("Gemini 3.8 Flash"),
            (Some(Flash), Some("3.8".into()))
        );
        assert_eq!(
            gemini("gemini-4-hydrogen"),
            (Some(Hydrogen), Some("4".into()))
        );
        assert_eq!(gemini("Gemini Experimental"), (Some(Gemini), None));
    }
}
