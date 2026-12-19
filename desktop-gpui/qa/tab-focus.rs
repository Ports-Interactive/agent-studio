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

// The test uses the same builder as busy desktop settings. An id rather
// than a tracked handle exercises GPUI's retained element state.
#[path = "../src/controls/availability.rs"]
mod availability;
use gpui::{Div, Role, Stateful, Toggled};
use std::{cell::Cell, rc::Rc};

struct Disclosures {
    observed: Rc<Cell<[u8; 7]>>,
}

impl Render for Disclosures {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use gpui::AccessibleAction::{Click, Collapse, Expand};
        div().size_full().children((0..7usize).map(|i| {
            let observed = self.observed.clone();
            div()
                .id(i)
                .role(Role::Button)
                .aria_label("Details")
                .when(i != 4, |d| d.aria_expanded(i == 1))
                .when(i != 3, |d| d.on_click(|_, _, _| {}))
                .when(i == 2, |d| d.aria_disabled(true))
                .when(i == 5, |d| {
                    d.on_a11y_action(Expand, |_, _, _| {})
                        .on_a11y_action(Collapse, |_, _, _| {})
                })
                .when(i == 6, |d| d.aria_hidden())
                .a11y_synthetic_children(move |tree| {
                    let node = tree.parent_node();
                    let mut actions = observed.get();
                    actions[i] = u8::from(node.supports_action(Click))
                        | (u8::from(node.supports_action(Expand)) << 1)
                        | (u8::from(node.supports_action(Collapse)) << 2);
                    observed.set(actions);
                })
                .size(px(25.))
        }))
    }
}

#[test]
fn disclosures_offer_only_valid_accessibility_transitions() {
    let mut app = TestAppContext::single();
    let observed = Rc::new(Cell::new([99; 7]));
    let actual = observed.clone();
    let (_, cx) = app.add_window_view(move |_, _| Disclosures { observed: actual });
    cx.simulate_accessibility_activation();
    cx.update(|w, cx| w.draw(cx).clear(cx));
    // Closed, open, disabled, read-only, plain, custom both ways, hidden.
    assert_eq!(observed.get(), [3, 5, 0, 0, 1, 7, 1]);
}

struct Updating {
    first: FocusHandle,
    last: FocusHandle,
    busy: bool,
    checked: bool,
    observed: Rc<Cell<Option<(bool, Toggled)>>>,
}

impl Render for Updating {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let observed = self.observed.clone();
        div()
            .size_full()
            .child(div().id("before").track_focus(&self.first).size(px(25.)))
            .child(
                div()
                    .id("automatic")
                    .role(Role::CheckBox)
                    .aria_label("Install updates")
                    .aria_toggled(if self.checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .tab_index(0)
                    .when(self.busy, availability::unavailable)
                    .a11y_synthetic_children(move |tree| {
                        let node = tree.parent_node();
                        observed.set(Some((node.is_disabled(), node.toggled().unwrap())));
                    })
                    .size(px(25.)),
            )
            .child(div().id("after").track_focus(&self.last).size(px(25.)))
    }
}

