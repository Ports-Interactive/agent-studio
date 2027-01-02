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
| `TimedTransformation::following` | Marks that move through the poses of a CSS animation's keyframes without being drawn again | All |
| Lines a hair short | Words whose box layout gave a hair less than they measured, as at some text sizes and zooms, keep to one line | All |
| Kept views stay told | A cached view that is drawn from what it was goes on telling assistive technology its part: before, everything in it was gone to a screen reader | All |
| Lengths down to a 64th | With `use_browser_layout`, a length, and where a box lies, is cut to a 64th of a device pixel as browsers cut it, and what lies just between two pixels goes to the further one: rounded to the nearest, lines and blocks drifted from 1.x's by a pixel further down a page | All |
| Fractions of what is laid out by itself | Dialogs, popovers, cached views and what a container query makes begin where 1.x has them, rather than on a whole device pixel. What scrolls still goes by whole ones, as far as a browser scrolls it | All |
| Lines end where a browser's do | One-line text ends after the last letter that leaves room for the ellipsis, and not up to 13 pixels before. A text cut after some lines is broken into them first, and the spaces that end a line hang over it | All |
| Icons as large as they are laid out | From the device pixel nearest to their corner: one of 11 pixels takes 16 and a half at 150%, where it was a pixel smaller one way once its box was rounded | All |
| Sprites keep to their own pixels | An icon of odd size showed a row of what lies beside it in the atlas once it was turned, as dashes over a picker's arrow. The edge of what is turned or scaled is drawn from its own | All |
| Weights between the named ones | The wordmark's 650, for one: DirectWrite lists only the named weights of a variable font. The size letters are drawn for is set as well, of which 1.x's files of Source Serif have one | Windows |
| Headless animations | The picture checks hold moments of the marks that the window moves by itself | All |
| `Window::last_press_was_keyboard` | What has the keyboard shows it after a key alone, as `:focus-visible` does | All |
| `TextSystem::set_letter_fonts` | The app says which font draws a letter its text's own lacks, as a page's order of fonts does. A line stands on its own font, and is higher only where another that lends it a letter needs it | All |
| The least a text needs | With `use_browser_layout`, text that may break needs the width of its longest word, and not of its whole line. A tooltip, and what is dragged, is as wide as what it holds or as it says it is at most, where it took the least there is | All |
| Letters down to a 64th | With `use_browser_layout`, letters are shaped at their size cut to a 64th of a device pixel, of which browsers take their widths: at a larger size a long line ended up to a pixel further | All |
| Discarded layouts untold | What is laid out only to see how it comes out (`Window::transact`) is not told to assistive technology twice | All |
| Presses out of sight | Assistive technology presses a control that is scrolled out of sight, which a click at its place does not reach | All |
| Hints and presses draw their own view | A tooltip or a press that comes or goes notifies the view it is in, where it refreshed the whole window | All |
| Views are kept for what they read | `Entity::kept`, `cached_while`, `but_for`, `named`: a cached view is drawn again as an entity it read changes, can be as high as its contents, and is kept inside another that is drawn again | All |
| A covered window draws nothing | The vsync thread looks whether other windows cover it, which Windows tells nobody, and asks it for no frame until it is uncovered. While something moves in it that is seen after two seconds at most, since the look waits for the window manager | Windows |
| Each frame begins with the display's own | The vsync thread waits for the display itself (`IDXGIOutput::WaitForVBlank`), that which shows a window and of several the fastest, and comes before all else the computer does. GPUI has it wait until the compositor is done (`DwmFlush`), which on a full computer left too little of the display's frame to draw the next one in. So it still is where no graphics card shows the display, as a remote desktop's. Zed had tried the compositor's clock (`DCompositionWaitForCompositorClock`) and taken it out again, since processes stayed that could not be ended | Windows |
| The window's thread hears an event | Of each frame of the display, and of what was dispatched to it. A message goes through the system's window manager, whose one lock all programs share: on a full computer every tenth frame began more than 4 ms late for it. The thread has a loop of its own, in which what moves is drawn first and messages are taken after it; at rest they come first, as ever. Where another loop runs on the thread, as while a window is moved or a menu is open, it is told by messages: the one that waits for the display finds that out by the thread being in one thing through four frames, or through 24 in what seems to be its own loop. A frame of what moves asks the window manager nothing: the windows are told of another cursor at once, a touchpad is asked only while it moves something, and what lies under the pointer is told to a web page once all rests | Windows |
| `Window::moves_on` | Runs a step of what moves with the next frame, and until that rests each frame is shown in its turn, where one that came late gave its place to the next: from then on one is in hand, for which there is a fourth buffer, and another that takes long leaves no gap. At rest the newest shows at once, and always where native views show, which the system moves without waiting for a turn | All; the turns on Windows |
| A frame without room waits alone | One that the display has no room for yet is handed over with its next, where the window's thread waited for room | Windows |
| `Window::shown_frames` | How many frames the window drew and handed over, which of them the display showed last, and with which of its own: for the checks, since one that was drawn in time may be seen late or never | Windows |
| `Window::was_unseen` | Says of the frame drawn now that nobody could see the window for a while before it, hidden, minimized or covered, so that what came meanwhile shows as it comes to rest and not on its way. All of that frame is drawn anew. A window that comes to the front is looked at with each frame of the display until it is in sight, where one that is covered is only ten times a second | All; a covered one on Windows |
| `aria_live` | Assistive technology tells what changed in an element wherever the user is, as the count of chats that wait | All |
| Alerts are live | What comes in a `Role::Alert` is read out by itself, as ARIA has it: to AccessKit a role alone says nothing of that. A status is only where it asks for it (`aria_live`), since one that scrolls into view again is no news | All |
| `Window::paint_mask` | What the window's stylesheets draw in one color is a mask the app rasterizes, drawn again for nothing but another size. One that pulses goes through its poses by the app's one clock, whenever it was drawn, in step with all others; `Window::moving_marks` has tests hold that | All |
| `Window::drawn_texts` | Tests hold what a frame drew, by words and places and of kept views too, beside what it told assistive technology and what it would be drawn as now; `NativeView::is_painted` says whether a frame has a view | All |
| What draws itself moved is found there | `Element::a11y_bounds`, for one that was laid out elsewhere than it shows: a screen reader pressed beside it, and drew its frame there | All |
| What cannot be used says so | `aria_disabled` on an element, and `Window::with_a11y_disabled` around those that have no such state of their own, as Kit's text fields: assistive technology took them for usable | All |
| Text and a page's pictures are dropped | `ExternalText` and `ExternalImages` beside the files another program drags, the pictures read as they are dropped, and a pointer that shows whether what lies under it takes what is dragged: a drop target answers a move as a page's does, by `prevent_default`. What is dragged is taken after a key as well, which kept every target from it | All; Windows tells of them |
| Marks that move are drawn alone | What the scene's animations move in is drawn and presented alone while nothing else changes; `Window::moving_part_differs` compares it with all of it drawn | Windows |
| A frame is drawn until it stands | What a drawing tells of itself (its width, that it overflows) has the frame drawn again, at most four times, before it shows: it took a frame each until then, as a flash. `observe_passes` and `record_debug_bounds` have tests see each | All |
| A kept view is as high as what is in it | A view of `kept` and an item of a list are measured as high as they come out (`AvailableSpace::MaxContent`), and not at the least they can be, where a grid gave nothing to rows whose contents are cut | All |
| What a view that is taken over is to the system | The areas that move the window and stand for its own buttons are taken over with a kept view: they were lost with it, so the window could not be dragged by its head once something else was drawn. `Window::hovered_window_control` says which the pointer is on | All |
| `ViewElement::stands` | A view of `cached_while` stays as it was drawn last, whatever changed, as what was there before stands until what follows can be seen | All |
| `ViewElement::slides` | A kept view whose place alone changed, by whole device pixels, is moved as it was drawn: it is painted beyond what clips it, and what shows of it is told apart. `Window::sight` says what shows. It is drawn anew where it came to rest and before a press or a key. `Hitbox::current_bounds` says where what answers the pointer is meanwhile. One that is taken over with the view around it is not forgotten: it is drawn anew all the same | All |
| `Window::sight_around` | What shows around an element whose own box is out of sight, as a card far down a page is: what takes the keyboard in there is brought into view by it. `Window::sight` is empty there | All |
| `ViewElement::slides_up_to` | A view slides only where it comes out no higher than that. How high it is may be known once it is laid out alone, for which a row of a chat was drawn twice as it came into sight: once to measure it, and again to slide | All |
| A kept view within a kept view | It shows as far as the one around it does: it goes along as that slides, and shows another part of itself where that is drawn again and has more room, or less. One that slid by itself, or was drawn within none that slides, is drawn anew as it comes into one: how it was cut off was noted another way. What cut it off only as it was painted, as something that fades in does with its first frame, is not kept with it. Such a one is drawn anew once that rests, but not before a press or a key, as all is that slid: the press is meant for what shows, and what it reads may be something else by then. It is for assistive technology, which presses by a name and not at a place, also where it is cut off. Nothing else has its turn in the drawing before a press, also with the first one after a key. One that `stands`, or that nobody can see, is waited for by none. Before that a third of the windows made at random came out wrong (`native/src/ui/kept/tests.rs`). `Window::drawn_texts` counts a text only where all that clip it together leave some of it | All |
| `Window::tell_shown` | A kept view tells what it shows by a number, as it is rendered. While that stays the same it stays as it was drawn, though something it read changed: to render a line of the sidebar takes a tenth of what it takes to lay it out and paint it | All |
| `App::tell_as_news` | What is told to change by itself, as every chat but the one that shows, waits its turn while something moves in the window: of the kept views that nothing else has out of date each frame draws as many as a quarter of it has room for, one at least, and the last of them after a quarter of a second, or after 24 frames where those take longer; one within another begins to wait as that is drawn. All at once took several frames, in which what scrolled stood still (`window/turns.rs`) | All |
| Assistive technology is told at rest | While its user scrolls nobody is told of a frame, and views slide: what they told moves with them. A quarter of a second after that rests, and every two seconds where it does not, what was drawn meanwhile is drawn again for its nodes, a little with each frame, and the tree goes out whole. Where another thing shows from then on (`App::tell_at_once`) all of that is in the frame that shows it, and a view that only `stands` holds it back. The tree goes out once the frame shows, which may be drawn a second time before that. What assistive technology asks for is done where that is by now, and only while the same is there still, by its role and its name. On Windows a window that one program asked once goes on telling for as long as it is there, for which every row in sight was drawn again with each frame of the wheel. The last tree says where each node lies, for the tests | All |
| `Window::holds_image` | Says whether the graphics hold a picture already, so that one with many tiles that comes back into sight is drawn whole at once, and not coarse until its tiles were asked for one after another | All |
| A variable font's weights on a Mac | CoreText lists the file of a variable font as one of a single weight, in which all of it was drawn. Each weight is drawn as it is asked for now, with what it takes to be drawn for a size (`opsz`) as the font's features name it | macOS |
| `App::on_quit_requested` | The system asks before it ends the app, from the Dock's menu or as its user logs out, and waits until the app has called `quit`. The handlers of `on_app_quit` have 200 ms, in which nothing else of the app runs | macOS |
| The wheel a native view leaves | One that hands a turn of the wheel to whatever holds it, as a page that cannot scroll that way, has the window's own content hear it | macOS |
| `NativeView::enter` | Tab goes on to the first element of a page, and Shift+Tab to its last: a web view goes by which way its window says the keyboard moves. Focused any other way it has it where it had it last | macOS |
| `NativeView::keep_keys`, `own_keys` | A key that a page has no use for does nothing in the window, where a letter would be written in the message box. Those it names are its own ahead of the window's, as one that writes a letter in it | macOS; its own keys on all |
| Views move with their frame | A frame that moves, shows or hides a native view is presented with the transaction that does so. The page was a frame or two ahead of what is drawn around it | macOS |
| What stands for a view is sized with it | A web view has something in its place while a part of its page fills the screen, and comes back as large as that is | macOS |
| Colors of sRGB on a Mac | What the window draws has the colors a page beside it has, and no longer those of the display, in which they are stronger | macOS, iOS |
| A native view can go on unseen | One that nothing paints can be shown by the app with no opacity, as a page that gets ready: the system stops one that is hidden. It lies beneath all others until it is painted | macOS |
| Undo of its own | Each native view has an undo manager: by the window's, which all in it share, Undo took back in one page what was written in another since | macOS |
| Starts on macOS 11 | The low power mode and the notice of its change came with macOS 12. The program was linked to the notice's name, without which 11 starts none that is, and asked for the mode as it started | macOS, iOS |
| A beat left out | Once a frame had to wait for a drawable, the next beat of the display draws nothing. All three were on their way to it then, and from there on every frame of what moves waited for most of a beat: a click was heard up to eleven seconds late | macOS |
| `Window::with_scale_between` | What was laid out at one place is painted at another and at another size, as CSS `transform` has it, for the window that Customize shows as a map is looked at. What clips what is scaled does not scale with it, for `with_scale` either, a mark that moves in it stays where that shows it, and texts are told of where they show. What is painted elsewhere than it lies is prepainted `with_mask_of_its_own`, and `painted_scale` says how large it comes out | All |
| `Window::with_letter_light` | Letters have the colors of a light by where they stand in it, as with CSS's `background-clip: text`, each the one of its middle. One that passes over them again and again, or has them come and go, moves by the app's one clock, and the scene colors its letters before it shows them: nothing is drawn again for that, and it is among what moves and is drawn alone. A sprite of text names its light where that of an icon names its animation, by which Direct3D's shader goes on telling the two apart. `Window::letters_in_light` and `letter_lights` have tests see it | All |
| `Window::paint_spread_mask` | A mask the app rasterizes in few dots and that is spread over a large box, as a light that fades is: one small tile whatever size it is drawn at | All |
| `Window::with_element_opacity` is public | What fades by itself and lies over nothing else needs no group, which has the frame drawn in parts | All |
| `ViewElement::stretches` | A view of `cached_while` is drawn whole and seen from elsewhere and at another size as it was drawn, in a frame that draws nothing of it: its shapes, pictures, marks and lights are where that shows them, and its letters are stretched until it is drawn at that size. To draw the window of Customize for each step of a turn of the wheel took up to 22 ms | All |
| `ViewElement::stays` | A view of `cached_while` goes by its number alone, whatever it read changes and as the window is refreshed, where that number tells of all it shows. `stands` is for one that something else is to take the place of, for which assistive technology waits | All |

