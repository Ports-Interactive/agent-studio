//! What draws a live page: the system's web view, behind an interface of its own, so that the pages
//! and their pool do not depend on it.
use super::Source;
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::{App, Keystroke, NativeView, Pixels, Point, Rgba, Window};
use serde_json::Value;
use std::rc::Rc;

/// What a live page tells the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// The page that holds the content can be told to show it.
    Ready,
    /// The content was drawn.
    Shown,
    /// Why there is no page.
    Failed(String),
    /// What drew it ended, as a browser's process that crashed does.
    Ended,
    /// A turn of the wheel the content left, in pixels at its usual size, down and right positive.
    WheelLeft { x: f32, y: f32 },
    /// The user pressed or typed in it.
    Touched,
    /// Tab went past its last element, or back past its first.
    LeftByTab { back: bool },
    /// Anything else its own page says (native/web/src/app.ts).
    Said(Value),
}

/// Takes a picture of a page, as a PNG file, or none.
pub type Taken = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

/// A page to open.
pub struct Opening<'a> {
    pub source: &'a Source,
    /// How many of the display's pixels show one of the page's.
    pub scale: f32,
    /// What shows where the page draws nothing: what the window has around it.
    pub surface: Rgba,
    /// Hears what the page tells, on the window's thread.
    pub told: UnboundedSender<Told>,
}

/// A live page. It ends as the last handle on it goes.
pub trait Live {
    /// Serves another page from now on, which hears it instead: `Ready` once it can show that, and
    /// nothing any more of what it showed before.
    fn hand_over(&self, source: &Source, told: UnboundedSender<Told>);
    /// Shows nothing and does nothing until it is handed over.
    fn rest(&self);
    /// What shows it in the window.
    fn view(&self) -> NativeView;
    /// Tells its own page something (native/web/src/app.ts).
    fn send(&self, message: &Value);
    /// Lets it draw and run, or rest while nobody sees it.
    fn show(&self, visible: bool);
    /// Makes it as large as its place will be, in pixels of the display, before it is anywhere: one
    /// that has to grow as it comes on screen draws anew there.
    fn room(&self, _: (i32, i32)) {}
    /// Presses it `at` from its corner, as the reader pressed what stood for it.
    fn press(&self, at: Point<Pixels>);
    /// How many of the display's pixels show one of the page's.
    fn scale(&self, scale: f32);
    /// What shows where the page draws nothing.
    fn surface(&self, color: Rgba);
    /// Whether the window is dark, for a page that follows the system's.
    fn dark(&self, dark: bool);
    /// The window moved on the display, where the page opens what shows beyond it, such as a list
    /// to choose from.
    fn moved(&self);
    /// A picture of what it shows now, as a PNG file, or none when it cannot be taken. One of a page
    /// that sizes itself may go on below it.
    fn picture(&self, taken: Taken);
    /// Moves the keyboard into it as Tab does, to its first element or its last.
    fn enter(&self, back: bool);
    /// Takes the keyboard, which it was given before it was there to take it.
    fn take_keyboard(&self) {}
    /// Whether `key` writes something in its page now, which it has then whatever else the key is for.
    fn writes(&self, _key: &Keystroke) -> bool {
        false
    }
    /// Goes to its site's page again, as a browser's Reload does.
    fn load_again(&self) {}
    /// Takes back what was written in it last, or with `again` writes it once more, where the page leaves the
    /// keys for that to the window.
    fn undo(&self, _again: bool) {}
}

pub trait Browser {
    /// Opens a page in `window`.
    fn open(
        &self,
        opening: Opening,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Rc<dyn Live>>;

    /// Whether no page has moved for a while: what a browser does beside one that scrolls shows there.
    fn is_still(&self) -> bool {
        true
    }
}

/// A system whose web views the window cannot show yet.
#[cfg(not(any(windows, target_os = "macos")))]
pub struct None;

#[cfg(not(any(windows, target_os = "macos")))]
impl Browser for None {
    fn open(&self, _: Opening, _: &mut Window, _: &mut App) -> anyhow::Result<Rc<dyn Live>> {
        anyhow::bail!("This computer shows no web content in Agent Studio yet.")
    }
}
