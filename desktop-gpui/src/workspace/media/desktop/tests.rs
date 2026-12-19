use super::{BAD_IMAGE, Local};
use gpui_kit::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat};
use std::io::Cursor;

#[test]
fn pasting_moves_image_data_and_preserves_file_order_without_taking_text_paste() {
    let mut item = ClipboardItem::new_string("keep editor paste".into());
    assert!(Local::pasted(item.clone()).is_empty());
    let bytes = bitmap();
    let allocation = bytes.as_ptr();
    item.entries.push(ClipboardEntry::Image(Image::from_bytes(
        ImageFormat::Bmp,
        bytes,
    )));
    item.entries
        .push(ClipboardEntry::ExternalPaths(ExternalPaths(
            ["one.png".into(), "two.jpg".into()].into_iter().collect(),
        )));
    let inputs = Local::pasted(item);
    let [Local::Bytes(image), Local::File(one), Local::File(two)] = inputs.as_slice() else {
        panic!("expected all three clipboard entries")
    };
    assert_eq!(image.bytes.as_ptr(), allocation);
    assert_eq!(one, std::path::Path::new("one.png"));
    assert_eq!(two, std::path::Path::new("two.jpg"));
}

fn pixels() -> image::RgbImage {
    image::RgbImage::from_fn(3, 2, |x, y| {
        image::Rgb([(31 * x) as u8, (179 * y) as u8, 201])
    })
}

fn bitmap() -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    pixels()
        .write_to(&mut out, image::ImageFormat::Bmp)
        .unwrap();
    out.into_inner()
}

#[test]
fn bitmap_clipboard_data_becomes_a_lossless_png_reference() {
    // GPUI places a BMP file header in front of a Windows clipboard DIB.
    // Three pixels per row require padding and exercise bottom-up decoding.
    let (hash, picture, reference) = Local::Bytes(Image::from_bytes(ImageFormat::Bmp, bitmap()))
        .read()
        .expect("Paste a bitmap from the clipboard");
    assert_eq!(picture.format, ImageFormat::Png);
    assert_eq!(reference["name"], "Pasted image.png");
    assert_eq!(reference["mediaType"], "image/png");
    assert_eq!(reference["hash"], hash);
    assert_eq!(reference["bytes"], picture.bytes.len());
    assert_eq!(hash, studio_relay::image_hash(&picture.bytes));
    assert!(reference.get("data").is_none());
    assert_eq!(
        image::load_from_memory(&picture.bytes).unwrap().to_rgb8(),
        pixels()
    );

    // Pasting the equivalent PNG keeps the encoded bytes and storage hash
    // while still making a second attachment with a distinct ID.
    let (other, second, repeated) = Local::Bytes((*picture).clone()).read().unwrap();
    assert_eq!(hash, other);
    assert_eq!(picture.bytes, second.bytes);
    assert_ne!(reference["id"], repeated["id"]);
}

#[test]
fn truncated_clipboard_data_and_unsupported_formats_are_not_sendable() {
    let mut broken = bitmap();
    broken.truncate(36);
    assert!(
        Local::Bytes(Image::from_bytes(ImageFormat::Bmp, broken))
            .read()
            .is_err()
    );
    assert_eq!(
        Local::Bytes(Image::from_bytes(ImageFormat::Svg, b"<svg/>".to_vec()))
            .read()
            .err()
            .as_deref(),
        Some(BAD_IMAGE)
    );
}
