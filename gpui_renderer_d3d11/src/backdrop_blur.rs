//! Draws backdrop blurs: `backdrop_blur.hlsl` in the passes [`BackdropBlurUniforms`] describes.

use anyhow::{Context, Result};
use gpui::{BackdropBlur, BackdropBlurUniforms};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC,
        D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
        D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_ALWAYS, D3D11_DEPTH_STENCIL_DESC,
        D3D11_DEPTH_WRITE_MASK_ZERO, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT,
        ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11DepthStencilView,
        ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
        ID3D11SamplerState, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    },
    Dxgi::Common::DXGI_SAMPLE_DESC,
};

use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_fragment_shader, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};
use crate::display_colors::DisplayColors;

struct Shaders {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
}

impl Shaders {
    fn new(device: &ID3D11Device, module: ShaderModule) -> Result<Self> {
        Ok(Self {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
        })
    }
}

/// A picture a pass draws into and the next one reads.
struct Picture {
    target: Option<ID3D11RenderTargetView>,
    resource: Option<ID3D11ShaderResourceView>,
}

impl Picture {
    fn new(device: &ID3D11Device, [width, height]: [u32; 2]) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: RENDER_TARGET_FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture: Option<ID3D11Texture2D> = None;
        let (mut target, mut resource) = (None, None);
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("creating a backdrop blur's texture")?;
            device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            device.CreateShaderResourceView(&texture, None, Some(&mut resource))?;
        }
        Ok(Self { target, resource })
    }
}

/// The frame a blur reads and draws over.
pub(crate) struct Frame<'a> {
    pub(crate) target: &'a Option<ID3D11RenderTargetView>,
    pub(crate) resource: &'a Option<ID3D11ShaderResourceView>,
    pub(crate) depth_stencil: Option<&'a ID3D11DepthStencilView>,
    pub(crate) viewport: &'a D3D11_VIEWPORT,
    pub(crate) sampler: &'a Option<ID3D11SamplerState>,
}

pub(crate) struct BackdropBlurs {
    reduce: Shaders,
    blur: Shaders,
    composite: Shaders,
    uniforms: ID3D11Buffer,
    replaces: ID3D11BlendState,
    covers: ID3D11BlendState,
    no_depth: ID3D11DepthStencilState,
    /// Two pictures as large as any blur needed since the window last changed size.
    pictures: Option<([u32; 2], [Picture; 2])>,
}

