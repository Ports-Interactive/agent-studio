//! Draws backdrop blurs: `backdrop_blur.metal` in the passes [`BackdropBlurUniforms`] describes.
//!
//! A blur reads the frame as it stands, and a layer's drawables can only be drawn into, which
//! lets Core Animation present them faster (`framebufferOnly`). So a frame with blurs is drawn
//! into a picture of its own up to the last of them, and from there on into its target, which
//! starts as a copy of the picture. On an Apple GPU, where the frame leaves tile memory and
//! returns to it around a blur anyway, that costs no more than a drawable that can be read. A
//! frame without any is drawn into its target from the start.

use anyhow::{Context as _, Result};
use gpui::{BackdropBlur, BackdropBlurPlan, BackdropBlurUniforms, DevicePixels, Scene, Size};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLCommandBuffer, MTLCommandEncoder, MTLCompareFunction,
    MTLDepthStencilDescriptor, MTLDepthStencilState, MTLDevice, MTLLibrary, MTLLoadAction,
    MTLPixelFormat, MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLStorageMode, MTLStoreAction,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage, MTLViewport,
};
use std::{mem, ops::Range, ptr::NonNull};

// The struct in the shaders is all `float4`s.
const _: () = assert!(mem::size_of::<BackdropBlurUniforms>() == (7 + 16) * 16);

type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
/// A texture a pass draws into and a later one reads.
type Picture = Retained<ProtocolObject<dyn MTLTexture>>;

pub(crate) struct BackdropBlurs {
    reduce: Pipeline,
    blur: Pipeline,
    copy: Pipeline,
    composite: Pipeline,
    /// Neither tests nor writes depth.
    no_depth: Retained<ProtocolObject<dyn MTLDepthStencilState>>,
    /// How to draw each of the frame's blurs, or nothing for those that show nowhere in it.
    plans: Vec<Option<BackdropBlurPlan>>,
    /// What a frame is drawn into up to its last blur, kept for later ones of the same size.
    frame: Option<Picture>,
    /// Two pictures as large as any blur needed since the frame last changed size.
    reduced: Option<[Picture; 2]>,
}

