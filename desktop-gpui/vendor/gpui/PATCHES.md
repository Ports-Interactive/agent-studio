# Local GPUI source

This directory contains the [gpui 0.3.0 package](https://crates.io/crates/gpui/0.3.0) under Apache 2.0.
The original license is in `LICENSE-APACHE`. The registry archive SHA-256 is
`92c8921628e3982138048a3f759d156040a440ca299c99977a8472e4c311035c`.
Its VCS record names [zed-industries/gpui at 531fd5df](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui).

## Scope

The import preserves `src/`, `build.rs`, `resources/`, `README.md`, `tests/`, `test_fonts/`
and the EXIF test fixture byte-for-byte. The registry's normalized Cargo manifest
omits only the example target declarations here. The remaining examples, docs,
registry metadata and upstream lockfile aren't needed by this application.
Like the published library, its standalone upstream SVG font tests reference
assets outside the package. Run Agent Studio's locked tests from `desktop-gpui`.

To compare with a clean extracted registry package, run
`git diff --no-index <path-to-gpui-0.3.0>/src vendor/gpui/src` from `desktop-gpui`.
The only local source changes should be the patches recorded below.
