//! Match GPUI's rounded lower corners on the WebView2 clipping window.
//! Coordinates are in physical pixels and relative to that window alone.
use super::{ENDED, Holder};
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HRGN, RGN_OR, SetWindowRgn,
};

struct Region(HRGN);
impl Region {
    fn new(handle: HRGN) -> Result<Self, String> {
        if handle.is_null() {
            Err(ENDED.into())
        } else {
            Ok(Self(handle))
        }
    }
}
impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: only newly allocated, non-transferred regions are dropped.
        unsafe {
            DeleteObject(self.0);
        }
    }
}

#[derive(Default)]
pub(super) struct Outline(Option<(i32, i32, i32)>);

impl Outline {
    pub(super) fn apply(
        &mut self,
        holder: &Holder,
        width: i32,
        height: i32,
        radius: i32,
    ) -> Result<(), String> {
        let r = radius.min(width / 2).min(height / 2);
        let shape = (r > 0).then_some((width, height, r));
        if shape == self.0 {
            return Ok(());
        }
        // SAFETY: the holder was created on this STA and lives for the call.
        // SetWindowRgn takes the region only on success. Windows disposes the
        // old one on replacement, explicit removal or window destruction.
        unsafe {
            if shape.is_some() {
                // GDI omits the lower and right endpoints of a rounded
                // region. Union a rectangular top strip to preserve the
                // straight edge below the toolbar.
                let bottom = Region::new(CreateRoundRectRgn(
                    0,
                    0,
                    width.saturating_add(1),
                    height.saturating_add(1),
                    r * 2,
                    r * 2,
                ))?;
                let strip = Region::new(CreateRectRgn(0, 0, width, r))?;
                if CombineRgn(bottom.0, bottom.0, strip.0, RGN_OR) == 0
                    || SetWindowRgn(holder.0, bottom.0, 1) == 0
                {
                    return Err(ENDED.into());
                }
                std::mem::forget(bottom);
            } else if SetWindowRgn(holder.0, std::ptr::null_mut(), 1) == 0 {
                return Err(ENDED.into());
            }
        }
        self.0 = shape;
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn verify(holder: &Holder, rounded: bool) {
    use windows_sys::Win32::Graphics::Gdi::{GetWindowRgn, PtInRegion};
    use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::GetClientRect};
    // SAFETY: read a copy of our own synthetic window's mask. The scratch
    // destination remains caller-owned, even on an unmasked window.
    unsafe {
        let copy = Region::new(CreateRectRgn(0, 0, 1, 1)).unwrap();
        let kind = GetWindowRgn(holder.0, copy.0);
        if !rounded {
            assert_eq!(kind, 0, "Docking clears the modal region");
            return;
        }
        assert!(kind > 1);
        let mut rect = RECT::default();
        assert_ne!(GetClientRect(holder.0, &mut rect), 0);
        let (x, y) = (rect.right - 1, rect.bottom - 1);
        for (left, top) in [(0, 0), (x, 0), (x / 2, y), (0, y / 2), (x, y / 2)] {
            assert_ne!(PtInRegion(copy.0, left, top), 0, "Visible ({left}, {top})");
        }
        for left in [0, x] {
            assert_eq!(PtInRegion(copy.0, left, y), 0, "Clipped ({left}, {y})");
        }
        assert_eq!(PtInRegion(copy.0, x + 1, y / 2), 0);
        assert_eq!(PtInRegion(copy.0, x / 2, y + 1), 0);
    }
}
