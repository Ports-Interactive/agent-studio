//! What stands beside the stage of Customize: the templates of its part, large, of which the sample wears the one the
//! pointer or the keyboard is on and the part the one that is pressed; or all one can choose of it, in tabs.
use super::{
    bench::Bench,
    looks,
    parts::{self, Group, Holds},
    rows::{FEW, few_high},
    samples::{Sample, Worn},
    shots::{Cut, shot, window_shot},
    templates::{self, Shown},
};
use crate::{
    kit::{El, el, ib_of, item, menu_here, soft, tabs},
    look::{self, Arranged},
    ui::{asks_menu, pointed},
};
use gpui_kit::{
    App, Bounds, Context, InteractiveElement as _, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, SharedString, StatefulInteractiveElement as _, Window, point, px,
};
use std::{cell::Cell, collections::HashSet, rc::Rc};

/// What a template of `part` with the look `look` is drawn as, and how large.
fn large(part: &str, look: &Arranged) -> Option<(Sample, Cut)> {
    let own = |sample, high| Some((sample, Cut::Times { times: 1., high }));
    match part {
        "row" => own(Sample::Few(FEW), few_high(look)),
        "sidebar" => own(Sample::Sidebar, 420.),
        "footer" => own(Sample::Foot, 84.),
        "tabs" | "header" => own(Sample::Top, 110.),
        "messages" => own(Sample::Ended, 380.),
        "composer" => own(Sample::Box(super::samples::Holds::Text), 176.),
        "now" => Some((
            Sample::Now,
            Cut::Fits {
                wide: 960.,
                high: 640.,
                from: Some(0.),
            },
        )),
        _ => None,
    }
}

/// What one can do with the template `id` of their own beside having the part wear it.
fn ways_with(
    part: &'static str,
    id: &SharedString,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let id = id.clone();
    let holds = move |_: &mut Window, _: &mut App| {
        let (renamed, gone) = (id.clone(), id.clone());
        let renames = item("Rename").icon("pencil").keys("F2");
        let deletes = item("Delete").icon("trash").danger();
        vec![
            renames
                .press(move |window, cx| templates::rename(part, &renamed, window, cx))
                .into(),
            deletes
                .press(move |_, cx| templates::forget(part, &gone, cx))
                .into(),
        ]
    };
    menu_here("template", at)
        .label("Template")
        .open(holds, window, cx);
}

impl Bench {
    /// All templates of `part`.
    pub(super) fn templates(
        &mut self,
        part: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let all = templates::of(part, cx);
        let known: HashSet<&SharedString> = all.iter().map(|own| &own.id).collect();
        self.places.retain(|id, _| known.contains(id));
        let cards: Vec<El> = (all.iter())
            .map(|own| self.template(part, own, window, cx))
            .collect();
        let sign = match part {
            "window" | "panel" | "now" => "div.d-large.wide",
            _ => "div.d-large",
        };
        // A whole look goes to another device as text.
        let as_text = (part == "window").then(|| {
            let copies = soft("Copy as text").key("look-copy");
            let pastes = soft("Paste a look").key("look-paste");
            el("div.acts")
                .child(copies.press(|_, _, cx| looks::copy_look(cx)))
                .child(pastes.press(|_, window, cx| looks::paste(false, window, cx)))
        });
        let own = el("div.scroll.in-column")
            .child(el(sign).children(cards))
            .children(as_text);
        self.scrolled(format!("templates/{part}"), own, window, cx)
    }

