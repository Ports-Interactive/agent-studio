//! Samples drawn small, or as they are within a frame: what a template or a choice comes to. Each stays as it was
//! drawn until its own look is another, whatever goes on in the app or is chosen of another part meanwhile, and those
//! that take long are drawn one with each frame, so that nothing waits for all of them.
use super::samples::{self, Moment, Sample, Shows, WIDE, Worn, world::World};
use crate::{
    kit::{self, El, at_times, el, fitted},
    ui,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EntityId, IntoElement, Pixels,
    Render, SharedString, Size, StyleRefinement, Styled as _, Window, px,
};
use std::{
    cell::{Cell, OnceCell},
    hash::Hash,
    rc::Rc,
    time::{Duration, Instant},
};

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// A part that is drawn from what it is given alone.
struct Still {
    name: &'static str,
    draw: Draw,
    of: u64,
    /// What it was drawn of last.
    drawn: Option<u64>,
    /// It takes long, and waits for its turn.
    long: bool,
}

thread_local! {
    /// What takes long and was drawn last, and when, until the frame after that.
    static SPENT: Cell<Option<(EntityId, Instant)>> = const { Cell::new(None) };
}

/// Whether `own`, which takes long, can be drawn for this frame: one is, more than once where the frame is laid out
/// again, and the others have their turn after it. Should the window of the last one be gone, whatever waits goes on by
/// itself soon.
fn takes_turn(own: EntityId, window: &mut Window, cx: &App) -> bool {
    const AT_MOST: Duration = Duration::from_millis(100);
    let now = cx.background_executor().now();
    let others = SPENT.get().filter(|(of, _)| *of != own);
    if others.is_some_and(|(_, at)| now.saturating_duration_since(at) < AT_MOST) {
        window.request_animation_frame();
        return false;
    }
    SPENT.set(Some((own, now)));
    window.on_next_frame(|_, _| SPENT.set(None));
    true
}

impl Render for Still {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // One that shows already never gives way to nothing, whatever has it drawn anew.
        if self.long && self.drawn.is_none() && !takes_turn(cx.entity_id(), window, cx) {
            return gpui_kit::div().into_any_element();
        }
        ui::draws(self.name);
        self.drawn = Some(self.of);
        // What it reads of the app has it drawn again no more than its number does.
        let draw = self.draw.clone();
        Later(draw).into_any_element()
    }
}

/// Made as it is laid out, by when it is known what it stands in.
#[derive(IntoElement)]
struct Later(Draw);

impl gpui_kit::RenderOnce for Later {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

/// How a part goes on once it was drawn.
#[derive(Clone, Copy, Debug)]
pub enum Goes {
    /// As large as the box it stands in, and drawn again with the window.
    On,
    /// The same, which nothing has drawn again but what it is of, and which is moved as it was drawn. One that takes
    /// `long` waits for its turn.
    Still { long: bool },
    /// This large, and seen at any other size and from anywhere as it was drawn (`kit::scaled`). What it reads of this
    /// entity is in its number.
    Seen(Size<Pixels>, EntityId),
}

/// What `draw` draws, the part `name`, drawn again as `of` or its size is another.
pub fn still(
    name: &'static str,
    id: impl Into<ElementId>,
    of: impl Hash,
    goes: Goes,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let stays = matches!(goes, Goes::Still { .. });
    let long = matches!(goes, Goes::Still { long: true });
    let (id, draw): (ElementId, Draw) = (id.into(), Rc::new(draw));
    // Another display draws the same in other pixels.
    let of = ui::made_of((ui::made_of(of), window.scale_factor().to_bits()));
    let part: Entity<Still> = window.with_global_id((id.clone(), "still").into(), |id, window| {
        window.with_element_state(id, |part: Option<Entity<Still>>, _| {
            let part = part.unwrap_or_else(|| {
                let draw = draw.clone();
                cx.new(|cx: &mut Context<Still>| {
                    let own = cx.entity_id();
                    kit::watch_rooms(own, cx);
                    cx.on_release(move |_, cx| kit::leave_rooms(own, cx))
                        .detach();
                    Still {
                        name,
                        draw,
                        of,
                        drawn: None,
                        long,
                    }
                })
            });
            (part.clone(), part)
        })
    });
    // Its rooms are known once it was laid out for the first time: where its rules are others by them, it is drawn by
    // those before the frame shows.
    let own = part.entity_id();
    let changed = kit::rooms_changed(own, cx);
    let drawn = part.update(cx, |part, _| {
        (part.draw, part.of, part.long) = (draw, of, long);
        part.drawn
    });
    let is_due = drawn != Some(of) || changed;
    // One that takes long shows as it was drawn before until its turn comes.
    let waits = is_due && long && drawn.is_some() && !takes_turn(own, window, cx);
    let style = match goes {
        Goes::Seen(size, _) => StyleRefinement::default().w(size.width).h(size.height),
        _ => StyleRefinement::default().size_full(),
    };
    let part = part.cached_while(style, of).named(id);
    let part = part.stands(waits).stays(stays && !is_due);
    match goes {
        Goes::On => part.into_any_element(),
        // One of a page that scrolls is moved as it was drawn.
        Goes::Still { .. } => part.slides().into_any_element(),
        Goes::Seen(_, but_for) => part.stretches().but_for([but_for]).into_any_element(),
    }
}

/// How a sample is cut out of what it is drawn as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut {
    /// Laid out `wide`, and as wide as its box: `high` of it from `from` on, or its middle.
    Fits {
        wide: f32,
        high: f32,
        from: Option<f32>,
    },
    /// At so many `times` its size, `high` as it is in that.
    Times { times: f32, high: f32 },
}

