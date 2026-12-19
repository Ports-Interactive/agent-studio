//! Exercise the browser classifier and its upstream grapheme tests on native CI.
extern crate gpui_kit as gpui;

#[path = "../vendor/gpui_platform_web/src/canvas_fallback.rs"]
mod canvas_fallback;
#[path = "../vendor/gpui_platform_web/src/css_clusters.rs"]
mod css_clusters;
#[path = "../vendor/gpui_platform_web/src/mixed_colors.rs"]
mod mixed_colors;
