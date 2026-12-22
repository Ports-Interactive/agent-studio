//! Shows native views beneath the frame: each draws into a DirectComposition visual of its own,
//! under the swap chain's, and the frame is cleared where the view shows at the view's turn in the
//! drawing order, so that whatever is drawn later covers it. The visuals are moved and clipped as
//! the frame that placed them is presented.

use std::collections::HashMap;

use anyhow::{Context, Result};
use gpui::{Bounds, NativeViewId, PaintNativeView, Rgba, ScaledPixels, Scene};
use windows::Win32::{
    Foundation::POINT,
    Graphics::{
        Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        Direct3D11::{
            D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_OP_ADD, D3D11_BLEND_ZERO,
            D3D11_COLOR_WRITE_ENABLE_ALL, ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState,
            ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView,
            ID3D11Texture2D, ID3D11VertexShader,
        },
        DirectComposition::{
            IDCompositionDevice, IDCompositionRectangleClip, IDCompositionScaleTransform,
            IDCompositionSurface, IDCompositionVisual,
        },
        Dxgi::Common::DXGI_ALPHA_MODE_PREMULTIPLIED,
    },
};

use crate::backdrop_blur::no_depth_state;
use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_fragment_shader, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};
use crate::display_colors::DisplayColors;

/// Where a view shows, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeViewPlace {
    /// The view's top left corner, from the window's.
    pub origin: [f32; 2],
    /// The view's size, before clipping.
    pub size: [f32; 2],
    /// What shows of it, from its own top left: left, top, right, bottom.
    clip: [f32; 4],
    /// The rounding of the corners that show: top left, top right, bottom right, bottom left.
    radii: [f32; 4],
}

impl NativeViewPlace {
    /// Where `view` shows, unless its clip leaves nothing of it.
    fn new(view: &PaintNativeView) -> Option<Self> {
        let shown = view.bounds.intersect(&view.content_mask.bounds);
        if shown.is_empty() {
            return None;
        }
        let Bounds { origin, size } = view.bounds;
        let (width, height) = (size.width.0, size.height.0);
        let left = shown.origin.x.0 - origin.x.0;
        let top = shown.origin.y.0 - origin.y.0;
        let (right, bottom) = (left + shown.size.width.0, top + shown.size.height.0);
        // A corner is the view's own, and rounded, only where the clip leaves it.
        let within = 0.5;
        let (at_left, at_top) = (left <= within, top <= within);
        let (at_right, at_bottom) = (right >= width - within, bottom >= height - within);
        let radii = view.corner_radii;
        let rounded = |corner: bool, radius: ScaledPixels| if corner { radius.0 } else { 0.0 };
        Some(Self {
            origin: [origin.x.0.round(), origin.y.0.round()],
            size: [width, height],
            clip: [left, top, right, bottom],
            radii: [
                rounded(at_left && at_top, radii.top_left),
                rounded(at_right && at_top, radii.top_right),
                rounded(at_right && at_bottom, radii.bottom_right),
                rounded(at_left && at_bottom, radii.bottom_left),
            ],
        })
    }
}

struct View {
    visual: IDCompositionVisual,
    clip: IDCompositionRectangleClip,
    /// Where it was last placed, or none while it is hidden.
    place: Option<NativeViewPlace>,
}

/// The visuals of a window's native views.
pub(crate) struct NativeVisuals {
    device: IDCompositionDevice,
    /// Holds every view's visual.
    container: IDCompositionVisual,
    /// Shows a color where a view has not caught up with the frame yet.
    backdrop: Backdrop,
    views: HashMap<NativeViewId, View>,
    /// The views the last scene showed, from back to front.
    stacking: Vec<NativeViewId>,
}

impl NativeVisuals {
    /// The visuals of a window that shows none yet, behind `frame` in `root`.
    pub(crate) fn new(
        device: &IDCompositionDevice,
        root: &IDCompositionVisual,
        frame: &IDCompositionVisual,
    ) -> Result<Self> {
        unsafe {
            let container = device.CreateVisual()?;
            let backdrop = Backdrop::new(device)?;
            root.AddVisual(&container, false, frame)?;
            root.AddVisual(&backdrop.visual, false, &container)?;
            Ok(Self {
                device: device.clone(),
                container,
                backdrop,
                views: HashMap::new(),
                stacking: Vec::new(),
            })
        }
    }

