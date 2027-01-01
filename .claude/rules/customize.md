---
paths:
  - "native/src/customize/**"
  - "native/src/look/**"
  - "native/look/desk.css"
  - "native/pictures/mock/page/{desk,studio,ways,look}.js"
  - "native/src/settings/{list,mod}.rs"
---

# Customize, in 2.0

A page of Settings with the places of a chat: the parts in the list of Settings, where the chats are, one of them where a chat stands over chats nobody has, and its templates and what one can choose of it where the side panel stands. Why it is so is in `docs/decisions/customize-is-a-workbench.md`.

- **It is no mode** (the owner: "it feels like a complete different app"). It shows while `frame::customized` says a part, the window around it stays its user's and works, and nothing of it is entered, ended or kept by a button. What its user comes back to (`customize::left_on`) is kept on the device.
- **Its room is worked out before anything is drawn** (`room.rs`), from the window's width and what the look has around the page. The sample has the page and its choices the column beside it; where that leaves too little of either, the choices stand beneath.
- **A sample is what the window draws,** with the same elements and sheets. A part that gets another element, class or state gets it there too, best by sharing what draws it, as the rows do (`sidebar::rows::face`). Never a chat, an account or a number of its user's.
- **Nothing in a sample lights up, answers a press or is read aloud:** the owner had that taken out. What can happen in one has a button below it, and everything else is chosen beside it.
- **Trying is not choosing.** A template shows on the sample while the pointer or the keyboard is on it, and nothing that is kept changes before a press. So does "Hold for the original".
- **All of it can be taken back.** A choice, a theme, a kept look and a template are steps of one history (`look::change`, `change_themes`, `change_mine`, `change_templates`; several at once with `change_as_one`). A line that offers Undo is told by `kit::tell_undo` with `look::way_back`: it undoes that change alone where others came after it, and goes once that was undone in another way. What changes nothing is no step, and leaves Redo as it was.
- **What the device keeps has to outlive an older release,** which leaves out of a look what it does not know as it saves that. Anything new goes into `NEWER` as well (`look/arranged.rs`), as names in full color do, and comes back part by part: what its user changed there stays.
- **A new choice** goes into `choices.rs` by where the look keeps it, with what draws its values: a sample wherever the window differs by it, else a small picture. `native/src/customize/tests/draws.rs` holds that each value changes what the real window draws. The rows' templates are in `src/lib/row-templates.json`, which the phone reads too.
- **Its speed comes from drawing once.** The window around a part is drawn whole and then moved and stretched (`ViewElement::stretches`), and drawn anew once it rests. What follows the camera reads `Moves` alone. The small pictures are drawn once for good (`stays`), so nothing in one may fade in: what comes in slowly elsewhere is there at once in `.in-shot`. A sample is drawn again in the second in which a time that shows in it reads otherwise, and at no other: tell each by `World::told`, or `took` for what works.
- All sheets are one: a class of `desk.css` that another sheet has brings that one's rules along. The engine skips `@media` and refuses `clamp()` with a share: ask by `min-width`, `max-width` and `@container`.
- `node scripts/native-speed.mjs --pages full customize customize-flies customize-zoom customize-drag customize-hover customize-scroll customize-rests` measures it.
