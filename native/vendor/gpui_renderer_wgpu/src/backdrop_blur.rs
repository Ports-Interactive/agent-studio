//! Draws backdrop blurs: `backdrop_blur.wgsl` in the passes [`BackdropBlurUniforms`] describes.

use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use gpui::{BackdropBlur, BackdropBlurPlan, BackdropBlurUniforms};

use crate::frame_picture::{Picture, Pictures};
use crate::wgpu_renderer::FrameQueries;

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

pub(crate) struct BackdropBlurs {
    uniforms_layout: wgpu::BindGroupLayout,
    reduce: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    /// Every blur's uniforms, each as far from the last as the device wants them.
    uniforms: Uniforms,
    uniforms_stride: usize,
    /// How to draw each of the frame's blurs, or nothing for those that show nowhere in it.
    plans: Vec<Option<BackdropBlurPlan>>,
    frame_size: [u32; 2],
    /// Two pictures as large as any blur needed since the frame last changed size.
    reduced: Option<[Picture; 2]>,
}

impl BackdropBlurs {
    pub(crate) fn new(device: &wgpu::Device, pictures: &Pictures) -> Self {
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
        let shaders = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop_blur_shaders"),
            source: wgpu::ShaderSource::Wgsl(SHADERS.into()),
        });
        let pipeline = |fragment, blend, in_frame| {
            let uniforms = Some(&uniforms_layout);
            pictures.pipeline(device, &shaders, fragment, uniforms, blend, in_frame)
        };
        // The frame holds premultiplied colors whatever its target makes of its alpha.
        let covers = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let uniforms_stride = size_of::<BackdropBlurUniforms>()
            .next_multiple_of(device.limits().min_uniform_buffer_offset_alignment as usize);

        Self {
            reduce: pipeline("fs_reduce", None, false),
            blur: pipeline("fs_blur", None, false),
            composite: pipeline("fs_composite", covers, true),
            uniforms: Uniforms::new(
                device,
                &uniforms_layout,
                UNIFORMS_PER_BLUR * uniforms_stride,
            ),
            uniforms_stride,
            uniforms_layout,
            plans: Vec::new(),
            frame_size: [0, 0],
            reduced: None,
        }
    }

    /// Readies a frame of `size` with these blurs, or without any.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pictures: &Pictures,
        blurs: &[BackdropBlur],
        size: [u32; 2],
    ) {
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
            return;
        };

        let held = self
            .reduced
            .as_ref()
            .map_or([0, 0], |[first, _]| first.size());
        let reduced = largest(held, reduced);
        if reduced != held {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
            let make = |_| pictures.make(device, reduced, usage);
            self.reduced = Some(std::array::from_fn(make));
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
        encoder: &mut wgpu::CommandEncoder,
        frame: &Picture,
        index: usize,
        mut queries: Option<&mut (dyn FrameQueries + 'static)>,
    ) {
        let (Some(plan), Some([first, second])) = (&self.plans[index], &self.reduced) else {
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

    /// Draws blur `index` over the frame. The pass is left with the blur's viewport and bind
    /// groups.
    pub(crate) fn composite(&self, index: usize, pass: &mut wgpu::RenderPass<'_>) {
        let (Some(plan), Some([first, _])) = (&self.plans[index], &self.reduced) else {
            return;
        };
        let [left, top, width, height] = plan.uniforms.region;
        pass.set_viewport(left, top, width, height, 0.0, 1.0);
        self.draw(&self.composite, self.uniforms_offset(index, 0), first, pass);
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
        pass.set_bind_group(0, &picture.bind_group, &[]);
        pass.set_bind_group(1, &self.uniforms.bind_group, &[uniforms_offset]);
        pass.draw(0..4, 0..1);
    }

    fn uniforms_offset(&self, index: usize, pass: usize) -> u32 {
        ((index * UNIFORMS_PER_BLUR + pass) * self.uniforms_stride) as u32
    }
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
