//! Draws groups that fade as one picture ([`GroupOpacity`]): the frame is copied where a group
//! begins, and blended back over the group where it ends.

use anyhow::{Context as _, Result};
use gpui::GroupOpacity;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlendFactor, MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLDevice,
    MTLLibrary, MTLOrigin, MTLRenderCommandEncoder, MTLSize, MTLTexture, MTLTextureUsage,
};
use std::iter;

use crate::frame_picture::{
    DepthStencilState, Picture, Pipeline, copy_pipeline, cover_viewport, dimensions, new_picture,
    no_depth_state, set_viewport,
};

pub(crate) struct GroupOpacities {
    /// Mixes a kept frame with what is there, as far as the blend color's alpha says.
    fade: Pipeline,
    no_depth: DepthStencilState,
    /// A copy of the frame for each slot used since it last changed size, of which only the areas
    /// of the groups being drawn are kept up to date.
    kept: Vec<Picture>,
    /// How many of the frame's groups begin together at each edge, from that one on.
    begun: Vec<usize>,
}

impl GroupOpacities {
    pub(crate) fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        // Opacity is mixed like the colors: a frame is clear where a native view shows through it.
        let mix = [
            MTLBlendFactor::BlendAlpha,
            MTLBlendFactor::OneMinusBlendAlpha,
        ];
        Ok(Self {
            fade: copy_pipeline(device, library, Some(mix))?,
            no_depth: no_depth_state(device)?,
            kept: Vec::new(),
            begun: Vec::new(),
        })
    }

    /// Readies a frame of `size` with these edges, or without any.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        edges: &[GroupOpacity],
        size: [u32; 2],
    ) -> Result<()> {
        if self
            .kept
            .first()
            .is_some_and(|kept| dimensions(kept) != size)
        {
            self.kept.clear();
        }
        let shows = |edge: &&GroupOpacity| edge.area(size[0], size[1]).is_some();
        let slots = edges.iter().filter(shows).map(|edge| edge.slot + 1).max();
        while self.kept.len() < slots.unwrap_or(0) {
            let kept = new_picture(device, size, MTLTextureUsage::ShaderRead)?;
            self.kept.push(kept);
        }
        self.begun = begun_together(edges, size);
        Ok(())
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
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        frame: &ProtocolObject<dyn MTLTexture>,
        edges: &[GroupOpacity],
        index: usize,
    ) -> Result<()> {
        let command_encoder = command_buffer
            .blitCommandEncoder()
            .context("creating the command encoder where a group begins")?;
        let [width, height] = dimensions(frame);
        for edge in &edges[index..index + self.begun[index]] {
            let Some([left, top, right, bottom]) = edge.area(width, height) else {
                continue;
            };
            let origin = MTLOrigin {
                x: left as usize,
                y: top as usize,
                z: 0,
            };
            let size = MTLSize {
                width: (right - left) as usize,
                height: (bottom - top) as usize,
                depth: 1,
            };
            // SAFETY: The area lies inside the frame, which the kept one is as large as. The
            // command buffer retains both.
            unsafe {
                command_encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    frame, 0, 0, origin, size, &self.kept[edge.slot], 0, 0, origin,
                );
            }
        }
        command_encoder.endEncoding();
        Ok(())
    }

    /// Blends what was kept back over the group that ends at `edge`, if one does. The encoder is
    /// left with the group's viewport and depth stencil state.
    pub(crate) fn end(
        &self,
        edge: &GroupOpacity,
        command_encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        let (Some(opacity), Some(kept)) = (edge.opacity, self.kept.get(edge.slot)) else {
            return;
        };
        let [width, height] = dimensions(kept);
        let Some([left, top, right, bottom]) = edge.area(width, height) else {
            return;
        };
        let rest = 1.0 - opacity;
        let area = [left, top, right - left, bottom - top].map(|length| length as f32);
        command_encoder.setDepthStencilState(Some(&self.no_depth));
        command_encoder.setBlendColorRed_green_blue_alpha(rest, rest, rest, rest);
        set_viewport(area, command_encoder);
        cover_viewport(&self.fade, kept, command_encoder);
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

#[cfg(test)]
mod tests;
