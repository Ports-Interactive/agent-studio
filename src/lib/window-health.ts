// What this window tells the desktop app about itself with each check-in (requested 2026-12-09,
// after its picture froze and took no input while the page, the app and two replies ran on, and
// nothing said why): whether it drew a frame since the last check-in, how long it was busy, how
// much input reached it and whether it had focus. The app keeps ten minutes of it for its
// diagnostics and builds again a window that stops drawing while in use
// (src-tauri/src/window_health.rs, docs/standards/diagnostics.md). It costs one animation frame
// asked for per check-in and a counter per input event: nothing runs at every frame.

export type WindowHealth = {
  /**
   * Whether a frame was drawn since the last check-in asked for one: null when none was asked
   * for, as while hidden, or too short a time ago to tell.
   */
  painted: boolean | null;
  /** Milliseconds of long tasks since the last check-in, where the engine reports them. */
  busyMs: number | null;
  /** Presses, pointer moves, keys and wheel turns that reached the window since then. */
  inputs: number;
  focused: boolean;
};

/** How long a frame asked for may take before none drawn means the window draws nothing. */
export const framePatience = 1000;

const inputEvents = ['pointerdown', 'pointermove', 'keydown', 'wheel'] as const;

type Target = Pick<Window, 'addEventListener' | 'removeEventListener'>;

/** Watches this window between check-ins; `take` gives what happened since the last one. */
export function watchWindowHealth(
  options: {
    frame?: (run: () => void) => void;
    now?: () => number;
    target?: Target;
    focused?: () => boolean;
    longTasks?: (add: (ms: number) => void) => (() => void) | undefined;
  } = {},
): { take: (shown: boolean) => WindowHealth; stop: () => void } {
  const frame = options.frame ?? ((run: () => void) => void requestAnimationFrame(run));
  const now = options.now ?? (() => performance.now());
  const target = options.target ?? window;
  const focused = options.focused ?? (() => document.hasFocus());
  let askedAt: number | undefined;
  let drawn = false;
  let inputs = 0;
  const counted = () => void inputs++;
  for (const type of inputEvents)
    target.addEventListener(type, counted, { capture: true, passive: true });
  let busy: number | null = null;
  const stopLongTasks = (options.longTasks ?? observeLongTasks)((ms) => (busy = (busy ?? 0) + ms));
  if (stopLongTasks) busy = 0;
  return {
    take(shown) {
      const at = now();
      let painted: boolean | null = null;
      if (askedAt !== undefined) {
        if (drawn) {
          painted = true;
          askedAt = undefined;
        } else if (!shown) {
          // Hidden now: what it drew meanwhile cannot be told.
          askedAt = undefined;
        } else if (at - askedAt >= framePatience) {
          painted = false;
          askedAt = undefined;
        }
      }
      if (shown && askedAt === undefined) {
        askedAt = at;
        drawn = false;
        frame(() => (drawn = true));
      }
      const health = { painted, busyMs: busy, inputs, focused: focused() };
      inputs = 0;
      if (busy !== null) busy = 0;
      return health;
    },
    stop() {
      for (const type of inputEvents) target.removeEventListener(type, counted, { capture: true });
      stopLongTasks?.();
    },
  };
}

/** Adds up the page's long tasks where the engine reports them (Chromium; not WebKit). */
function observeLongTasks(add: (ms: number) => void): (() => void) | undefined {
  if (
    typeof PerformanceObserver === 'undefined' ||
    !PerformanceObserver.supportedEntryTypes?.includes('longtask')
  )
    return undefined;
  const observer = new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) add(entry.duration);
  });
  observer.observe({ type: 'longtask' });
  return () => observer.disconnect();
}
