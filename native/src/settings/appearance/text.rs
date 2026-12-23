//! Text of Settings → Appearance: the font and size of each kind of text, how high chat's lines are,
//! and whether a code font joins characters into signs.
use super::{Appearance, group, reset, row, row_name};
use crate::{
    look::{self, HasLook, appearance::Appearance as Kept, fonts::Role},
    ui::{checkbox, picker, stepper},
};
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, Styled, div, px};

const ROLES: [(Role, &str); 3] = [
    (Role::Interface, "Interface"),
    (Role::Chat, "Chat"),
    (Role::Code, "Code"),
];

fn differs(now: &Kept, usual: &Kept) -> bool {
    now.fonts != usual.fonts
        || now.sizes != usual.sizes
        || now.line_spacing != usual.line_spacing
        || now.ligatures != usual.ligatures
}

fn give_back(now: &mut Kept, usual: Kept) {
    now.fonts = usual.fonts;
    now.sizes = usual.sizes;
    now.line_spacing = usual.line_spacing;
    now.ligatures = usual.ligatures;
}

/// A tenth up or down, without a tail of floating point.
fn spaced(from: f64, up: bool) -> f64 {
    let to = from + if up { 0.1 } else { -0.1 };
    (to * 100.).round() / 100.
}

impl Appearance {
    pub(super) fn text(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let settings = look::settings(cx).clone();
        let changed = differs(&settings, &Kept::default());
        let rows = ROLES.map(|(role, name)| {
            let id = |part: &str| SharedString::from(format!("{}-{part}", role.name()));
            let kept = settings.fonts.get(role).clone();
            let font = picker(
                id("font"),
                format!("{name} font"),
                self.fonts.choices(role, &kept, cx),
                kept,
            )
            .field()
            .searchable()
            .heading("Find a font")
            .typed(self.fonts.typed(role, cx))
            .on_change(move |font, _, cx| {
                let font = font.to_string();
                look::change(cx, false, |settings| match role {
                    Role::Interface => settings.fonts.interface = font,
                    Role::Chat => settings.fonts.chat = font,
                    Role::Code => settings.fonts.code = font,
                });
            });
            let sizes = role.size();
            let size = stepper(
                id("size"),
                format!("{name} text size"),
                *settings.sizes.get(role),
                [sizes.least, sizes.most],
            )
            .precision(0.5)
            .on_change(move |size, _, cx| {
                look::change(cx, false, |settings| match role {
                    Role::Interface => settings.sizes.interface = size,
                    Role::Chat => settings.sizes.chat = size,
                    Role::Code => settings.sizes.code = size,
                });
            });
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(row_name(name, cx).w(look.text_px(58.)))
                .child(div().flex_1().min_w(px(0.)).child(font))
                .child(size)
        });
        let spacing = stepper(
            "line-spacing",
            "Line spacing",
            settings.line_spacing,
            [1.2, 2.4],
        )
        .precision(0.05)
        .step(spaced)
        .on_change(|spacing, _, cx| {
            look::change(cx, false, |settings| settings.line_spacing = spacing);
        });
        // Geist Mono has none to turn off.
        let ligatures = (!settings.fonts.code.is_empty()).then(|| {
            let joins = checkbox("ligatures", "Ligatures in code", settings.ligatures)
                .text(look.text_sm)
                .on_change(|joins, _, cx| {
                    look::change(cx, false, |settings| settings.ligatures = joins);
                });
            div().flex().child(joins)
        });
        let reset = reset("reset-text", "Reset text", changed, give_back);
        group("appearance-text", "Text", reset, cx)
            .children(rows)
            .child(row("Line spacing", spacing, cx))
            .children(ligatures)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_spacing_steps_by_tenths() {
        assert_eq!(spaced(1.7, true), 1.8);
        assert_eq!(spaced(1.75, false), 1.65);
    }

    #[test]
    fn what_differs_is_what_reset_gives_back() {
        let usual = Kept::default();
        let mut now = Kept {
            ligatures: false,
            corners: 0.,
            ..Kept::default()
        };
        now.fonts.code = "Fira Code Variable".into();
        assert!(differs(&now, &usual));
        give_back(&mut now, usual.clone());
        assert!(!differs(&now, &usual));
        assert_eq!(now.corners, 0., "that is Layout's");
    }
}
