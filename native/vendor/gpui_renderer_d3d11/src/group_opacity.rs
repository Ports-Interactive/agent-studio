//! Draws groups that fade as one picture ([`GroupOpacity`]): the frame is copied where a group
//! begins, and blended back over the group where it ends.

use anyhow::{Context, Result};
use gpui::GroupOpacity;
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::{
        D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_BLEND_FACTOR, D3D11_BLEND_DESC,
        D3D11_BLEND_INV_BLEND_FACTOR, D3D11_BLEND_OP_ADD, D3D11_BOX, D3D11_COLOR_WRITE_ENABLE_ALL,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11BlendState, ID3D11Buffer,
        ID3D11DepthStencilState, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
        ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    },
    Dxgi::Common::DXGI_SAMPLE_DESC,
};

use crate::backdrop_blur::no_depth_state;
use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_fragment_shader, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};

/// A copy of the frame, of which only the areas of the groups being drawn are kept up to date.
struct KeptFrame {
    texture: ID3D11Texture2D,
    resource: Option<ID3D11ShaderResourceView>,
}

impl KeptFrame {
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
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let (mut texture, mut resource) = (None, None);
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("creating a kept frame")?;
            device.CreateShaderResourceView(&texture, None, Some(&mut resource))?;
            Ok(Self { texture, resource })
        }
    }
}

pub(crate) struct GroupOpacities {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    uniforms: ID3D11Buffer,
    blend: ID3D11BlendState,
    no_depth: ID3D11DepthStencilState,
    /// A frame for each slot a scene has used since the window last changed size.
    kept: Vec<KeptFrame>,
}

impl GroupOpacities {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        let module = ShaderModule::GroupOpacity;
        Ok(Self {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
            uniforms: create_constant_buffer::<[f32; 4]>(device)?
                .context("creating the group opacities' uniforms")?,
            blend: blend_state(device)?,
            no_depth: no_depth_state(device)?,
            kept: Vec::new(),
        })
    }

    /// Lets go of the kept frames, which the next groups make as large as the window then is.
    pub(crate) fn release_frames(&mut self) {
        self.kept.clear();
    }

    /// Keeps the frame where the group begins, or blends it back where the group ends.
    pub(crate) fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: &ID3D11Texture2D,
        target: &Option<ID3D11RenderTargetView>,
        size: [u32; 2],
        edge: &GroupOpacity,
    ) -> Result<()> {
        let Some([left, top, right, bottom]) = edge.area(size[0], size[1]) else {
            return Ok(());
        };
        let Some(opacity) = edge.opacity else {
            while self.kept.len() <= edge.slot {
                self.kept.push(KeptFrame::new(device, size)?);
            }
            let area = D3D11_BOX {
                left,
                top,
                front: 0,
                right,
                bottom,
                back: 1,
            };
            let kept = &self.kept[edge.slot].texture;
            unsafe { context.CopySubresourceRegion(kept, 0, left, top, 0, frame, 0, Some(&area)) };
            return Ok(());
        };
        let kept = self
            .kept
            .get(edge.slot)
            .context("a group ended before it began")?;
        let [x, y] = [left as f32, top as f32];
        let uniforms = [x, y, right as f32 - x, bottom as f32 - y];
        update_buffer(context, &self.uniforms, &[uniforms])?;
        let uniforms = Some(self.uniforms.clone());
        unsafe {
            context.OMSetRenderTargets(Some(std::slice::from_ref(target)), None);
            context.OMSetDepthStencilState(&self.no_depth, 0);
            context.OMSetBlendState(&self.blend, Some(&[1.0 - opacity; 4]), 0xffff_ffff);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(&self.fragment, None);
            context.VSSetConstantBuffers(2, Some(std::slice::from_ref(&uniforms)));
            context.PSSetShaderResources(0, Some(std::slice::from_ref(&kept.resource)));
            context.Draw(4, 0);
            // The next group copies into what this one read.
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

/// Mixes what is drawn with the frame by the blend factor, opacity included: a frame can be clear
/// where a native view shows through it.
fn blend_state(device: &ID3D11Device) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    let target = &mut desc.RenderTarget[0];
    target.BlendEnable = true.into();
    target.BlendOp = D3D11_BLEND_OP_ADD;
    target.BlendOpAlpha = D3D11_BLEND_OP_ADD;
    target.SrcBlend = D3D11_BLEND_BLEND_FACTOR;
    target.DestBlend = D3D11_BLEND_INV_BLEND_FACTOR;
    target.SrcBlendAlpha = D3D11_BLEND_BLEND_FACTOR;
    target.DestBlendAlpha = D3D11_BLEND_INV_BLEND_FACTOR;
    target.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    let mut state = None;
    unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
    state.context("creating the group opacities' blend state")
}