    pub(crate) fn contains(&self, id: NativeViewId) -> bool {
        self.views.contains_key(&id)
    }

    /// Makes the visual a view draws into, hidden until a frame shows the view.
    pub(crate) fn attach(&mut self, id: NativeViewId) -> Result<IDCompositionVisual> {
        unsafe {
            let visual = self.device.CreateVisual()?;
            let clip = self.device.CreateRectangleClip()?;
            clip_to(&clip, [0.0; 4], [0.0; 4])?;
            visual.SetClip(&clip)?;
            add_in_front(&self.container, &visual)?;
            self.device.Commit()?;
            self.views.insert(
                id,
                View {
                    visual: visual.clone(),
                    clip,
                    place: None,
                },
            );
            Ok(visual)
        }
    }

    pub(crate) fn detach(&mut self, id: NativeViewId) -> Result<()> {
        self.stacking.retain(|shown| *shown != id);
        if let Some(view) = self.views.remove(&id) {
            unsafe {
                self.container.RemoveVisual(&view.visual)?;
                self.device.Commit()?;
            }
        }
        Ok(())
    }

    /// Shows what a view changed of its own visual.
    pub(crate) fn commit(&self) -> Result<()> {
        unsafe { self.device.Commit()? };
        Ok(())
    }

    /// Where the last frame showed a view.
    pub(crate) fn place(&self, id: NativeViewId) -> Option<NativeViewPlace> {
        self.views.get(&id)?.place
    }

    /// Shows the views where `scene` painted them, and hides the others.
    pub(crate) fn follow(
        &mut self,
        scene: &Scene,
        context: &ID3D11DeviceContext,
        device: &ID3D11Device,
        frame: [f32; 2],
        display: &DisplayColors,
    ) -> Result<()> {
        if self.views.is_empty() {
            return Ok(());
        }
        let mut changed = false;
        for (id, view) in &mut self.views {
            let place = scene
                .native_views
                .iter()
                .find(|painted| painted.id == *id)
                .and_then(NativeViewPlace::new);
            if place == view.place {
                continue;
            }
            changed = true;
            view.place = place;
            unsafe {
                match place {
                    Some(place) => {
                        view.visual.SetOffsetX2(place.origin[0])?;
                        view.visual.SetOffsetY2(place.origin[1])?;
                        clip_to(&view.clip, place.clip, place.radii)?;
                    }
                    None => clip_to(&view.clip, [0.0; 4], [0.0; 4])?,
                }
            }
        }
        changed |= self.restack(scene)?;
        // One color for them all: the one painted last says which, as on macOS.
        let background = scene
            .native_views
            .iter()
            .rev()
            .find(|view| self.views.contains_key(&view.id))
            .map(|view| display.show(view.background.into()));
        changed |= self.backdrop.show(background, context, device, frame)?;
        if changed {
            unsafe { self.device.Commit()? };
        }
        Ok(())
    }

    /// Puts the views in the order the scene draws them in, the later in front.
    fn restack(&mut self, scene: &Scene) -> Result<bool> {
        let stacking: Vec<_> = scene
            .native_views
            .iter()
            .map(|view| view.id)
            .filter(|id| self.views.contains_key(id))
            .collect();
        if stacking == self.stacking || stacking.len() < 2 {
            self.stacking = stacking;
            return Ok(false);
        }
        for id in &stacking {
            let visual = &self.views[id].visual;
            unsafe { self.container.RemoveVisual(visual)? };
            add_in_front(&self.container, visual)?;
        }
        self.stacking = stacking;
        Ok(true)
    }
}

/// Puts `visual` in front of all the others in `container`: behind none of them, as
/// DirectComposition has it.
fn add_in_front(container: &IDCompositionVisual, visual: &IDCompositionVisual) -> Result<()> {
    unsafe { container.AddVisual(visual, false, None::<&IDCompositionVisual>)? };
    Ok(())
}

