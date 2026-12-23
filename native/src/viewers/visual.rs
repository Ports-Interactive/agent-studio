//! A visual a reply shows (VisualizationView.svelte): a page of its own at its marker in the answer,
//! as high as what it shows, with what can be done with it under it while the pointer is there.
use super::shelf::held;
use crate::{
    chat::{Of, Piece},
    look::HasLook,
    model::Visualization,
    motion::{EASE, fading, moving},
    panels::{self, Beside},
    ui::{Held, Hinted, Touchable, icon, part, ringed, scaled, touch},
    web::{Content, Source, WebPage, web_view},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, IntoElement, ParentElement,
    Styled, Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// The room a visual leaves below itself.
const AFTER: f32 = 12.;

/// The page of a visual, for as long as its chat is on screen.
struct Visual {
    revision: u64,
    page: Entity<WebPage>,
}

fn page(visual: &Visualization, cx: &mut App) -> Entity<WebPage> {
    let source = visual.source.to_string();
    WebPage::new(Source::App(Content::Visual { source }), cx)
}

impl Visual {
    fn new(visual: &Visualization, cx: &mut Context<Self>) -> Self {
        Self {
            revision: visual.revision,
            page: page(visual, cx),
        }
    }

    /// A visual its agent wrote anew is another page, in the place of the last.
    fn follow(&mut self, visual: &Visualization, cx: &mut Context<Self>) {
        if self.revision != visual.revision {
            self.revision = visual.revision;
            self.page = page(visual, cx);
        }
    }
}

/// The piece of the visual `id` of a message.
pub fn piece(of: &Of, id: &str, cx: &mut App) -> Option<Piece> {
    let visual = of
        .read(cx)?
        .visualizations
        .iter()
        .find(|visual| visual.id == id)?
        .clone();
    let key = of.key(format!("visual/{id}"));
    let shown = held(
        &of.chat_id,
        &key,
        |cx| cx.new(|cx| Visual::new(&visual, cx)),
        cx,
    );
    shown.update(cx, |shown, cx| shown.follow(&visual, cx));
    let height = shown.read(cx).page.read(cx).height();
    let version = u64::from(height.as_f32().to_bits()) << 32 | (visual.revision & 0xffff_ffff);
    let (of, id) = (of.clone(), ElementId::from(key.clone()));
    let piece = Piece::new(key, version, move |window, cx| {
        draw(&of, &visual, &shown, id.clone(), window, cx)
    });
    Some(piece.margins(0., AFTER))
}

fn draw(
    of: &Of,
    visual: &Visualization,
    shown: &Entity<Visual>,
    id: ElementId,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let page = shown.read(cx).page.clone();
    let touched = touch(&id, window, cx);
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle());
    let focus = focus.read(cx).clone();
    let shows = touched.read(cx).hovered || focus.contains_focused(window, cx);
    let shows = if shows { 1. } else { 0. };
    let shows = moving(&id, "actions", shows, look.duration, EASE, window, cx);
    let title = &visual.title;
    let beside = || Beside::Visual {
        message: of.message.clone(),
        id: visual.id.clone(),
    };
    let restarts = page.clone();
    let chat = of.chat_id.clone();
    let (docks, opens) = ((chat.clone(), beside()), (chat, beside()));
    let actions = [
        button(
            part(&id, "restart"),
            "rotate-ccw",
            format!("Restart {title}"),
            "Restart",
            Rc::new(move |window, cx| {
                restarts.update(cx, |page, cx| page.reload(window, cx));
            }),
            window,
            cx,
        ),
        button(
            part(&id, "beside"),
            "panel-right-open",
            format!("Open {title} in side panel"),
            "Open in side panel",
            Rc::new(move |_, cx| panels::open(&docks.0, docks.1.clone(), cx)),
            window,
            cx,
        ),
        button(
            part(&id, "expand"),
            "maximize-2",
            format!("Expand {title}"),
            "Expand and view source",
            Rc::new(move |_, cx| panels::open_large(&opens.0, opens.1.clone(), cx)),
            window,
            cx,
        ),
    ];
    div()
        .id(id)
        .track_focus(&focus)
        .role(gpui_kit::Role::Region)
        .aria_label(title.clone())
        .relative()
        .w_full()
        .min_w(px(0.))
        .pb(look.control_px(22.))
        .child(web_view(&page).named(format!("{title} visualization")))
        .child(
            div()
                .absolute()
                .bottom_0()
                .right_0()
                .flex()
                .gap(px(2.))
                .opacity(shows)
                .children(actions),
        )
        // Over its page, which hides the pointer from what lies behind it.
        .touches(&touched)
        .into_any_element()
}

/// One of the small buttons under a visual.
fn button(
    id: ElementId,
    glyph: &'static str,
    name: String,
    hint: &'static str,
    act: super::card::Act,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, None, true, window, cx);
    let (color, background) = match held.hovered() {
        true => (look.text, look.hover),
        false => (look.text_muted, look.hover.opacity(0.)),
    };
    let color = fading(&held.id, "color", color, window, cx);
    let background = fading(&held.id, "background", background, window, cx);
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(name)
        .flex()
        .items_center()
        .justify_center()
        .w(look.control_px(26.))
        .h(look.control_px(22.))
        .rounded(look.radius_sm)
        .bg(background)
        .cursor_pointer()
        .hint(hint)
        .on_click(move |_, window, cx| act(window, cx))
        .child(icon(glyph, 15.).color(color));
    let gives = if held.pressed() { 0.93 } else { 1. };
    let ringed = ringed(button, &held, look.radius_sm);
    scaled(&held.id, gives, ringed, window, cx).into_any_element()
}
