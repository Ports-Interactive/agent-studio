//! Appearance: tests/appearance.spec.ts.
use super::*;
use crate::look::{
    self, Mode,
    appearance::{Appearance, Preference},
    themes::Theme,
};
use gpui_kit::{ClipboardItem, WindowAppearance};

/// The look as it is kept.
fn kept(cx: &mut VisualTestContext) -> Appearance {
    cx.update(|_, cx| look::settings(cx).clone())
}

/// The theme that shows.
fn theme(cx: &mut VisualTestContext) -> Theme {
    cx.update(|_, cx| look::settings(cx).theme(look::mode(cx)).clone())
}

/// The tile of the theme called `name` among those of `mode`.
fn tile(name: &str, mode: &str, cx: &mut VisualTestContext) -> String {
    let themes = kept(cx).own;
    let own = themes.iter().find(|theme| theme.name == name);
    let own = own.unwrap_or_else(|| panic!("there is no theme {name}"));
    format!("{mode}-themes/{}", own.id)
}

fn paste(text: &str, cx: &mut VisualTestContext) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
    let paste = if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    };
    keys(paste, cx);
}

#[gpui_kit::test]
fn the_wheel_turns_the_page_over_the_sample_too(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    // Too narrow for the sample beside the controls, it stands above them, and not all fits.
    cx.simulate_resize(size(px(700.), px(2000.)));
    settle(cx);
    let top = |cx: &mut VisualTestContext| place("sample", cx).unwrap().top();
    let before = top(cx);
    wheel("sample", 80., cx);
    assert_eq!(before - top(cx), px(80.));
}

#[gpui_kit::test]
fn a_color_changed_in_a_theme_makes_a_theme_of_your_own(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    assert_eq!(theme(cx).id, "graphite");
    click("dark-themes/nord", cx);
    assert_eq!(theme(cx).name, "Nord");
    assert!(!is_there("theme-name", cx) && !is_there("delete", cx));

    // Nord stays as it is: the change goes into a copy, which takes its place.
    let accent = |cx: &mut VisualTestContext| theme(cx).colors.accent.hex();
    click("color-accent", cx);
    fill("color-accent/text", "#ff9e64", cx);
    assert_eq!(theme(cx).name, "Nord copy");
    assert_eq!(accent(cx), "#ff9e64");
    keys("escape", cx);
    assert!(!is_there("color-accent/popover", cx));
    assert_eq!(focused(cx).as_deref(), Some("color-accent"));
    fill("theme-name", "Fjord", cx);
    assert_eq!(theme(cx).name, "Nord copy", "until the name is left");
    keys("enter", cx);
    assert_eq!(theme(cx).name, "Fjord");

    // The accent it began with comes back, and the theme stays the user's own.
    click("color-accent", cx);
    click("color-accent/reset", cx);
    assert_eq!(accent(cx), "#88c0d0");
    assert!(!is_there("color-accent/reset", cx));
    keys("escape", cx);
    assert_eq!(theme(cx).name, "Fjord");

    // A copy stands beside it, its name ready to be typed over.
    click("duplicate", cx);
    assert_eq!(theme(cx).name, "Fjord 2");
    cx.simulate_input("Reef");
    keys("enter", cx);
    let names = kept(cx).own.into_iter().map(|theme| theme.name);
    assert_eq!(names.collect::<Vec<_>>(), ["Fjord", "Reef"]);
    assert_eq!(theme(cx).name, "Reef");
    // A name of nothing is none.
    fill("theme-name", "", cx);
    keys("enter", cx);
    assert_eq!(theme(cx).name, "Reef");
}