/// Clips to left, top, right and bottom, rounded at the corners.
fn clip_to(clip: &IDCompositionRectangleClip, edges: [f32; 4], radii: [f32; 4]) -> Result<()> {
    let [left, top, right, bottom] = edges;
    let [top_left, top_right, bottom_right, bottom_left] = radii;
    unsafe {
        clip.SetLeft2(left)?;
        clip.SetTop2(top)?;
        clip.SetRight2(right)?;
        clip.SetBottom2(bottom)?;
        clip.SetTopLeftRadiusX2(top_left)?;
        clip.SetTopLeftRadiusY2(top_left)?;
        clip.SetTopRightRadiusX2(top_right)?;
        clip.SetTopRightRadiusY2(top_right)?;
        clip.SetBottomRightRadiusX2(bottom_right)?;
        clip.SetBottomRightRadiusY2(bottom_right)?;
        clip.SetBottomLeftRadiusX2(bottom_left)?;
        clip.SetBottomLeftRadiusY2(bottom_left)?;
    }
    Ok(())
}

/// One pixel of a color, stretched over the window beneath the native views. The compositor moves
/// a view by itself, so for a frame or two the frame can be clear where the view is not yet, and
/// what lies behind the window would show through.
struct Backdrop {
    visual: IDCompositionVisual,
    surface: IDCompositionSurface,
    scale: IDCompositionScaleTransform,
    shown: Option<([u8; 4], [f32; 2])>,
}

impl Backdrop {
    fn new(device: &IDCompositionDevice) -> Result<Self> {
        unsafe {
            let visual = device.CreateVisual()?;
            let scale = device.CreateScaleTransform()?;
            visual.SetTransform(&scale)?;
            Ok(Self {
                visual,
                surface: device.CreateSurface(
                    1,
                    1,
                    RENDER_TARGET_FORMAT,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )?,
                scale,
                shown: None,
            })
        }
    }

