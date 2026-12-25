import { createRawSnippet, mount, unmount } from 'svelte';

type Card = ReturnType<typeof mount>;

/**
 * Keeps each file and visual of a running reply drawn once, wherever the reply comes to show it.
 * What an agent sends the user stands below its call, then where a text places it, then in the
 * answer or folded away with the work (shown-places.ts), while its reader may be turning a model,
 * hearing a sound or looking at a comparison in the file viewer: drawn anew at each place, it would
 * start over there and close the viewer. So each is drawn in a host of its own, which the place that
 * shows it now takes in. One that no place shows, as in a closed Work history, stays as it was.
 *
 * A place takes its host as the page is drawn, never by an attachment or an `$effect`, none of
 * which runs after one that failed (`growing-text.svelte.ts`). A card is mounted right after that
 * instead, outside of every effect: mounted within the effect of its first place it would be a part
 * of that, and Svelte 5.57 runs none of a card's effects any more once an update that concerned it
 * had taken that place away, so a picture that came into view was never read.
 */
export class ShownHosts {
  readonly #hosts = new Map<string, { element: HTMLElement; card: Card }>();
  /** The places of what is yet to be drawn. */
  readonly #waiting = new Map<string, Element>();
  readonly #draw: (key: string, target: HTMLElement) => Card;

  /** `draw` mounts what `key` names in `target`, for as long as the reply shows it. */
  constructor(draw: (key: string, target: HTMLElement) => Card) {
    this.#draw = draw;
  }

  /** A place that shows what `key` names. */
  place = createRawSnippet<[key: string]>((key) => ({
    render: () => '<div class="shown-place"></div>',
    setup: (place) => this.#show(key(), place),
  }));

  /** Lets go of all but `keys`: what the reply shows no more, and everything once it is gone. */
  keep(keys?: { has(key: string): boolean }) {
    for (const key of this.#waiting.keys()) if (!keys?.has(key)) this.#waiting.delete(key);
    for (const [key, { card }] of this.#hosts)
      if (!keys?.has(key)) {
        this.#hosts.delete(key);
        void unmount(card);
      }
  }

  #show(key: string, place: Element) {
    const host = this.#hosts.get(key);
    if (host) return move(host.element, place);
    const waits = this.#waiting.has(key);
    this.#waiting.set(key, place);
    if (waits) return;
    // Before the browser paints what is drawn now.
    queueMicrotask(() => {
      const place = this.#waiting.get(key);
      if (!place) return;
      this.#waiting.delete(key);
      const element = document.createElement('div');
      element.className = 'shown-host';
      place.append(element);
      this.#hosts.set(key, { element, card: this.#draw(key, element) });
    });
  }
}

/** Moves an element with the focus in it and the pages it frames, where the browser can. */
function move(element: HTMLElement, to: Element) {
  const target = to as Element & { moveBefore?(node: Node, before: Node | null): void };
  if (target.moveBefore && element.isConnected && target.isConnected)
    try {
      return target.moveBefore(element, null);
    } catch {
      // Not between these two: it moves as any element does.
    }
  target.append(element);
}
