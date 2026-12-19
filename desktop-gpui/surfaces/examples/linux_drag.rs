//! External GTK drag source for an isolated X11 test session. It deliberately
//! offers several full-length local URIs, including spaces and escaped names.
//! The destination is the real desktop application, operated with the mouse.
#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
const TILES: [u32; 4] = [0x1cddd5ff, 0xfd306bff, 0x2285ffff, 0xffce31ff];

#[cfg(target_os = "linux")]
fn check_frame() {
    // xwd header is big endian. Our private Xvfb uses 32-bit BGRX pixels.
    let bytes = std::fs::read(std::env::temp_dir().join("frame.xwd")).unwrap();
    let field = |i: usize| u32::from_be_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
    assert_eq!(
        [field(1), field(7), field(11), field(14)],
        [7, 0, 32, 0xff0000]
    );
    let start = field(0) + field(19) * 12;
    let mut columns = TILES.map(|_| (usize::MAX, 0, 0));
    for row in bytes[start..].chunks_exact(field(12)) {
        for (x, pixel) in row.as_chunks::<4>().0.iter().take(field(4)).enumerate() {
            let rgb = u32::from_le_bytes(*pixel) << 8 | 255;
            if let Some(index) = TILES.iter().position(|item| *item == rgb) {
                let (left, right, count) = &mut columns[index];
                *left = x.min(*left);
                *right = x.max(*right);
                *count += 1;
            }
        }
    }
    for (left, right, count) in columns {
        assert!(count > 1200, "missing thumbnail, found {columns:?}");
        assert!(
            (50..=64).contains(&(right - left)),
            "duplicated or clipped tile {columns:?}"
        );
    }
    assert!(columns.windows(2).all(|pair| pair[0].1 < pair[1].0));
    println!("Verified paste and three ordered, distinct thumbnails");
}

#[cfg(target_os = "linux")]
fn main() {
    use gtk::{
        TargetEntry, TargetFlags, Window, WindowType,
        gdk::{DragAction, ModifierType},
        gdk_pixbuf::{Colorspace, Pixbuf},
        prelude::*,
    };
    use std::{env, fs};
    use url::Url;

    assert_eq!(env::var("STUDIO_X11_TEST").as_deref(), Ok("isolated"));
    if env::args().any(|arg| arg == "--check") {
        return check_frame();
    }
    gtk::init().unwrap();
    if env::args().any(|arg| arg == "--paste") {
        let tile = Pixbuf::new(Colorspace::Rgb, true, 8, 56, 56).unwrap();
        tile.fill(TILES[0]);
        tile.savev(env::temp_dir().join("paste.png"), "png", &[])
            .unwrap();
        return;
    }
    let dir = env::temp_dir().join(format!("drop-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let mut files = dir.clone();
    let short = env::args().any(|arg| arg == "--short");
    let incremental = env::args().any(|arg| arg == "--incremental");
    for _ in 0..if short { 0 } else { 3 } {
        files.push("草".repeat(65));
        fs::create_dir(&files).unwrap();
    }
    let mut list = vec![];
    for (i, color) in TILES[1..].iter().copied().enumerate() {
        let tile = Pixbuf::new(Colorspace::Rgb, true, 8, 56, 56).unwrap();
        tile.fill(color);
        let path = files.join(format!("Tile #{}.png", i + 1));
        tile.savev(&path, "png", &[]).unwrap();
        list.push(Url::from_file_path(path).unwrap().to_string());
    }
    let bytes: usize = list.iter().map(|s| s.len() + 2).sum();
    assert_eq!(bytes > 4096, !short);
    let window = Window::new(WindowType::Toplevel);
    window.set_title("Image drag QA");
    window.set_default_size(110, 78);
    window.set_decorated(false);
    window.move_(4, 4);
    let surface = gtk::EventBox::new();
    surface.add(&gtk::Label::new(Some("3 images")));
    surface.drag_source_set(
        ModifierType::BUTTON1_MASK,
        &[TargetEntry::new("text/uri-list", TargetFlags::empty(), 0)],
        DragAction::COPY,
    );
    surface.connect_drag_data_get(move |_, _, selection, _, _| {
        let uris: Vec<_> = list.iter().map(String::as_str).collect();
        if incremental {
            // Force X11 INCR by inserting a large, valid URI list comment.
            // The receiver must drop the comment and preserve all three URIs.
            let payload = format!(
                "#{}\r\n{}\r\n",
                "x".repeat(18 * 1024 * 1024),
                uris.join("\r\n")
            );
            selection.set(
                &gtk::gdk::Atom::intern("text/uri-list"),
                8,
                payload.as_bytes(),
            );
            println!("DRAG_INCR {} {}", uris.len(), payload.len());
        } else {
            assert!(selection.set_uris(&uris));
            println!("DRAG_OFFER {} {bytes}", uris.len());
        }
    });
    surface.connect_drag_end(|_, _| {
        println!("DRAG_END");
        gtk::main_quit();
    });
    window.connect_destroy(|_| gtk::main_quit());
    window.add(&surface);
    window.show_all();
    println!("DRAG_READY");
    gtk::main();
    // Keep the files until the test display is discarded. The application
    // loads each attachment on its background executor after accepting a drop.
}
