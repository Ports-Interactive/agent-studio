//! Keyboard traversal uses this frame's order. Explicit handles are
//! reusable, including for controls active only while a popup is visible.
use gpui::{
    Context, FocusHandle, IntoElement, Render, TestAppContext, Window, div, prelude::*, px,
};

#[derive(Clone)]
struct Controls {
    handles: [FocusHandle; 6],
    overrides: bool,
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let [first, hidden, gated, panel, sorted, last] = &self.handles;
        let button = |name: &'static str| div().id(name).size(px(25.));
        div()
            .size_full()
            .child(button("start").track_focus(first))
            .child(button("sentinel").track_focus(hidden))
            .child(
                button("gated")
                    .track_focus(gated)
                    .when(self.overrides, |d| d.tab_index(0).tab_stop(false)),
            )
            .child(
                button("panel")
                    .when(self.overrides, |d| d.tab_stop(true))
                    .track_focus(panel),
            )
            .child(
                button("sorted")
                    .track_focus(sorted)
                    .when(self.overrides, |d| d.tab_index(-1)),
            )
            .child(button("end").track_focus(last))
    }
}

#[test]
fn tracked_controls_honor_explicit_tab_stops_and_reset_to_their_defaults_next_frame() {
    let mut app = TestAppContext::single();
    let (entity, cx) = app.add_window_view(|_, cx| Controls {
        handles: std::array::from_fn(|i| cx.focus_handle().tab_stop(matches!(i, 0 | 2 | 5))),
        overrides: true,
    });
    let handles = cx.read(|cx| entity.read(cx).handles.clone());
    let [first, sentinel, gated, panel, sorted, last] = &handles;
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        w.focus(first, cx);
        w.focus_next(cx);
        assert!(panel.is_focused(w), "skip sentinel and disabled control");
        w.focus_next(cx);
        assert!(last.is_focused(w));
        w.focus_prev(cx);
        w.focus_prev(cx);
        assert!(first.is_focused(w));
        w.focus_prev(cx);
        assert!(
            sorted.is_focused(w),
            "negative GPUI index sorts before zero"
        );
        w.focus(sentinel, cx);
        assert!(
            sentinel.is_focused(w),
            "programmatic focus is independent of tab order"
        );
        w.focus_next(cx);
        assert!(panel.is_focused(w));
        assert!(!panel.tab_stop && gated.tab_stop && !sorted.tab_stop);
        entity.update(cx, |controls, cx| {
            controls.overrides = false;
            cx.notify();
        });
        w.draw(cx).clear(cx);
        w.focus(first, cx);
        w.focus_next(cx);
        assert!(gated.is_focused(w));
        w.focus_next(cx);
        assert!(last.is_focused(w));
        w.focus_prev(cx);
        assert!(gated.is_focused(w));
    });
}