#[gpui_kit::test]
fn deleting_a_theme_asks_until_it_is_answered_or_another_shows(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    click("dark-themes/nord", cx);
    for name in ["Fjord", "Reef"] {
        click("duplicate", cx);
        cx.simulate_input(name);
        keys("enter", cx);
    }
    let [fjord, reef] = ["Fjord", "Reef"].map(|name| tile(name, "dark", cx));
    let asks = |cx: &mut VisualTestContext| is_there("delete-theme", cx);
    click("delete", cx);
    assert!(asks(cx));
    // From the trash button the keyboard goes to Cancel, which gives focus back to it.
    keys("tab enter", cx);
    assert!(!asks(cx));
    assert_eq!(focused(cx).as_deref(), Some("delete"));
    click("delete", cx);
    click(&fjord, cx);
    click(&reef, cx);
    assert!(!asks(cx), "another theme showed");
    click("delete", cx);
    for preference in ["light", "dark"] {
        click(&format!("theme/{preference}"), cx);
    }
    assert_eq!(theme(cx).name, "Reef");
    assert!(!asks(cx));

    for own in [reef, fjord] {
        click(&own, cx);
        click("delete", cx);
        keys("tab tab enter", cx);
        assert!(!is_there(&own, cx));
        // What it began as shows again, and has the keyboard.
        assert_eq!(theme(cx).id, "nord");
        assert_eq!(focused(cx).as_deref(), Some("dark-themes/nord"));
    }
    // The app's own look keeps nothing.
    click("dark-themes/graphite", cx);
    assert_eq!(kept(cx), Appearance::default());
    assert_eq!(kept(cx).text(), None);
}

#[gpui_kit::test]
fn a_theme_is_copied_as_text_and_imported_again(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    click("dark-themes/dracula", cx);
    click("copy", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let copied: Value = serde_json::from_str(&copied.unwrap()).unwrap();
    assert_eq!(
        (&copied["name"], &copied["mode"]),
        (&json!("Dracula"), &json!("dark"))
    );
    assert_eq!(copied["colors"]["background"], "#282a36");

    click("import-theme", cx);
    click("add-theme", cx);
    assert!(is_there("import-text", cx), "there is nothing to import");
    click("import-text", cx);
    paste("body { background: red }", cx);
    click("add-theme", cx);
    assert!(says("This is not a theme.", cx));
    assert_eq!(theme(cx).id, "dracula");
    // Escape puts it away, and what was pasted is there when it opens again.
    click("import-text", cx);
    keys("escape", cx);
    assert!(!is_there("import-text", cx));
    assert_eq!(focused(cx).as_deref(), Some("import-theme"));
    keys("enter", cx);
    click("add-theme", cx);
    assert!(says("This is not a theme.", cx));

    // A light theme pasted while dark shows turns the app light, with that theme.
    let mint = json!({ "name": "Mint",
        "colors": { "background": "#f2fbf6", "text": "#123326", "accent": "#128a5c" } });
    click("import-text", cx);
    choose_all(cx);
    paste(&format!("```json\n{mint}\n```"), cx);
    assert!(!says("This is not a theme.", cx));
    // Tab goes from the text to Import.
    keys("tab enter", cx);
    assert!(!is_there("import-text", cx));
    cx.update(|_, cx| assert_eq!(look::preference(cx), Preference::Light));
    assert_eq!(theme(cx).name, "Mint");
    let mint = tile("Mint", "light", cx);
    assert_eq!(focused(cx), Some(mint));
    // The same one again has a name of its own.
    click("copy", cx);
    click("import-theme", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    paste(&copied.unwrap(), cx);
    click("add-theme", cx);
    assert_eq!(theme(cx).name, "Mint 2");
}

#[gpui_kit::test]
fn system_has_a_theme_for_each_appearance(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    let system = |appearance, cx: &mut VisualTestContext| {
        cx.update(|_, cx| look::system_changed(appearance, cx));
        settle(cx);
    };
    assert!(!is_there("light-themes/paper", cx));
    click("theme/system", cx);
    system(WindowAppearance::Dark, cx);
    click("dark-themes/gruvbox-dark", cx);
    // The other appearance is chosen without being shown.
    click("light-themes/solarized-light", cx);
    assert_eq!(theme(cx).id, "gruvbox-dark");
    system(WindowAppearance::Light, cx);
    assert_eq!(theme(cx).id, "solarized-light");
    // Colors now edits the light theme.
    click("color-background", cx);
    fill("color-background/text", "#ffffff", cx);
    assert_eq!(theme(cx).name, "Solarized Light copy");
    let kept = kept(cx);
    assert_eq!(kept.theme(Mode::Dark).id, "gruvbox-dark");
}

#[gpui_kit::test]
fn themes_are_chosen_from_the_keyboard(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    click("theme/dark", cx);
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("dark-themes/graphite"));
    keys("right", cx);
    assert_eq!(focused(cx).as_deref(), Some("dark-themes/black"));
    assert_eq!(theme(cx).id, "black");
    keys("end", cx);
    assert_eq!(theme(cx).id, "solarized-dark");
    keys("right", cx);
    assert_eq!(theme(cx).id, "graphite", "they go around");
    keys("end home", cx);
    assert_eq!(theme(cx).id, "graphite");
    // The whole list is one stop of the keyboard's.
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("import-theme"));
}

