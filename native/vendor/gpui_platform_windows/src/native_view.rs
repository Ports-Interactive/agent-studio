//! Native views in a GPUI window on Windows: whatever draws into a DirectComposition visual, such
//! as a WebView2 hosted without a window of its own. GPUI's renderer shows the visual beneath the
//! window's content (`gpui_renderer_d3d11`'s `native_views.rs`); this gives the view what Windows
//! gives the window: the pointer where the view shows, the cursor it asks for, and the keyboard
//! while it is focused.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use ::windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, WPARAM},
    Graphics::{DirectComposition::IDCompositionVisual, Gdi::ScreenToClient},
    System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON, MK_XBUTTON1, MK_XBUTTON2},
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{GetFocus, SetFocus},
        WindowsAndMessaging::{
            GetCursorPos, HCURSOR, PostMessageW, SetCursor, WM_LBUTTONDOWN, WM_LBUTTONUP,
            WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
            WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
        },
    },
};
use anyhow::Result;
use gpui::{KeyDownEvent, NativeViewId, Pixels, PlatformInput, Point};
use gpui_util::ResultExt;

use crate::{
    HiLoWord, WindowsWindowInner, WindowsWindowState, graphics::NativeViewPlace, handle_key_event,
    logical_point,
};

/// Something a Windows application shows inside a GPUI window, as a [`gpui::NativeView`]: hand
/// [`gpui::NativeView::new`] the address of an `Rc<dyn WindowsNativeView>`, which GPUI clones and
/// keeps until the view is detached.
///
/// GPUI calls these on the window's thread, some of them while it draws, so none may call back
/// into GPUI before it returns.
pub trait WindowsNativeView {
    /// The view was attached to a window, which `host` reaches.
    fn attached(&self, host: WindowsNativeViewHost) {
        let _ = host;
    }

    /// Draw into `visual` from now on, or nowhere for none. The view gets a visual as it is
    /// attached, and another, of the new device, after the graphics device was lost.
    fn set_visual(&self, visual: Option<&IDCompositionVisual>);

    /// The view now shows at `origin`, from the window's top left corner, in `size`, both in
    /// device pixels, or shows nowhere. What of it shows is clipped by GPUI.
    fn placed(&self, place: Option<WindowsNativeViewPlace>);

    /// A mouse message for the view. Answers whether the view takes it, which matters for the
    /// wheel: one the view leaves scrolls what holds the view.
    fn mouse(&self, event: WindowsNativeViewMouse) -> bool;

    /// Keyboard input moves to the view.
    fn focus(&self);

    /// The cursor to show over the view, or none to hide it.
    fn cursor(&self) -> Option<HCURSOR>;
}

/// Where a native view shows in its window, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowsNativeViewPlace {
    /// Its top left corner, from the window's.
    pub origin: (i32, i32),
    /// Its size, before clipping.
    pub size: (i32, i32),
}

impl From<NativeViewPlace> for WindowsNativeViewPlace {
    fn from(place: NativeViewPlace) -> Self {
        let whole = |[a, b]: [f32; 2]| (a.round() as i32, b.round() as i32);
        Self {
            origin: whole(place.origin),
            size: whole(place.size),
        }
    }
}

/// A mouse message for a native view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowsNativeViewMouse {
    /// `WM_MOUSEMOVE`, `WM_LBUTTONDOWN`, `WM_MOUSEWHEEL` and so on, or `WM_MOUSELEAVE`.
    pub message: u32,
    /// The keys and buttons held, as `MK_` flags.
    pub keys: u32,
    /// How far the wheel turned, or which X button it is.
    pub data: i32,
    /// Where, in device pixels from the view's top left corner.
    pub position: (i32, i32),
}

/// What a native view tells its window.
#[derive(Clone)]
pub struct WindowsNativeViewHost {
    id: NativeViewId,
    window: Weak<WindowsWindowInner>,
}

impl WindowsNativeViewHost {
    /// Offers GPUI a key pressed while the view has keyboard input, before the view uses it, as
    /// `WM_KEYDOWN` or `WM_SYSKEYDOWN` tells it. Answers whether GPUI took it, for a binding the
    /// view reserves ([`gpui::NativeView::reserve_action`]) or one that is under way.
    pub fn key_down(&self, virtual_key: u32, lparam: isize) -> bool {
        let Some(window) = self.window.upgrade() else {
            return false;
        };
        let mut pressed = None;
        handle_key_event(
            WPARAM(virtual_key as usize),
            LPARAM(lparam),
            &window.state,
            |keystroke, prefer_character_input| {
                let event = KeyDownEvent {
                    keystroke,
                    is_held: lparam & (0x1 << 30) > 0,
                    prefer_character_input,
                };
                pressed = Some(event.clone());
                PlatformInput::KeyDown(event)
            },
        );
        let views = &window.state.native_views;
        let (Some(event), Some(mut callback)) = (pressed, views.key_down_before.take()) else {
            return false;
        };
        let taken = callback(event);
        views.key_down_before.set(Some(callback));
        taken
    }