The two changes "from GPUI after 0.3.0" are GPUI's own, taken ahead of its next release: they fall
away in a rebase onto it.

A group painted inside `paint_layer` fades without the text in it, whose own layers are drawn after
the outer one. Paint the group around the layer.

## Testing it

The published crates come without their test files, so GPUI's own suite runs in a checkout of its
repository with the fork's sources laid over it: check out the release's tag, copy each
`native/vendor/<crate>/src` and `build.rs` over `crates/<crate>`, add the features of the `windows`
crate that `native/vendor/gpui_platform_windows/Cargo.toml` has and the checkout lacks, and `calc` to those
of `taffy` in `crates/gpui/Cargo.toml`, then

```bash
cargo +1.100.1 test -p gpui -p gpui_renderer_d3d11 -p gpui_platform_windows --lib \
  --features gpui/test-support,gpui_renderer_d3d11/test-support -- --skip test_clipboard
cargo +1.100.1 test -p gpui_renderer_wgpu --lib --features test-support -- --test-threads=1
```

The second runs its tests one after another: each makes graphics devices of its own, and Vulkan's loader
(1.4.341) now and then ends the program where several come and go at once. `test_clipboard` writes to the
clipboard of whoever runs it. What the changes look like is checked by `native/pictures`, and what web
pages do by `scripts/native-web-smoke.mjs`.

Last run on 2027-01-01, on Windows, over all of the changes: 643 tests of the first line and 69 of the
second pass. The features the checkout lacks are `Win32_Devices_Display`, `Win32_Graphics_Dxgi`, `Win32_Graphics_Dxgi_Common` and
`Win32_UI_ColorSystem`. On a Mac the Apple crates take their place, in the same checkout, with `font-kit`:

```bash
cargo +1.100.1 test -p gpui -p gpui_platform_macos -p gpui_platform_apple --lib --no-fail-fast \
  --features gpui/test-support,gpui_platform_macos/test-support,gpui_platform_macos/runtime_shaders,gpui_platform_apple/test-support,gpui_platform_apple/font-kit,gpui_platform_apple/runtime_shaders \
  -- --skip test_clipboard
```

Last run there on 2026-12-29, on macOS 26.6.2, over all of the changes down to the undo of its own: 647 pass. The keys a view names itself (`own_keys`)
were touched once more after that, and ran on Windows. Their shaders also run as
C++ beside the other renderers' pictures, all but the last change to them (a sprite's own pixels). iOS was
not compiled.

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
