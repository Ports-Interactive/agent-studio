//! The element that shows a page, as wide and as high as what holds it, or for a visual as high as
//! the page is.
use super::page::{Phase, Place, WebPage};
use crate::{
    look::HasLook,
    pictures::picture,
    ui::{TextStyles, aloud},
    viewers,
};
use agent_studio_markup::clipped;
use gpui_kit::{
    App, Corners, Entity, Hsla, IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels,
    RenderOnce, Role, SharedString, Styled, Window,
    base::input::{Redo, Undo},
    canvas, div,
    prelude::*,
    px,
};

#[derive(IntoElement)]
pub struct WebView {
    page: Entity<WebPage>,
    name: Option<SharedString>,
    corners: Corners<Pixels>,
    surface: Option<Hsla>,
    uncovered: bool,
}

pub fn web_view(page: &Entity<WebPage>) -> WebView {
    WebView {
        page: page.clone(),
        name: None,
        corners: Corners::default(),
        surface: None,
        uncovered: false,
    }
}

impl WebView {
    /// What assistive technology hears where the keyboard enters it, as an `iframe`'s title.
    pub fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Rounds it, as `overflow: hidden` and a radius do.
    pub fn rounded(mut self, corners: impl Into<Corners<Pixels>>) -> Self {
        self.corners = corners.into();
        self
    }

    /// Nothing stands for it while it comes, or once it cannot: what holds it says so itself.
    pub fn uncovered(mut self) -> Self {
        self.uncovered = true;
        self
    }

    /// What it lies on, which shows wherever the page draws nothing: the window's own background
    /// unless said.
    pub fn on(mut self, surface: Hsla) -> Self {
        self.surface = Some(surface);
        self
    }
}

impl RenderOnce for WebView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = cx.look();
        let key = ("web-view", self.page.entity_id());
        window.use_keyed_state(key, cx, |window, cx| Place::new(&self.page, window, cx));
        let scale = window.scale_factor();
        let surface = self.surface.unwrap_or(look.bg);
        self.page
            .update(cx, |page, cx| page.follow(scale, surface, cx));
        let page = self.page.read(cx);
        let sizes_itself = page.source().sizes_itself();
        let height = page.height();
        let (phase, still) = (page.phase().clone(), page.still());
        let entry = page.entry().clone();
        let view = page.view().filter(|_| page.is_on_screen());
        // Over a live view too, which may still hold what it showed another page.
        let waiting = !self.uncovered && still.is_none() && phase != Phase::Shown;
        let takes_presses = page.takes_presses();
        let corners = self.corners;
        let cut = view.clone();
        let (shown, pressed) = (self.page.clone(), self.page.clone());
        let waits = self.page.clone();
        let (back, again) = (self.page.clone(), self.page.clone());
        div()
            .id(("web-page", self.page.entity_id()))
            .when_some(self.name, |this, name| {
                this.role(Role::Iframe).aria_label(name)
            })
            .track_focus(&entry)
            // A Mac's menu bar asks for them.
            .on_action(move |_: &Undo, _, cx| back.read(cx).undo(false))
            .on_action(move |_: &Redo, _, cx| again.read(cx).undo(true))
            .relative()
            .w_full()
            .map(|this| match sizes_itself {
                true => this.h(height),
                false => this.h_full(),
            })
            // Where it is on screen, asked as each frame lays it out.
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let on_screen = bounds.intersects(&window.content_mask().bounds);
                        shown.read(cx).lies.set(bounds);
                        if shown.read(cx).is_on_screen() != on_screen {
                            let shown = shown.clone();
                            window.defer(cx, move |window, cx| {
                                shown.update(cx, |page, cx| page.place(on_screen, window, cx));
                            });
                        }
                    },
                    move |bounds, _, window, cx| {
                        // As the round corners of what is around it cut it, which it draws before.
                        if let Some(view) = &cut {
                            view.set_corner_radii(clipped(bounds, corners).1);
                        }
                        if !waits.read(cx).is_pressed() {
                            return;
                        }
                        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                            // One on the page itself comes after this, and counts anew.
                            if phase.capture() {
                                waits.update(cx, |page, _| page.press_elsewhere());
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(view.map(|view| div().absolute().inset_0().child(view)))
            .children(still.map(|still| {
                let still = picture(&still, corners);
                div().absolute().inset_0().child(still)
            }))
            .when(waiting, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_tl(corners.top_left)
                        .rounded_tr(corners.top_right)
                        .rounded_br(corners.bottom_right)
                        .rounded_bl(corners.bottom_left)
                        .bg(surface)
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(px(12.))
                        .sized(look.text_sm, &look)
                        .text_color(look.text_muted)
                        .map(|this| match phase {
                            Phase::Failed(reason) => {
                                let this = this.id("failed").role(Role::Alert);
                                this.child(aloud(reason)).into_any_element()
                            }
                            _ if sizes_itself => this.into_any_element(),
                            _ => this.child(viewers::waits("Loading")).into_any_element(),
                        }),
                )
            })
            // The page gets what was pressed before it was there.
            .when(takes_presses, |this| {
                let press = move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    pressed.update(cx, |page, cx| {
                        let at = event.position - page.lies.get().origin;
                        page.press(at, window, cx);
                    });
                };
                let over = div().absolute().inset_0().block_mouse_except_scroll();
                this.child(over.on_mouse_down(MouseButton::Left, press))
            })
    }
}