    fn template(
        &mut self,
        part: &'static str,
        own: &Shown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> El {
        let now = look::chosen(cx);
        let on = templates::wears(&now, part, &own.set);
        // What is no part of it is as the window has it.
        let to = templates::worn(&self.settled(), part, &own.set);
        let worn = Worn::of(&to, cx);
        let key = SharedString::from(format!("template/{part}/{}", own.id));
        let picture = match large(part, &to) {
            Some((sample, cut)) => shot(key.clone(), sample, &worn, cut, window, cx),
            None => window_shot(key.clone(), &worn, window, cx),
        };
        let place = self.places.entry(own.id.clone());
        let place = place.or_insert_with(|| cx.focus_handle()).clone();
        let (id, set, bench) = (own.id.clone(), own.set.clone(), cx.weak_entity());
        let card = el("button.large-one")
            .key(key.clone())
            .focused_by(&place.tab_stop(true))
            .pressed(on)
            .says(own.name.clone())
            .child(el("b").child(own.name.clone()))
            .child(picture)
            .on_hover(move |on, _, cx| {
                let _ = bench.update(cx, |bench, cx| {
                    let now = on.then(|| id.clone());
                    // What the pointer left may be another by now.
                    if *on || bench.hovers.as_ref() == Some(&id) {
                        bench.hovers = now;
                        cx.notify();
                    }
                });
            })
            .press(move |_, _, cx| templates::wear(part, &set, cx));
        if !own.mine {
            return el("span.large-box").child(card);
        }
        let lies: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let (told, id) = (lies.clone(), own.id.clone());
        let card = card.lies(move |bounds, _, _| told.set(bounds)).on_key_down(
            move |event: &KeyDownEvent, window, cx| {
                if asks_menu(event) {
                    // Beneath its name, which stands above its picture.
                    let at = lies.get().origin + point(px(12.), px(24.));
                    ways_with(part, &id, pointed(at), window, cx);
                } else if event.keystroke.key == "f2" {
                    templates::rename(part, &id, window, cx);
                } else {
                    return;
                }
                cx.stop_propagation();
            },
        );
        // They lie on the template, which is not what is pressed.
        let (renamed, gone, asked) = (own.id.clone(), own.id.clone(), own.id.clone());
        let names = ib_of("pencil", 13., "Rename")
            .says(format!("Rename {}", own.name))
            .class("tp-x")
            .class("tp-name")
            .key(SharedString::from(format!("{key}/rename")))
            .press(move |_, window, cx| {
                cx.stop_propagation();
                templates::rename(part, &renamed, window, cx);
            });
        let away = ib_of("x", 13., "Delete")
            .says(format!("Delete {}", own.name))
            .class("tp-x")
            .key(SharedString::from(format!("{key}/delete")))
            .press(move |_, _, cx| {
                cx.stop_propagation();
                templates::forget(part, &gone, cx);
            });
        el("span.large-box.mine")
            .child(card)
            .child(names)
            .child(away)
            .on_mouse_down(
                MouseButton::Right,
                move |event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    ways_with(part, &asked, pointed(event.position), window, cx);
                },
            )
    }

    /// All one can choose of `part`, in tabs. What the window does has few choices of many kinds: one kind below the
    /// other, with the keys.
    pub(super) fn choices(
        &mut self,
        part: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<El> {
        let groups = parts::groups(part);
        if part == "do" {
            let mut all = Vec::new();
            for group in &groups {
                let own = self.group(part, group, window, cx);
                let head = el("h4").child(group.name);
                all.push(el("section.part-of").child(head).children(own));
            }
            let keys = el("section.part-of").child(self.keys(cx));
            let bench = cx.weak_entity();
            all.push(match self.seeks_keys {
                true => keys.lies(move |at, window, cx| {
                    let bench = bench.clone();
                    window.defer(cx, move |_, cx| {
                        let _ = bench.update(cx, |bench, cx| bench.shows_keys(at, cx));
                    });
                }),
                false => keys,
            });
            let own = el("div.scroll.choice-in").children(all);
            return vec![self.scrolled("do".into(), own, window, cx)];
        }
        let kept = self.left.tabs.get(part);
        let now = groups
            .iter()
            .find(|own| kept.is_some_and(|kept| kept == own.id));
        let now = now.unwrap_or(&groups[0]);
        let list = (groups.len() > 1).then(|| {
            let list = groups.iter().map(|own| (own.id, own.name.into(), None));
            let bench = cx.weak_entity();
            let list = tabs(
                parts::part(part).name,
                &now.id,
                list.collect(),
                move |tab, _, cx| {
                    let _ = bench.update(cx, |bench, cx| {
                        bench.left.tabs.insert(part.into(), tab.into());
                        bench.left.keep(cx);
                        cx.notify();
                    });
                },
            );
            let list = el("div.choice-tabs").child(list);
            crate::kit::sideways("customize/tabs", list, window, cx)
        });
        let own = self.group(part, now, window, cx);
        let own = el("div.scroll.choice-in").children(own);
        let own = self.scrolled(format!("choices/{part}/{}", now.id), own, window, cx);
        list.into_iter().chain([own]).collect()
    }

    fn group(
        &mut self,
        part: &'static str,
        group: &Group,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<El> {
        match &group.holds {
            Holds::Ways(of) => self.ways(*of, window, cx),
            Holds::States => Self::states(cx),
            Holds::Options(options) => {
                let own = look::chosen(cx);
                let options = options.iter().filter(|choice| choice.shows(&own));
                let options = options.flat_map(|choice| self.choice(choice, None, window, cx));
                options.collect()
            }
            Holds::Acts { acts, apart } => {
                let acts = acts.iter().filter_map(|id| super::choices::act(id));
                let own = acts.flat_map(|act| {
                    let name = act.alone.filter(|_| *apart && part != "do");
                    self.choice(&act.choice, name, window, cx)
                });
                own.collect()
            }
        }
    }
}
