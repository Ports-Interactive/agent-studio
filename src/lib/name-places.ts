import type { Attachment } from 'svelte/attachments';

/** After so many names the light comes over them at the same time again: it takes 4.2s to, and 0.14s to the next name. */
const ROUND = 30;

/**
 * Tells the light over each name at work of a list (RowTitle.svelte) how far down that the name stands, by which it
 * comes there a little later than to the one above and goes down the list at a slant: by the order of the names alone,
 * and anew as rows come, go or move, before the next frame shows.
 */
export const placesNames: Attachment<HTMLElement> = (list) => {
  function place() {
    let above = -1;
    for (const own of list.querySelectorAll<HTMLElement>('.row-title, .row-sweep'))
      if (own.classList.contains('row-title')) above++;
      else own.style.setProperty('--place', String(above % ROUND));
  }
  place();
  const rows = new MutationObserver(place);
  rows.observe(list, { childList: true, subtree: true });
  return () => rows.disconnect();
};
