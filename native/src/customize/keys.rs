//! The keys of the window, each to be pressed anew.
use super::{draw::choice, studio::Studio};
use crate::{
    frame::keys::{self, Does},
    kit::{El, el, ib_of},
    look::{self, HasLook},
};
use gpui_kit::{Context, IntoElement, MouseDownEvent, SharedString, Styled as _, canvas};

/// Has `does` on the keys `told`, or on those it has by itself.
fn give(does: Does, told: Option<String>, cx: &mut gpui_kit::App) {
    look::change(cx, |own| match told.filter(|told| told != does.first()) {
        Some(told) => _ = own.keys.insert(does.id().into(), told),
        None => _ = own.keys.remove(does.id()),
    });
}

impl Studio {
    /// Waits for the keys that are to do `does`, or no longer where it did already.
    fn waits_for(&mut self, does: Does, cx: &mut Context<Self>) {
        let again = self.keying == Some(does);
        self.keying = (!again).then_some(does);
        cx.notify();
        if again {
            return keys::stop_listening();
        }
        let own = cx.weak_entity();
        keys::listen(move |told, _, cx| {
            let _ = own.update(cx, |own, cx| {
                own.keying = None;
                cx.notify();
            });
            if told.is_some() {
                give(does, told, cx);
            }
        });
    }

    /// Nobody presses keys for it any more.
    pub(super) fn stop_keying(&mut self, cx: &mut Context<Self>) {
        if self.keying.take().is_some() {
            keys::stop_listening();
            cx.notify();
        }
    }

    /// A press anywhere but on the button that waits has it wait no more.
    fn hears_elsewhere(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let own = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase.capture() && !bounds.contains(&event.position) {
                        let _ = own.update(cx, |own, cx| own.stop_keying(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn keys(&self, cx: &mut Context<Self>) -> El {
        let own = cx.own();
        let now = |does: Does| own.keys.get(does.id()).map_or(does.first(), String::as_str);
        let rows = Does::ALL.map(|does| {
            let waits = self.keying == Some(does);
            let also = Does::ALL
                .into_iter()
                .find(|other| *other != does && now(*other) == now(does));
            let also = also.map(|other| el("small.warn").child(format!(" also {}", other.name())));
            let key = |part: &str| SharedString::from(format!("key/{}{part}", does.id()));
            let back = (own.keys.contains_key(does.id()) && !waits).then(|| {
                ib_of("rotate-ccw", 13., format!("Back to {}", does.first()))
                    .key(key("/back"))
                    .press(move |_, _, cx| give(does, None, cx))
            });
            let studio = cx.weak_entity();
            let says = if waits {
                "Press keys\u{2026}".into()
            } else {
                keys::of(does, cx)
            };
            let elsewhere = waits.then(|| self.hears_elsewhere(cx));
            let cap = el("button.key-cap")
                .key(key(""))
                .class_if(waits, "on")
                .says(format!("{}: {says}", does.name()))
                .child(says)
                .press(move |_, _, cx| {
                    let _ = studio.update(cx, |studio, cx| studio.waits_for(does, cx));
                });
            let cap = elsewhere.into_iter().fold(cap, El::still);
            el("div.order")
                .child(el("span").child(does.name()).children(also))
                .children(back)
                .child(cap)
        });
        choice("Keys").class("keys-list").children(rows)
    }
}
