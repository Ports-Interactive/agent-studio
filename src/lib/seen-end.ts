// A conversation follows its end once its reader scrolls there, and a running reply moves that end
// on while they do. The browser carries a turn of the wheel, a scrolling key or a press on the
// scrollbar's track smoothly to where the end was at that moment, so what arrived in the tenths of
// a second it took left the reader a line or two above the new end, not following it (reported
// 2026-12-06: a running chat scrolled all the way down came back where it had been left instead of
// at its end). So the end that counts is the one the reader saw when they last asked to go down.

/** How long a conversation may still move after the reader asked, with room to spare. */
const CARRIES = 1000;
/** Nobody answers to what has been on screen for less. */
const REACTION = 150;
/** How long what the reader opened may take to load. */
const LOADS = 300;
/** Within this many pixels of the end is at the end. */
const AT_END = 2;

export interface SeenEnd {
  /** From now on the conversation scrolls as far down as `range`. */
  note(range: number, now?: number): void;
  /** The reader asked to go down at `time`, when the conversation scrolled as far as `range`. */
  down(range: number, time: number): void;
  /** The reader turned back up. */
  up(): void;
  /** Whether scrolling down to `top` brought the reader to the end they saw as they asked. */
  reached(top: number, now?: number): boolean;
  /**
   * The reader opened or closed something: what moves the end for a moment is what they asked for,
   * not something that arrived as they scrolled.
   */
  toggled(now?: number): void;
  /**
   * The conversation was scrolled `by` pixels to keep what it shows in its place, as when a panel
   * beside it makes it narrower: the ends the reader saw are as much further down.
   */
  moved(by: number): void;
  /** Another conversation is shown. */
  clear(): void;
}

/** Whether a scrolling conversation shows its end. */
export const atEnd = (scroll: HTMLElement) =>
  scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop < AT_END;

const DOWN_KEYS = new Set(['ArrowDown', 'PageDown', 'End', ' ']);
const UP_KEYS = new Set(['ArrowUp', 'PageUp', 'Home']);

/**
 * Which way a key scrolls the conversation, if it does: one pressed in it or with focus nowhere. In
 * a field it moves the caret, and Space presses the control it is on.
 */
export function scrollsBy(event: KeyboardEvent, scroll: HTMLElement): 'up' | 'down' | undefined {
  const { target, key, shiftKey } = event;
  const up = UP_KEYS.has(key) || (key === ' ' && shiftKey);
  if (!(up || (DOWN_KEYS.has(key) && !shiftKey)) || !(target instanceof Element)) return undefined;
  const scrolls =
    target === scroll ||
    target === target.ownerDocument.body ||
    (key !== ' ' &&
      scroll.contains(target) &&
      !target.closest('input, textarea, select, [contenteditable]'));
  return scrolls ? (up ? 'up' : 'down') : undefined;
}

// Whether the wheel over `target`, or a key pressed there, first scrolls something in the
// conversation, such as a long output.
function scrollsWithin(scroll: HTMLElement, target: EventTarget | null) {
  if (!(target instanceof Element) || !scroll.contains(target)) return false;
  for (let inner: Element | null = target; inner && inner !== scroll; inner = inner.parentElement)
    if (
      inner.scrollHeight - inner.clientHeight - inner.scrollTop >= 1 &&
      /auto|scroll/.test(getComputedStyle(inner).overflowY)
    )
      return true;
  return false;
}

/**
 * Tells `end` whenever the reader asks to go down or turns back up in `scroll`: with the wheel, a
 * key, or the scrollbar, whose track scrolls a page at a time. `down` runs after the wheel or a key
 * asked, since a conversation that cannot go further down reports no scroll.
 */
export function watchReader(scroll: HTMLElement, end: SeenEnd, down: () => void) {
  const asked = (event: Event) =>
    end.down(scroll.scrollHeight - scroll.clientHeight, event.timeStamp);
  const goDown = (event: Event) => {
    if (event.defaultPrevented || scrollsWithin(scroll, event.target)) return;
    asked(event);
    down();
  };
  const wheel = (event: WheelEvent) => {
    if (event.ctrlKey || !event.deltaY) return;
    if (event.deltaY < 0) end.up();
    else goDown(event);
  };
  const key = (event: KeyboardEvent) => {
    if (scrollsBy(event, scroll) === 'down') goDown(event);
  };
  const press = (event: PointerEvent) => {
    if (event.target === scroll && event.offsetX >= scroll.clientWidth) asked(event);
  };
  // Passive, so a busy main thread never delays the start of a scroll.
  scroll.addEventListener('wheel', wheel, { passive: true });
  scroll.addEventListener('pointerdown', press, { passive: true });
  // With focus nowhere, keys scroll the conversation too.
  window.addEventListener('keydown', key);
  return () => {
    scroll.removeEventListener('wheel', wheel);
    scroll.removeEventListener('pointerdown', press);
    window.removeEventListener('keydown', key);
  };
}

export function createSeenEnd(): SeenEnd {
  // Where the end was lately, oldest first, each from its time until the next one's.
  let ends: { range: number; from: number }[] = [];
  let asked = -Infinity;
  let loaded = -Infinity;
  function note(range: number, now = performance.now()) {
    if (now < loaded) ends = [];
    else if (ends.at(-1)?.range === range) return;
    ends.push({ range, from: now });
    // Only what a scroll under way can still ask about.
    while (ends.length > 1 && ends[1].from <= now - CARRIES - REACTION) ends.shift();
  }
  return {
    note,
    down(range, time) {
      note(range, time);
      asked = time;
    },
    up() {
      asked = -Infinity;
    },
    reached(top, now = performance.now()) {
      if (now - asked > CARRIES) return false;
      for (let i = ends.length - 1; i >= 0; i--) {
        if (ends[i].range - top < AT_END) return true;
        if (ends[i].from <= asked - REACTION) return false;
      }
      return false;
    },
    toggled(now = performance.now()) {
      ends = [];
      loaded = now + LOADS;
    },
    moved(by) {
      for (const end of ends) end.range += by;
    },
    clear() {
      ends = [];
      asked = loaded = -Infinity;
    },
  };
}
