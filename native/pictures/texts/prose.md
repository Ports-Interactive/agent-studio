# The release, in short

The build **passed on every runner**, and the page shows each of the *twelve* charts again. Open [the release notes](https://github.com/example/app/releases) or read `docs/RELEASE.md`, which says what `npm run verify` checks; the old way, ~~by hand~~, is gone.
A line that is broken here
and goes on there, with a long word: Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichen.

## What changed

1. The sidebar keeps its place while you scroll, and `Ctrl+N` starts a new chat.
2. Replies that end while the window is hidden:
   - show a dot,
   - count in the badge, and
     - nested once more, with a [link](https://example.com/a/very/long/path/that/goes/on?with=a&query=string) in it.
3. **Bold**, *italic*, ***both***, and [**a bold link**](https://example.com) beside `code`.

### Tasks

- [x] Read the rules
- [ ] Write the tests
- An ordinary item after them

#### A small heading

> A quote with *emphasis*, and `code` in it.
>
> Its second paragraph, long enough to need a second line at the width a chat has on a large display, or so I hope.

---

| Model | Input | Output | Notes |
| :--- | ---: | :---: | --- |
| Opus | $5.00 | $25.00 | The default |
| Haiku | $1.00 | $5.00 | `fast`, and **cheap** |

```rust
/// Whether `code` runs in a console.
pub fn shell(label: &str) -> Option<Shell> {
    let label = label.to_lowercase();
    match label.as_str() {
        "bash" | "sh" => Some(Shell::Posix), // the usual ones
        _ => None,
    }
}
```

The last paragraph, with an address of its own: https://example.com/docs and a mail to someone@example.com.
