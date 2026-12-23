//! The fonts offered for each kind of text (src/lib/fonts.ts): the app's own, the system's, those the
//! app brings, then this computer's by name.
use super::Installed;
use crate::{
    look::{
        HasLook,
        fonts::{BRAND, BUNDLED, Role, system, warm},
    },
    ui::Choice,
};
use gpui_kit::{App, AppContext as _, Font, FontWeight, SharedString, Task};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    rc::Rc,
    time::Duration,
};

/// A chosen font as its picker names it (`fontName`).
pub(super) fn font_name(kept: &str, role: Role) -> String {
    match (kept, role) {
        ("", Role::Interface) => "Geist".into(),
        ("", Role::Chat) => "Same as interface".into(),
        ("", Role::Code) => "Geist Mono".into(),
        ("system", _) => "System".into(),
        ("serif", _) => "System serif".into(),
        _ => {
            let bundled = BUNDLED.iter().find(|font| font.kept == kept);
            bundled.map_or(kept, |font| font.name).into()
        }
    }
}

/// The fonts to choose from for `role`, each by the name it is kept under (`fontChoices`). Code has
/// only those whose letters have one width.
fn offered(role: Role, installed: &[Installed]) -> Vec<String> {
    let code = role == Role::Code;
    let mut kept: Vec<String> = vec![String::new(), "system".into()];
    if !code {
        kept.push("serif".into());
    }
    let bundled = BUNDLED.iter().filter(|font| font.mono == code);
    kept.extend(bundled.map(|font| font.kept.to_owned()));
    // One the app brings that is installed too, under either of its names, is one choice.
    let known: HashSet<String> = kept
        .iter()
        .flat_map(|font| [font.to_lowercase(), font_name(font, role).to_lowercase()])
        .collect();
    let others: BTreeMap<String, &str> = installed
        .iter()
        .filter(|font| font.mono || !code)
        .map(|font| (font.family.to_lowercase(), &*font.family))
        .filter(|(name, _)| !known.contains(name))
        .collect();
    kept.extend(others.into_values().map(str::to_owned));
    kept
}

/// The family text of `role` is drawn in while no other font is chosen, or this computer lacks the one
/// that is, given the interface's.
fn own(role: Role, interface: &SharedString) -> SharedString {
    match role {
        Role::Interface => BRAND.into(),
        Role::Chat => interface.clone(),
        Role::Code => "Geist Mono".into(),
    }
}

/// The family a font kept as `kept` is drawn in.
fn family(
    kept: &str,
    role: Role,
    installed: &[Installed],
    interface: &SharedString,
) -> SharedString {
    let has = |family: &&&str| {
        family.starts_with('.') || installed.iter().any(|font| font.family == **family)
    };
    if let Some(families) = system(kept, role == Role::Code) {
        let found = families.iter().find(has).or(families.last());
        return found.copied().unwrap_or_default().into();
    }
    if kept.is_empty() {
        return own(role, interface);
    }
    if let Some(font) = BUNDLED.iter().find(|font| font.kept == kept) {
        return font.family.into();
    }
    // Until they are listed, any may be there.
    if installed.is_empty() || is_installed(kept, installed) {
        return kept.to_owned().into();
    }
    own(role, interface)
}

fn is_installed(family: &str, installed: &[Installed]) -> bool {
    let mut fonts = installed.iter();
    fonts.any(|font| font.family.eq_ignore_ascii_case(family))
}

/// What a picker's choices were made of: the font kept, and the interface's.
type Of = (SharedString, SharedString);

/// What the pickers of the three kinds of text list, kept while neither the fonts of this computer
/// nor the ones chosen change.
#[derive(Default)]
pub(super) struct Fonts {
    installed: Rc<Vec<Installed>>,
    made: BTreeMap<&'static str, (Of, Rc<Vec<Choice>>)>,
}

/// How long the text system is left to the window between two fonts it reads.
const PAUSE: Duration = Duration::from_millis(10);

impl Fonts {
    pub(super) fn set_installed(&mut self, installed: Vec<Installed>) {
        self.installed = Rc::new(installed);
        self.made.clear();
    }

