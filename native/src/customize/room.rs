//! How the page is divided on which a part of the window is customized: its sample, and beside that what one can choose of
//! it, where a chat has its side panel. A page with no room for both has the choices below the sample, and one that is too
//! low has one go down from the one to the other.
use crate::{
    frame::{self, Fit},
    model::HasModel,
};
use gpui_kit::{App, Window};

/// How wide the sample and its choices are at least beside one another, what the choices have of the page until their
/// reader made them another width, and what they have of a very wide one.
const SAMPLE: f32 = 360.;
const CHOICES: f32 = 330.;
const SHARE: f32 = 0.36;
const MOST: f32 = 920.;
/// How high a window is at least that has room for both below one another, and for both beside one another: in a lower
/// one what stands around the sample leaves it next to nothing.
const LOW: f32 = 450.;
const FLAT: f32 = 300.;
/// What the head of the sample needs to have all of it in one row, with what shows the part alone and without, and what the
/// window's own buttons take of it.
const ONE_ROW: f32 = 560.;
const BARE_ROW: f32 = 360.;
const BUTTONS: f32 = 138.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// How wide the page is, with the choices where they stand beside the sample.
    pub page: f32,
    /// How wide those are there, and none where they stand below.
    pub beside: Option<f32>,
    /// It is too low for both below one another.
    pub is_short: bool,
    /// What is about the part has a row of its own below the head.
    pub is_narrow: bool,
}

impl Room {
    /// The room in the window as it is now, for the part `part`.
    pub fn of(part: &str, window: &Window, cx: &App) -> Self {
        // What the window does shows no sample, and all of the window is no part that could show alone.
        let has_sample = part != "do";
        let one_row = match part {
            "window" | "do" => BARE_ROW,
            _ => ONE_ROW,
        };
        let page = frame::lay(window, cx).page;
        let [least, most] = Self::bounds(page);
        let wide = cx.model().frame.read(cx).choices;
        let wide = wide.unwrap_or_else(|| Self::first(page));
        let high = Fit::of(window).high;
        let has_room = has_sample && most >= least && high >= FLAT;
        let beside = has_room.then(|| wide.clamp(least, most).round());
        // They end the head of the choices where those stand beside it.
        let buttons = beside.is_none() && !frame::tabbed(window, cx) && !frame::on_mac();
        let head = page - beside.unwrap_or_default() - if buttons { BUTTONS } else { 0. };
        Self {
            page,
            beside,
            is_short: has_sample && beside.is_none() && high < LOW,
            is_narrow: head < one_row,
        }
    }

    /// How narrow and how wide the choices can be made beside the sample on a page `page` wide.
    pub fn bounds(page: f32) -> [f32; 2] {
        [CHOICES, page - SAMPLE]
    }

    /// How wide they are there until their reader made them another width.
    pub fn first(page: f32) -> f32 {
        (page * SHARE).clamp(CHOICES, MOST)
    }
}