    /// Shows `color` over the whole frame, or nothing for none or a clear one.
    fn show(
        &mut self,
        color: Option<Rgba>,
        context: &ID3D11DeviceContext,
        device: &ID3D11Device,
        frame: [f32; 2],
    ) -> Result<bool> {
        let shown = color.filter(|color| color.a > 0.0).map(|color| {
            (
                [color.r, color.g, color.b, color.a].map(|v| (v * 255.0).round() as u8),
                frame,
            )
        });
        if shown == self.shown {
            return Ok(false);
        }
        unsafe {
            match shown {
                Some((_, [width, height])) => {
                    let color = color.unwrap_or_default();
                    let mut offset = POINT::default();
                    let texture: ID3D11Texture2D = self.surface.BeginDraw(None, &mut offset)?;
                    let drawn = (|| -> Result<()> {
                        let mut target: Option<ID3D11RenderTargetView> = None;
                        device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
                        let target = target.context("creating the backdrop's target")?;
                        // The surface may be part of a larger texture, but only its own pixel shows.
                        context.ClearRenderTargetView(
                            &target,
                            &[
                                color.r * color.a,
                                color.g * color.a,
                                color.b * color.a,
                                color.a,
                            ],
                        );
                        Ok(())
                    })();
                    self.surface.EndDraw()?;
                    drawn?;
                    self.visual.SetContent(&self.surface)?;
                    self.scale.SetScaleX2(width)?;
                    self.scale.SetScaleY2(height)?;
                }
                None => self.visual.SetContent(None::<&windows::core::IUnknown>)?,
            }
        }
        self.shown = shown;
        Ok(true)
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
struct NativeViewUniforms {
    area: [f32; 4],
    shape: [f32; 4],
    radii: [f32; 4],
}

/// Clears the frame where native views show.
pub(crate) struct NativeViewEraser {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    uniforms: ID3D11Buffer,
    takes_away: ID3D11BlendState,
    no_depth: ID3D11DepthStencilState,
}

impl NativeViewEraser {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        let module = ShaderModule::NativeViewErase;
        Ok(Self {
            vertex: create_vertex_shader(device, shader_bytes(module, ShaderStage::Vertex)?)?,
            fragment: create_fragment_shader(device, shader_bytes(module, ShaderStage::Fragment)?)?,
            uniforms: create_constant_buffer::<NativeViewUniforms>(device)?
                .context("creating the native views' uniforms")?,
            takes_away: takes_away(device)?,
            no_depth: no_depth_state(device)?,
        })
    }

    /// Clears the frame, which is the target already, where `view` shows.
    pub(crate) fn erase(
        &self,
        context: &ID3D11DeviceContext,
        view: &PaintNativeView,
    ) -> Result<()> {
        let area = view.bounds.intersect(&view.content_mask.bounds);
        if area.is_empty() {
            return Ok(());
        }
        let rectangle = |bounds: Bounds<ScaledPixels>| {
            [
                bounds.origin.x.0,
                bounds.origin.y.0,
                bounds.size.width.0,
                bounds.size.height.0,
            ]
        };
        let uniforms = NativeViewUniforms {
            area: rectangle(area),
            shape: rectangle(view.bounds),
            radii: [
                view.corner_radii.top_left.0,
                view.corner_radii.top_right.0,
                view.corner_radii.bottom_right.0,
                view.corner_radii.bottom_left.0,
            ],
        };
        update_buffer(context, &self.uniforms, std::slice::from_ref(&uniforms))?;
        unsafe {
            context.VSSetConstantBuffers(2, Some(&[Some(self.uniforms.clone())]));
            context.PSSetConstantBuffers(2, Some(&[Some(self.uniforms.clone())]));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(&self.fragment, None);
            context.OMSetBlendState(&self.takes_away, None, 0xFFFFFFFF);
            context.OMSetDepthStencilState(&self.no_depth, 0);
            context.Draw(4, 0);
        }
        Ok(())
    }
}

/// Leaves the frame times one minus the shader's alpha.
fn takes_away(device: &ID3D11Device) -> Result<ID3D11BlendState> {
    let mut desc = D3D11_BLEND_DESC::default();
    let target = &mut desc.RenderTarget[0];
    target.BlendEnable = true.into();
    target.BlendOp = D3D11_BLEND_OP_ADD;
    target.BlendOpAlpha = D3D11_BLEND_OP_ADD;
    target.SrcBlend = D3D11_BLEND_ZERO;
    target.SrcBlendAlpha = D3D11_BLEND_ZERO;
    target.DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
    target.DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
    target.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
    let mut state = None;
    unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
    state.context("creating a blend state")
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ContentMask, Corners, HitboxId, Hsla, point, size};

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(x.into(), y.into()),
            size: size(width.into(), height.into()),
        }
    }

    #[test]
    fn a_view_keeps_the_corners_its_clip_leaves_it() {
        let view = |clip: Bounds<ScaledPixels>| {
            NativeViewPlace::new(&PaintNativeView {
                order: 0,
                id: NativeViewId::for_test(1),
                hitbox_id: HitboxId::placeholder(),
                bounds: area(20., 40., 300., 200.),
                content_mask: ContentMask { bounds: clip },
                background: Hsla::default(),
                corner_radii: Corners::all(ScaledPixels::from(12.)),
            })
        };
        let whole = view(area(0., 0., 1000., 1000.)).unwrap();
        assert_eq!(whole.origin, [20., 40.]);
        assert_eq!(whole.clip, [0., 0., 300., 200.]);
        assert_eq!(whole.radii, [12.; 4]);
        // Scrolled under the top of what holds it, its upper corners are cut off square.
        let scrolled = view(area(0., 100., 1000., 1000.)).unwrap();
        assert_eq!(scrolled.origin, [20., 40.]);
        assert_eq!(scrolled.clip, [0., 60., 300., 200.]);
        assert_eq!(scrolled.radii, [0., 0., 12., 12.]);
        assert_eq!(view(area(0., 500., 1000., 1000.)), None);
    }
}
