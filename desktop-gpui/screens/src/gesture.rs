//! Pointer policy shared by GPUI's desktop and web implementations.
use crate::Item;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pointer {
    Mouse,
    Pen,
    Touch,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Pending,
    Dragging,
    Menu,
    Cancelled,
    Click,
    Drop,
}

/// Call only for a primary unmodified press. Touch stays available for scrolling.
/// The UI supplies hit-testing, pointer capture and the final accepted target.
#[derive(Debug, Clone)]
pub struct Drag {
    pub computer: String,
    pub item: Item,
    pub pointer: Pointer,
    pub start: [f32; 2],
    pub point: [f32; 2],
    begun: u64,
    state: Gesture,
}

impl Drag {
    pub fn begin(
        computer: impl Into<String>,
        item: Item,
        pointer: Pointer,
        point: [f32; 2],
        now_ms: u64,
    ) -> Self {
        Self {
            computer: computer.into(),
            item,
            pointer,
            start: point,
            point,
            begun: now_ms,
            state: Gesture::Pending,
        }
    }
    pub fn moved(&mut self, point: [f32; 2]) -> Gesture {
        self.point = point;
        if self.state == Gesture::Pending {
            let distance = (self.start[0] - point[0]).hypot(self.start[1] - point[1]);
            if self.pointer == Pointer::Touch {
                if distance > 8. {
                    self.state = Gesture::Cancelled;
                }
            } else if distance >= 5. {
                self.state = Gesture::Dragging;
            }
        }
        self.state.clone()
    }
    pub fn tick(&mut self, now_ms: u64) -> Gesture {
        if self.pointer == Pointer::Touch
            && self.state == Gesture::Pending
            && now_ms.saturating_sub(self.begun) >= 500
        {
            self.state = Gesture::Menu;
        }
        self.state.clone()
    }
    pub fn finish(self, accepted: bool) -> Gesture {
        match self.state {
            Gesture::Pending => Gesture::Click,
            Gesture::Dragging if accepted => Gesture::Drop,
            _ => Gesture::Cancelled,
        }
    }
    pub fn scroll(&self, top: f32, bottom: f32, elapsed_ms: u64) -> f32 {
        if self.state != Gesture::Dragging {
            return 0.;
        }
        let y = self.point[1];
        let step = if y < top + 40. {
            -((top + 40. - y) / 40.).min(1.)
        } else if y > bottom - 40. {
            ((y - bottom + 40.) / 40.).min(1.)
        } else {
            0.
        };
        step * 900. * (elapsed_ms.min(50) as f32) / 1000.
    }
}
