//! The list of Settings, which stands at the side while the window is there, in the place of the chats: a field to find
//! something by, the pages, and beneath Look and behavior the parts of the window that are customized there.
use super::{Page, now};
use crate::{
    customize,
    frame::{self, Fit},
    kit::{El, el, icon, scrolled_by, typed},
    look,
    model::{HasModel, Place},
    palette::{SETTINGS, single},
    ui::{draws, typing},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    Render, ScrollHandle, SharedString, Window,
    base::input::{InputEvent, InputState},
};

pub struct List {
    find: Entity<InputState>,
    scroll: ScrollHandle,
    /// The page of Settings that shows and the part that is customized there, none while another place does.
    shown: Option<(&'static str, &'static str)>,
}

/// What is found: pages in their order, and of the parts under Look and behavior those that are meant, where not all are.
struct Found {
    pages: Vec<&'static Page>,
    parts: Option<Vec<&'static customize::Named>>,
    /// Where on that page is what is called so itself: a part, and the tab of what one can choose there.
    named: Option<(&'static str, Option<&'static str>)>,
}

impl Found {
    fn has(&self, (page, part): (&str, &str)) -> bool {
        match (&self.parts, page) {
            (Some(parts), "look") => parts.iter().any(|own| own.id == part),
            _ => self.pages.iter().any(|own| own.0 == page),
        }
    }
}

/// The pages whose name or words hold `sought`, or where none do those with a setting whose name does. A part of the
/// window is found by its name beneath its page.
fn found(sought: &str) -> Found {
    let sought = sought.trim().to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&sought);
    let named = |page: &Page| holds(page.1) || holds(page.3);
    let parts =
        match sought.is_empty() || SETTINGS.iter().any(|page| page.0 == "look" && named(page)) {
            true => None,
            false => Some(customize::named_as(&sought)),
        };
    let has_parts = parts.as_ref().is_some_and(|parts| !parts.is_empty());
    let pages = |holds: &dyn Fn(&Page) -> bool| -> Vec<&'static Page> {
        let pages = SETTINGS.iter();
        pages
            .filter(|page| holds(page) || has_parts && page.0 == "look")
            .collect()
    };
    let mut all = pages(&named);
    if all.is_empty() {
        all = pages(&|page| single().any(|(name, on, _)| on == page.0 && holds(name)));
    }
    // A part by all of its name, and a single setting by the first words of its own.
    let begins = |name: &str| {
        let rest = name.to_lowercase();
        let rest = rest.strip_prefix(&sought);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    let part = customize::named_as("").into_iter();
    let part = part.filter(|own| own.name.to_lowercase() == sought);
    let part = part.map(|own| (own.id, None)).next();
    let within = || {
        let mut all = single().filter(|own| begins(own.0));
        let (part, tab) = all.find_map(|own| own.2)?;
        Some((part, Some(tab)))
    };
    let named = part.or_else(within).filter(|_| !sought.is_empty());
    Found {
        pages: all,
        parts: parts.filter(|_| has_parts),
        named,
    }
}

