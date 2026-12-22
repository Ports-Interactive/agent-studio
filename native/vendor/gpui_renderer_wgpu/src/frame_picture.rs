//! The picture a frame is drawn into while something painted in it is still to read it.
//!
//! A backdrop blur reads the frame as it stands, and a group that fades keeps what it begins
//! over. But a surface's textures are only sure to be drawn into: not every platform lets them be
//! sampled or copied. So a frame with either is drawn into a picture of its own until it has been
//! read for the last time, and from there on into its target, which starts as a copy of the
//! picture. That costs one copy of the frame, however often it is read. A frame that nothing
//! reads is drawn into its target from the start.

use std::iter;

use crate::wgpu_renderer::DEPTH_FORMAT;

const SHADERS: &str = include_str!("frame_picture.wgsl");

/// A picture that is drawn or copied into, and read later.
pub(crate) struct Picture {
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) bind_group: wgpu::BindGroup,
}

impl Picture {
    pub(crate) fn size(&self) -> [u32; 2] {
        [self.texture.width(), self.texture.height()]
    }
}

/// Makes pictures in the frame's format, and the pipelines that read them.
pub(crate) struct Pictures {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    shaders: wgpu::ShaderModule,
}

impl Pictures {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("picture_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("picture_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shaders = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("frame_picture_shaders"),
            source: wgpu::ShaderSource::Wgsl(SHADERS.into()),
        });
        Self {
            format,
            layout,
            sampler,
            shaders,
        }
    }

    /// Makes a picture of `size` that is read, and written as `usage` allows.
    pub(crate) fn make(
        &self,
        device: &wgpu::Device,
        size: [u32; 2],
        usage: wgpu::TextureUsages,
    ) -> Picture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture_bind_group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Picture {
            texture,
            view,
            bind_group,
        }
    }

    /// A pipeline that covers its viewport with a picture as it is, pixel for pixel.
    pub(crate) fn copy_pipeline(
        &self,
        device: &wgpu::Device,
        blend: Option<wgpu::BlendState>,
    ) -> wgpu::RenderPipeline {
        self.pipeline(device, &self.shaders, "fs_copy", None, blend, true)
    }

    /// A pipeline that covers its viewport with what the shader `fragment` makes of a picture,
    /// and of `uniforms` if it takes any. What is drawn into the frame shares its passes, and so
    /// their depth buffer, though it neither tests nor writes it.
    pub(crate) fn pipeline(
        &self,
        device: &wgpu::Device,
        shaders: &wgpu::ShaderModule,
        fragment: &str,
        uniforms: Option<&wgpu::BindGroupLayout>,
        blend: Option<wgpu::BlendState>,
        in_frame: bool,
    ) -> wgpu::RenderPipeline {
        let layouts: Vec<_> = iter::once(&self.layout).chain(uniforms).map(Some).collect();
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(fragment),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fragment),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &self.shaders,
                entry_point: Some("vs_cover_viewport"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shaders,
                entry_point: Some(fragment),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: in_frame.then(|| wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    }
}

pub(crate) struct FramePicture {
    pub(crate) pictures: Pictures,
    copy: wgpu::RenderPipeline,
    /// Kept for later frames of the same size.
    picture: Option<Picture>,
}

impl FramePicture {
    /// Of frames in `format`.
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let pictures = Pictures::new(device, format);
        Self {
            copy: pictures.copy_pipeline(device, None),
            pictures,
            picture: None,
        }
    }

    /// Readies the picture of a frame of `size`, if anything reads the frame.
    pub(crate) fn prepare(&mut self, device: &wgpu::Device, size: [u32; 2], is_read: bool) {
        if self
            .picture
            .as_ref()
            .is_some_and(|picture| picture.size() != size)
        {
            self.picture = None;
        }
        if is_read && self.picture.is_none() {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
            self.picture = Some(self.pictures.make(device, size, usage));
        }
    }

    /// What the frame is drawn into while it is still to be read this often, or nothing if that
    /// is its target.
    pub(crate) fn picture(&self, reads_left: usize) -> Option<&Picture> {
        self.picture.as_ref().filter(|_| reads_left > 0)
    }

    /// Replaces what the pass draws into, which is as large as the frame, with the picture.
    pub(crate) fn copy(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(picture) = &self.picture {
            pass.set_pipeline(&self.copy);
            pass.set_bind_group(0, &picture.bind_group, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SHADERS;

    #[test]
    fn the_shaders_are_valid() {
        let module = naga::front::wgsl::parse_str(SHADERS).expect("shaders should parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("shaders should validate");
    }
}
