//! What this computer is at: its processor, memory and graphics, the builds, tests and measurements on
//! it, and who uses it.
use super::{shows, wide_in};
use crate::{
    kit::{el, slides},
    model::HasModel,
    reservations, resources,
};
use gpui_kit::{AppContext as _, Context, Entity, IntoElement, Render, Window};

pub struct ComputerView {
    kept: Entity<reservations::Kept>,
    programs: Entity<resources::Programs>,
    /// Who uses what is read while the page shows.
    looks: bool,
}

impl ComputerView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe_in(&model.nav, window, |view, _, window, cx| {
            view.follow(window, cx)
        })
        .detach();
        cx.observe_in(&model.frame, window, |view, _, window, cx| {
            view.follow(window, cx)
        })
        .detach();
        cx.observe_window_visibility(window, |view, _, window, cx| view.follow(window, cx))
            .detach();
        cx.on_release(|view, cx| {
            if view.looks {
                let resources = cx.model().resources.clone();
                resources.update(cx, |resources, _| resources.hides_details());
            }
        })
        .detach();
        let mut view = Self {
            kept: cx.new(reservations::Kept::new),
            programs: cx.new(|_| resources::Programs::default()),
            looks: false,
        };
        view.follow(window, cx);
        view
    }

    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        let looks = shows("computer", cx) && window.is_visible();
        if std::mem::replace(&mut self.looks, looks) == looks {
            return;
        }
        self.kept.update(cx, |kept, cx| kept.shows(looks, cx));
        let resources = cx.model().resources.clone();
        resources.update(cx, |resources, cx| match looks {
            true => resources.shows_details(cx),
            false => resources.hides_details(),
        });
    }
}

impl Render for ComputerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::draws("usage/computer");
        let (wide, measures) = wide_in("usage/computer", window, cx);
        let wide = super::column_in(wide);
        let figures = slides(
            "computer/figures",
            "computer/figures",
            wide,
            0,
            |_: &mut Self, _, cx| resources::figures(cx),
            window,
            cx,
        );
        let kept = slides(
            "computer/kept",
            "computer/kept",
            wide,
            1,
            |view: &mut Self, _, _| el("div").put(view.kept.clone()),
            window,
            cx,
        );
        let programs = slides(
            "computer/programs",
            "computer/programs",
            wide,
            2,
            |view: &mut Self, _, _| el("div").put(view.programs.clone()),
            window,
            cx,
        );
        let column = el("div.narrow.wide-ish")
            .child(figures)
            .child(kept)
            .child(programs);
        el("div").key("computer").put(measures).child(column)
    }
}
