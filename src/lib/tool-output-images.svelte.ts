import { untrack } from 'svelte';
import { whenNear } from './model-viewer';
import { createFetchCache, toolOutputImageUrl } from './tool-output';
import { keptImageFile, readToolOutputImage } from './transport';

// What a window shows of the images it already loaded, bounded so a long run of screenshots
// cannot pile up: the URL of a file this computer keeps, whose bytes the window's own image cache
// holds, or the bytes read from another computer. The chat's thumbnails and the file viewer share
// them, so opening an image reads nothing again.
const images = createFetchCache<string>((src) => src.length * 2, {
  entries: 64,
  bytes: 96_000_000,
});

/** An image a call kept on the computer that ran it. */
export type KeptImageSource = {
  runId: string;
  toolId: string;
  index: number;
  connectionId?: string;
};
const imageKey = ({ runId, toolId, index }: KeptImageSource) => `${runId}\n${toolId}\n${index}`;

/** Whether the window loads an image from this URL. */
function loads(url: string): Promise<boolean> {
  return new Promise((done) => {
    const image = new Image();
    image.onload = () => done(true);
    image.onerror = () => done(false);
    image.src = url;
  });
}

/**
 * What an img shows of a kept image: this computer's window loads its own file by URL, which the
 * browser fetches and decodes as it does any picture, and another device reads the image through
 * the relay. A file here that does not load is read too, which tells why.
 */
async function load(source: KeptImageSource): Promise<string> {
  const file = keptImageFile(source);
  if (file && (await loads(file))) return file;
  const { runId, toolId, index, connectionId } = source;
  return toolOutputImageUrl(await readToolOutputImage(runId, toolId, index, connectionId));
}

export function loadKeptImage(source: KeptImageSource): Promise<string> {
  return images.get(imageKey(source), () => load(source));
}

/**
 * One kept image, loaded while the component that creates it lives, once its place comes near the
 * view (`watch`), as a model's or a document's does: a chat that shows hundreds of them loads those
 * the reader sees, rather than all of them as it opens.
 */
export class KeptImage {
  /** What the image's img shows, once loaded. */
  src = $state<string>();
  error = $state('');
  #attempt = $state(0);
  #near = $state(false);

  constructor(source: () => KeptImageSource) {
    // An image this window already loaded shows at once, as the file viewer opens it from the
    // chat's thumbnail, rather than a moment later; it was near the view, so its next source
    // loads at once too.
    this.src = images.peek(imageKey(source()));
    this.#near = this.src !== undefined;
    // Only the image's identity selects it; relay updates of the call do not reload it.
    const key = $derived.by(() => imageKey(source()));
    $effect(() => {
      void key;
      void this.#attempt;
      if (!this.#near) return;
      let live = true;
      this.error = '';
      untrack(() => loadKeptImage(source())).then(
        (value) => {
          if (live) this.src = value;
        },
        (reason) => {
          if (live) this.error = String(reason instanceof Error ? reason.message : reason);
        },
      );
      return () => {
        live = false;
      };
    });
  }

  /** Watches the image's placeholder, and loads the image once it comes near the view. */
  watch = (placeholder: HTMLElement) =>
    whenNear(placeholder, () => {
      this.#near = true;
    });

  retry() {
    this.#attempt++;
  }
}