    /// The view changed its visual, as by drawing into it for the first time, which shows from now
    /// on. What it draws into the visual's content shows by itself.
    pub fn visual_changed(&self) {
        if let Some(window) = self.window.upgrade() {
            let renderer = window.state.renderer.borrow();
            renderer.commit_native_views().log_err();
        }
    }

    /// The view asks for another cursor ([`WindowsNativeView::cursor`]).
    pub fn cursor_changed(&self) {
        if let Some(window) = self.window.upgrade()
            && window.state.native_views.under_pointer.get() == Some(self.id)
        {
            window.show_native_view_cursor();
        }
    }

    /// The view took keyboard input by itself, which GPUI's focus then follows.
    pub fn focused(&self) {
        if let Some(window) = self.window.upgrade() {
            window.state.native_views.focused.set(Some(self.id));
            window.tell_native_view_focused(self.id);
        }
    }
}

type HitTest = Box<dyn FnMut(Point<Pixels>) -> Option<NativeViewId>>;

/// Who has the pointer while a button is held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Held {
    #[default]
    Nobody,
    /// It was pressed on the window's own content, or GPUI kept the press.
    Window,
    View(NativeViewId),
}

struct Attached {
    id: NativeViewId,
    view: Rc<dyn WindowsNativeView>,
    place: Option<NativeViewPlace>,
}

/// A window's native views.
#[derive(Default)]
pub(crate) struct NativeViews {
    views: RefCell<Vec<Attached>>,
    under_pointer: Cell<Option<NativeViewId>>,
    /// Something else may lie under the pointer, which has not moved since.
    moved_under_pointer: Cell<bool>,
    held: Cell<Held>,
    /// The view that has keyboard input, or gets it back with the window's activation.
    focused: Cell<Option<NativeViewId>>,
    pub(crate) hit_test: Cell<Option<HitTest>>,
    pub(crate) view_focused: Cell<Option<Box<dyn FnMut(NativeViewId)>>>,
    pub(crate) key_down_before: Cell<Option<Box<dyn FnMut(KeyDownEvent) -> bool>>>,
}

impl NativeViews {
    fn get(&self, id: NativeViewId) -> Option<Rc<dyn WindowsNativeView>> {
        let views = self.views.borrow();
        let attached = views.iter().find(|attached| attached.id == id)?;
        Some(attached.view.clone())
    }

    /// Whether the pointer is over a native view, whose cursor then shows.
    pub(crate) fn has_pointer(&self) -> bool {
        self.under_pointer.get().is_some()
    }
}

/// A mouse message on its way to the native view under the pointer.
pub(crate) struct NativeViewEvent {
    id: NativeViewId,
    view: Rc<dyn WindowsNativeView>,
    event: WindowsNativeViewMouse,
}

const BUTTONS: u32 = MK_LBUTTON.0 | MK_RBUTTON.0 | MK_MBUTTON.0 | MK_XBUTTON1.0 | MK_XBUTTON2.0;

fn is_press(message: u32) -> bool {
    matches!(
        message,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    )
}

fn is_release(message: u32) -> bool {
    matches!(
        message,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP
    )
}

fn is_wheel(message: u32) -> bool {
    matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL)
}

impl WindowsWindowInner {
    pub(crate) fn attach_native_view(
        self: &Rc<Self>,
        id: NativeViewId,
        view: Rc<dyn WindowsNativeView>,
    ) -> Result<Box<dyn Any>> {
        let visual = self.state.renderer.borrow_mut().attach_native_view(id)?;
        view.attached(WindowsNativeViewHost {
            id,
            window: Rc::downgrade(self),
        });
        view.set_visual(Some(&visual));
        self.state.native_views.views.borrow_mut().push(Attached {
            id,
            view,
            place: None,
        });
        Ok(Box::new(Attachment {
            id,
            window: Rc::downgrade(self),
        }))
    }

