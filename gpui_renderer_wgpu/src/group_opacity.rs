//! Draws groups that fade as one picture ([`GroupOpacity`]): the frame is copied where a group
//! begins, and blended back over the group where it ends.

use std::iter;

use gpui::GroupOpacity;

use crate::frame_picture::{Picture, Pictures};

pub(crate) struct GroupOpacities {
    /// Mixes a kept frame with what is there, as far as the blend constant says.
    fade: wgpu::RenderPipeline,
    /// A copy of the frame for each slot used since it last changed size, of which only the areas
    /// of the groups being drawn are kept up to date.
    kept: Vec<Picture>,
    /// How many of the frame's groups begin together at each edge, from that one on.
    begun: Vec<usize>,
}

impl GroupOpacities {
    pub(crate) fn new(device: &wgpu::Device, pictures: &Pictures) -> Self {
        // Opacity is mixed like the colors: a transparent window's frame is clear in places.
        let mix = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        let blend = wgpu::BlendState {
            color: mix,
            alpha: mix,
        };
        Self {
            fade: pictures.copy_pipeline(device, Some(blend)),
            kept: Vec::new(),
            begun: Vec::new(),
        }
    }

    /// Readies a frame of `size` with these edges, or without any.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        pictures: &Pictures,
        edges: &[GroupOpacity],
        size: [u32; 2],
    ) {
        if self.kept.first().is_some_and(|kept| kept.size() != size) {
            self.kept.clear();
        }
        let shows = |edge: &&GroupOpacity| edge.area(size[0], size[1]).is_some();
        let slots = edges.iter().filter(shows).map(|edge| edge.slot + 1).max();
        while self.kept.len() < slots.unwrap_or(0) {
            let usage = wgpu::TextureUsages::COPY_DST;
            self.kept.push(pictures.make(device, size, usage));
        }
        self.begun = begun_together(edges, size);
    }

    /// How often the frame is read: once for all groups that begin together.
    pub(crate) fn reads(&self) -> usize {
        self.begun.iter().filter(|count| **count > 0).count()
    }

    /// Whether the frame is read at edge `index`.
    pub(crate) fn reads_at(&self, index: usize) -> bool {
        self.begun[index] > 0
    }

    /// Keeps what `frame` holds for the groups that begin at edge `index`.
    pub(crate) fn begin(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Picture,
        edges: &[GroupOpacity],
        index: usize,
    ) {
        let [width, height] = frame.size();
        for edge in &edges[index..index + self.begun[index]] {
            let Some([left, top, right, bottom]) = edge.area(width, height) else {
                continue;
            };
            let [from, into] = [frame, &self.kept[edge.slot]].map(|picture| {
                let origin = wgpu::Origin3d {
                    x: left,
                    y: top,
                    z: 0,
                };
                wgpu::TexelCopyTextureInfo {
                    origin,
                    ..picture.texture.as_image_copy()
                }
            });
            let size = wgpu::Extent3d {
                width: right - left,
                height: bottom - top,
                depth_or_array_layers: 1,
            };
            encoder.copy_texture_to_texture(from, into, size);
        }
    }

    /// Blends what was kept back over the group that ends at `edge`, if one does. The pass is left
    /// with the group's viewport and bind group.
    pub(crate) fn end(&self, edge: &GroupOpacity, pass: &mut wgpu::RenderPass<'_>) {
        let (Some(opacity), Some(kept)) = (edge.opacity, self.kept.get(edge.slot)) else {
            return;
        };
        let [width, height] = kept.size();
        let Some([left, top, right, bottom]) = edge.area(width, height) else {
            return;
        };
        let rest = f64::from(1.0 - opacity);
        pass.set_pipeline(&self.fade);
        pass.set_blend_constant(wgpu::Color {
            r: rest,
            g: rest,
            b: rest,
            a: rest,
        });
        pass.set_bind_group(0, &kept.bind_group, &[]);
        pass.set_viewport(
            left as f32,
            top as f32,
            (right - left) as f32,
            (bottom - top) as f32,
            0.0,
            1.0,
        );
        pass.draw(0..4, 0..1);
    }
}

/// How many groups begin at each of these edges, in a frame of `size`. Those that begin one right
/// after the other all do so at the first of them, so that the frame is read once for them all.
fn begun_together(edges: &[GroupOpacity], size: [u32; 2]) -> Vec<usize> {
    // Edges come last in their draw order, so nothing is drawn between two of the same.
    let together = |edge: &GroupOpacity, next: &GroupOpacity| {
        edge.order == next.order && edge.opacity.is_none() && next.opacity.is_none()
    };
    let begins =
        |edge: &GroupOpacity| edge.opacity.is_none() && edge.area(size[0], size[1]).is_some();
    let counts = edges.chunk_by(together).flat_map(|run| {
        let count = if run.iter().any(begins) { run.len() } else { 0 };
        iter::once(count).chain(iter::repeat_n(0, run.len() - 1))
    });
    counts.collect()
}

// The headless renderer draws through Vulkan or OpenGL, which Apple's systems lack.
#[cfg(all(test, not(any(target_family = "wasm", target_vendor = "apple"))))]
mod tests;
