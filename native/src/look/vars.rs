//! What an arrangement is to the window's stylesheet (native/look): the values its rules go by, and
//! the letters it names.
use super::{
    appearance,
    arranged::{Arranged, Corners, Density, Lines},
    fonts,
    inks::inks,
    sheet::Mode,
    themes::Theme,
    ways::Shows,
};
use agent_studio_markup::{self as markup, Name, Own, Page, Sheet};
use gpui_kit::{App, Font, FontFallbacks, FontStyle, FontWeight, px};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// The window's sheets, in the order they come.
const SHEETS: [&str; 11] = [
    include_str!("../../look/app.css"),
    include_str!("../../look/parts.css"),
    include_str!("../../look/history.css"),
    include_str!("../../look/made.css"),
    include_str!("../../look/flows.css"),
    include_str!("../../look/context.css"),
    include_str!("../../look/holds.css"),
    include_str!("../../look/ways.css"),
    include_str!("../../look/desk.css"),
    include_str!("../../look/pixels.css"),
    include_str!("../../look/window.css"),
];

thread_local! {
    static PIXELS: Cell<bool> = const { Cell::new(false) };
    static SHEET: Rc<Sheet> = Rc::new(Page::read(&SHEETS));
    static FACES: RefCell<HashMap<String, Rc<markup::Face>>> = RefCell::default();
}

/// The sheets, read once.
pub fn sheet() -> Rc<Sheet> {
    SHEET.with(Rc::clone)
}

/// The families of a font, the first of them the one chosen.
pub fn stack(family: &str) -> String {
    let rest = match family {
        own if own.contains("Mono") => "ui-monospace, Consolas, monospace",
        own if own.contains("Serif") => "Georgia, serif",
        _ => "'Geist', system-ui, sans-serif",
    };
    format!("'{family}', {rest}")
}

fn pixels(length: f32) -> String {
    format!("{length}px")
}

/// Everything the rules go by: the theme's tokens, worked out as 1.x works them out, with the sizes,
/// corners, lines and letters of the arrangement.
pub fn values(own: &Arranged, mode: Mode, themes: &[Theme]) -> Vec<(String, String)> {
    worn(own, mode, themes).1
}

/// The same, and whether what it comes to is dark or light: a theme chosen for the dark may be a pale one.
pub fn worn(own: &Arranged, mode: Mode, themes: &[Theme]) -> (Mode, Vec<(String, String)>) {
    let look = own.theme(mode, themes).look();
    let base = look.base;
    let mut values = appearance::tokens(&look);
    let shows = Shows::of(&look);
    let own_tokens = values.clone();
    let line = match own.lines {
        Lines::None => "transparent".into(),
        Lines::Soft => values["--border"].clone(),
        Lines::Strong => values["--border-hover"].clone(),
    };
    let round = match own.corners {
        Corners::Square => 0.,
        Corners::Subtle => 0.5,
        Corners::Round => 1.,
        Corners::Soft => 1.7,
    };
    let pill = match own.corners {
        Corners::Square => "0px",
        Corners::Subtle => "4px",
        _ => "99px",
    };
    let air = match own.density {
        Density::Compact => "0.75",
        Density::Normal => "1",
        Density::Roomy => "1.25",
    };
    let mut put = |name: &str, value: String| {
        values.insert(name.into(), value);
    };
    put("--line", line);
    put("--ui", stack(own.letters()));
    put("--read", stack(own.chat_letters()));
    put("--mono", stack(own.code_letters()));
    put("--code-fs", pixels(own.code_text));
    put("--leading", own.leading.to_string());
    let ligatures = if own.ligatures { "normal" } else { "none" };
    put("--liga", ligatures.into());
    put("--fs", pixels(own.text));
    put("--fs-s", pixels(own.text - 1.));
    put("--fs-xs", pixels(own.text - 2.));
    put("--chat-fs", pixels(own.chat_text));
    for (name, radius) in [("--r1", 5.), ("--r2", 8.), ("--r3", 12.), ("--r4", 16.)] {
        put(name, pixels(radius * round));
    }
    put("--pill", pill.into());
    put("--row", pixels(own.row_height()));
    put("--air", air.into());
    put("--chat-w", pixels(own.chat_width()));
    put("--side-w", pixels(own.side.width));
    put("--panel-w", pixels(own.panel.width));
    put("--panel-h", pixels(own.panel.high));
    put("--dot", "99px".into());
    for (name, value) in own.row.way.values(base, shows) {
        put(name, value);
    }
    for (name, value) in inks(&own_tokens, base) {
        put(name, value);
    }
    if own.is_pixels() {
        // Drawn in pixels every corner goes in steps of one pixel (pixels.css).
        for name in ["--r1", "--r2", "--r3", "--r4", "--pill"] {
            put(name, "var(--p)".into());
        }
        put("--dot", "0px".into());
    }
    (base, values.into_iter().collect())
}

