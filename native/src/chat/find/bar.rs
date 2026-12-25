//! The bar Find is asked in, over the messages: how many times the words are there, at which of them its
//! reader is, and the ways to the others.
use super::{Finder, Way};
use crate::kit::{El, el, ib, icon, typed};
use gpui_kit::{
    Context, IntoElement, KeyDownEvent, Render, Window, base::input::InputAccessibility, prelude::*,
};

impl Render for Finder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (at, all) = self.count();
        self.field.update(cx, |field, cx| {
            field.set_placeholder("Find in chat", window, cx);
            let read = InputAccessibility::new(Some(gpui_kit::Role::SearchInput));
            field.set_accessibility(read.with_label(Some("Find in chat".into())));
        });
        let count = self.search.sought().is_some().then(|| match all {
            0 => "None".to_owned(),
            all => format!("{at} of {all}"),
        });
        let finder = cx.entity();
        let go = |way: Way| {
            let finder = finder.clone();
            move |_: &crate::kit::Press, window: &mut Window, cx: &mut gpui_kit::App| {
                finder.update(cx, |finder, cx| finder.go(way, window, cx));
            }
        };
        let way = |key: &'static str, name: &'static str, mark: &str, way: Way| -> El {
            ib(mark, name).key(key).disabled(all == 0).press(go(way))
        };
        let closes = finder.clone();
        let close = ib("x", "Close")
            .key("find-close")
            .press(move |_, window, cx| {
                closes.update(cx, |finder, cx| finder.close(window, cx));
            });
        el("div.finder")
            .key("find")
            .role("search")
            .says("Find in chat")
            .focused_by(&self.bar)
            .on_key_down(cx.listener(|finder, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    finder.close(window, cx);
                }
            }))
            .child(icon("search", 14.))
            .child(el("div.finder-in").child(typed(&self.field, "Find in chat")))
            .child(
                el("small.finder-n")
                    .role("status")
                    .child(count.unwrap_or_default()),
            )
            .child(way("find-previous", "Before", "arrow-up", Way::Back))
            .child(way("find-next", "Next", "arrow-down", Way::On))
            .child(close)
            // A press of a button leaves the keyboard where it is, as in a browser's bar.
            .capture_any_mouse_down(|_, _, _| {})
    }
}