    /// Gives every view a visual of the graphics device that replaced a lost one.
    pub(crate) fn attach_native_views_again(&self) {
        let views: Vec<_> = {
            let mut views = self.state.native_views.views.borrow_mut();
            views
                .iter_mut()
                .map(|attached| {
                    attached.place = None;
                    (attached.id, attached.view.clone())
                })
                .collect()
        };
        for (id, view) in views {
            let visual = self.state.renderer.borrow_mut().attach_native_view(id);
            view.set_visual(visual.log_err().as_ref());
        }
    }

    /// Tells the views the last frame moved where they are now.
    pub(crate) fn tell_native_views_placed(&self) {
        let moved: Vec<_> = {
            let mut views = self.state.native_views.views.borrow_mut();
            let renderer = self.state.renderer.borrow();
            views
                .iter_mut()
                .filter_map(|attached| {
                    let place = renderer.native_view_place(attached.id);
                    (place != attached.place).then(|| {
                        attached.place = place;
                        (attached.view.clone(), place)
                    })
                })
                .collect()
        };
        if moved.is_empty() {
            return;
        }
        for (view, place) in moved {
            view.placed(place.map(Into::into));
        }
        self.state.native_views.moved_under_pointer.set(true);
    }

    /// What lies under a pointer that stays still may be another view now, or another part of one: it
    /// is told as if the pointer had moved, which GPUI's own content passes over. Once all rests, as
    /// browsers do it: where the pointer is the system's window manager is asked for, which a frame
    /// of what moves would wait for.
    pub(crate) fn tell_native_view_at_pointer(&self) {
        let waits = &self.state.native_views.moved_under_pointer;
        if !waits.get() || self.state.draw_coordinator.moved.get() {
            return;
        }
        waits.set(false);
        if self.state.hovered.get() {
            let mut at = POINT::default();
            unsafe {
                if GetCursorPos(&mut at).is_ok() && ScreenToClient(self.hwnd, &mut at).as_bool() {
                    let place = ((at.y as u32 & 0xffff) << 16) | (at.x as u32 & 0xffff);
                    let keys = self.state.native_view_buttons.get();
                    PostMessageW(
                        Some(self.hwnd),
                        WM_MOUSEMOVE,
                        WPARAM(keys as usize),
                        LPARAM(place as isize),
                    )
                    .log_err();
                }
            }
        }
    }

