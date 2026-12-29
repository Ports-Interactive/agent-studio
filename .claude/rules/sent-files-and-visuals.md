---
paths:
  - "src-tauri/core/src/providers/{sent_files,visualize,images}.rs"
  - "src-tauri/core/src/tool_output/files.rs"
  - "src/lib/{sent-files,shown-places,shown-hosts,model-scene,model-viewer,image-zoom,comparison,tables,wheel-focus,native-drag,dialog-backdrop,visualizations,visualization-preview,media-time}.ts"
  - "src/lib/{shown-files,file-viewer,model-lighting,model-pane,audio-player}.svelte.ts"
  - "src/lib/components/{FileViewer,FileCard,ShownCard,SentFilesView,ModelView,ModelStage,CompareView,CompareImage,CompareModel,ComparePane,ZoomableImage,ViewedImage,TableView,TableGrid,DocumentView,VideoView,AudioView,UnknownFile,VisualizationView}.svelte"
  - "native/src/work/timeline/places.rs"
  - "native/src/viewers/**"
---

# Files, comparisons and visuals an agent shows

**What is taken.**

- Only what the chat's own agent hands over by its tool: never a path in prose, a link or another tool's output.
- A file is told by its own first bytes, a table and a document by their name and by being readable text. Each one refused says why to the agent. No limit on size or number, and no model is made smaller for the viewer.
- Bytes stay on the computer that ran the reply, and go with that run. The chat keeps only names, sizes and captions: never the contents, and never in a later prompt.
- A visual is self-contained HTML, saved whole with the reply. It runs without network and tells the app nothing but its height.
- **A new kind of file goes into `laterSentFiles`,** which takes any: earlier releases validate the other two fields strictly and would refuse the whole chat.

**Where it stands.** What is shown on the way stands beneath the call that sent it until a text places it by its marker, and once only: in a message to the user, else in the answer. When the reply ends it folds away with the work, unless the answer came right after it. The rule stands twice, in `shown-places.ts` and `work/timeline/places.rs`, with the same cases: change both together. One that runs is never drawn anew at another place, or a model's camera and a sound begin again.

**The viewer** covers the window, for all files of a chat in the order of the page (the owner's words).

- Draw it beside the chat, never inside what shows the file: a running reply folds that away, and a hidden dialog held the whole window. It closes by Escape, by Close and by a click beside the file, but not by a drag that ends there.
- It goes on showing its file, zoomed as it is, until its reader closes it.
- Zoom goes to the very point under the pointer, with hardly an end (the owner: "allow higher / any zoom level").
- In a chat the wheel zooms a model or a comparison only while that has the focus, else it scrolls the chat (the owner's words).

**Speed.** A picture, a model, a table or a sound is read as it comes near the view, and never as base64 through the page: a chat with 86 pictures once stood still for seconds. A model out of view gives its graphics back and comes back as it was. Tables draw only the rows in sight.

**On another device** a model comes whole, or as eight pictures where that fails. A file crosses the relay only when its reader asks for it.

**compare_files** is send_files side by side. Synced is how it begins, and what one pane does the others of its kind do. Which mode is on is this window's memory.