    /// Reads the fonts the lists draw their names in, one after another, so that opening a list does
    /// not have the window wait for their files.
    pub(super) fn warm(&self, cx: &App) -> Task<()> {
        let look = cx.look();
        let interface = &look.interface.family;
        let listed = [Role::Interface, Role::Code].map(|role| {
            let fonts = offered(role, &self.installed).into_iter();
            let family = |font: String| family(&font, role, &self.installed, interface);
            fonts.map(family).collect::<Vec<_>>()
        });
        let families: BTreeSet<SharedString> = listed.into_iter().flatten().collect();
        let fonts: Vec<Font> = families
            .into_iter()
            .map(|family| Font {
                family,
                ..look.interface.font(FontWeight(500.))
            })
            .collect();
        let (text, executor) = (cx.text_system().clone(), cx.background_executor().clone());
        cx.background_spawn(async move {
            for font in fonts {
                warm(&font, &text);
                executor.timer(PAUSE).await;
            }
        })
    }

    /// The choices for `role`, whose font now is `kept`. One typed by hand, or of another device,
    /// stays a choice.
    pub(super) fn choices(&mut self, role: Role, kept: &str, cx: &App) -> Rc<Vec<Choice>> {
        let interface = cx.look().interface.family.clone();
        let of: Of = (kept.to_owned().into(), interface);
        if let Some((made_of, choices)) = self.made.get(role.name())
            && *made_of == of
        {
            return choices.clone();
        }
        let mut fonts = offered(role, &self.installed);
        if !fonts.iter().any(|font| font == kept) {
            fonts.push(kept.to_owned());
        }
        let choice = |font: String| {
            let family = family(&font, role, &self.installed, &of.1);
            let name = font_name(&font, role);
            Choice::new(font, name).font(family)
        };
        let choices = Rc::new(fonts.into_iter().map(choice).collect::<Vec<_>>());
        self.made.insert(role.name(), (of, choices.clone()));
        choices
    }

    /// The font a typed name stands for, which says when this computer does not have it.
    pub(super) fn typed(&self, role: Role, cx: &App) -> impl Fn(&str) -> Option<Choice> + use<> {
        let installed = self.installed.clone();
        let own = own(role, &cx.look().interface.family);
        move |text| {
            let choice = Choice::new(text.to_owned(), text.to_owned());
            Some(if is_installed(text, &installed) {
                choice.font(text.to_owned())
            } else {
                choice.font(own.clone()).detail("Not installed")
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look;
    use gpui_kit::TestAppContext;

    fn installed() -> Vec<Installed> {
        let font = |family: &str, mono| Installed {
            family: family.into(),
            mono,
        };
        vec![
            font("Verdana", false),
            font("Consolas", true),
            font("inter", false),
            font("Arial", false),
            font("arial", false),
            font("JetBrains Mono", true),
        ]
    }

    #[test]
    fn code_lists_only_fonts_of_one_width() {
        let named = |role| {
            let fonts = offered(role, &installed()).into_iter();
            fonts.map(|font| font_name(&font, role)).collect::<Vec<_>>()
        };
        assert_eq!(
            named(Role::Code),
            [
                "Geist Mono",
                "System",
                "JetBrains Mono",
                "Fira Code",
                "Consolas"
            ]
        );
        // The bundled Inter and an installed one are one choice.
        assert_eq!(
            named(Role::Interface)[..7],
            [
                "Geist",
                "System",
                "System serif",
                "Inter",
                "Atkinson Hyperlegible",
                "OpenDyslexic",
                "Source Serif"
            ]
        );
        let last = named(Role::Interface)[7..].to_vec();
        assert_eq!(
            last.iter()
                .map(|name| name.to_lowercase())
                .collect::<Vec<_>>(),
            ["arial", "consolas", "jetbrains mono", "verdana"]
        );
        assert_eq!(font_name("", Role::Chat), "Same as interface");
        assert_eq!(font_name("Zapf Nowhere", Role::Chat), "Zapf Nowhere");
    }

    #[gpui_kit::test]
    fn a_font_this_computer_lacks_shows_in_the_one_that_stands_in(cx: &mut TestAppContext) {
        cx.update(|cx| {
            look::init(&BTreeMap::new(), None, cx);
            let mut fonts = Fonts::default();
            fonts.set_installed(installed());
            let typed = fonts.typed(Role::Code, cx);
            let known = typed("consolas").unwrap();
            assert_eq!((known.detail, known.font), (None, Some("consolas".into())));
            let nowhere = typed("Zapf Nowhere").unwrap();
            assert_eq!(nowhere.detail.as_deref(), Some("Not installed"));
            assert_eq!(
                (&*nowhere.id, nowhere.font),
                ("Zapf Nowhere", Some("Geist Mono".into()))
            );
            // As it does once it is chosen.
            let choices = fonts.choices(Role::Chat, "Zapf Nowhere", cx);
            assert_eq!(choices.last().unwrap().font, Some(BRAND.into()));
        });
    }
}
