//! Painted rows borrow the list's clipping and scrolling. During a move,
//! sample only the spans crossing the viewport, including rows newly
//! exposed by a displaced block. The lifted folder's children travel with it.
use super::{
    geometry::Layout,
    groups::Navigation,
    lift::{self, Pose},
    *,
};
use std::ops::Range;

// .order-lifted combines a 1px outer stroke with --shadow-md.
// Shadows preserve the row's hit target and its exact grab point.
fn lift_shadows() -> Vec<BoxShadow> {
    let shadow = |y, blur, opacity| BoxShadow {
        color: rgba(opacity).into(),
        offset: point(px(0.), zoom_px(y)),
        blur_radius: zoom_px(blur),
        spread_radius: px(0.),
        inset: false,
    };
    let stroke = BoxShadow {
        spread_radius: zoom_px(1.),
        ..shadow(0., 0., crate::appearance::token_rgba("border-strong"))
    };
    if palette().dark {
        vec![stroke, shadow(6., 16., 0x47), shadow(1., 3., 0x3d)]
    } else {
        vec![stroke, shadow(4., 14., 0x12), shadow(1., 3., 0x0f)]
    }
}

struct View<'a> {
    layout: &'a Layout,
    entries: &'a Navigation,
    tight: bool,
}
impl View<'_> {
    fn row(&self, index: usize, studio: &Studio, cx: &Context<Studio>) -> Div {
        studio.row_entry(
            &self.entries.rows[index],
            index,
            self.tight,
            self.layout.slots[index].height,
            cx,
        )
    }

    fn moving(
        &self,
        visible: Range<usize>,
        pose: &Pose,
        studio: &Studio,
        w: &mut Window,
        cx: &Context<Studio>,
    ) -> Div {
        let first = visible.start;
        let slots = &self.layout.slots;
        // The first requested list slot anchors this temporary painting
        // layer. Positions are relative to its prepaint origin, so the
        // native scroll offset stays in effect, including touch momentum.
        let top = slots[first].top - slots[first].inset;
        let last = slots[visible.end - 1];
        let bottom = last.top + last.height;
        let now = Instant::now();
        if pose.moving(now) && w.is_visible() {
            w.request_animation_frame()
        }
        let mut layer = div().relative().w_full().h(bottom - top);
        for (group, dy, raised) in pose.blocks(now) {
            let rows = lift::clipped(slots, group.clone(), (top - dy)..(bottom - dy));
            if rows.is_empty() {
                continue;
            }
            let start = slots[group.start].top;
            let end = slots[group.end - 1];
            let mut block = div()
                .absolute()
                .left_0()
                .top(start + dy - top)
                .w_full()
                .h(end.top + end.height - start);
            if raised {
                block = block
                    .rounded(radius(6.))
                    .shadow(lift_shadows())
                    .bg(rgb(palette().overlay))
                    .when_some(studio.ws().inspect.as_ref(), |b, p| {
                        b.child(p.bounds("nav-lift".into()))
                    });
            }
            for index in rows {
                let row = self
                    .row(index, studio, cx)
                    .absolute()
                    .left_0()
                    .top(slots[index].top - start);
                block = block.child(row);
            }
            layer = layer.child(block);
        }
        layer.when(studio.ws().nav.drag.is_some(), |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor(CursorStyle::ClosedHand),
            )
        })
    }
}

impl Studio {
    pub(super) fn visible_navigation(
        &self,
        entries: &Navigation,
        visible: Range<usize>,
        tight: bool,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Vec<Div> {
        if visible.is_empty() {
            return Vec::new();
        }
        let geometry = entries.layout(w);
        let view = View {
            layout: &geometry,
            entries,
            tight,
        };
        if let Some(pose) = self.ws().nav.pose(&geometry) {
            return vec![view.moving(visible, pose, self, w, cx)];
        }
        visible
            .map(|index| {
                let layout = &geometry;
                let slot = layout.slots[index];
                let row = view.row(index, self, cx);
                if slot.inset > px(0.) {
                    div()
                        .w_full()
                        .h(layout.sizes[index].height)
                        .pt(slot.inset)
                        .child(row)
                } else {
                    row
                }
            })
            .collect()
    }
}
