#[cfg(feature = "d3d11")]
pub(crate) use gpui_renderer_d3d11::{
    D3D11Renderer as GraphicsRenderer, D3D11Session as GraphicsSession, NativeViewPlace,
};

#[cfg(not(feature = "d3d11"))]
pub(crate) use unavailable::{GraphicsRenderer, GraphicsSession, NativeViewPlace};

#[cfg(not(feature = "d3d11"))]
mod unavailable {
    use std::sync::Arc;

    use anyhow::Result;
    use gpui::{
        DevicePixels, GpuSpecs, NativeViewId, PlatformAtlas, Scene, ShownFrames, Size,
        WindowBackgroundAppearance,
    };
    use windows::Win32::{Foundation::HWND, Graphics::DirectComposition::IDCompositionVisual};

    #[derive(Clone, Copy)]
    pub(crate) enum GraphicsSession {}

    impl GraphicsSession {
        pub(crate) fn new(_disable_direct_composition: bool) -> Result<Self> {
            anyhow::bail!(crate::graphics::WINDOWING_REQUIRES_D3D11)
        }

        pub(crate) fn device_monitor(
            &self,
            _on_recovered: impl Fn(&Self) + Send + 'static,
        ) -> fn() -> Result<()> {
            match *self {}
        }

        pub(crate) fn uses_direct_composition(&self) -> bool {
            match *self {}
        }

        pub(crate) fn create_renderer(
            &self,
            _hwnd: HWND,
            _font_params: &crate::direct_write::FontRenderingParams,
        ) -> Result<GraphicsRenderer> {
            match *self {}
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    pub(crate) struct NativeViewPlace {
        pub origin: [f32; 2],
        pub size: [f32; 2],
    }

    pub(crate) enum GraphicsRenderer {}

    impl GraphicsRenderer {
        pub(crate) fn resize(&mut self, _size: Size<DevicePixels>) {
            match *self {}
        }

        pub(crate) fn mark_drawable(&mut self) {
            match *self {}
        }

        pub(crate) fn draw(
            &mut self,
            _scene: &Scene,
            _background_appearance: WindowBackgroundAppearance,
        ) -> Result<()> {
            match *self {}
        }

        pub(crate) fn present_waiting(&mut self) -> Result<bool> {
            match *self {}
        }

        pub(crate) fn takes_part(&self) -> bool {
            match *self {}
        }

        pub(crate) fn draw_again(
            &mut self,
            _scene: &Scene,
            _part: Option<&MovingPart>,
            _background_appearance: WindowBackgroundAppearance,
        ) -> Result<()> {
            match *self {}
        }

        #[cfg(feature = "test-support")]
        pub(crate) fn render_part_to_image(
            &mut self,
            _part: &MovingPart,
            _background_appearance: WindowBackgroundAppearance,
        ) -> Result<image::RgbaImage> {
            match *self {}
        }

        #[cfg(feature = "test-support")]
        pub(crate) fn render_to_image(
            &mut self,
            _scene: &Scene,
            _background_appearance: WindowBackgroundAppearance,
        ) -> Result<image::RgbaImage> {
            match *self {}
        }

        pub(crate) fn attach_native_view(
            &mut self,
            _id: NativeViewId,
        ) -> Result<IDCompositionVisual> {
            match *self {}
        }

        pub(crate) fn detach_native_view(&mut self, _id: NativeViewId) -> Result<()> {
            match *self {}
        }

        pub(crate) fn native_view_place(&self, _id: NativeViewId) -> Option<NativeViewPlace> {
            match *self {}
        }

        pub(crate) fn commit_native_views(&self) -> Result<()> {
            match *self {}
        }

        pub(crate) fn set_display_colors(&mut self, _to_display: Option<[[f32; 3]; 3]>) -> bool {
            match *self {}
        }

        pub(crate) fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
            match *self {}
        }

        pub(crate) fn gpu_specs(&self) -> Result<GpuSpecs> {
            match *self {}
        }

        pub(crate) fn shown_frames(&self) -> Option<ShownFrames> {
            match *self {}
        }

        pub(crate) fn show_each_frame(&mut self, _each: bool) {
            match *self {}
        }
    }
}
pub(crate) const WINDOWING_REQUIRES_D3D11: &str = "Windows windowing requires the `d3d11` feature";
