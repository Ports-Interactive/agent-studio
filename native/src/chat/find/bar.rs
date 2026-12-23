//! The bar a search is written in, over the chat's top corner: its field, which of the matches its
//! reader is at, and the way to the one before and the next.
use super::{Finder, Way};
use crate::{
    look::HasLook,
    motion::{EASE, entering, fading, moving},
    ui::{Button, TextStyles, editing, faded, glowing, icon, measured},
};
use gpui_kit::{
    Context, ElementId, Focusable, IntoElement, KeyDownEvent, ParentElement, Render, Role, Styled,
    Window, base::input::InputAccessibility, canvas, div, prelude::*, px,
};

/// How far it lies from the chat's top, and from its scrollbar.
const AWAY: f32 = 8.;
const SCROLLBAR: f32 = 10.;

impl Render for Finder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let (at, all) = self.count();
        let id = ElementId::from("find");
        let focused = self.field.focus_handle(cx).is_focused(window);
        self.field.update(cx, |field, cx| {
            field.set_placeholder("Find", window, cx);
            let read = InputAccessibility::new(Some(Role::SearchInput));
            field.set_accessibility(read.with_label(Some("Find".into())));
        });
        let border = match focused {
            true => look.accent_border,
            false => look.border_strong,
        };
        let border = fading(&id, "border", border, window, cx);
        let glow = if focused { 1. } else { 0. };
        let glow = moving(&id, "glow", glow, look.duration_fast, EASE, window, cx);
        let count = (self.search.sought().is_some()).then(|| {
            div()
                .id("count")
                .role(Role::Status)
                .aria_label(format!("{at} of {all}"))
                .flex_none()
                .sized(look.text_xs, &look)
                .font_features(look.interface.with(&[("tnum", 1)]))
                .text_color(look.text_muted)
                .child(format!("{at}/{all}"))
        });
        let button = |id: &'static str, name: &'static str, glyph: &'static str| {
            Button::icon(id, icon(glyph, 15.), name).side(look.control_sm)
        };
        let go = |way: Way| {
            cx.listener(move |finder, _: &gpui_kit::ClickEvent, window, cx| {
                finder.go(way, window, cx)
            })
        };
        let (back, on) = (go(Way::Back), go(Way::On));
        let close = cx.listener(|finder, _: &gpui_kit::ClickEvent, window, cx| {
            finder.close(window, cx);
        });
        let previous = button("find-previous", "Previous", "chevron-up").disabled(all == 0);
        let next = button("find-next", "Next", "chevron-down").disabled(all == 0);
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            // A press of one leaves the keyboard where it is, as in a browser's bar.
            .id("find-buttons")
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .child(measured("find-previous", previous.on_click(back)))
            .child(measured("find-next", next.on_click(on)))
            .child(measured(
                "find-close",
                button("find-close", "Close", "x").on_click(close),
            ));
        let bar = div()
            .id(id.clone())
            .role(Role::Search)
            .aria_label("Find")
            .track_focus(&self.bar)
            .block_mouse_except_scroll()
            .on_key_down(cx.listener(|finder, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    finder.close(window, cx);
                }
            }))
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(11.))
            .pr(px(4.))
            .py(px(4.))
            .border_1()
            .border_color(border)
            .rounded(look.radius_lg)
            .bg(look.surface_overlay)
            .shadow(look.shadow_md.clone())
            .child(
                // As wide whatever the count is, whose room is the field's.
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .w(look.text_px(212.))
                    .child(
                        editing(&self.field, look.text_sm, cx)
                            .flex_1()
                            .min_w(px(0.))
                            .leading(1.45),
                    )
                    .children(count.map(|count| measured("find-count", count))),
            )
            .child(buttons);
        let handle = self.handle.clone();
        let lies = canvas(move |bounds, _, _| handle.cover(bounds), |_, (), _, _| {});
        let shown = entering(&id, look.duration_fast, window, cx);
        let bar = glowing(&id, bar, glow, look.radius_lg);
        div()
            .absolute()
            .top(px(AWAY))
            .right(px(AWAY + SCROLLBAR))
            .child(faded(bar, shown).reaching(px(24.)))
            .child(lies.absolute().inset_0())
    }
}
