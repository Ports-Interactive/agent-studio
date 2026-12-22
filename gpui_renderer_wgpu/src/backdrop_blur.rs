//! Draws backdrop blurs: `backdrop_blur.wgsl` in the passes [`BackdropBlurUniforms`] describes.
//!
//! A blur reads the frame as it stands, and a surface's textures are only sure to be drawn into:
//! not every platform lets them be sampled or copied. So a frame with blurs is drawn into a
//! picture of its own up to the last of them, and from there on into its target, which starts as
//! a copy of the picture. That costs one copy of the frame, however many blurs it has. A frame
//! without any is drawn into its target from the start.

use std::{num::NonZeroU64, ops::Range};

use bytemuck::{Pod, Zeroable};
use gpui::{BackdropBlur, BackdropBlurPlan, BackdropBlurUniforms, DevicePixels, Scene, Size};

use crate::wgpu_renderer::{DEPTH_FORMAT, FrameQueries};

const SHADERS: &str = include_str!("backdrop_blur.wgsl");

/// A blur's uniforms: as they are for reducing and compositing, blurring along x, and along y.
const UNIFORMS_PER_BLUR: usize = 3;

#[repr(transparent)]
#[derive(Clone, Copy)]
struct UniformData(BackdropBlurUniforms);

// SAFETY: The uniforms are nothing but `f32`s, one after another: any bytes make up some, and
// none are padding.
unsafe impl Zeroable for UniformData {}
unsafe impl Pod for UniformData {}

struct Uniforms {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// A picture a pass draws into and a later one reads.
struct Picture {
    size: [u32; 2],
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

pub(crate) struct BackdropBlurs {
    format: wgpu::TextureFormat,
    uniforms_layout: wgpu::BindGroupLayout,
    picture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    reduce: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    /// Every blur's uniforms, each as far from the last as the device wants them.
    uniforms: Uniforms,
    uniforms_stride: usize,
    /// How to draw each of the frame's blurs, or nothing for those that show nowhere in it.
    plans: Vec<Option<BackdropBlurPlan>>,
    /// What a frame is drawn into up to its last blur, kept for later ones of the same size.
    frame: Option<Picture>,
    /// Two pictures as large as any blur needed since the frame last changed size.
    reduced: Option<[Picture; 2]>,
}

impl BackdropBlurs {
    /// Blurs for frames in `format`.
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let uniforms_size = NonZeroU64::new(size_of::<BackdropBlurUniforms>() as u64);
        let uniforms_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop_blur_uniforms_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: uniforms_size,
                },
                count: None,
            }],
        });
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop_blur_picture_layout"),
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
            label: Some("backdrop_blur_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let shaders = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop_blur_shaders"),
            source: wgpu::ShaderSource::Wgsl(SHADERS.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop_blur_layout"),
            bind_group_layouts: &[Some(&uniforms_layout), Some(&picture_layout)],
            immediate_size: 0,
        });
        // What is drawn into the frame shares its passes, and so their depth buffer, though it
        // neither tests nor writes it.
        let pipeline = |label, fragment, blend, in_frame: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shaders,
                    entry_point: Some("vs_cover_viewport"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shaders,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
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
        };
        // The frame holds premultiplied colors whatever its target makes of its alpha.
        let covers = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let uniforms_stride = size_of::<BackdropBlurUniforms>()
            .next_multiple_of(device.limits().min_uniform_buffer_offset_alignment as usize);

        Self {
            format,
            reduce: pipeline("backdrop_reduce", "fs_reduce", None, false),
            blur: pipeline("backdrop_blur", "fs_blur", None, false),
            copy: pipeline("backdrop_copy", "fs_copy", None, true),
            composite: pipeline("backdrop_composite", "fs_composite", covers, true),
            uniforms: Uniforms::new(
                device,
                &uniforms_layout,
                UNIFORMS_PER_BLUR * uniforms_stride,
            ),
            uniforms_stride,
            uniforms_layout,
            picture_layout,
            sampler,
            plans: Vec::new(),
            frame: None,
            reduced: None,
        }
    }

    /// Readies a frame of `size` with these blurs, or without any.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        blurs: &[BackdropBlur],
        size: Size<DevicePixels>,
    ) {
        let size = [size.width.0 as u32, size.height.0 as u32];
        if self.frame.as_ref().is_some_and(|frame| frame.size != size) {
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
            return;
        };

        if self.frame.is_none() {
            self.frame = Some(self.picture(device, size));
        }
        let held = self
            .reduced
            .as_ref()
            .map_or([0, 0], |[first, _]| first.size);
        let reduced = largest(held, reduced);
        if reduced != held {
            self.reduced = Some([self.picture(device, reduced), self.picture(device, reduced)]);
        }

        let needed = self.plans.len() * UNIFORMS_PER_BLUR * self.uniforms_stride;
        if self.uniforms.buffer.size() < needed as u64 {
            self.uniforms =
                Uniforms::new(device, &self.uniforms_layout, needed.next_power_of_two());
        }
        for (index, plan) in self.plans.iter().enumerate() {
            let Some(plan) = plan else { continue };
            let passes: [_; UNIFORMS_PER_BLUR] =
                [plan.uniforms, plan.blurring(false), plan.blurring(true)];
            for (pass, uniforms) in passes.into_iter().enumerate() {
                queue.write_buffer(
                    &self.uniforms.buffer,
                    self.uniforms_offset(index, pass).into(),
                    bytemuck::bytes_of(&UniformData(uniforms)),
                );
            }
        }
    }

    /// What the frame is drawn into up to its last blur, or nothing if none shows in it.
    pub(crate) fn frame(&self) -> Option<&wgpu::TextureView> {
        let frame = self.frame.as_ref()?;
        self.plans
            .iter()
            .any(Option::is_some)
            .then_some(&frame.view)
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
        target: &'a wgpu::TextureView,
    ) -> (&'a wgpu::TextureView, wgpu::LoadOp<wgpu::Color>) {
        match &self.frame {
            Some(frame) if !self.is_last(index) => (&frame.view, wgpu::LoadOp::Load),
            _ => (target, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)),
        }
    }

    fn is_last(&self, index: usize) -> bool {
        self.plans[index + 1..].iter().all(Option::is_none)
    }

    /// Reduces and blurs the part of the frame that blur `index` reads, in passes of their own.
    pub(crate) fn blur(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        index: usize,
        mut queries: Option<&mut (dyn FrameQueries + 'static)>,
    ) {
        let (Some(plan), Some(frame), Some([first, second])) =
            (&self.plans[index], &self.frame, &self.reduced)
        else {
            return;
        };
        for (pass, pipeline, from, into) in [
            (0, &self.reduce, frame, first),
            (1, &self.blur, first, second),
            (2, &self.blur, second, first),
        ] {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("backdrop_blur_pass"),
                timestamp_writes: queries
                    .as_deref_mut()
                    .and_then(|queries| queries.timestamp_writes()),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &into.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            if let Some(queries) = queries.as_deref_mut() {
                queries.pass_began(&mut render_pass);
            }
            let [width, height] = plan.reduced.map(|length| length as f32);
            render_pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
            self.draw(
                pipeline,
                self.uniforms_offset(index, pass),
                from,
                &mut render_pass,
            );
            if let Some(queries) = queries.as_deref_mut() {
                queries.pass_ending(&mut render_pass);
            }
        }
    }

    /// Draws blur `index` over the frame, first in a pass into what [`Self::frame_after`] gives.
    /// The pass is left with the blur's viewport and bind groups.
    pub(crate) fn composite(&self, index: usize, pass: &mut wgpu::RenderPass<'_>) {
        let (Some(plan), Some(frame), Some([first, _])) =
            (&self.plans[index], &self.frame, &self.reduced)
        else {
            return;
        };
        let uniforms = self.uniforms_offset(index, 0);
        if self.is_last(index) {
            self.draw(&self.copy, uniforms, frame, pass);
        }
        let [left, top, width, height] = plan.uniforms.region;
        pass.set_viewport(left, top, width, height, 0.0, 1.0);
        self.draw(&self.composite, uniforms, first, pass);
    }

    /// Covers the pass's viewport with what `pipeline` makes of `picture`.
    fn draw(
        &self,
        pipeline: &wgpu::RenderPipeline,
        uniforms_offset: u32,
        picture: &Picture,
        pass: &mut wgpu::RenderPass<'_>,
    ) {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.uniforms.bind_group, &[uniforms_offset]);
        pass.set_bind_group(1, &picture.bind_group, &[]);
        pass.draw(0..4, 0..1);
    }

    fn uniforms_offset(&self, index: usize, pass: usize) -> u32 {
        ((index * UNIFORMS_PER_BLUR + pass) * self.uniforms_stride) as u32
    }

    fn picture(&self, device: &wgpu::Device, size: [u32; 2]) -> Picture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("backdrop_blur_picture"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop_blur_picture_bind_group"),
            layout: &self.picture_layout,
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
            size,
            view,
            bind_group,
        }
    }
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
        .map(move |end| std::mem::replace(&mut start, end)..end)
}

