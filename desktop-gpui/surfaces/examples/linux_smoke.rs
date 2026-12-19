//! Create one private X11 window, without an existing Agent Studio profile.
//! Run inside an isolated graphical session. All requests stay in this test.
#[cfg(target_os = "linux")]
mod common;

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    use std::{
        fs,
        io::Write,
        thread,
        time::{Duration, Instant},
    };
    use studio_surfaces::{Bounds, Content, Event, Key, Surfaces};
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConnectionExt, CreateWindowAux, WindowClass},
    };

    let (owner, index) = x11rb::connect(None).unwrap();
    let screen = &owner.setup().roots[index];
    let id = owner.generate_id().unwrap();
    owner
        .create_window(
            screen.root_depth,
            id,
            screen.root,
            80,
            80,
            660,
            500,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &CreateWindowAux::new().background_pixel(screen.white_pixel),
        )
        .unwrap()
        .check()
        .unwrap();
    owner.map_window(id).unwrap().check().unwrap();
    owner.flush().unwrap();
    let dir = std::env::temp_dir().join(format!("studio-surface-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(".studio-gpui"), "agent-studio/2").unwrap();
    fs::write(dir.join(".studio-qa"), "").unwrap();

    let engine = Surfaces::x11(id, 1., &dir).unwrap();
    let hosted = Key::new("temporary", "hosted");
    engine
        .open(
            hosted.clone(),
            Content::published(
                common::RUN,
                "https://claude.ai/artifact/123456789ABCDEFGHJKLMN",
            ),
        )
        .unwrap();
    engine.place(&hosted, Bounds::new(0, 0, 200, 200));
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        assert!(
            Instant::now() < until,
            "QA profile did not reject a hosted URL"
        );
        match engine.poll() {
            None => thread::sleep(Duration::from_millis(10)),
            Some(Event::Failure {
                key: Some(key),
                message,
            }) if key == hosted => {
                assert!(message.contains("Hosted pages"));
                break;
            }
            other => panic!("Unexpected hosted-page event {other:?}"),
        }
    }
    engine.close(&hosted);
    common::documents(&engine, || {
        // Verify the real X child shape, including a width change at
        // constant radius, and docking with the same child window.
        use x11rb::protocol::shape::{ConnectionExt as _, SK};
        let children = owner.query_tree(id).unwrap().reply().unwrap().children;
        let [child] = children.as_slice() else {
            panic!("Expected one retained document child, got {children:?}");
        };
        let document = Key::new("synthetic", "artifact");
        for (width, radius) in [(600, 12), (480, 12), (480, 0), (600, 12)] {
            let bounds = Bounds::new(24, -40, width, 460)
                .clipped_to(Bounds::new(0, 0, 660, 500))
                .rounded_bottom(radius);
            engine.place(&document, bounds);
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let size = owner.get_geometry(*child).unwrap().reply().unwrap();
                let rects = owner
                    .shape_get_rectangles(*child, SK::BOUNDING)
                    .unwrap()
                    .reply()
                    .unwrap()
                    .rectangles;
                let filled = |x: i32, y: i32| {
                    rects.iter().any(|r| {
                        let dx = x - i32::from(r.x);
                        let dy = y - i32::from(r.y);
                        dx >= 0 && dx < i32::from(r.width) && dy >= 0 && dy < i32::from(r.height)
                    })
                };
                if i32::from(size.width) == width
                    && size.height == 420
                    && filled(0, 0)
                    && filled(width - 1, 0)
                    && filled(0, 419) == (radius == 0)
                    && filled(width - 1, 419) == (radius == 0)
                    && filled(12, 419)
                    && filled(width - 13, 419)
                {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "Incorrect outline at {width}x420 r={radius}, geometry {size:?}, shape {rects:?}"
                );
                thread::sleep(Duration::from_millis(30));
            }
        }
        println!("X11_OUTLINE_OK");
        println!("SMOKE_DRAWN {id}");
        std::io::stdout().flush().unwrap();
        if let Some(receipt) = std::env::var_os("STUDIO_SMOKE_CAPTURED") {
            let until = Instant::now() + Duration::from_secs(90);
            while !std::path::Path::new(&receipt).exists() {
                assert!(Instant::now() < until, "No capture receipt");
                thread::sleep(Duration::from_millis(30));
            }
        }
    });
    engine.shutdown();
    fs::remove_file(dir.join(".studio-gpui")).unwrap();
    fs::remove_file(dir.join(".studio-qa")).unwrap();
    fs::remove_dir(dir).unwrap();
    println!("SMOKE_OK");
}
