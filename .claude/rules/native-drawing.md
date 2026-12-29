---
paths:
  - "native/src/{kit,ui,look,customize,shell_tests}/**"
  - "native/src/{motion,wheel,drawn_tests}.rs"
  - "native/look/**"
  - "native/markup/**"
---

# What the native window draws with

- **As in a browser.** A press goes to the topmost element and to what that stands in (`markup/src/press.rs`). What an element holds never takes the pointer from it, so its look and what shows with it stay while the pointer is on a scrollbar, a web page or a card in it. GPUI's own `is_hovered`, `group_hover` and `on_hover` have it the other way: don't use them for this.
- **What lets presses through** by `pointer-events: none` still has the pointer rest on what lies beneath: say so where it should not.
- **Bars that show with the pointer.** What is a little wider than its box (`kit::sideways`) has a bar while the wheel would turn the box, while the pointer is on the bar or on a button over the box, and for as long as the bar is held. What scrolls both ways, and code in an answer, always has one. An edge that is dragged leaves the bar beside it free (`.grip`), and a button in a corner stands before the bar (`El::still`), so that each keeps its presses. `shell_tests/bars.rs` tries them.
- **Text that is no control's name** is told to assistive technology as a value (`aria_value`), never as a label: Windows reads a text that has only a label as nothing.
- **What gives way first.** All may shrink (`min-width: 0` in app.css). Short things are `flex: none`; what gives way first says `flex-shrink: 1000000`, what goes before that a million times as much, since with ten thousand the rest is cut a hair short. That order holds among the children of one element alone. Two texts either of which can be long stand in a `.both`.
- **Kept parts stand in parts.** One that kept what cut it off, how it was lit or a first frame that showed nothing stays wrong until something else draws it. After a change to the fork's views run `ui/kept/tests.rs` with more seeds: it draws random windows beside ones drawn whole.
- **A page that scrolls is made of parts that slide** (`kit::slides`), moved as they were drawn. Give a new page the same, name its parts in `drawn_tests.rs`, and picture it again, since margins no longer collapse across a part's edges.
- **What goes on by itself is news** (`window::draws_news_in_turns`), of which a frame draws a little while something moves. While its user scrolls, a window that some program read once tells it nothing but every two seconds.
- **The middle button** scrolls every box (`ui/scroll/pan.rs`). What answers that button itself goes through `kit::middle`, which stops its press, or a list long enough would scroll by it.
- **Customize** keeps only what differs from the default, so a changed default reaches everyone who never chose another.
- `Window::moving_marks` tells a test what moves. What a view kept of a chat goes as the chat is left (`let_go`).
