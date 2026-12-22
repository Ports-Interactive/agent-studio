# The GPUI fork

`native/vendor` holds the six GPUI crates Agent Studio changes: `gpui`, its platforms for Windows,
macOS and Apple's systems in general, and its renderers for Direct3D 11 and wgpu.
`native/Cargo.toml` puts them in the place of the published ones.

The fork is a history of its own inside this repository's. Its first commit is GPUI 0.3.0 as
crates.io has it, and every commit after it is one change. `native/gpui-fork.json` names both
ends, and each commit here that takes a new state of the fork has the fork's own as its second
parent, so a clone holds all of it.

```bash
node scripts/gpui-fork.mjs log                  # the changes, a commit each
node scripts/gpui-fork.mjs check                # whether native/vendor is the fork's last commit
node scripts/gpui-fork.mjs commit -m "<text>"   # what was edited in native/vendor, as the next change
node scripts/gpui-fork.mjs open ../gpui-fork    # a worktree of the fork, to rework its commits
node scripts/gpui-fork.mjs take <commit>        # native/vendor becomes that commit's crates
node scripts/gpui-fork.mjs update 0.4.0         # rebase the changes onto another release
```

Keep each change separate, and fold a later correction into the commit it corrects
(`git commit --fixup`, `git rebase --autosquash` in a worktree of the fork), so that moving to a
new GPUI stays a rebase.

## The changes

| Change | What it is for | Systems |
|---|---|---|
| `Window::with_scale` | Pressed controls, as CSS `scale` | All |
| Backdrop blur | What lies under a dialog, at half resolution as in Chromium | All |
| Letter spacing | Headings, among a font's features | All |
| Content zoom | Settings → Appearance → Zoom, as a browser's | All |
| Rounded native views | Web pages with the corners of their card | Windows, macOS |
| Native views on Windows | Web pages beneath the window's drawing | Windows |
| Headless renderer on Windows | The picture checks, from GPUI after 0.3.0 | Windows |
| Text as Chromium draws it | Weight, positions and ClearType coverage | Windows |
| Text width | Line breaks where 1.x has them, from GPUI after 0.3.0 | All |
| `use_browser_layout` | Edges, rows and baselines where 1.x has them | All |
| `Window::with_group_opacity` | Dialogs and menus fade as one picture | All |
| `NativeView::is_behind_blur` | Which pages a dialog covers | All |
| Display colors | Colors as browsers show them on a display with an ICC profile | Windows |
| `App::set_window_appearance` | The window's frame dark or light as the app is | Windows |

The two changes "from GPUI after 0.3.0" are GPUI's own, taken ahead of its next release: they fall
away in a rebase onto it.

A group painted inside `paint_layer` fades without the text in it, whose own layers are drawn after
the outer one. Paint the group around the layer.

## Testing it

The published crates come without their test files, so GPUI's own suite runs in a checkout of its
repository with the fork's sources laid over it: check out the release's tag, copy each
`native/vendor/<crate>/src` and `build.rs` over `crates/<crate>`, add the features of the `windows`
crate that `native/vendor/gpui_platform_windows/Cargo.toml` has and the checkout lacks, then

```bash
cargo +1.100.1 test -p gpui -p gpui_renderer_d3d11 -p gpui_platform_windows --lib \
  --features gpui/test-support,gpui_renderer_d3d11/test-support -- --skip test_clipboard
cargo +1.100.1 test -p gpui_renderer_wgpu --lib --features test-support
```

`test_clipboard` writes to the clipboard of whoever runs it. What the changes look like is checked
by `native/pictures`, and what web pages do by `scripts/native-web-smoke.mjs`.

Last run on 2026-12-22, on Windows: 593 tests of the first line and 69 of the second pass. The
Apple crates were checked and linted for macOS, and their shaders run as C++ beside the other
renderers' pictures, but no Mac has built or run them, and iOS was not compiled.

## Moving to a new GPUI

`update <version>` fetches the release, rebases the changes onto it in a worktree and says how to
take the result. Kit pins the GPUI it was made for, so both move together. Tried on 2026-12-22
against GPUI's own branch, 320 commits after 0.3.0: the first change met eight small conflicts in
two files, as any rebase does.

## Upstream

GPUI has no native views on Windows (`NativeView::new` fails there), and says so in its docs. The
change is a commit of its own and could go to them, with these facts:

- A view draws into a DirectComposition visual beneath the swap chain's; the frame is cleared where
  the view shows at its turn in the drawing order, so later elements cover it and the clip and
  corners apply, as on macOS.
- The pointer, wheel, cursor and keyboard reach the view through one trait, `WindowsNativeView`,
  whose wheel may answer that it leaves a turn to what holds it.
- It is what WebView2's visual hosting needs. Agent Studio runs its web views on a thread of their
  own over it.
- Its tests cover clips and corners; stacking and everything else is checked in real windows
  (`scripts/native-web-smoke.mjs`).

Their CONTRIBUTING.md asks for a discussion before a feature's code, held by a person who knows the
change, and not by an agent. So a person starts it, and nothing is sent from here.