impl BackdropBlurs {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        Ok(Self {
            reduce: Shaders::new(device, ShaderModule::BackdropReduce)?,
            blur: Shaders::new(device, ShaderModule::BackdropBlur)?,
            composite: Shaders::new(device, ShaderModule::BackdropComposite)?,
            uniforms: create_constant_buffer::<BackdropBlurUniforms>(device)?
                .context("creating the backdrop blurs' uniforms")?,
            replaces: blend_state(device, false)?,
            covers: blend_state(device, true)?,
            no_depth: no_depth_state(device)?,
            pictures: None,
        })
    }

    /// Lets go of the pictures, which the next blur makes as large as it needs.
    pub(crate) fn release_pictures(&mut self) {
        self.pictures = None;
    }

    fn pictures(&mut self, device: &ID3D11Device, size: [u32; 2]) -> Result<&[Picture; 2]> {
        let held = self.pictures.as_ref().map_or([0, 0], |(held, _)| *held);
        if held[0] < size[0] || held[1] < size[1] {
            let size = [held[0].max(size[0]), held[1].max(size[1])];
            self.pictures = Some((
                size,
                [Picture::new(device, size)?, Picture::new(device, size)?],
            ));
        }
        self.pictures
            .as_ref()
            .map(|(_, pictures)| pictures)
            .context("the backdrop blurs' pictures are missing")
    }

    /// Draws `blur` over the frame as it stands. The viewport is the last pass's afterwards.
    pub(crate) fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: Frame,
        blur: &BackdropBlur,
        display: &DisplayColors,
    ) -> Result<()> {
        let (width, height) = (frame.viewport.Width as u32, frame.viewport.Height as u32);
        let Some(mut plan) = blur.plan(width, height) else {
            return Ok(());
        };
        let tint = display.show(blur.tint.into());
        plan.uniforms.tint = [tint.r, tint.g, tint.b, tint.a];
        self.pictures(device, plan.reduced)?;
        let Some((_, [first, second])) = &self.pictures else {
            return Ok(());
        };
        let reduced = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: plan.reduced[0] as f32,
            Height: plan.reduced[1] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            context.VSSetConstantBuffers(2, Some(&[Some(self.uniforms.clone())]));
            context.PSSetConstantBuffers(2, Some(&[Some(self.uniforms.clone())]));
            context.PSSetSamplers(0, Some(std::slice::from_ref(frame.sampler)));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.OMSetDepthStencilState(&self.no_depth, 0);
        }
        let pass = |shaders: &Shaders,
                    uniforms: BackdropBlurUniforms,
                    from: &Option<ID3D11ShaderResourceView>,
                    into: &Option<ID3D11RenderTargetView>,
                    depth_stencil: Option<&ID3D11DepthStencilView>,
                    viewport: &D3D11_VIEWPORT,
                    blend: &ID3D11BlendState|
         -> Result<()> {
            update_buffer(context, &self.uniforms, std::slice::from_ref(&uniforms))?;
            unsafe {
                // What is read next was drawn into just now, and must stop being the target first.
                context.OMSetRenderTargets(Some(std::slice::from_ref(into)), depth_stencil);
                context.PSSetShaderResources(0, Some(std::slice::from_ref(from)));
                context.RSSetViewports(Some(std::slice::from_ref(viewport)));
                context.VSSetShader(&shaders.vertex, None);
                context.PSSetShader(&shaders.fragment, None);
                context.OMSetBlendState(blend, None, 0xFFFFFFFF);
                context.Draw(4, 0);
                context.PSSetShaderResources(0, Some(&[None]));
            }
            Ok(())
        };
        pass(
            &self.reduce,
            plan.uniforms,
            frame.resource,
            &first.target,
            None,
            &reduced,
            &self.replaces,
        )?;
        pass(
            &self.blur,
            plan.blurring(false),
            &first.resource,
            &second.target,
            None,
            &reduced,
            &self.replaces,
        )?;
        pass(
            &self.blur,
            plan.blurring(true),
            &second.resource,
            &first.target,
            None,
            &reduced,
            &self.replaces,
        )?;
        pass(
            &self.composite,
            plan.uniforms,
            &first.resource,
            frame.target,
            frame.depth_stencil,
            frame.viewport,
            &self.covers,
        )
    }
}

/// Covers what is there with a premultiplied color, or replaces it.
fn blend_state(device: &ID3D11Device, covers: bool) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    let target = &mut desc.RenderTarget[0];
    target.BlendEnable = covers.into();
    target.BlendOp = D3D11_BLEND_OP_ADD;
    target.BlendOpAlpha = D3D11_BLEND_OP_ADD;
    target.SrcBlend = D3D11_BLEND_ONE;
    target.SrcBlendAlpha = D3D11_BLEND_ONE;
    target.DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
    target.DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
    target.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    let mut state = None;
    unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
    state.context("creating a blend state")
}

/// Neither tests nor writes depth.
pub(crate) fn no_depth_state(device: &ID3D11Device) -> Result<ID3D11DepthStencilState> {
    let desc = D3D11_DEPTH_STENCIL_DESC {
        DepthEnable: false.into(),
        DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
        DepthFunc: D3D11_COMPARISON_ALWAYS,
        StencilEnable: false.into(),
        ..Default::default()
    };
    let mut state = None;
    unsafe { device.CreateDepthStencilState(&desc, Some(&mut state))? };
    state.context("creating a depth stencil state")
}