#[gpui_kit::test]
fn fonts_are_found_by_name_and_sizes_typed(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    let pick = |name: &str, search: &str, cx: &mut VisualTestContext| {
        click(name, cx);
        cx.simulate_input(search);
        settle(cx);
        keys("enter", cx);
        assert!(
            !is_there(&format!("{name}/popover"), cx),
            "{name}: {search}"
        );
        assert_eq!(focused(cx).as_deref(), Some(name));
    };
    pick("interface-font", "verd", cx);
    pick("chat-font", "source", cx);
    // Geist Mono has no ligatures to turn off.
    assert!(!is_there("ligatures/box", cx));
    pick("code-font", "jet", cx);
    let fonts = kept(cx).fonts;
    assert_eq!(fonts.interface, "Verdana");
    assert_eq!(fonts.chat, "Source Serif 4 Variable");
    assert_eq!(fonts.code, "JetBrains Mono Variable");
    assert!(kept(cx).ligatures);
    click("ligatures/box", cx);
    assert!(!kept(cx).ligatures);
    // Code offers only fonts whose letters have one width.
    click("code-font", cx);
    assert!(is_there("code-font/options/Consolas", cx));
    assert!(!is_there("code-font/options/Verdana", cx));
    keys("escape", cx);
    // A font the list lacks can be typed, and stays a choice.
    pick("interface-font", "Zapf Nowhere", cx);
    assert_eq!(kept(cx).fonts.interface, "Zapf Nowhere");
    click("interface-font", cx);
    assert!(is_there("interface-font/options/Zapf Nowhere", cx));
    cx.simulate_input("geist");
    keys("escape", cx);
    assert_eq!(kept(cx).fonts.interface, "Zapf Nowhere");

    click("interface-size/plus", cx);
    assert_eq!(kept(cx).sizes.interface, 14.);
    let size = |typed: &str, leaves: &str, cx: &mut VisualTestContext| {
        fill("code-size", typed, cx);
        keys(leaves, cx);
        kept(cx).sizes.code
    };
    // One past what the interface holds takes the nearest it does, and text stays a number.
    assert_eq!(size("300", "enter", cx), 24.);
    assert_eq!(size("15,5", "tab", cx), 15.5);
    assert_eq!(size("large", "enter", cx), 15.5);
    click("line-spacing/plus", cx);
    assert_eq!(kept(cx).line_spacing, 1.8);
    click("corners/0", cx);
    click("reset-text", cx);
    assert!(!is_there("reset-text", cx));
    let given_back = Appearance {
        corners: 0.,
        ..Appearance::default()
    };
    assert_eq!(kept(cx), given_back, "Layout has its own Reset");
}

#[gpui_kit::test]
fn the_layout_is_chosen_and_given_back(cx: &mut TestAppContext) {
    let (_, cx) = open(computer(), cx);
    assert!(!is_there("reset-layout", cx));
    for choice in [
        "chat-width/1080",
        "corners/1.5",
        "resources/compact",
        "subchats/off",
    ] {
        click(choice, cx);
    }
    click("sidebar-motion/box", cx);
    click("zoom/plus", cx);
    let chosen = Appearance {
        chat_width: 1080.,
        corners: 1.5,
        resource_meters: "compact".into(),
        subchats: "off".into(),
        sidebar_motion: false,
        zoom: 1.1,
        ..Appearance::default()
    };
    assert_eq!(kept(cx), chosen);
    click("reset-layout", cx);
    assert_eq!(kept(cx), Appearance::default());
}