impl BackdropBlurs {
    pub(crate) fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        let pipeline = |fragment, covers, in_frame| {
            build_pipeline_state(device, library, fragment, covers, in_frame)
        };
        let no_depth = MTLDepthStencilDescriptor::new();
        no_depth.setDepthCompareFunction(MTLCompareFunction::Always);
        no_depth.setDepthWriteEnabled(false);
        Ok(Self {
            reduce: pipeline("backdrop_reduce_fragment", false, false)?,
            blur: pipeline("backdrop_blur_fragment", false, false)?,
            copy: pipeline("backdrop_copy_fragment", false, true)?,
            composite: pipeline("backdrop_composite_fragment", true, true)?,
            no_depth: device
                .newDepthStencilStateWithDescriptor(&no_depth)
                .context("creating the backdrop blurs' depth stencil state")?,
            plans: Vec::new(),
            frame: None,
            reduced: None,
        })
    }

    /// Readies a frame of `size` with these blurs, or without any.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        blurs: &[BackdropBlur],
        size: Size<DevicePixels>,
    ) -> Result<()> {
        let size = [size.width.0 as u32, size.height.0 as u32];
        if self
            .frame
            .as_ref()
            .is_some_and(|frame| dimensions(frame) != size)
        {
            self.frame = None;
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

        if self.frame.is_none() {
            self.frame = Some(new_picture(device, size)?);
        }
        let held = self
            .reduced
            .as_ref()
            .map_or([0, 0], |[first, _]| dimensions(first));
        let reduced = largest(held, reduced);
        if reduced != held {
            self.reduced = Some([new_picture(device, reduced)?, new_picture(device, reduced)?]);
        }
        Ok(())
    }

    /// What the frame is drawn into up to its last blur, or nothing if none shows in it.
    pub(crate) fn frame(&self) -> Option<&ProtocolObject<dyn MTLTexture>> {
        let frame = self.frame.as_deref()?;
        self.plans.iter().any(Option::is_some).then_some(frame)
    }

    /// Whether the frame's blur `index` shows anywhere in it.
    pub(crate) fn shows(&self, index: usize) -> bool {
        self.plans[index].is_some()
    }

    /// What the frame goes on being drawn into after blur `index`: its picture while another blur
    /// is still to read it, and else `target`, where [`Self::composite`] copies it.
    pub(crate) fn frame_after<'a>(
        &'a self,
        index: usize,
        target: &'a ProtocolObject<dyn MTLTexture>,
    ) -> (&'a ProtocolObject<dyn MTLTexture>, MTLLoadAction) {
        match &self.frame {
            Some(frame) if !self.is_last(index) => (frame, MTLLoadAction::Load),
            _ => (target, MTLLoadAction::DontCare),
        }
    }

    fn is_last(&self, index: usize) -> bool {
        self.plans[index + 1..].iter().all(Option::is_none)
    }

    /// Reduces and blurs the part of the frame that blur `index` reads, in passes of their own.
    pub(crate) fn blur(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        index: usize,
    ) -> Result<()> {
        let (Some(plan), Some(frame), Some([first, second])) =
            (&self.plans[index], &self.frame, &self.reduced)
        else {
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

    /// Draws blur `index` over the frame, first with an encoder into what [`Self::frame_after`]
    /// gives. The encoder is left with the blur's viewport and depth stencil state.
    pub(crate) fn composite(
        &self,
        index: usize,
        command_encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        let (Some(plan), Some(frame), Some([first, _])) =
            (&self.plans[index], &self.frame, &self.reduced)
        else {
            return;
        };
        command_encoder.setDepthStencilState(Some(&self.no_depth));
        if self.is_last(index) {
            draw(&self.copy, &plan.uniforms, frame, command_encoder);
        }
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
    command_encoder.setRenderPipelineState(pipeline);
    // SAFETY: Metal copies the uniforms, which match the shaders' struct, and retains the
    // picture. Every shader reads both, or the picture alone, at index zero.
    unsafe {
        command_encoder.setFragmentBytes_length_atIndex(
            NonNull::from(uniforms).cast(),
            mem::size_of_val(uniforms),
            0,
        );
        command_encoder.setFragmentTexture_atIndex(Some(picture), 0);
        command_encoder.drawPrimitives_vertexStart_vertexCount(
            MTLPrimitiveType::TriangleStrip,
            0,
            4,
        );
    }
}

fn set_viewport(
    [left, top, width, height]: [f32; 4],
    command_encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
) {
    command_encoder.setViewport(MTLViewport {
        originX: left.into(),
        originY: top.into(),
        width: width.into(),
        height: height.into(),
        znear: 0.0,
        zfar: 1.0,
    });
}

fn dimensions(picture: &ProtocolObject<dyn MTLTexture>) -> [u32; 2] {
    [picture.width() as u32, picture.height() as u32]
}

fn new_picture(
    device: &ProtocolObject<dyn MTLDevice>,
    [width, height]: [u32; 2],
) -> Result<Picture> {
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: No picture is larger than the frame, whose size the device supports.
    unsafe {
        descriptor.setWidth(width as usize);
        descriptor.setHeight(height as usize);
    }
    descriptor.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .context("allocating a backdrop blur's picture")
}

/// Covers what is there with a premultiplied color, or replaces it. What is drawn into the frame
/// shares its passes, and so their depth buffer.
fn build_pipeline_state(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    fragment_fn_name: &str,
    covers: bool,
    in_frame: bool,
) -> Result<Pipeline> {
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .with_context(|| format!("locating function {name}"))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setLabel(Some(&NSString::from_str(fragment_fn_name)));
    descriptor.setVertexFunction(Some(function("backdrop_blur_vertex")?.as_ref()));
    descriptor.setFragmentFunction(Some(function(fragment_fn_name)?.as_ref()));
    // SAFETY: Index zero is within the pipeline's color attachment array.
    let color_attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color_attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    color_attachment.setBlendingEnabled(covers);
    color_attachment.setRgbBlendOperation(MTLBlendOperation::Add);
    color_attachment.setAlphaBlendOperation(MTLBlendOperation::Add);
    color_attachment.setSourceRGBBlendFactor(MTLBlendFactor::One);
    color_attachment.setSourceAlphaBlendFactor(MTLBlendFactor::One);
    color_attachment.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
    color_attachment.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
    if in_frame {
        descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    }
    device
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .with_context(|| format!("creating the {fragment_fn_name} render pipeline"))
}

/// The scene's quads in the stretches their opaque ones are drawn in: up to the first backdrop
/// blur, from there to the next, and so on. Within one draw order quads come first.
pub(crate) fn opaque_stretches(scene: &Scene) -> impl Iterator<Item = Range<usize>> + '_ {
    let ends = scene
        .backdrop_blurs
        .iter()
        .map(|blur| scene.quads.partition_point(|quad| quad.order <= blur.order));
    let mut start = 0;
    ends.chain([scene.quads.len()])
        .map(move |end| mem::replace(&mut start, end)..end)
}

#[cfg(test)]
mod tests;