impl Uniforms {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, size: usize) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backdrop_blur_uniforms"),
            size: size as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop_blur_uniforms_bind_group"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: NonZeroU64::new(size_of::<BackdropBlurUniforms>() as u64),
                }),
            }],
        });
        Self { buffer, bind_group }
    }
}

// The headless renderer draws through Vulkan or OpenGL, which Apple's systems lack.
#[cfg(all(test, not(any(target_family = "wasm", target_vendor = "apple"))))]
mod tests;

#[cfg(test)]
mod shader_tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn the_shaders_are_valid_and_read_the_uniforms_as_they_are_laid_out() {
        let module = naga::front::wgsl::parse_str(SHADERS).expect("shaders should parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("shaders should validate");

        let uniforms = module
            .types
            .iter()
            .find(|(_, ty)| ty.name.as_deref() == Some("BackdropBlurUniforms"))
            .map(|(_, ty)| &ty.inner);
        let Some(naga::TypeInner::Struct { members, span }) = uniforms else {
            panic!("the shaders have no uniforms: {uniforms:?}");
        };
        assert_eq!(*span as usize, size_of::<BackdropBlurUniforms>());
        let pass = offset_of!(BackdropBlurUniforms, pass);
        for (name, offset) in [
            ("region", offset_of!(BackdropBlurUniforms, region)),
            ("shape", offset_of!(BackdropBlurUniforms, shape)),
            ("radii", offset_of!(BackdropBlurUniforms, radii)),
            ("tint", offset_of!(BackdropBlurUniforms, tint)),
            ("reduced", offset_of!(BackdropBlurUniforms, reduced)),
            ("axis", pass),
            ("reduction", pass + 8),
            ("opacity", pass + 12),
            (
                "sample_count",
                offset_of!(BackdropBlurUniforms, sample_count),
            ),
            ("samples", offset_of!(BackdropBlurUniforms, samples)),
        ] {
            let member = members
                .iter()
                .find(|member| member.name.as_deref() == Some(name))
                .unwrap_or_else(|| panic!("the uniforms have no {name}"));
            assert_eq!(member.offset as usize, offset, "{name}");
        }
    }
}
