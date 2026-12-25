/**
 * The files a chat's replies show, connected so the viewer steps from one to the next, and the
 * images each call returned, which it steps through on their own.
 *
 * Each image and model registers the element that places it in the chat, and the viewer
 * orders them as the page does: reply by reply, and within a reply where each group's marker
 * stands. The chat renders every message, so its order is the conversation's.
 *
 * One viewer is drawn beside the chat (`FileViewer.svelte`), never inside what shows a file. A
 * running reply folds, moves and closes its calls as it goes on, and an open dialog drawn inside
 * one went with it: moved, it lay under the composer and answered no Escape; hidden, it still
 * held everything else in the window inert with nothing to see or close, until a reload
 * (2026-12-20: "it eventually breaks the app and it freezes everything until I reload").
 */
import { getContext, setContext, type Snippet } from 'svelte';
import { SvelteMap } from 'svelte/reactivity';
import type { ToolOutputImageInfo } from './tool-output';

type Described = {
  /** The file's name, as the reply gave it. */
  name: string;
  /** Its dimensions and size, or its format and size, as the chat shows them. */
  label: string;
  /** The caption of the group it came in. */
  caption?: string;
};
export type ViewedImage = Described & {
  kind: 'image';
  runId: string;
  toolId: string;
  connectionId?: string;
  info: ToolOutputImageInfo;
  alt: string;
};
export type ViewedModel = Described & {
  kind: 'model';
  /** The model at full size, drawn by its inline view, which keeps its animation and turn. */
  view: Snippet;
  /** Tells the inline view the viewer shows its model, so it gives up its scene meanwhile. */
  shown(showing: boolean): void;
};
/** Files compared side by side, which the viewer shows together as one of the chat's files. */
export type ViewedComparison = Described & {
  kind: 'comparison';
  /** Every pane at full size, drawn by the comparison in the chat. */
  view: Snippet;
  /** Tells the comparison the viewer shows it, so its models give up their scenes meanwhile. */
  shown(showing: boolean): void;
};
/** A table, a document, a video or a sound, which its card in the chat draws at full size too. */
export type ViewedPage = Described & {
  kind: 'table' | 'document' | 'video' | 'audio';
  /** The file at full size, drawn by its card, which keeps what it already read. */
  view: Snippet;
  /** Tells the card the viewer shows its file, so a video in the chat pauses meanwhile. */
  shown(showing: boolean): void;
};
export type ViewedFile = ViewedImage | ViewedModel | ViewedComparison | ViewedPage;

/** What names a picture wherever the chat shows it: the call that kept it, and its place there. */
export const pictureId = ({ runId, toolId, info }: ViewedImage) =>
  `${runId}\n${toolId}\n${info.index}`;

type Placed = {
  describe: () => ViewedFile;
  /** Names the files it is stepped through with: none for the files the chat's replies show. */
  among?: () => string;
};

export class FileViewer {
  readonly #files = new SvelteMap<Element, Placed>();
  /** Where the shown file stands in the chat, while the viewer is open. */
  current = $state<Element>();
  /**
   * How often a file was asked for. A dialog reports that it closed a moment after it did (40 ms
   * in WebView2 158), so a file opened in between finds the last one still current, and only
   * this count tells the viewer to show its dialog again.
   */
  opened = $state(0);
  /** The picture on show, where the chat last showed it (`keep`). */
  #kept?: { at: Element; picture: ViewedImage; among?: string };

  /**
   * An attachment registering the file `describe` returns where its element stands; the element
   * leaving the page removes it. The description is read when needed, so a file whose details
   * change, as a table's do as its rows arrive, stays registered as it was: registering it again
   * would leave the open viewer without its file for a moment, which closed and reopened it.
   * `among` names the files it is stepped through with, as a call's own images are; without it,
   * they are the files the chat's replies show.
   */
  attach(describe: () => ViewedFile, among?: () => string) {
    return (element: Element) => {
      const placed = { describe, among };
      this.#files.set(element, placed);
      return () => {
        if (this.#files.get(element) === placed) this.#files.delete(element);
      };
    };
  }
  file(element: Element | undefined): ViewedFile | undefined {
    if (!element) return;
    const placed = this.#files.get(element);
    if (placed) return placed.describe();
    return this.#kept?.at === element ? this.#kept.picture : undefined;
  }
  /**
   * The files the one on show is stepped through with, in the order the chat shows them: none for
   * one that folded away with its reply's work, and of the replies' none in a closed Work history.
   */
  ordered(): Element[] {
    const shown = this.current?.isConnected && this.#files.get(this.current);
    if (!shown) return [];
    const among = shown.among?.();
    const shows = (element: Element) =>
      element.isConnected &&
      (among !== undefined ||
        element === this.current ||
        !element.closest('details:not([open])'));
    return [...this.#files]
      .filter(([element, placed]) => placed.among?.() === among && shows(element))
      .map(([element]) => element)
      .sort((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));
  }
  /**
   * Keeps the picture on show, `file`, until the reader closes it, though its place in the chat
   * goes: a reply that ends closes its Work history, and one that sends another image draws the two
   * as a gallery. The viewer goes on from where the chat shows it now, if it does. Any other file is
   * drawn by its own card, and goes with it.
   */
  keep(file: ViewedFile | undefined) {
    const at = this.current;
    if (!at || file?.kind !== 'image') {
      this.#kept = undefined;
      return;
    }
    const placed = this.#files.get(at);
    if (placed) {
      this.#kept = { at, picture: file, among: placed.among?.() };
      return;
    }
    const again = [...this.#files].find(([, { describe, among }]) => {
      if (among?.() !== this.#kept?.among) return false;
      const other = describe();
      return other.kind === 'image' && pictureId(other) === pictureId(file);
    });
    if (again) this.current = again[0];
  }
  /** Opens the file whose element holds `from`, such as the button that was clicked. */
  open(from: Element) {
    for (let element: Element | null = from; element; element = element.parentElement)
      if (this.#files.has(element)) {
        this.current = element;
        this.opened++;
        return;
      }
  }
  step(by: number) {
    const order = this.ordered();
    const index = this.current ? order.indexOf(this.current) : -1;
    if (index >= 0 && order[index + by]) this.current = order[index + by];
  }
  close() {
    this.current = undefined;
  }
}

const key = Symbol('file-viewer');
/** Connects the files shown below this component; the viewer itself is rendered beside them. */
export function provideFileViewer(viewer = new FileViewer()) {
  return setContext(key, viewer);
}
export function fileViewer(): FileViewer | undefined {
  return getContext(key);
}
