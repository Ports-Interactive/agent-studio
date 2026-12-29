//! Customize drawn beside the window: how it looks and what it does, each in its half.
use super::{
    choices::{self, BEHAVES, COLORS, Choice, LETTERS, SHAPE},
    looks::{Looks, keep_look},
    map,
    order::{Lies, Moving},
    parts, pick,
};
use crate::{
    frame::{
        Edit,
        keys::{self, Does},
    },
    kit::{El, el, go, ib, ib_of, icon, scrolled_by, soft, tabs},
    look::{
        self,
        arranged::{Arranged, at},
        installed::Installed,
    },
    model::HasModel,
};
use gpui_kit::{
    App, Bounds, Context, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Window, point, px,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

pub struct Studio {
    looks: Looks,
    scroll: ScrollHandle,
    /// What showed last, which begins at its top.
    shown: SharedString,
    /// The choices of the part come into view next, from under the drawing it was chosen on.
    to_part: Rc<Cell<bool>>,
    /// The rest of a theme's colors show too.
    pub(super) more: bool,
    /// The next keys that are pressed are to do this.
    pub(super) keying: Option<Does>,
    /// An entry of a list that is dragged among the others.
    pub(super) moving: Option<Moving>,
    pub(super) lies: Lies,
    /// The letters this computer has, once they were asked for.
    pub(super) installed: Vec<Installed>,
    pub(super) reads_letters: bool,
    /// The places of the keyboard on the drawing of the window.
    places: HashMap<&'static str, FocusHandle>,
}

/// Whether every choice of `options` is as the design has it.
fn are_first(options: &[Choice], own: &Arranged) -> bool {
    let (own, first) = (own.value(), Arranged::default().value());
    options
        .iter()
        .all(|choice| at(&own, choice.path) == at(&first, choice.path))
}

/// Has all of `options` be as the design has it.
fn restore(options: &'static [Choice], cx: &mut App) {
    let first = Arranged::default().value();
    look::change(cx, |own| {
        for choice in options {
            if let Some(to) = at(&first, choice.path) {
                *own = own.with(choice.path, to.clone());
            }
        }
    });
}

impl Studio {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let frame = cx.model().frame.clone();
        cx.observe(&frame, |own, frame, cx| {
            if frame.read(cx).edit.is_none() {
                own.stop_keying(cx);
            }
            cx.notify();
        })
        .detach();
        // As a window that is built again takes it along.
        cx.on_release(|own, _| {
            if own.keying.is_some() {
                keys::stop_listening();
            }
        })
        .detach();
        let places = choices::PARTS
            .iter()
            .map(|part| (part.id, cx.focus_handle()))
            .collect();
        Self {
            looks: Looks::new(cx),
            scroll: ScrollHandle::new(),
            shown: SharedString::default(),
            to_part: Rc::default(),
            more: false,
            keying: None,
            moving: None,
            lies: Lies::default(),
            installed: Vec::new(),
            reads_letters: false,
            places,
        }
    }

    fn head(&self, edit: &Edit, cx: &mut Context<Self>) -> El {
        let picking = cx.model().frame.read(cx).picking;
        let list = vec![
            (true, "Look".into(), None),
            (false, "Behavior".into(), None),
        ];
        let halves = tabs("Customize", &edit.look, list, |look, _, cx| {
            turn(cx, move |edit| edit.look = look);
        });
        let (undoes, _) = look::steps(cx);
        let picks = ib(
            "square-mouse-pointer",
            if picking {
                "Stop picking"
            } else {
                "Pick a part in the window"
            },
        );
        el("header.head")
            .child(halves.class("halves"))
            .child(el("span.gap"))
            .child(
                picks
                    .key("customize/pick")
                    .class_if(picking, "is-on")
                    .pressed(picking)
                    .press(move |_, _, cx| pick(!picking, cx)),
            )
            .child(
                ib("undo-2", "Undo")
                    .key("customize/undo")
                    .class_if(!undoes, "dim")
                    .press(|_, _, cx| look::undo(cx)),
            )
            .child(
                go("Done")
                    .class("small")
                    .key("customize/done")
                    .press(|_, _, cx| super::close(cx)),
            )
    }

    /// What `options` let one choose, those that mean something as the window is now.
    fn options(
        &mut self,
        options: &[Choice],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<El> {
        let own = look::chosen(cx);
        let options = options.iter().filter(|choice| choice.shows(&own));
        options
            .flat_map(|choice| self.choice(choice, None, window, cx))
            .collect()
    }

    fn part(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Vec<El> {
        let part = choices::part(id);
        let options = part.options;
        let first = are_first(options, &look::chosen(cx));
        let back = ib_of("rotate-ccw", 14., "As it was")
            .key("customize/restore")
            .class_if(first, "dim")
            .press(move |_, _, cx| restore(options, cx));
        let (waits, scroll, own) = (self.to_part.clone(), self.scroll.clone(), cx.weak_entity());
        let comes = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            if !waits.replace(false) {
                return;
            }
            let (scroll, own) = (scroll.clone(), own.clone());
            window.defer(cx, move |_, cx| {
                let (at, view) = (scroll.offset(), scroll.bounds());
                scroll.set_offset(point(at.x, at.y - (bounds.top() - view.top() - px(6.))));
                let _ = own.update(cx, |_, cx| cx.notify());
            });
        };
        let head = el("div.map-part").key("customize/part").lies(comes);
        let mut all = vec![head.child(el("b").child(part.name)).child(back)];
        all.extend(self.options(options, window, cx));
        if !part.does.is_empty() {
            all.push(el("h4").child("What it does"));
        }
        for act in part.does.iter().filter_map(|id| choices::act(id)) {
            all.extend(self.choice(&act.choice, act.alone, window, cx));
        }
        all
    }

    fn behavior(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<El> {
        let mut all = Vec::new();
        for (name, acts) in BEHAVES {
            all.push(el("h4").child(name));
            for act in acts.iter().filter_map(|id| choices::act(id)) {
                all.extend(self.choice(&act.choice, None, window, cx));
            }
        }
        all.push(self.keys(cx));
        all
    }

    fn looks(&mut self, cx: &mut Context<Self>) -> Vec<El> {
        let (gallery, known) = self.looks.gallery(cx);
        let keeps = (!known).then(|| {
            soft("Keep this look")
                .key("look-keep")
                .press(|_, window, cx| keep_look(window, cx))
        });
        std::iter::once(gallery).chain(keeps).collect()
    }

    fn foot() -> El {
        let holds = |on: bool| move |_: &mut Window, cx: &mut App| look::show_first(on, cx);
        let (down, up, left) = (holds(true), holds(false), holds(false));
        let first = el("button.soft.small")
            .key("customize/first")
            .on_mouse_down(MouseButton::Left, move |_, window, cx| down(window, cx))
            .on_mouse_up(MouseButton::Left, move |_, window, cx| up(window, cx))
            .on_hover(move |on, window, cx| {
                if !on {
                    left(window, cx);
                }
            })
            .child(icon("eye", 14.))
            .child("Hold for the original");
        let reset = soft("Reset")
            .class("small")
            .key("customize/reset")
            .press(|_, _, cx| {
                look::change(cx, |own| *own = Arranged::default());
            });
        el("footer").child(first).child(el("span.gap")).child(reset)
    }
}

/// Turns Customize to something else of it.
fn turn(cx: &mut App, change: impl FnOnce(&mut Edit)) {
    let frame = cx.model().frame.clone();
    frame.update(cx, |frame, cx| {
        frame.picking = false;
        if let Some(edit) = &mut frame.edit {
            change(edit);
        }
        cx.notify();
    });
    super::over::point_out(None, cx);
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let whole = el("aside.studio")
            .key("studio")
            .role("region")
            .says("Customize");
        let Some(edit) = cx.model().frame.read(cx).edit.clone() else {
            return whole;
        };
        let part = choices::part(&edit.part).id;
        let of_parts = edit.look && edit.tab == "parts";
        let phone = super::fit().phone();
        // Another tab begins at its top, and so does another part.
        let shown = SharedString::from(match (edit.look, of_parts) {
            (false, _) => "do".to_owned(),
            (true, true) => format!("parts/{part}"),
            (true, false) => edit.tab.to_string(),
        });
        if shown != self.shown {
            // On a phone the drawing goes along with the choices.
            match phone && of_parts && self.shown.starts_with("parts/") {
                true => self.to_part.set(true),
                false => self.scroll.set_offset(point(px(0.), px(0.))),
            }
            self.shown = shown;
            self.stop_keying(cx);
        }
        let own = look::chosen(cx);
        let map =
            of_parts.then(|| el("div.map-box").child(map::draw(&own, part, &self.places, cx)));
        let (over, within) = if phone { (None, map) } else { (map, None) };
        let children = match (edit.look, &*edit.tab) {
            (false, _) => self.behavior(window, cx),
            (true, "parts") => self.part(part, window, cx),
            (true, "looks") => self.looks(cx),
            (true, "colors") => self.options(&COLORS, window, cx),
            (true, "letters") => self.options(&LETTERS, window, cx),
            (true, _) => self.options(&SHAPE, window, cx),
        };
        let list = edit.look.then(|| {
            let names = ["Looks", "Colors", "Letters", "Shape", "Parts"];
            let list = names.map(|name| (name.to_lowercase(), name.into(), None));
            let now = edit.tab.to_string();
            el("div.studio-tabs").child(tabs("Look", &now, list.into(), |tab: String, _, cx| {
                turn(cx, move |edit| edit.tab = tab.into());
            }))
        });
        let body = el("div.scroll.panel-in")
            .key("customize/body")
            .children(within)
            .children(children);
        let body = scrolled_by("customize/scroll", &self.scroll, body, window, cx);
        let whole = whole
            .child(self.head(&edit, cx))
            .children(list)
            .children(over)
            .child(body)
            .child(Self::foot())
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let held = key.modifiers;
                let main = if cfg!(target_os = "macos") {
                    held.platform
                } else {
                    held.control
                };
                match key.key.as_str() {
                    "escape" if cx.model().frame.read(cx).picking => pick(false, cx),
                    "escape" => super::close(cx),
                    "z" if main && !crate::ui::typing(window) => match held.shift {
                        true => look::redo(cx),
                        false => look::undo(cx),
                    },
                    _ => return,
                }
                cx.stop_propagation();
            });
        parts::part(whole, "studio", 0, true)
    }
}