impl Cut {
    /// The whole window.
    pub const WINDOW: Self = Self::Fits {
        wide: WIDE,
        high: samples::HIGH,
        from: Some(0.),
    };

    fn key(self) -> [u32; 4] {
        match self {
            Self::Fits { wide, high, from } => {
                let from = from.map_or(u32::MAX, f32::to_bits);
                [0, wide.to_bits(), high.to_bits(), from]
            }
            Self::Times { times, high } => [1, times.to_bits(), high.to_bits(), 0],
        }
    }
}

/// Whether it takes a while to draw.
fn is_long(sample: Sample) -> bool {
    matches!(
        sample,
        Sample::Window(_)
            | Sample::Sidebar
            | Sample::Past
            | Sample::Panel
            | Sample::Now
            | Sample::Ended
            | Sample::Goes
    )
}

/// The chats of all that is drawn small, which nothing happens to.
fn still_world() -> Rc<World> {
    thread_local!(static WORLD: OnceCell<Rc<World>> = const { OnceCell::new() });
    WORLD.with(|world| world.get_or_init(Rc::default).clone())
}

/// `sample` in the look `worn`, `cut` out as a picture known by `id`.
pub fn shot(
    id: impl Into<SharedString>,
    sample: Sample,
    worn: &Worn,
    cut: Cut,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (id, worn) = (id.into(), worn.clone());
    let of = (worn.number, sample, cut.key(), cx.reduce_motion());
    let draw = move |_: &mut Window, cx: &mut App| {
        let root = samples::draw(sample, &worn, &still_world(), Moment::default(), None, cx);
        // What stands beside the name of a way has little room around it.
        let small = matches!(cut, Cut::Times { times, .. } if times < 1.);
        let whole = matches!(sample, Sample::Window(_));
        let root = root.class("in-shot").class_if(small, "in-card");
        let root = root.class_if(whole, "whole");
        match cut {
            Cut::Fits { wide, from, .. } => fitted(root, px(wide), from.map(px)).into_any_element(),
            Cut::Times { times, .. } => at_times(root, times).into_any_element(),
        }
    };
    let long = is_long(sample);
    let picture = still(
        "customize/shot",
        id,
        of,
        Goes::Still { long },
        draw,
        window,
        cx,
    );
    // What belongs to a page stands on the ground of one.
    let of_page = matches!(
        sample,
        Sample::Ended | Sample::Goes | Sample::Folds | Sample::Box(_) | Sample::Now
    );
    let own = el("span.shot").class_if(of_page, "on-page").put(picture);
    match cut {
        Cut::Fits { wide, high, .. } => own.style(format!("aspect-ratio:{wide}/{high}")),
        Cut::Times { high, .. } => own.style(format!("height:{high}px")),
    }
}

/// The whole window in a look.
pub fn window_shot(
    id: impl Into<SharedString>,
    worn: &Worn,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let sample = Sample::Window(Shows::Working);
    shot(id, sample, worn, Cut::WINDOW, window, cx).class("win-shot")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        kit::page,
        look::arranged::Arranged,
        testing::{drawn, stage},
    };
    use gpui_kit::TestAppContext;
    use serde_json::json;

    /// The names of the lists give way to their icons by how wide the sidebar of each is, and not by how wide that of
    /// the one drawn before it was.
    #[gpui_kit::test]
    fn each_goes_by_its_own_width(cx: &mut TestAppContext) {
        let narrow = Rc::new(Cell::new(true));
        let own = narrow.clone();
        let (view, cx) = stage(cx, move |window, cx| {
            let own = match own.get() {
                true => Arranged::of(&json!({"side": {"width": 236}})),
                false => Arranged::default(),
            };
            let id = format!("one/{}", own.side.width);
            let picture = window_shot(id, &Worn::of(&own, cx), window, cx);
            page(cx).child(picture).into_any_element()
        });
        let names = |cx: &mut gpui_kit::VisualTestContext| {
            let all = drawn(cx);
            let named = |name: &str| {
                all.iter()
                    .any(|own| own.starts_with(&format!("\"{name}\"")))
            };
            assert!(named("Chats"), "{all:#?}");
            named("History")
        };
        assert!(!names(cx), "a narrow one has icons");
        narrow.set(false);
        cx.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
        assert!(names(cx), "and one that is wider names them");
    }

    /// A picture is drawn once, so nothing in it is on its way: what comes in slowly elsewhere is there at once.
    #[gpui_kit::test]
    fn a_picture_has_all_of_it_from_the_first(cx: &mut TestAppContext) {
        let (view, cx) = stage(cx, |window, cx| {
            // What the reply is on shows as a card, which fades in where a reply runs.
            let own = Arranged::of(
                &json!({"chat": {"work": "steps"}, "row": {"way": {"work": ["soft"]}}}),
            );
            let picture = window_shot("one", &Worn::of(&own, cx), window, cx);
            page(cx).child(picture).into_any_element()
        });
        let boxes = |cx: &mut gpui_kit::VisualTestContext| {
            drawn(cx);
            let quads = cx.update(|window, _| window.painted_quads()).into_iter();
            let seen = quads.filter(|own| own.background.as_solid().is_some_and(|own| own.a > 0.));
            let boxes = seen.map(|own| own.bounds.map(|side| side.as_f32().round() as i32));
            // What pulses is no larger, and drawn as a mark while it does.
            let boxes = boxes.filter(|own| own.size.width > 16);
            boxes
                .map(|own| format!("{own:?}"))
                .collect::<std::collections::BTreeSet<_>>()
        };
        let moving = boxes(cx);
        cx.update(|_, cx| {
            cx.set_reduce_motion(true);
            view.update(cx, |_, cx| cx.notify());
        });
        assert_eq!(moving, boxes(cx));
    }
}