#[test]
fn a_busy_checkbox_restores_focus_and_semantics_on_error_and_success() {
    let mut app = TestAppContext::single();
    let observed = Rc::new(Cell::new(None));
    let actual = observed.clone();
    let (view, cx) = app.add_window_view(move |_, cx| Updating {
        first: cx.focus_handle().tab_stop(true),
        last: cx.focus_handle().tab_stop(true),
        busy: false,
        checked: false,
        observed: actual,
    });
    cx.simulate_accessibility_activation();
    let (first, last) = cx.read(|cx| {
        let v = view.read(cx);
        (v.first.clone(), v.last.clone())
    });
    let mut toggle: Option<FocusHandle> = None;
    // First request fails, leaving the old value. The second succeeds.
    for (busy, checked) in [
        (false, false),
        (true, false),
        (false, false),
        (true, false),
        (false, true),
    ] {
        cx.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.busy = busy;
                v.checked = checked;
                cx.notify();
            });
            observed.set(None);
            w.draw(cx).clear(cx);
            assert_eq!(
                observed.get(),
                Some((
                    busy,
                    if checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    }
                ))
            );
            w.focus(&first, cx);
            w.focus_next(cx);
            if busy {
                assert!(last.is_focused(w));
                w.focus_prev(cx);
                assert!(first.is_focused(w));
            } else {
                let toggle = toggle.get_or_insert_with(|| w.focused(cx).expect("checkbox focus"));
                assert!(toggle.is_focused(w) && !last.is_focused(w) && !first.is_focused(w));
                w.focus_next(cx);
                assert!(last.is_focused(w));
                w.focus_prev(cx);
                assert!(toggle.is_focused(w));
            }
        });
    }
}

// Move focus across a nested form, including a control below the first
// viewport. Keyboard entry reveals once. Pointer focus and later scrolling
// must not fight the user's chosen position.
#[derive(Clone)]
struct FocusScroll {
    outer: gpui::ScrollHandle,
    inner: gpui::ScrollHandle,
    controls: [FocusHandle; 2],
}

impl Render for FocusScroll {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let target = |index: usize| {
            div()
                .id(index)
                .h(px(20.))
                .flex_none()
                .track_focus(&self.controls[index])
        };
        let fields = div()
            .id("fields")
            .flex()
            .flex_col()
            .size(px(100.))
            .flex_none()
            .overflow_y_scroll()
            .track_scroll(&self.inner)
            .child(target(0))
            .child(div().h(px(140.)).flex_none())
            .child(target(1))
            .child(div().h(px(30.)).flex_none());
        div()
            .id("page")
            .flex()
            .flex_col()
            .size(px(150.))
            .overflow_y_scroll()
            .track_scroll(&self.outer)
            .child(div().h(px(30.)).flex_none())
            .child(fields)
            .child(div().h(px(140.)).flex_none())
    }
}

#[test]
fn nested_scroll_reveals_only_new_keyboard_focus_in_opted_in_forms() {
    for active in [false, true] {
        let mut app = TestAppContext::single();
        let handle = || {
            let h = gpui::ScrollHandle::new();
            if active {
                h.with_focus_reveal(px(8.))
            } else {
                h
            }
        };
        let (entity, cx) = app.add_window_view(|_, cx| FocusScroll {
            outer: handle(),
            inner: handle(),
            controls: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
        });
        let fields = cx.read(|cx| entity.read(cx).clone());
        let [first, last] = &fields.controls;
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            assert!(!w.last_input_was_keyboard());
            w.focus(last, cx);
            w.draw(cx).clear(cx);
            assert_eq!(fields.inner.offset().y, px(0.), "pointer focus");
            w.focus(first, cx);
            w.draw(cx).clear(cx);
        });
        cx.simulate_keystrokes("f7");
        cx.update(|w, cx| {
            assert!(w.last_input_was_keyboard());
            w.focus_next(cx);
            assert!(last.is_focused(w));
            w.draw(cx).clear(cx);
            assert_eq!(fields.inner.max_offset().y, px(110.));
            assert_eq!(
                fields.inner.offset().y,
                if active { px(-88.) } else { px(0.) }
            );
            assert_eq!(fields.outer.offset().y, px(0.), "only the inner form moves");
            fields.inner.set_offset(gpui::point(px(0.), px(-28.)));
            w.draw(cx).clear(cx);
            assert_eq!(fields.inner.offset().y, px(-28.), "manual scroll survives");
            w.focus_prev(cx);
            assert!(first.is_focused(w));
            w.draw(cx).clear(cx);
            assert_eq!(
                fields.inner.offset().y,
                if active { px(0.) } else { px(-28.) }
            );
        });
    }
}