    /// The native view a mouse message is for, as GPUI's last frame has it. A view the pointer
    /// left is told so.
    pub(crate) fn native_view_event(
        &self,
        handle: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<NativeViewEvent> {
        let views = &self.state.native_views;
        let is_mouse = message == WM_MOUSEMOVE
            || message == WM_MOUSELEAVE
            || is_press(message)
            || is_release(message)
            || is_wheel(message);
        if !is_mouse || views.views.borrow().is_empty() {
            return None;
        }
        if message == WM_MOUSELEAVE {
            self.set_native_view_under_pointer(None);
            return None;
        }
        let mut at = POINT {
            x: lparam.signed_loword() as i32,
            y: lparam.signed_hiword() as i32,
        };
        if is_wheel(message) {
            // The wheel alone names its place on the screen.
            unsafe { ScreenToClient(handle, &mut at).ok().log_err() };
        }
        let keys = wparam.loword() as u32;
        self.state.native_view_buttons.set(keys & BUTTONS);
        let target = match views.held.get() {
            Held::View(id) => Some(id),
            Held::Window => None,
            Held::Nobody => self.hit_test_native_view(at),
        };
        self.set_native_view_under_pointer(target);
        let Some(id) = target else {
            if is_press(message) {
                views.held.set(Held::Window);
                // The press takes keyboard input back from a view, whose handle GPUI may go on
                // focusing where nothing else takes the focus.
                if views.focused.take().is_some() {
                    self.take_keyboard_input();
                }
            } else if is_release(message) && keys & BUTTONS == 0 {
                views.held.set(Held::Nobody);
            }
            return None;
        };
        let view = views.get(id)?;
        let origin = self.state.renderer.borrow().native_view_place(id)?.origin;
        Some(NativeViewEvent {
            id,
            view,
            event: WindowsNativeViewMouse {
                message,
                keys,
                data: match message {
                    WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_XBUTTONDOWN | WM_XBUTTONUP => {
                        wparam.signed_hiword() as i32
                    }
                    _ => 0,
                },
                position: (
                    at.x - origin[0].round() as i32,
                    at.y - origin[1].round() as i32,
                ),
            },
        })
    }

    /// Hands the view a turn of the wheel, answering whether it took it.
    pub(crate) fn turn_wheel_over_native_view(&self, event: &NativeViewEvent) -> bool {
        is_wheel(event.event.message) && event.view.mouse(event.event)
    }

    /// Hands the view a move, press or release GPUI has been told of already, unless GPUI kept the
    /// press.
    pub(crate) fn tell_native_view(&self, event: NativeViewEvent, kept: bool) {
        let views = &self.state.native_views;
        let NativeViewEvent { id, view, event } = event;
        if is_wheel(event.message) {
            return;
        }
        if is_press(event.message) && views.held.get() == Held::Nobody {
            if kept {
                views.held.set(Held::Window);
                return;
            }
            views.held.set(Held::View(id));
        }
        view.mouse(event);
        if is_press(event.message) {
            // GPUI may have focused the view's handle already, and says so only when that changes.
            views.focused.set(Some(id));
            view.focus();
            self.tell_native_view_focused(id);
        } else if is_release(event.message) && event.keys & BUTTONS == 0 {
            views.held.set(Held::Nobody);
        }
    }

    fn hit_test_native_view(&self, at: POINT) -> Option<NativeViewId> {
        let position = logical_point(at.x as f32, at.y as f32, self.state.scale_factor.get());
        let views = &self.state.native_views;
        let mut hit_test = views.hit_test.take()?;
        let id = hit_test(position);
        views.hit_test.set(Some(hit_test));
        // A view the frame has not shown yet has no place to be told of.
        id.filter(|id| {
            self.state
                .renderer
                .borrow()
                .native_view_place(*id)
                .is_some()
        })
    }

    fn set_native_view_under_pointer(&self, id: Option<NativeViewId>) {
        let views = &self.state.native_views;
        let previous = views.under_pointer.replace(id);
        if previous == id {
            return;
        }
        if let Some(previous) = previous.and_then(|previous| views.get(previous)) {
            previous.mouse(WindowsNativeViewMouse {
                message: WM_MOUSELEAVE,
                keys: 0,
                data: 0,
                position: (0, 0),
            });
        }
        if id.is_some() {
            self.show_native_view_cursor();
        } else {
            unsafe { SetCursor(self.state.current_cursor.get()) };
        }
    }

    /// Shows the cursor of the view under the pointer, answering whether there is one.
    pub(crate) fn show_native_view_cursor(&self) -> bool {
        let views = &self.state.native_views;
        let Some(view) = views.under_pointer.get().and_then(|id| views.get(id)) else {
            return false;
        };
        unsafe { SetCursor(view.cursor()) };
        true
    }

    /// GPUI focused a native view, or its own content.
    pub(crate) fn focus_native_view(&self, id: Option<NativeViewId>) {
        let views = &self.state.native_views;
        let previous = views.focused.replace(id);
        if previous == id {
            return;
        }
        match id.and_then(|id| views.get(id)) {
            Some(view) => view.focus(),
            None if previous.is_some() => self.take_keyboard_input(),
            None => {}
        }
    }

    /// The window got keyboard input, which belongs to the view that had it before, as when the
    /// user comes back from another window.
    pub(crate) fn give_native_view_keyboard_input(&self) {
        let views = &self.state.native_views;
        if let Some(view) = views.focused.get().and_then(|id| views.get(id)) {
            view.focus();
        }
    }

    fn take_keyboard_input(&self) {
        unsafe {
            if GetFocus() != self.hwnd {
                SetFocus(Some(self.hwnd)).log_err();
            }
        }
    }

    fn tell_native_view_focused(&self, id: NativeViewId) {
        let views = &self.state.native_views;
        if let Some(mut callback) = views.view_focused.take() {
            callback(id);
            views.view_focused.set(Some(callback));
        }
    }
}

impl WindowsWindowState {
    /// Whether the pointer is over a native view, which then decides the cursor.
    pub(crate) fn native_view_has_pointer(&self) -> bool {
        self.native_views.has_pointer()
    }
}

/// Detaches a native view once GPUI drops it.
struct Attachment {
    id: NativeViewId,
    window: Weak<WindowsWindowInner>,
}

impl Drop for Attachment {
    fn drop(&mut self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let views = &window.state.native_views;
        if views.focused.get() == Some(self.id) {
            views.focused.set(None);
            window.take_keyboard_input();
        }
        if views.under_pointer.get() == Some(self.id) {
            views.under_pointer.set(None);
        }
        if views.held.get() == Held::View(self.id) {
            views.held.set(Held::Window);
        }
        let detached = {
            let mut views = views.views.borrow_mut();
            let at = views.iter().position(|attached| attached.id == self.id);
            at.map(|at| views.remove(at))
        };
        if let Some(detached) = detached {
            detached.view.set_visual(None);
        }
        window
            .state
            .renderer
            .borrow_mut()
            .detach_native_view(self.id)
            .log_err();
    }
}
