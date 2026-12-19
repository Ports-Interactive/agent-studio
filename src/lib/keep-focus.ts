/**
 * Keeps focus where it is as something is pressed: the `mousedown` handler of an option whose list
 * closes once focus leaves it, or of an open picker's own button. `mousedown` is the event that
 * moves focus. Cancelling `pointerdown` in its place leaves that to the browser, and iOS 27 sends a
 * tap's mouse events all the same (WebKit bug 329600, still in 27.3): every list on a phone closed
 * before the click that chooses from it.
 */
export function keepFocus(event: MouseEvent) {
  event.preventDefault();
}
