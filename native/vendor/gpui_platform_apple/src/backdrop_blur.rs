//! Draws backdrop blurs: `backdrop_blur.metal` in the passes [`BackdropBlurUniforms`] describes.

use anyhow::{Context as _, Result};
use gpui::{BackdropBlur, BackdropBlurPlan, BackdropBlurUniforms};
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlendFactor, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLLibrary, MTLLoadAction,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineState, MTLStoreAction,
    MTLTexture, MTLTextureUsage,
};
use std::{mem, ptr::NonNull};

use crate::frame_picture::{
    DepthStencilState, Picture, Pipeline, cover_viewport, dimensions, new_picture, no_depth_state,
    picture_pipeline, set_viewport,
};

// The struct in the shaders is all `float4`s.
const _: () = assert!(mem::size_of::<BackdropBlurUniforms>() == (7 + 16) * 16);

pub(crate) struct BackdropBlurs {
    reduce: Pipeline,
    blur: Pipeline,
    composite: Pipeline,
    no_depth: DepthStencilState,
    /// How to draw each of the frame's blurs, or nothing for those that show nowhere in it.
    plans: Vec<Option<BackdropBlurPlan>>,
    frame_size: [u32; 2],
    /// Two pictures as large as any blur needed since the frame last changed size.
    reduced: Option<[Picture; 2]>,
}

impl BackdropBlurs {
    pub(crate) fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        let pipeline = |fragment, blend, in_frame| {
            picture_pipeline(device, library, fragment, blend, in_frame)
        };
        // The frame holds premultiplied colors.
        let covers = Some([MTLBlendFactor::One, MTLBlendFactor::OneMinusSourceAlpha]);
        Ok(Self {
            reduce: pipeline("backdrop_reduce_fragment", None, false)?,
            blur: pipeline("backdrop_blur_fragment", None, false)?,
            composite: pipeline("backdrop_composite_fragment", covers, true)?,
            no_depth: no_depth_state(device)?,
            plans: Vec::new(),
            frame_size: [0, 0],
            reduced: None,
        })
    }

    /// Readies a frame of `size` with these blurs, or without any.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        blurs: &[BackdropBlur],
        size: [u32; 2],
    ) -> Result<()> {
        if self.frame_size != size {
            self.frame_size = size;
            self.reduced = None;
        }
        self.plans.clear();
        self.plans
            .extend(blurs.iter().map(|blur| blur.plan(size[0], size[1])));
        let largest = |[width, height]: [u32; 2], other: [u32; 2]| {
            [width.max(other[0]), height.max(other[1])]
        };
        let plans = self.plans.iter().flatten();
        let Some(reduced) = plans.map(|plan| plan.reduced).reduce(largest) else {
            return Ok(());
        };

        let held = self
            .reduced
            .as_ref()
            .map_or([0, 0], |[first, _]| dimensions(first));
        let reduced = largest(held, reduced);
        if reduced != held {
            let make = || new_picture(device, reduced, MTLTextureUsage::RenderTarget);
            self.reduced = Some([make()?, make()?]);
        }
        Ok(())
    }

    /// How often the frame is read: once for each blur that shows in it.
    pub(crate) fn reads(&self) -> usize {
        self.plans.iter().flatten().count()
    }

    /// Whether the frame's blur `index` shows anywhere in it.
    pub(crate) fn shows(&self, index: usize) -> bool {
        self.plans[index].is_some()
    }

    /// Reduces and blurs the part of `frame` that blur `index` reads, in passes of their own.
    pub(crate) fn blur(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        frame: &ProtocolObject<dyn MTLTexture>,
        index: usize,
    ) -> Result<()> {
        let (Some(plan), Some([first, second])) = (&self.plans[index], &self.reduced) else {
            return Ok(());
        };
        for (pipeline, uniforms, from, into) in [
            (&self.reduce, plan.uniforms, frame, first),
            (&self.blur, plan.blurring(false), first, second),
            (&self.blur, plan.blurring(true), second, first),
        ] {
            let descriptor = MTLRenderPassDescriptor::new();
            // SAFETY: Index zero is within the render pass's color attachment array.
            let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
            attachment.setTexture(Some(into));
            // What lies outside the viewport is never read.
            attachment.setLoadAction(MTLLoadAction::DontCare);
            attachment.setStoreAction(MTLStoreAction::Store);
            let command_encoder = command_buffer
                .renderCommandEncoderWithDescriptor(&descriptor)
                .context("creating a backdrop blur's command encoder")?;
            let [width, height] = plan.reduced.map(|length| length as f32);
            set_viewport([0.0, 0.0, width, height], &command_encoder);
            draw(pipeline, &uniforms, from, &command_encoder);
            command_encoder.endEncoding();
        }
        Ok(())
    }

    /// Draws blur `index` over the frame. The encoder is left with the blur's viewport and depth
    /// stencil state.
    pub(crate) fn composite(
        &self,
        index: usize,
        command_encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        let (Some(plan), Some([first, _])) = (&self.plans[index], &self.reduced) else {
            return;
        };
        command_encoder.setDepthStencilState(Some(&self.no_depth));
        set_viewport(plan.uniforms.region, command_encoder);
        draw(&self.composite, &plan.uniforms, first, command_encoder);
    }
}

/// Covers the viewport with what `pipeline` makes of `picture`.
fn draw(
    pipeline: &ProtocolObject<dyn MTLRenderPipelineState>,
    uniforms: &BackdropBlurUniforms,
    picture: &ProtocolObject<dyn MTLTexture>,
    command_encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
) {
    // SAFETY: Metal copies the uniforms, which match the shaders' struct and are read at index
    // zero.
    unsafe {
        command_encoder.setFragmentBytes_length_atIndex(
            NonNull::from(uniforms).cast(),
            mem::size_of_val(uniforms),
            0,
        );
    }
    cover_viewport(pipeline, picture, command_encoder);
}

#[cfg(test)]
mod tests;