impl List {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (frame, nav) = (cx.model().frame.clone(), cx.model().nav.clone());
        cx.observe_in(&frame, window, |list, _, window, cx| {
            list.follow(window, cx)
        })
        .detach();
        cx.observe_in(&nav, window, |list, _, window, cx| list.follow(window, cx))
            .detach();
        // A part says whether something of it was changed.
        let own = cx.weak_entity();
        look::on_change(cx, move |cx| {
            _ = own.update(cx, |_, cx| cx.notify());
        });
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find a setting"));
        cx.subscribe_in(&find, window, |_, find, told, window, cx| {
            let sought = find.read(cx).value().to_string();
            match told {
                // As narrow as a phone the window has the list or its page, and goes to that once one is through: with
                // Enter, or a press on what is found.
                InputEvent::Change if Fit::of(window).phone() => cx.notify(),
                InputEvent::Change => {
                    cx.notify();
                    Self::shows(&sought, window, cx);
                }
                InputEvent::PressEnter { .. } if !found(&sought).pages.is_empty() => {
                    Self::shows(&sought, window, cx);
                    frame::go_setting(now(cx), cx);
                }
                _ => {}
            }
        })
        .detach();
        Self {
            find,
            scroll: ScrollHandle::new(),
            shown: Self::shown(cx),
        }
    }

    fn shown(cx: &App) -> Option<(&'static str, &'static str)> {
        let is_there = *cx.model().nav.read(cx).place() == Place::Settings;
        is_there.then(|| (now(cx), cx.model().frame.read(cx).part))
    }

    /// Goes by what shows now. Words that do not lead to that were for something else, as they are once Settings was left:
    /// the list has all of it again.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = Self::shown(cx);
        if std::mem::replace(&mut self.shown, shown) == shown {
            return;
        }
        let sought = self.find.read(cx).value();
        let leads = shown.is_some_and(|shown| found(&sought).has(shown));
        if !sought.is_empty() && !leads {
            self.find
                .update(cx, |find, cx| find.set_value("", window, cx));
        }
        cx.notify();
    }

    /// Has what is called so itself show, else the first that is found, where what shows is none of that.
    fn shows(sought: &str, window: &mut Window, cx: &mut App) {
        let found = found(sought);
        match found.named {
            Some((part, Some(tab))) => return customize::opens_at(part, tab, window, cx),
            Some((part, None)) => return frame::customize(part, cx),
            None => {}
        }
        if found.has((now(cx), cx.model().frame.read(cx).part)) {
            return;
        }
        let meant = found.parts.as_ref().and_then(|parts| parts.first());
        match (found.pages.first(), meant) {
            (Some(("look", ..)), Some(part)) => frame::customize(part.id, cx),
            (Some((first, ..)), _) => frame::go_setting(*first, cx),
            _ => {}
        }
    }

    /// A page to go to. The one with the parts beneath it has them out while it shows.
    fn page((id, name, glyph, _): &'static Page, at: &str) -> El {
        let (on, folds) = (*id == at, *id == "look");
        let own = el("button")
            .key(SharedString::from(format!("setting/{id}")))
            .class_if(on, if folds { "is-open" } else { "on" })
            .child(icon(glyph, 16.))
            .child(el("span").child(*name))
            .press(move |_, _, cx| frame::go_setting(*id, cx));
        match folds {
            true => own.expanded(on),
            false => own.selected(on),
        }
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        draws("settings/list");
        let at = now(cx);
        let found = found(&self.find.read(cx).value());
        let none = found
            .pages
            .is_empty()
            .then(|| el("p.none").child("Nothing found."));
        let parts = match &found.parts {
            Some(parts) => Some(parts.clone()),
            None => (at == "look").then(|| customize::named_as("")),
        };
        let mut parts =
            parts.map(|parts| el("div.set-parts").children(customize::entries(parts, cx)));
        let mut entries = Vec::new();
        for page in &found.pages {
            entries.push(Self::page(page, at));
            if page.0 == "look" {
                entries.extend(parts.take());
            }
        }
        let back = el("button.set-back")
            .key("settings/back")
            .says("Settings, back, Esc")
            .title("Back")
            .child(icon("arrow-left", 15.))
            .child(el("span").child("Settings"))
            .child(el("kbd").child("Esc"))
            .press(|_, _, cx| frame::leave_settings(cx));
        let find = self.find.clone();
        let field = el("input.field")
            .key("find-setting")
            .child(typed(&self.find, "Find a setting"))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key != "escape" || !typing(window) {
                    return;
                }
                // What is looked for goes first.
                match find.read(cx).value().is_empty() {
                    true => frame::leave_settings(cx),
                    false => find.update(cx, |find, cx| find.set_value("", window, cx)),
                }
                cx.stop_propagation();
            });
        let list = el("nav.set-list.scroll")
            .key("settings/list")
            .role("navigation")
            .says("Settings")
            .child(field)
            .children(entries)
            .children(none);
        let list = scrolled_by("settings/list", &self.scroll, list, window, cx);
        el("div.set-side")
            .key("settings/side")
            .child(back)
            .child(list)
    }
}
