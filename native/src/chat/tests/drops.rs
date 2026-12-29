//! What another program drags over the window: text, which goes into the field under the pointer or the
//! message being written, and the pictures of a browser's page.
use super::*;
use crate::{look, testing::drawn};
use gpui_kit::{
    ExternalImages, ExternalOffer, ExternalPaths, ExternalText, FileDropEvent, Image, ImageFormat,
    InputEvent, size,
};

/// A picture of one pixel.
fn picture() -> Vec<u8> {
    let mut file = std::io::Cursor::new(Vec::new());
    let pixel = image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]));
    pixel.write_to(&mut file, image::ImageFormat::Png).unwrap();
    file.into_inner()
}

impl Shown<'_> {
    /// Tells the window of a drag, and answers whether what is under the pointer would take it.
    fn hears(&mut self, event: FileDropEvent) -> bool {
        let taken = self.cx.update(|window, cx| {
            let heard = window.dispatch_event(event.to_platform_input(), cx);
            heard.default_prevented
        });
        settle(self.cx);
        taken
    }

    /// Drags `offer` to the middle of `name`, and answers whether that takes it.
    fn drags(&mut self, offer: ExternalOffer, name: &str) -> bool {
        let position = self.place(name).unwrap_or_else(|| panic!("no {name}"));
        let position = position.center();
        self.hears(FileDropEvent::Offered { position, offer });
        // What takes it may show only while it is dragged.
        self.hears(FileDropEvent::Pending { position })
    }

    fn drops(&mut self, name: &str) {
        let position = self.place(name).unwrap().center();
        self.hears(FileDropEvent::Submit { position });
    }

    fn reads(&mut self, text: &str) -> bool {
        reads(self.cx).iter().any(|line| line == text)
    }
}

fn text(text: &'static str) -> ExternalOffer {
    ExternalOffer::Text(ExternalText(text.into()))
}

fn images(images: Vec<Image>) -> ExternalOffer {
    ExternalOffer::Images(ExternalImages(images))
}

#[gpui_kit::test]
fn dropped_text_goes_where_it_is_dropped_or_into_the_message(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    assert!(shown.drags(text("Two\nlines"), "message"));
    shown.drops("message");
    assert!(shown.reads("MultilineTextInput Message Two\nlines"));
    // What was dropped is chosen, so that typing takes its place, and the field has the keyboard.
    shown.cx.simulate_input("One");
    settle(shown.cx);
    assert!(shown.reads("MultilineTextInput Message One"));
    // Over the messages it goes on from the caret, and loses nothing that is chosen.
    choose_all(shown.cx);
    assert!(shown.drags(text(" more"), "messages"));
    shown.drops("messages");
    assert!(shown.reads("MultilineTextInput Message One more"));
    // The buttons in its head are as much of the chat.
    for (name, says) in [
        ("name", "One more."),
        ("more", "One more.."),
        ("side-panel", "One more..."),
    ] {
        assert!(shown.drags(text("."), name), "{name} takes nothing");
        shown.drops(name);
        assert!(shown.reads(&format!("MultilineTextInput Message {says}")));
    }
    // So is what shows the list, where the sidebar is hidden and in a narrow window.
    shown.cx.update(|_, cx| {
        look::set("side.kind", "hidden", cx);
        look::set("top.tabs", false, cx);
    });
    for (wide, says) in [(1400., "One more...."), (560., "One more.....")] {
        shown.cx.simulate_resize(size(px(wide), px(900.)));
        settle(shown.cx);
        assert!(shown.drags(text("."), "to-list"), "{wide} wide");
        shown.drops("to-list");
        assert!(shown.reads(&format!("MultilineTextInput Message {says}")));
    }
}

#[gpui_kit::test]
fn a_field_of_one_line_takes_text_as_one(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    shown.cx.update(crate::chat::show_instructions);
    settle(shown.cx);
    let field = "instructions/budget";
    assert!(shown.drags(text("32000,\nor so"), field));
    shown.drops(field);
    assert!(shown.reads("TextInput Tokens it may think 32000, or so"));
    // Nothing of the chat takes what is dragged over the dialog before it.
    assert!(!shown.drags(text("lost"), "instructions/save"));
    shown.drops("instructions/save");
    keys("escape", shown.cx);
    assert!(!reads(shown.cx).iter().any(|line| line.contains("lost")));
}

#[gpui_kit::test]
fn the_pictures_of_a_page_are_attached(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    // They come only as they are dropped.
    assert!(shown.drags(images(Vec::new()), "messages"));
    let position = shown.place("messages").unwrap().center();
    let picture = Image::from_bytes(ImageFormat::Png, picture());
    let offer = images(vec![picture]);
    shown.hears(FileDropEvent::Offered { position, offer });
    shown.drops("messages");
    let named = |shown: &mut Shown| {
        let lines = reads(shown.cx);
        lines.iter().any(|line| line.contains("image.png"))
    };
    assert!(named(&mut shown), "{:#?}", reads(shown.cx));
    // Ones that never came are told.
    assert!(shown.drags(images(Vec::new()), "messages"));
    shown.drops("messages");
    let lines = reads(shown.cx);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Could not read the image.")),
        "{lines:#?}"
    );
}

/// The message box is where one aims at first.
#[gpui_kit::test]
fn files_are_taken_all_over_the_chat(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    for (name, over) in [("one.png", "messages"), ("two.png", "message")] {
        let path = folder.path().join(name);
        std::fs::write(&path, picture()).unwrap();
        let position = shown.place(over).unwrap().center();
        let paths = ExternalPaths(vec![path].into());
        shown.hears(FileDropEvent::Entered { position, paths });
        assert!(shown.hears(FileDropEvent::Pending { position }), "{over}");
        let says = |shown: &mut Shown| {
            let lines = drawn(shown.cx);
            lines.iter().any(|line| line.contains("Drop images here"))
        };
        assert!(says(&mut shown), "{over}");
        shown.drops(over);
        assert!(!says(&mut shown), "{over}");
        let lines = reads(shown.cx);
        assert!(lines.iter().any(|line| line.contains(name)), "{lines:#?}");
    }
}

#[gpui_kit::test]
fn a_drag_that_ends_elsewhere_leaves_nothing(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    assert!(shown.drags(text("gone"), "messages"));
    shown.hears(FileDropEvent::Exited);
    let position = shown.place("messages").unwrap().center();
    assert!(!shown.hears(FileDropEvent::Pending { position }));
    shown.drops("messages");
    assert!(!reads(shown.cx).iter().any(|line| line.contains("gone")));
}
