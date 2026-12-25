//! The letters of the window, of the chat and of code: those the app brings, and any other this computer has.
use super::{choices::Letters, draw::choice, studio::Studio};
use crate::{
    kit::{Choice, El, el, pick},
    look::{self, arranged::Arranged, fonts::BUNDLED, vars::stack},
    settings::own_window,
};
use gpui_kit::{Context, SharedString};
use serde_json::Value;

/// The letters the app offers for the window and the chat, by their families.
const FACES: [(&str, &str); 8] = [
    ("Geist", "Geist"),
    ("Inter", "Inter"),
    ("Atkinson Hyperlegible Next", "Atkinson Hyperlegible"),
    ("Source Serif 4", "Source Serif"),
    ("JetBrains Mono", "JetBrains Mono"),
    ("Saira", "Saira"),
    ("Chakra Petch", "Chakra Petch"),
    ("Quantico", "Quantico"),
];
const FEW: [(&str, &str); 2] = [
    ("Source Serif 4", "Serif"),
    ("Atkinson Hyperlegible Next", "Legible"),
];
const CODE: [(&str, &str); 3] = [
    ("Geist Mono", "Geist Mono"),
    ("JetBrains Mono", "JetBrains Mono"),
    ("Consolas", "Consolas"),
];

impl Letters {
    fn path(self) -> &'static str {
        match self {
            Self::Window => "font",
            Self::Chat | Self::ChatInFew => "chatFont",
            Self::Code => "codeFont",
        }
    }

    fn now(self, own: &Arranged) -> &str {
        match self {
            Self::Window => &own.font,
            Self::Chat | Self::ChatInFew => &own.chat_font,
            Self::Code => &own.code_font,
        }
    }

    /// What it is called to choose none, and the letters that are then.
    fn first(self, own: &Arranged) -> (&'static str, String) {
        let bare = Arranged {
            font: match self {
                Self::Window => String::new(),
                _ => own.font.clone(),
            },
            game: own.game,
            ..Arranged::default()
        };
        match self {
            Self::Window => ("As drawn", bare.letters().into()),
            Self::Chat | Self::ChatInFew => ("As the window", bare.letters().into()),
            Self::Code => ("As drawn", bare.code_letters().into()),
        }
    }
}

impl Studio {
    /// Asks this computer for its letters, once.
    fn read_letters(&mut self, cx: &mut Context<Self>) {
        if self.reads_letters {
            return;
        }
        self.reads_letters = true;
        let Some(asked) = own_window(cx).map(|own| own.installed_fonts(cx)) else {
            return;
        };
        cx.spawn(async move |own, cx| {
            // Without them those of the app are left to choose from.
            let found = asked.await.unwrap_or_default();
            let _ = own.update(cx, |own, cx| {
                own.installed = found;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn letters(
        &mut self,
        name: &'static str,
        of: Letters,
        cx: &mut Context<Self>,
    ) -> El {
        self.read_letters(cx);
        let own = look::chosen(cx);
        let now = of.now(&own).to_owned();
        let code = of == Letters::Code;
        let (first, usual) = of.first(&own);
        let faces: &[(&str, &str)] = match of {
            Letters::Window | Letters::Chat => &FACES,
            Letters::ChatInFew => &FEW,
            Letters::Code => &CODE,
        };
        let tile = |family: &str, name: &str, letters: &str| {
            let to = family.to_owned();
            let path = of.path();
            el("button")
                .key(SharedString::from(format!("choice/{path}/{family}")))
                .pressed(now == family)
                .child(
                    el("b")
                        .style(format!("font-family:{}", stack(letters)))
                        .child(if code { "{ }" } else { "Ag" }),
                )
                .child(el("span").child(name.to_owned()))
                .press(move |_, _, cx| look::set(path, Value::from(to.clone()), cx))
        };
        let mut tiles = vec![tile("", first, &usual)];
        tiles.extend(
            faces
                .iter()
                .map(|(family, name)| tile(family, name, family)),
        );
        // One of this computer's own shows beside them once it is chosen.
        let elsewhere = !now.is_empty() && !faces.iter().any(|own| own.0 == now);
        if elsewhere {
            tiles.push(tile(&now, &now, &now));
        }
        let whole = choice(name).child(el("div.pics.fonts").children(tiles));
        if of == Letters::ChatInFew {
            return whole;
        }
        let known = |family: &str| faces.iter().any(|own| own.0 == family);
        let brought = BUNDLED
            .iter()
            .filter(|own| !known(own.family) && (own.mono || !code));
        let mut others: Vec<Choice<SharedString>> = brought
            .map(|own| Choice::new(SharedString::from(own.family), own.name))
            .collect();
        for own in &self.installed {
            let listed = known(&own.family) || others.iter().any(|other| *other.own == *own.family);
            if !listed && (own.mono || !code) {
                others.push(Choice::new(own.family.clone().into(), own.family.clone()));
            }
        }
        others.sort_by_cached_key(|own| crate::format::name_order(&own.name));
        let path = of.path();
        let all = pick(
            format!("{name} letters"),
            SharedString::from(now),
            others,
            move |to, _, cx| {
                look::set(path, Value::from(to.to_string()), cx);
            },
        );
        let all = all.unknown("Any other").draw();
        whole.child(
            all.class("small")
                .key(SharedString::from(format!("choice/{path}/others"))),
        )
    }
}
