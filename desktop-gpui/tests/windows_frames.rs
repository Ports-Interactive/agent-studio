//! Pure state tests. Run with the app's ordinary tests on every build host.
#[path = "../vendor/gpui_platform_windows/src/frame_demand.rs"]
mod frame_demand;
use frame_demand::FrameDemand;
use std::sync::Arc;

#[test]
fn repeated_ticks_do_not_consume_a_pending_paint() {
    let frame = FrameDemand::default();
    assert!(!frame.pending());
    frame.request();
    frame.request();
    assert!(frame.pending());
    assert!(frame.pending());
    frame.begin_paint();
    assert!(!frame.pending());
}

#[test]
fn scheduling_during_a_paint_survives_even_if_the_os_coalesces_damage() {
    let frame = Arc::new(FrameDemand::default());
    frame.request();
    frame.begin_paint();
    let ui = frame.clone();
    std::thread::spawn(move || ui.request()).join().unwrap();
    // The in-flight handler validates the window here. The next compositor
    // callback can still see that a follow-up paint is outstanding.
    assert!(frame.pending());
    frame.begin_paint();
    assert!(!frame.pending());
}

#[test]
fn touchpad_continues_through_inertia_reset_and_interruption() {
    let frame = FrameDemand::default();
    frame.interaction(true);
    frame.begin_paint();
    assert!(frame.pending());
    frame.motion(true);
    frame.interaction(false);
    for _ in 0..16 {
        frame.begin_paint();
        assert!(frame.pending());
    }
    frame.interaction(true);
    frame.motion(false);
    frame.begin_paint();
    assert!(frame.pending());
    frame.interaction(false);
    assert!(frame.pending());
    frame.begin_paint();
    assert!(!frame.pending());
    frame.motion(true);
    frame.motion(false);
    assert!(frame.pending());
    frame.begin_paint();
    assert!(!frame.pending());
}