/// The values by the names the engine knows them by.
pub fn named(values: Vec<(String, String)>) -> impl Iterator<Item = (Name, Rc<str>)> {
    let values = values.into_iter();
    values.map(|(name, value)| (Name::of(&name), Rc::from(value)))
}

/// Whether the window is drawn in pixels now.
pub fn in_pixels() -> bool {
    PIXELS.get()
}

/// What `draw` makes, whose icons and prints are drawn as `own` has them: in pixels or not.
pub fn drawn_as<R>(own: &Arranged, draw: impl FnOnce() -> R) -> R {
    let before = PIXELS.replace(own.is_pixels());
    let drawn = draw();
    PIXELS.set(before);
    drawn
}

/// Has every element of the window drawn by the arrangement from now on.
pub fn show(own: &Arranged, mode: Mode, themes: &[Theme], cx: &mut App) {
    PIXELS.set(own.is_pixels());
    let values = named(values(own, mode, themes));
    let own = Rc::new(Own::new(values, None));
    Page::show(sheet(), own, Rc::new(face), cx);
}

/// The font a stack of families names, loaded if the app brings it, with how far it reaches.
pub fn face(stack: &str, cx: &App) -> Rc<markup::Face> {
    if let Some(face) = FACES.with_borrow(|faces| faces.get(stack).cloned()) {
        return face;
    }
    let mut families = stack.split(',').map(|family| {
        let family = family.trim().trim_matches(['"', '\'']);
        match family {
            "system-ui" | "sans-serif" => ".SystemUIFont",
            "ui-monospace" | "monospace" => "Consolas",
            "serif" => "Times New Roman",
            own => own,
        }
    });
    let family = families.next().unwrap_or(".SystemUIFont").to_owned();
    let mut rest: Vec<String> = families.map(str::to_owned).collect();
    rest.dedup();
    let text = cx.text_system();
    fonts::ready(&family, text);
    let features = fonts::drawn_for_text(&family, &fonts::kerned(&[]));
    let font = Font {
        family: family.clone().into(),
        features: features.clone(),
        fallbacks: None,
        weight: FontWeight(400.),
        style: FontStyle::Normal,
    };
    let (id, em) = (text.resolve_font(&font), px(1000.));
    let face = Rc::new(markup::Face {
        family: family.into(),
        fallbacks: FontFallbacks::from_fonts(rest),
        features,
        ascent: text.ascent(id, em) / em,
        descent: text.descent(id, em).abs() / em,
    });
    FACES.with_borrow_mut(|faces| faces.insert(stack.to_owned(), face.clone()));
    face
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the design's page works out for its own look (`varsOf`), but for what only it has.
    #[test]
    fn the_sheets_say_nothing_the_window_does_not_know() {
        assert_eq!(sheet().unread, Vec::<String>::new());
    }

    #[test]
    fn values_follow_the_arrangement() {
        let of = |own: &Arranged| -> HashMap<String, String> {
            values(own, Mode::Dark, &[]).into_iter().collect()
        };
        let first = of(&Arranged::default());
        assert_eq!(first["--fs-s"], "12px");
        assert_eq!(first["--r3"], "12px");
        assert_eq!(first["--line"], first["--border"]);
        assert_eq!(first["--ui"], "'Geist', 'Geist', system-ui, sans-serif");
        let pixels = of(&Arranged::of(
            &serde_json::json!({"game": 1, "lines": "strong"}),
        ));
        assert_eq!(pixels["--r3"], "var(--p)");
        assert_eq!(pixels["--line"], pixels["--border-hover"]);
        assert!(pixels["--ui"].starts_with("'Saira'"));
        assert!(pixels["--mono"].starts_with("'JetBrains Mono'"));
    }
}
