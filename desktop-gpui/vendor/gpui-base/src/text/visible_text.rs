//! Visible browser document text. Native clients use the upstream AccessKit
//! text model. A browser already owns its editing DOM and needs only the
//! rendered parts of each non-editable document for its semantic layer.

use gpui::{A11ySubtreeBuilder, Bounds, Pixels, TextLayout, Window, accesskit, point, px};

#[derive(Default)]
pub(crate) struct VisibleText(Vec<(Bounds<Pixels>, f32, String)>);

impl VisibleText {
    /// The layout has already been shaped. Find only the visible rows,
    /// including partial rows, using GPUI's selection hit testing. No copy
    /// of a large unpainted paragraph or unfolded document is needed.
    pub(crate) fn capture(&mut self, text: &str, layout: &TextLayout, window: &Window) {
        if text.is_empty() || !window.is_a11y_active() {
            return;
        }
        let bounds = layout.bounds();
        let clip = bounds
            .intersect(&window.content_mask().bounds)
            .intersect(&window.visual_viewport_bounds());
        let height = layout.line_height();
        if clip.size.width <= px(0.) || clip.size.height <= px(0.) || height <= px(0.) {
            return;
        }
        let mut offset = 0;
        let mut top = bounds.top();
        for line in layout.line_layouts() {
            if top >= clip.bottom() {
                break;
            }
            let bottom = top + line.size(height).height;
            if bottom > clip.top() && line.len() > 0 {
                let first = ((clip.top() - top) / height).floor().max(0.) as usize;
                let end = ((clip.bottom().min(bottom) - top) / height).ceil() as usize;
                for i in first..end.min(line.wrap_boundaries().len() + 1) {
                    let y = height * i as f32;
                    let at = |x| line.index_for_position(point(x, y + height * 0.5), height);
                    let x = if clip.left() <= bounds.left() {
                        px(-1.)
                    } else {
                        clip.left() - bounds.left()
                    };
                    let start = at(x).unwrap_or_else(|i| i);
                    let right = if clip.right() >= bounds.right() {
                        Pixels::MAX
                    } else {
                        clip.right() - bounds.left()
                    };
                    let end = match at(right) {
                        Ok(i) => {
                            i + text
                                .get(offset + i..)
                                .and_then(|s| s.chars().next())
                                .map_or(0, char::len_utf8)
                        }
                        Err(i) => i,
                    };
                    let Some(row) = text.get(offset + start..offset + end.min(line.len())) else {
                        continue;
                    };
                    if row.trim().is_empty() {
                        continue;
                    }
                    let area = Bounds::from_corners(
                        point(clip.left(), clip.top().max(top + y)),
                        point(clip.right(), clip.bottom().min(top + y + height)),
                    );
                    self.0.push((area, window.scale_factor(), row.to_owned()));
                }
            }
            top = bottom;
            offset += line.len() + 1;
        }
    }

    pub(crate) fn push(&mut self, builder: &mut A11ySubtreeBuilder, bottom: Option<Pixels>) {
        for (index, (bounds, scale, text)) in self.0.drain(..).enumerate() {
            if bottom.is_some_and(|edge| bounds.top() >= edge) {
                continue;
            }
            let scaled = |n: Pixels| f64::from(f32::from(n) * scale);
            let mut node = accesskit::Node::new(accesskit::Role::Label);
            node.set_value(text);
            node.set_bounds(accesskit::Rect::new(
                scaled(bounds.left()),
                scaled(bounds.top()),
                scaled(bounds.right()),
                scaled(bounds.bottom()),
            ));
            let id = builder.synthetic_node_id(("painted-text", index));
            builder.push_child(id, node);
        }
    }
}
