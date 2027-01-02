// A Windows desktop of its own for a check of the real app (hidden-desktop.ps1): its windows never
// show on the user's screen, cover what they do or take the keyboard from them.
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

/** Opens the desktop. Programs started on it get `env`. */
export function hiddenDesktop(env) {
  const helper = spawn(
    // By its path, since `env` may name other folders to find programs in.
    join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    [
      ...['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass'],
      ...['-File', fileURLToPath(new URL('hidden-desktop.ps1', import.meta.url))],
      ...['-Desktop', `agent-studio-qa-${process.pid}`],
    ],
    { env, stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true },
  );
  const answers = createInterface({ input: helper.stdout })[Symbol.asyncIterator]();
  // Answers come in the order of the requests.
  let last = Promise.resolve();
  const ask = (action, request = {}) =>
    (last = last
      .catch(() => {})
      .then(async () => {
        helper.stdin.write(`${JSON.stringify({ action, ...request })}\n`);
        const { value, done } = await answers.next();
        if (done) throw new Error('The hidden desktop closed.');
        const { result, error } = JSON.parse(value);
        if (error) throw new Error(`${action}: ${error}`);
        return result;
      }));
  return {
    /** Starts a program and tells its process id. Its arguments are quoted each, or one text as it stands. */
    start: (program, folder, args = []) => {
      const given = typeof args === 'string' ? args : args.map((arg) => `"${arg}"`).join(' ');
      return ask('start', { program, folder, arguments: given });
    },
    /** Whether a program holds the mutex of this name. */
    held: (mutex) => ask('held', { mutex }),
    /** The names a process gave its threads. */
    threads: (process) => ask('threads', { process }),
    /** The top-level windows of a process. */
    windows: (process) => ask('windows', { process }),
    /** Every window inside one. */
    children: (window) => ask('children', { window }),
    /** Gives a window the keyboard, as a click on it does. */
    activate: (window) => ask('activate', { window }),
    /** What has the keyboard in a window's app, then the windows that hold it. */
    focused: (window) => ask('focused', { window }),
    /** Types into whatever has the keyboard, a character every `every` ms. */
    type: (window, text, every = 40) => ask('type', { window, text, every }),
    /** Presses a key by its virtual code, with others held, such as 17 for Ctrl. */
    press: (window, key, held = []) => ask('press', { window, key, held }),
    /** `ShowWindow`: 0 hides it, 4 shows it and 7 minimizes it, none activating it. */
    show: (window, command) => ask('show', { window, command }),
    picture: (window, path) => ask('picture', { window, path }),
    /** The colors a window shows at some points of the screen, each `[x, y]`, as `rrggbb`. */
    colors: (window, points) => ask('colors', { window, points: points.flat() }),
    /** The windows inside one, the one in front first. */
    stack: (window) => ask('stack', { window }),
    /** The window a click at a point of the screen reaches, then the windows that hold it. */
    hit: (x, y) => ask('hit', { x, y }),
    /**
     * Clicks at a point of the screen: whatever window lies over it takes the click. With a `process` it
     * fails where that is a window of another.
     */
    click: (x, y, process = 0) => ask('click', { x, y, process }),
    /** Moves the pointer to a point of the screen in so many steps, with what `take` took. */
    move: (x, y, steps = 1) => ask('move', { x, y, steps }),
    /**
     * Presses the left button at a point of the screen, and keeps it down until `drop`. It fails where a
     * window of another process lies there.
     */
    take: (x, y, process) => ask('take', { x, y, process }),
    drop: () => ask('drop'),
    /**
     * What a window tells assistive technology, in the order it reads it: each part's `role`,
     * `name`, place on the screen (`x`, `y`, `width`, `height`), state and `depth`. The first
     * time wakes it in the app, which then tells it with its next frame.
     */
    parts: (window) => ask('parts', { window }),
    /** Turns the wheel over a point of the screen, down where `notches` is negative. */
    wheel: (x, y, notches) => ask('wheel', { x, y, notches }),
    /** Moves and sizes a window without activating it. */
    place: (window, x, y, width, height) => ask('place', { window, x, y, width, height }),
    close: () => helper.stdin.end(),
  };
}
