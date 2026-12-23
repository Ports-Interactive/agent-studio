//! Lengths as Chromium lays a page out in: 64ths of one of the display's pixels. Every length of 1.x's
//! sheet becomes one before anything is placed, and what is placed is rounded only as it is painted.
use std::{
    iter::Sum,
    ops::{Add, AddAssign, Div, Mul, Sub, SubAssign},
};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Unit(i32);

impl Unit {
    pub const ZERO: Self = Self(0);
    /// Longer than anything.
    pub const MOST: Self = Self(i32::MAX / 4);

    /// A length of the sheet, whose last bit is cut off.
    pub fn new(pixels: f32) -> Self {
        // What a float falls short of a 64th by is none of the length's own.
        Self((pixels * 64. + 1. / 64.).floor() as i32)
    }

    pub const fn whole(pixels: i32) -> Self {
        Self(pixels * 64)
    }

    /// The nearest to `pixels`, as the size of a font is taken.
    pub fn nearest(pixels: f32) -> Self {
        Self((pixels * 64.).round() as i32)
    }

    /// The least that holds `pixels`, as a run of text is wide.
    pub fn holding(pixels: f32) -> Self {
        Self((pixels * 64. - 1. / 64.).ceil() as i32)
    }

    pub fn pixels(self) -> f32 {
        self.0 as f32 / 64.
    }

    /// Whole pixels, the rest cut off downwards.
    pub fn floor(self) -> i32 {
        self.0.div_euclid(64)
    }

    /// `part` of `whole` of it.
    pub fn share(self, part: Self, whole: Self) -> Self {
        if whole.0 == 0 {
            return Self::ZERO;
        }
        Self((i64::from(self.0) * i64::from(part.0) / i64::from(whole.0)) as i32)
    }
}

impl Add for Unit {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl AddAssign for Unit {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sub for Unit {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

impl SubAssign for Unit {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

impl Mul<i32> for Unit {
    type Output = Self;
    fn mul(self, times: i32) -> Self {
        Self(self.0.saturating_mul(times))
    }
}

impl Div<i32> for Unit {
    type Output = Self;
    fn div(self, parts: i32) -> Self {
        Self(self.0 / parts)
    }
}

impl Sum for Unit {
    fn sum<I: Iterator<Item = Self>>(all: I) -> Self {
        all.fold(Self::ZERO, Add::add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_cut_to_a_64th() {
        // The line of 14px prose on a display at 150%, as Edge has it: 1.7 times 21.
        assert_eq!(Unit::new(1.7 * 21.).pixels(), 35.6875);
        assert_eq!(Unit::new(18.), Unit::whole(18));
        assert_eq!(Unit::new(4.5).pixels(), 4.5);
        assert_eq!(Unit::holding(10.01).pixels(), 10.015625);
        assert_eq!(Unit::holding(10.), Unit::whole(10));
        assert_eq!(Unit::new(-0.8125).floor(), -1);
        assert_eq!(Unit::new(4.34375).floor(), 4);
    }
}
