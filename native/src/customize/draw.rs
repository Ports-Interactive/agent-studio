//! One thing to choose, drawn by what it is.
use super::{
    bars::{self, Bar},
    choices::{Choice, Kind, Val},
    colors,
    pictures::PICTURES,
    studio::Studio,
};
use crate::{
    alerts,
    kit::{El, el, icon, slider, svg, switch, tabs},
    look::{
        self,
        arranged::{List, at},
    },
    model::{HasModel, Place},
    sidebar,
};
use gpui_kit::{
    App, AppContext as _, Context, InteractiveElement as _, MouseButton, MouseDownEvent,
    SharedString, Window,
};

/// A group of what can be chosen, by its name.
pub(super) fn choice(name: &str) -> El {
    el("fieldset.choice")
        .role("group")
        .says(name.to_owned())
        .child(el("legend").child(name.to_owned()))
}

/// Puts `to` where the look keeps `path`, and has the window show what that changes.
fn choose(path: &'static str, to: Val, cx: &mut App) {
    look::set(path, to.value(), cx);
    let model = cx.model().clone();
    match path {
        "now.kind" => model.nav.update(cx, |nav, cx| nav.go(Place::Now, cx)),
        "side.past" => sidebar::show_list(List::History, cx),
        _ => {}
    }
}

fn turn(path: &'static str, on: bool, cx: &mut App) {
    look::set(path, on, cx);
    let model = cx.model().clone();
    match path {
        "panel.open" => {
            if let Some(chat) = model.nav.read(cx).chat().cloned() {
                model.frame.update(cx, |frame, cx| {
                    frame.change_panel(&chat, |panel| (panel.open, panel.shut) = (on, !on), cx);
                });
            }
        }
        // As it sounds, where there is an app behind the window.
        "do.chime" if on && cx.has_global::<crate::window::Studio>() => {
            cx.background_spawn(async { _ = alerts::chime() }).detach();
        }
        _ => {}
    }
}

/// The small picture of the value `to` of `path`, where there is one.
fn picture(path: &str, to: Val) -> Option<El> {
    let name = format!("{path}/{}", to.name());
    let at = PICTURES
        .binary_search_by(|own| own.0.cmp(name.as_str()))
        .ok()?;
    Some(svg(&format!(
        r#"<svg class="pic" viewBox="0 0 64 44">{}</svg>"#,
        PICTURES[at].1
    )))
}

/// The buttons of a bar that show in none, each to be pressed into it or dragged to its place there.
fn tray(name: &'static str, bar: Bar, cx: &App) -> El {
    let off = bars::missing(bar, &look::chosen(cx));
    let says = if off.is_empty() {
        "All shown"
    } else {
        "Not shown"
    };
    let pieces = off.into_iter().map(|id| {
        let (name, glyph) = bars::called(id);
        el("button.tray-piece")
            .key(SharedString::from(format!("tray/{id}")))
            .title("Drag it into the window, or press")
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    bars::hold(id, None, event.position, cx);
                },
            )
            .press(move |_, _, cx| bars::add(id, bar, cx))
            .child(icon(glyph, 16.))
            .child(el("span").child(name))
    });
    let pieces: Vec<El> = pieces.collect();
    choice(name).child(
        el("div.tray")
            .child(el("small").child(says))
            .child(el("div").children(pieces)),
    )
}

impl Studio {
    /// What `own` lets one choose. `name`: what it is called here, where that is not its own name.
    pub(super) fn choice(
        &mut self,
        own: &Choice,
        name: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<El> {
        let (name, path) = (name.unwrap_or(own.name), own.path);
        let all = look::chosen(cx).value();
        let now = at(&all, path).cloned().unwrap_or_default();
        vec![match own.kind {
            Kind::Pick {
                values,
                plain: true,
            } => {
                let chosen = values.iter().position(|own| own.0.is(&now));
                let list = values.iter().enumerate();
                let list = list
                    .map(|(at, own)| (Some(at), own.1.into(), None))
                    .collect();
                choice(name).child(tabs(name, &chosen, list, move |at, _, cx| {
                    if let Some((to, _)) = at.and_then(|at| values.get(at)) {
                        choose(path, *to, cx);
                    }
                }))
            }
            Kind::Pick { values, .. } => {
                let tiles = values.iter().map(|(to, name)| {
                    let to = *to;
                    el("button")
                        .key(SharedString::from(format!("choice/{path}/{}", to.name())))
                        .pressed(to.is(&now))
                        .children(picture(path, to))
                        .child(el("span").child(*name))
                        .press(move |_, _, cx| choose(path, to, cx))
                });
                choice(name).child(el("div.pics").children(tiles))
            }
            Kind::Slide { range, unit } => {
                let now = now.as_f64().unwrap_or(range[0]);
                let now = (now * 1000.).round() / 1000.;
                let put = move |to: f64, cx: &mut App| {
                    look::drift(cx, |own| *own = own.with(path, to.into()));
                };
                let key = format!("choice/{path}");
                el("label.slide")
                    .child(
                        el("span")
                            .child(name)
                            .child(el("b").child(format!("{now}{unit}"))),
                    )
                    .child(slider(key, name, now, range, put, window, cx))
            }
            Kind::Flag => {
                let on = now.as_bool().unwrap_or_default();
                let own = switch(name, None, on, true, move |on, _, cx| turn(path, on, cx));
                own.key(SharedString::from(format!("choice/{path}")))
            }
            Kind::Pieces(bar) => tray(name, bar, cx),
            Kind::Order(of) => self.order(name, of, cx),
            Kind::Letters(of) => self.letters(name, of, cx),
            Kind::Themes => return colors::themes(name, cx),
            Kind::Wells => colors::wells(name, cx),
            Kind::Contrast => colors::contrast(name, window, cx),
            Kind::MoreColors => {
                let (open, studio) = (self.more, cx.weak_entity());
                let turns = el("button.quiet.turn-line")
                    .key("more-colors")
                    .expanded(open)
                    .child(
                        icon("chevron-right", 13.)
                            .class("turn")
                            .class_if(open, "down"),
                    )
                    .child(name)
                    .press(move |_, _, cx| {
                        let _ = studio.update(cx, |own, cx| {
                            own.more = !open;
                            cx.notify();
                        });
                    });
                let more = open.then(|| colors::more(cx));
                return std::iter::once(turns)
                    .chain(more.into_iter().flatten())
                    .collect();
            }
            Kind::ThemeActs => colors::acts(cx),
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::{super::choices::*, *};

    #[test]
    fn every_value_that_is_drawn_has_its_picture() {
        let parts = PARTS.iter().flat_map(|part| part.options);
        let all = parts
            .chain(ACTS.iter().map(|act| &act.choice))
            .chain(&SHAPE);
        for own in all {
            if let Kind::Pick {
                values,
                plain: false,
            } = own.kind
            {
                for (value, _) in values {
                    assert!(
                        picture(own.path, *value).is_some(),
                        "{} {value:?}",
                        own.path
                    );
                }
            }
        }
    }
}
