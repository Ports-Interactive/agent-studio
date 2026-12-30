//! One thing to choose, drawn by what it is: where a part of the window looks another way with it, as that part.
use super::{
    bench::Bench,
    choices::{Choice, Kind, Val},
    colors,
    pictures::PICTURES,
    samples::{Holds, Sample, Worn},
    shots::{Cut, shot, window_shot},
};
use crate::{
    alerts,
    kit::{El, el, icon, slider, svg, switch},
    look::{self, arranged::at},
};
use gpui_kit::{App, AppContext as _, Context, SharedString, Window};

/// A group of what can be chosen, by its name.
pub(super) fn choice(name: &str) -> El {
    el("fieldset.choice")
        .role("group")
        .says(name.to_owned())
        .child(el("legend").child(name.to_owned()))
}

fn turn(path: &'static str, on: bool, cx: &mut App) {
    look::set(path, on, cx);
    // As it sounds, where there is an app behind the window.
    if path == "do.chime" && on && cx.has_global::<crate::window::Studio>() {
        cx.background_spawn(async { _ = alerts::chime() }).detach();
    }
}

/// What shows the values of `path`: a part of the window, and what of it.
fn drawn_as(path: &str) -> Option<(Sample, Cut)> {
    let own = |sample, wide, high, from| Some((sample, Cut::Fits { wide, high, from }));
    let window = Some((Sample::Window(Default::default()), Cut::WINDOW));
    const THREE: Sample = Sample::Few(&["words", "forecast", "names"]);
    let written = Sample::Box(Holds::Text);
    match path {
        "row.lines" => own(THREE, 230., 150., Some(0.)),
        "density" => own(THREE, 230., 128., Some(0.)),
        "row.subs" => own(Sample::Few(&["tide"]), 270., 132., Some(0.)),
        "side.group" => own(Sample::Sidebar, 284., 300., Some(96.)),
        "side.find" => own(Sample::Sidebar, 284., 110., Some(0.)),
        "side.past" => own(Sample::Past, 284., 300., Some(96.)),
        "side.kind" | "side.at" | "panel.at" | "frame" | "lines" => window,
        "game" | "composer" | "corners" => own(written, 300., 190., None),
        // Whatever its buttons are, the names beside them have room.
        "engine" | "limits" => own(written, 360., 228., None),
        "meters" => own(Sample::Foot, 284., 84., None),
        "chat.width" => own(Sample::Ended, 1000., 420., Some(0.)),
        "chat.mine" => own(Sample::Ended, 340., 150., Some(0.)),
        "chat.marks" => own(Sample::Ended, 340., 170., Some(48.)),
        "chat.work" => own(Sample::Ended, 340., 330., Some(100.)),
        "chat.folds" => own(Sample::Folds, 340., 360., Some(0.)),
        "chat.thoughts" => own(Sample::Ended, 340., 210., Some(100.)),
        "chat.live" => own(Sample::Goes, 340., 300., Some(84.)),
        "now.kind" => own(Sample::Now, 860., 480., Some(0.)),
        _ => None,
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

impl Bench {
    /// The values of `path`, each drawn as what it comes to, or as a small picture of that.
    fn cards(
        &mut self,
        name: &'static str,
        path: &'static str,
        values: &'static [(Val, &'static str)],
        now: &serde_json::Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let (settled, sample) = (self.settled(), drawn_as(path));
        let mut cards = Vec::new();
        for (to, name) in values {
            let to = *to;
            let key = SharedString::from(format!("choice/{path}/{}", to.name()));
            let picture = match sample {
                Some((sample, cut)) => {
                    let worn = Worn::of(&settled.with(path, to.value()), cx);
                    Some(match sample {
                        Sample::Window(_) => window_shot(key.clone(), &worn, window, cx),
                        sample => shot(key.clone(), sample, &worn, cut, window, cx),
                    })
                }
                None => picture(path, to),
            };
            cards.push(
                el("button.card-way")
                    .key(key)
                    .pressed(to.is(now))
                    .children(picture)
                    .child(el("span.d-cap").child(*name))
                    .press(move |_, _, cx| look::set(path, to.value(), cx)),
            );
        }
        let all = el("div.d-cards")
            .class_if(values.len() == 3, "three")
            .class_if(sample.is_none(), "pics-cards");
        choice(name).child(all.children(cards))
    }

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
                let chips = values.iter().map(|(to, name)| {
                    let to = *to;
                    el("button")
                        .key(SharedString::from(format!("choice/{path}/{}", to.name())))
                        .role("radio")
                        .ticked(to.is(&now))
                        .child(*name)
                        .press(move |_, _, cx| look::set(path, to.value(), cx))
                });
                let all = el("div.d-chips.one-of").role("radiogroup").says(name);
                choice(name).class("by-name").child(all.children(chips))
            }
            Kind::Pick { values, .. } => self.cards(name, path, values, &now, window, cx),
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
            Kind::Pieces(bar) => self.chips(name, bar, cx),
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
                        drawn_as(own.path).is_some() || picture(own.path, *value).is_some(),
                        "{} {value:?}",
                        own.path
                    );
                }
            }
        }
        // And none is there that nothing shows.
        for (name, _) in PICTURES {
            let path = name.split('/').next().unwrap_or_default();
            assert!(drawn_as(path).is_none(), "{name}");
        }
    }
}
