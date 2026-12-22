//! The picture a frame is drawn into while something painted in it is still to read it.
//!
//! A backdrop blur reads the frame as it stands, and a group that fades keeps what it begins
//! over. But a layer's drawables can only be drawn into, which lets Core Animation present them
//! faster (`framebufferOnly`). So a frame with either is drawn into a picture of its own until it
//! has been read for the last time, and from there on into its target, which starts as a copy of
//! the picture. On an Apple GPU, where the frame leaves tile memory and returns to it each time
//! it is read anyway, that costs no more than a drawable that can be read. A frame that nothing
//! reads is drawn into its target from the start.

use anyhow::{Context as _, Result};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlendOperation, MTLCompareFunction, MTLDepthStencilDescriptor,
    MTLDepthStencilState, MTLDevice, MTLLibrary, MTLPixelFormat, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLStorageMode,
    MTLTexture, MTLTextureDescriptor, MTLTextureUsage, MTLViewport,
};

pub(crate) type Pipeline = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;
pub(crate) type DepthStencilState = Retained<ProtocolObject<dyn MTLDepthStencilState>>;
/// A texture that is drawn or copied into, and read later.
pub(crate) type Picture = Retained<ProtocolObject<dyn MTLTexture>>;

pub(crate) struct FramePicture {
    copy: Pipeline,
    no_depth: DepthStencilState,
    /// Kept for later frames of the same size.
    picture: Option<Picture>,
}

impl FramePicture {
    pub(crate) fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        library: &ProtocolObject<dyn MTLLibrary>,
    ) -> Result<Self> {
        Ok(Self {
            copy: copy_pipeline(device, library, None)?,
            no_depth: no_depth_state(device)?,
            picture: None,
        })
    }

    /// Readies the picture of a frame of `size`, if anything reads the frame.
    pub(crate) fn prepare(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        size: [u32; 2],
        is_read: bool,
    ) -> Result<()> {
        if self
            .picture
            .as_ref()
            .is_some_and(|picture| dimensions(picture) != size)
        {
            self.picture = None;
        }
        if is_read && self.picture.is_none() {
            self.picture = Some(new_picture(device, size, MTLTextureUsage::RenderTarget)?);
        }
        Ok(())
    }

    /// What the frame is drawn into while it is still to be read this often, or nothing if that
    /// is its target.
    pub(crate) fn picture(&self, reads_left: usize) -> Option<&ProtocolObject<dyn MTLTexture>> {
        self.picture.as_deref().filter(|_| reads_left > 0)
    }

    /// Replaces what is drawn into, which is as large as the frame, with the picture.
    pub(crate) fn copy(&self, command_encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>) {
        if let Some(picture) = &self.picture {
            command_encoder.setDepthStencilState(Some(&self.no_depth));
            cover_viewport(&self.copy, picture, command_encoder);
        }
    }
}

/// Makes a picture of `size` that is read, and used as `usage` says.
pub(crate) fn new_picture(
    device: &ProtocolObject<dyn MTLDevice>,
    [width, height]: [u32; 2],
    usage: MTLTextureUsage,
) -> Result<Picture> {
    let descriptor = MTLTextureDescriptor::new();
    // SAFETY: No picture is larger than the frame, whose size the device supports.
    unsafe {
        descriptor.setWidth(width as usize);
        descriptor.setHeight(height as usize);
    }
    descriptor.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    descriptor.setUsage(usage | MTLTextureUsage::ShaderRead);
    descriptor.setStorageMode(MTLStorageMode::Private);
    device
        .newTextureWithDescriptor(&descriptor)
        .context("allocating a picture")
}

pub(crate) fn dimensions(picture: &ProtocolObject<dyn MTLTexture>) -> [u32; 2] {
    [picture.width() as u32, picture.height() as u32]
}

/// Neither tests nor writes depth, though what is drawn into the frame shares the depth buffer of
/// its passes.
pub(crate) fn no_depth_state(device: &ProtocolObject<dyn MTLDevice>) -> Result<DepthStencilState> {
    let descriptor = MTLDepthStencilDescriptor::new();
    descriptor.setDepthCompareFunction(MTLCompareFunction::Always);
    descriptor.setDepthWriteEnabled(false);
    device
        .newDepthStencilStateWithDescriptor(&descriptor)
        .context("creating a depth stencil state without depth")
}

/// A pipeline that covers the viewport with a picture as it is, pixel for pixel.
pub(crate) fn copy_pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    blend: Option<[MTLBlendFactor; 2]>,
) -> Result<Pipeline> {
    picture_pipeline(device, library, "copy_picture_fragment", blend, true)
}

/// A pipeline that covers the viewport with what a shader makes of a picture: blended with what is
/// there by the factors of the two, or in its place. In the frame, the passes have a depth buffer.
pub(crate) fn picture_pipeline(
    device: &ProtocolObject<dyn MTLDevice>,
    library: &ProtocolObject<dyn MTLLibrary>,
    fragment_fn_name: &str,
    blend: Option<[MTLBlendFactor; 2]>,
    in_frame: bool,
) -> Result<Pipeline> {
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .with_context(|| format!("locating function {name}"))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    descriptor.setLabel(Some(&NSString::from_str(fragment_fn_name)));
    descriptor.setVertexFunction(Some(function("cover_viewport_vertex")?.as_ref()));
    descriptor.setFragmentFunction(Some(function(fragment_fn_name)?.as_ref()));
    // SAFETY: Index zero is within the pipeline's color attachment array.
    let color_attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color_attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
    if let Some([source, destination]) = blend {
        color_attachment.setBlendingEnabled(true);
        color_attachment.setRgbBlendOperation(MTLBlendOperation::Add);
        color_attachment.setAlphaBlendOperation(MTLBlendOperation::Add);
        color_attachment.setSourceRGBBlendFactor(source);
        color_attachment.setSourceAlphaBlendFactor(source);
        color_attachment.setDestinationRGBBlendFactor(destination);
        color_attachment.setDestinationAlphaBlendFactor(destination);
    }
    if in_frame {
        descriptor.setDepthAttachmentPixelFormat(MTLPixelFormat::Depth32Float);
    }
    device
        .newRenderPipelineStateWithDescriptor_error(&descriptor)
        .with_context(|| format!("creating the {fragment_fn_name} render pipeline"))
}

/// Covers the viewport with what one of these pipelines makes of a picture.
pub(crate) fn cover_viewport(
    pipeline: &ProtocolObject<dyn MTLRenderPipelineState>,
    picture: &ProtocolObject<dyn MTLTexture>,
    command_encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
) {
    command_encoder.setRenderPipelineState(pipeline);
    // SAFETY: Metal retains the picture, which the pipelines' shaders read at index zero.
    unsafe {
        command_encoder.setFragmentTexture_atIndex(Some(picture), 0);
        command_encoder.drawPrimitives_vertexStart_vertexCount(
            MTLPrimitiveType::TriangleStrip,
            0,
            4,
        );
    }
}

pub(crate) fn set_viewport(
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
