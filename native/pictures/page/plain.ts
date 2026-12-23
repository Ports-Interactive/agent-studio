// What a scene of 1.x's dialogs shows once it is open.

/** Lets `styles` apply, and shows the page as after the click that opened what it shows, which marks
 * no button as the keyboard's. */
export function plain(styles: string) {
  document.head.append(Object.assign(document.createElement('style'), { textContent: styles }));
  (document.activeElement as HTMLElement | null)?.blur();
}

/** The fade of what a heading opens is one the page's script does not reach, to have it end. */
export const PLAIN = 'details[open]::details-content { animation: none }';
