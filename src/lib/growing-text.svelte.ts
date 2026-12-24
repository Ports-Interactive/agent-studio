import { createRawSnippet } from 'svelte';

/**
 * Text that is still being written: the sanitized HTML `renderMarkdown` made of it, in a box with
 * the classes `kind`, whose clicks `click` takes. Each version changes only what differs from the
 * one before. `{@html}` makes every element anew at each word, which takes a code block back to the
 * start of the line its reader scrolled along, drops the text they selected and loses a press on
 * Copy that a word arrives during.
 *
 * It is drawn with the rest of the page (`$effect.pre`), never by an attachment or an `$effect`.
 * Those run one after another once the page is drawn, and none does after one that failed: a chat
 * opened in the same update as something else failed showed all of its running reply's comments and
 * reasoning blank until it was opened again (2026-12-22).
 */
export const growing = createRawSnippet<
  [html: string, kind: string, click: (event: MouseEvent) => void]
>((html, kind, click) => ({
  render: () => '<div></div>',
  setup(element) {
    element.className = kind();
    element.addEventListener('click', (event) => click()(event as MouseEvent));
    $effect.pre(() => {
      const next = document.createElement('template');
      next.innerHTML = html();
      redraw(element, next.content);
    });
  },
}));

/** Gives `shown` what `next` holds, keeping each of its own nodes that can become one of them. */
function redraw(shown: Node, next: Node) {
  let place = shown.firstChild;
  for (const node of [...next.childNodes]) {
    // Nearly all of a long text stays as it is.
    if (place?.isEqualNode(node)) {
      place = place.nextSibling;
      continue;
    }
    // A block's controls come before its code once its fence closes, and go again when the line
    // that closed it turns out to go on, so the code may also stand one place further.
    const kept = [place, place?.nextSibling].find((own) => own && becomes(own, node));
    if (!kept) {
      shown.insertBefore(node, place);
      continue;
    }
    if (kept !== place) place?.remove();
    if (kept instanceof CharacterData) rewrite(kept, node.nodeValue ?? '');
    else redraw(kept, node);
    place = kept.nextSibling;
  }
  while (place) {
    const rest = place.nextSibling;
    place.remove();
    place = rest;
  }
}

/** Whether a node becomes `next` by changing only what it holds. */
function becomes(own: Node, next: Node) {
  if (own.nodeName !== next.nodeName) return false;
  if (!(own instanceof Element) || !(next instanceof Element)) return true;
  return (
    own.attributes.length === next.attributes.length &&
    [...own.attributes].every(({ name, value }) => next.getAttribute(name) === value)
  );
}

/** Changes a text from where its two versions part, so a selection before that stays. */
function rewrite(own: CharacterData, text: string) {
  const was = own.data;
  let same = 0;
  while (same < was.length && was[same] === text[same]) same++;
  own.replaceData(same, was.length - same, text.slice(same));
}
