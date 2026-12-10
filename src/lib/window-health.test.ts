import { describe, expect, it } from 'vitest';
import { framePatience, watchWindowHealth } from './window-health';

function watch(options: { longTasks?: boolean } = {}) {
  let clock = 0;
  const frames: (() => void)[] = [];
  const listeners = new Map<string, EventListener>();
  let addLongTask: ((ms: number) => void) | undefined;
  let longTasksStopped = false;
  let focused = true;
  const health = watchWindowHealth({
    frame: (run) => void frames.push(run),
    now: () => clock,
    target: {
      addEventListener: (type: string, listener: EventListenerOrEventListenerObject) =>
        void listeners.set(type, listener as EventListener),
      removeEventListener: (type: string) => void listeners.delete(type),
    } as Pick<Window, 'addEventListener' | 'removeEventListener'>,
    focused: () => focused,
    longTasks:
      options.longTasks === false
        ? () => undefined
        : (add) => {
            addLongTask = add;
            return () => (longTasksStopped = true);
          },
  });
  return {
    health,
    frames,
    listeners,
    later: (ms = 5000) => (clock += ms),
    /** Draws a frame: every frame asked for runs. */
    draw: () => frames.splice(0).forEach((run) => run()),
    input: (type: string) => listeners.get(type)?.(new Event(type)),
    longTask: (ms: number) => addLongTask?.(ms),
    blur: () => (focused = false),
    longTasksStopped: () => longTasksStopped,
  };
}

describe('window health', () => {
  it('tells whether a frame was drawn since the check-in before asked for one', () => {
    const w = watch();
    // Nothing was asked for before the first check-in.
    expect(w.health.take(true).painted).toBeNull();
    expect(w.frames).toHaveLength(1);
    w.later();
    w.draw();
    expect(w.health.take(true).painted).toBe(true);
    // No frame for a whole check-in: the window draws nothing.
    w.later();
    expect(w.health.take(true).painted).toBe(false);
    // A frame drawn late still counts for the check-in after it.
    w.draw();
    w.later();
    expect(w.health.take(true).painted).toBe(true);
  });

  it('cannot tell yet when the check-in comes too soon after asking, and keeps waiting', () => {
    const w = watch();
    w.health.take(true);
    w.later(framePatience - 1);
    expect(w.health.take(true).painted).toBeNull();
    // The same frame is still awaited, not asked for again.
    expect(w.frames).toHaveLength(1);
    w.later(1);
    expect(w.health.take(true).painted).toBe(false);
  });

  it('asks for no frame while hidden and judges none drawn across hiding', () => {
    const w = watch();
    w.health.take(true);
    w.later();
    // Hidden by this check-in: what it drew meanwhile cannot be told.
    expect(w.health.take(false).painted).toBeNull();
    w.later();
    expect(w.health.take(false).painted).toBeNull();
    expect(w.frames).toHaveLength(1);
    // Shown again, it asks anew.
    w.later();
    expect(w.health.take(true).painted).toBeNull();
    expect(w.frames).toHaveLength(2);
  });

  it('counts the input and the long tasks since the last check-in, and focus', () => {
    const w = watch();
    for (const type of ['pointerdown', 'pointermove', 'pointermove', 'keydown', 'wheel'])
      w.input(type);
    w.longTask(120);
    w.longTask(80);
    expect(w.health.take(true)).toMatchObject({ inputs: 5, busyMs: 200, focused: true });
    w.blur();
    expect(w.health.take(true)).toMatchObject({ inputs: 0, busyMs: 0, focused: false });
    w.health.stop();
    expect(w.listeners.size).toBe(0);
    expect(w.longTasksStopped()).toBe(true);
  });

  it('says nothing of busy time where the engine reports no long tasks', () => {
    const w = watch({ longTasks: false });
    expect(w.health.take(true).busyMs).toBeNull();
  });
});
