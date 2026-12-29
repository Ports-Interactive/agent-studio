---
paths:
  - "src/lib/{models,model-marks,reroutes,keep-focus}.ts"
  - "src/lib/components/{ChoicePicker,ChoiceSlider,ColorPicker,ModelIcon,ModelMark,ReasoningLevel,AccountMark,ToolbarActions,PlanModePicker,SegmentedChoice}.svelte"
  - "src-tauri/core/src/models.rs"
  - "native/src/chat/{head,switches,strip}.rs"
  - "native/src/composer/{row,offers,standing}.rs"
  - "native/src/kit/{pick,prints,slider,menu}.rs"
  - "native/src/model/names.rs"
---

# The chat's toolbar, pickers and model marks

- **Every dropdown is the app's own picker** (`ChoicePicker`, `kit::pick`), never a native `select`, with its keys and accessible names.
- **Agent offers what the chosen computer has.** Leave out what is known not to be there, say No agents when there is none, and never show an empty button or an option nobody chose. Several accounts of an agent are chosen within it, never in a row of their own. A chat that has begun keeps its agent.
- **Model and Reasoning stand beside the send button** (the owner's words), in that order, and never move from under the pointer as a reply begins or ends. They choose for the next message.
- **The send button stops a running reply** while nothing is written, and queues once something is. A double click does one thing: Stop answers only half a second after it shows.
- **Reasoning is a slider** of the model's own levels. Each step counts at once, and a level the model no longer has stays in its place for a chat that has it.
- **A heading names the model that ran,** kept with the reply, so that a later catalog cannot rename it. A model nobody told stays CLI default. Where another model answered than was asked for, the reply says so in one line: Claude by comparing with the versioned name the picker had, Codex by what it reported.
- **An alias is named for what the chosen CLI makes of it** (Opus 5.5). One it does not resolve keeps its bare name, never "(latest)": an older CLI maps it to an older model.
- **Each line of models has its own print,** flat shapes in colors of its own that are the same in every theme. The version stands beside it, never over it. The ones of Gemini 4 are Fable's: the owner turned down the first. Keep the provider's glyph for a line nobody knows.
- The model catalog loads, is kept and is refreshed by itself: no button for it, and none that copies the chat as Markdown.
- **What must not take the focus** as it is pressed cancels `mousedown` (`keepFocus`), never `pointerdown`: iOS sends the `mousedown` of a tap all the same (WebKit bug 329600), and the list closed before the click that chooses from it. Test such controls with `.tap()` in both engines (`tests/phone-taps.spec.ts`).
- An action that opens a list of its own stays open when the actions are folded into ….
