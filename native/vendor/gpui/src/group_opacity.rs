//! Fades what an element paints as one picture, as CSS `opacity` does. An element's own opacity
//! fades each primitive by itself, so that the text of a faded button shows its background through
//! it, and its border the one beneath.

use crate::{Bounds, ContentMask, DrawOrder, Pixels, Primitive, ScaledPixels, Window};

/// Where a group of primitives that fade together begins or ends in a scene.
///
/// A renderer keeps the frame's `area` as it stands where the group begins, lets the group be drawn
/// over it, and where it ends blends what it kept back over the area, at what the group's opacity
/// leaves: that comes to the same as fading the group's own picture, whatever it is made of.
#[derive(Clone, Debug)]
pub struct GroupOpacity {
    /// When it is drawn.
    pub order: DrawOrder,
    /// What the group may paint in.
    pub bounds: Bounds<ScaledPixels>,
    /// What clips it.
    pub content_mask: ContentMask<ScaledPixels>,
    /// The group, by when it began: its beginning and its end have the same.
    pub(crate) group: usize,
    /// Which of the renderer's kept frames holds the area until the group ends: groups drawn at
    /// the same time share one unless they overlap.
    pub slot: usize,
    /// How much of the group shows, where it ends.
    pub opacity: Option<f32>,
}

impl GroupOpacity {
    /// Where a group begins, for none, or ends, for a renderer's test that paints no window.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(bounds: Bounds<ScaledPixels>, opacity: Option<f32>) -> Self {
        Self {
            order: 0,
            bounds,
            content_mask: ContentMask { bounds },
            group: 0,
            slot: 0,
            opacity,
        }
    }

    /// The device pixels the group may change in a frame of `width` by `height`: left, top, right
    /// and bottom.
    pub fn area(&self, width: u32, height: u32) -> Option<[u32; 4]> {
        let shown = self.bounds.intersect(&self.content_mask.bounds);
        let within = |value: ScaledPixels, end: u32| value.0.clamp(0.0, end as f32);
        let area = [
            within(shown.left(), width).floor() as u32,
            within(shown.top(), height).floor() as u32,
            within(shown.right(), width).ceil() as u32,
            within(shown.bottom(), height).ceil() as u32,
        ];
        (!shown.is_empty() && area[0] < area[2] && area[1] < area[3]).then_some(area)
    }
}

impl From<GroupOpacity> for Primitive {
    fn from(edge: GroupOpacity) -> Self {
        Self::GroupOpacity(edge)
    }
}

/// Gives each group, in drawing order, the first slot that no group still being drawn over the
/// same pixels holds.
pub(crate) fn assign_slots(groups: &mut [GroupOpacity]) {
    let mut open: Vec<(usize, usize, Bounds<ScaledPixels>)> = Vec::new();
    for edge in groups {
        if edge.opacity.is_some() {
            if let Some(at) = open.iter().position(|(group, ..)| *group == edge.group) {
                edge.slot = open.swap_remove(at).1;
            }
            continue;
        }
        let area = edge.bounds.intersect(&edge.content_mask.bounds);
        edge.slot = (0..)
            .find(|slot| {
                let mut holders = open.iter().filter(|(_, held, _)| held == slot);
                holders.all(|(.., held)| !held.intersects(&area))
            })
            .unwrap_or_default();
        open.push((edge.group, edge.slot, area));
    }
}

impl Window {
    /// Paints what `paint` paints inside `bounds` as one picture that is only `opacity` there, as
    /// CSS `opacity` does. Nothing outside `bounds` fades.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn with_group_opacity<R>(
        &mut self,
        opacity: f32,
        bounds: Bounds<Pixels>,
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if opacity >= 1.0 {
            return paint(self);
        }
        let edge = GroupOpacity {
            order: 0,
            bounds: self.snap_bounds(bounds),
            content_mask: self.snapped_content_mask(),
            group: 0,
            slot: 0,
            opacity: None,
        };
        self.next_frame.scene.insert_primitive(edge.clone());
        let result = paint(self);
        self.next_frame.scene.insert_primitive(GroupOpacity {
            opacity: Some(opacity.max(0.0)),
            ..edge
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PrimitiveBatch, Quad, Scene, point, size};

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(y)),
            size: size(ScaledPixels(width), ScaledPixels(height)),
        }
    }

    fn quad(bounds: Bounds<ScaledPixels>) -> Quad {
        Quad {
            bounds,
            content_mask: ContentMask { bounds },
            background: crate::white().into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_group_is_drawn_between_its_edges() {
        let mut scene = Scene::default();
        scene.insert_primitive(quad(area(0., 0., 50., 50.)));
        scene.insert_primitive(GroupOpacity::for_test(area(10., 10., 20., 20.), None));
        scene.insert_primitive(quad(area(10., 10., 20., 20.)));
        scene.insert_primitive(GroupOpacity::for_test(area(10., 10., 20., 20.), Some(0.5)));
        scene.insert_primitive(quad(area(15., 15., 50., 5.)));
        scene.finish();
        let drawn: Vec<_> = scene
            .batches()
            .map(|batch| match batch {
                PrimitiveBatch::Quads(range) => format!("quads {range:?}"),
                PrimitiveBatch::GroupOpacities(range) => {
                    format!("{:?}", scene.group_opacities[range][0].opacity)
                }
                other => other.label(),
            })
            .collect();
        assert_eq!(
            drawn,
            [
                "quads 0..1",
                "None",
                "quads 1..2",
                "Some(0.5)",
                "quads 2..3"
            ]
        );
    }

    #[test]
    fn groups_share_a_kept_frame_unless_they_overlap() {
        let mut scene = Scene::default();
        let (outer, left) = (area(0., 0., 100., 100.), area(10., 10., 20., 20.));
        let (right, beside) = (area(50., 10., 20., 20.), area(200., 0., 20., 20.));
        scene.insert_primitive(GroupOpacity::for_test(outer, None));
        for bounds in [left, right] {
            scene.insert_primitive(GroupOpacity::for_test(bounds, None));
            scene.insert_primitive(quad(bounds));
            scene.insert_primitive(GroupOpacity::for_test(bounds, Some(0.5)));
        }
        scene.insert_primitive(GroupOpacity::for_test(outer, Some(0.5)));
        scene.insert_primitive(GroupOpacity::for_test(beside, None));
        scene.insert_primitive(GroupOpacity::for_test(beside, Some(0.5)));
        scene.finish();
        let slot = |bounds| {
            let edges = scene.group_opacities.iter();
            let slots: Vec<_> = edges
                .filter(|edge| edge.bounds == bounds)
                .map(|edge| edge.slot)
                .collect();
            assert_eq!(slots[0], slots[1]);
            slots[0]
        };
        assert_eq!(
            [slot(outer), slot(left), slot(right), slot(beside)],
            [0, 1, 1, 0]
        );
    }

    #[test]
    fn a_group_out_of_sight_changes_nothing() {
        assert_eq!(
            GroupOpacity::for_test(area(10.4, 5., 10., 10.), None).area(15, 100),
            Some([10, 5, 15, 15])
        );
        assert_eq!(
            GroupOpacity::for_test(area(20., 5., 10., 10.), None).area(15, 100),
            None
        );
        assert_eq!(
            GroupOpacity::for_test(area(-20., 5., 10., 10.), None).area(15, 100),
            None
        );
    }
}
