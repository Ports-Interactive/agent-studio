//! Figures as 1.x sets them where they stand under one another or change in place, each as wide as
//! the others (`font-variant-numeric: tabular-nums`).
use crate::look::Tokens;
use gpui_kit::Styled;

pub trait Figures: Styled + Sized {
    fn figures(self, look: &Tokens) -> Self {
        self.font_features(look.interface.with(&[("tnum", 1)]))
    }
}

impl<E: Styled + Sized> Figures for E {}
