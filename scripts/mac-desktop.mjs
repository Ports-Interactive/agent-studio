// A Mac's own windows for a check of the real app (mac-desktop.m), with what hidden-desktop.mjs has on
// Windows. A Mac has no desktop that nobody sees: the app shows on the screen, and the check moves
// neither the user's pointer nor presses keys anywhere but in the app it started, which needs none of the
// permissions macOS asks its user for.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import { connect } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** The library the app loads, built where `folder` is unless it is there and newer than its source. */
export function driver(folder = join(tmpdir(), 'agent-studio-mac-desktop')) {
  const source = fileURLToPath(new URL('mac-desktop.m', import.meta.url));
  const library = join(folder, 'mac-desktop.dylib');
  if (!existsSync(library) || statSync(library).mtimeMs < statSync(source).mtimeMs) {
    execFileSync('mkdir', ['-p', folder]);
    execFileSync(
      'clang',
      [
        ...[
          '-dynamiclib',
          '-fobjc-arc',
          '-Wno-deprecated-declarations',
          '-O1',
          source,
          '-o',
          library,
        ],
        ...['AppKit', 'Carbon', 'CoreGraphics', 'ImageIO', 'QuartzCore'].flatMap((name) => [
          '-framework',
          name,
        ]),
      ],
      { stdio: 'inherit' },
    );
  }
  return library;
}

/** Windows' virtual codes of the keys the checks press, as a Mac's keyboard has them. */
const KEYS = {
  0x08: 51,
  0x09: 48,
  0x0d: 36,
  0x1b: 53,
  0x20: 49,
  0x21: 116,
  0x22: 121,
  0x23: 119,
  0x24: 115,
  0x25: 123,
  0x26: 126,
  0x27: 124,
  0x28: 125,
  0x2e: 117,
  0x71: 120,
};
const LETTERS = {
  ...{
    A: 0,
    S: 1,
    D: 2,
    F: 3,
    H: 4,
    G: 5,
    Z: 6,
    X: 7,
    C: 8,
    V: 9,
    B: 11,
    Q: 12,
    W: 13,
    E: 14,
    R: 15,
  },
  ...{ Y: 16, T: 17, O: 31, U: 32, I: 34, P: 35, L: 37, J: 38, K: 40, N: 45, M: 46 },
  ...{ 1: 18, 2: 19, 3: 20, 4: 21, 6: 22, 5: 23, 9: 25, 7: 26, 8: 28, 0: 29 },
};
/** What is held there where Windows holds Ctrl, Alt or Shift. */
const HELD = { 0x10: 'shift', 0xa0: 'shift', 0x11: 'cmd', 0xa2: 'cmd', 0x12: 'alt', 0xa4: 'alt' };

/** What a part is called on Windows, by which the checks look for it. */
function named({ role, subrole, title, value, expanded, ...part }) {
  const roles = {
    AXButton: 'Button',
    AXPopUpButton: 'ComboBox',
    AXComboBox: 'ComboBox',
    AXCheckBox: subrole === 'AXToggle' ? 'Button' : 'CheckBox',
    AXRadioButton: subrole === 'AXTabButton' ? 'TabItem' : 'RadioButton',
    AXMenuItem: 'MenuItem',
    AXMenu: 'Menu',
    AXTextField: 'Edit',
    AXTextArea: 'Edit',
    AXLink: 'Hyperlink',
    AXStaticText: 'Text',
    AXImage: 'Image',
    AXSlider: 'Slider',
    AXList: 'List',
    AXGroup: 'Group',
  };
  const own = {
    ...part,
    role: roles[role] ?? role,
    name: title ?? '',
    native: `${role} ${subrole ?? ''}`,
  };
  // The one macOS draws itself.
  if (subrole === 'AXCloseButton') own.name = 'Close window';
  if (expanded !== undefined) own.expanded = expanded ? 'Expanded' : 'Collapsed';
  if (role === 'AXStaticText') own.name = value ?? title ?? '';
  else if (role === 'AXCheckBox') own.toggled = value ? 'On' : 'Off';
  else if (role === 'AXRadioButton') own.selected = Boolean(value);
  else if (value !== undefined) own.value = String(value);
  return own;
}

/** Runs apps that a check drives. Programs started on it get `env`. */
export function macDesktop(env) {
  const library = driver();
  const folder = mkdtempSync('/tmp/agent-studio-qa-');
  const apps = new Map();
  // The app whose windows were asked for last, which a press at a point of the screen goes to.
  let current;

  /** How an app ended, if it did. One that macOS started is no child of the check, which cannot tell how. */
  const over = (app) => {
    if (!app || app.ended || !app.opened) return app?.ended;
    try {
      process.kill(app.opened, 0);
    } catch {
      app.ended = {};
    }
    return app.ended;
  };
  /** Knows the app that listens at `socket` by its process from now on, and answers that. */
  const met = async (socket) => {
    apps.set(socket, { socket });
    const { process: id } = await ask(socket, 'app');
    const app = apps.get(socket);
    apps.delete(socket);
    app.opened = id;
    apps.set(id, app);
    return id;
  };

  /** Asks the app `process` something: answers come in the order of the requests. */
  const ask = (process, action, request = {}) => {
    const app = apps.get(process);
    if (!app) throw new Error(`No app ${process} was started here.`);
    return (app.last = (app.last ?? Promise.resolve())
      .catch(() => {})
      .then(async () => {
        // It listens as soon as it has loaded, before it shows anything.
        for (let turn = 0; !app.link; turn++) {
          if (over(app)) throw new Error(`${action}: the app has ended.`);
          app.link = await new Promise((done) => {
            const link = connect(app.socket);
            link.once('connect', () => {
              const lines = createInterface({ input: link })[Symbol.asyncIterator]();
              done({ link, lines });
            });
            link.once('error', () => done(undefined));
          });
          if (!app.link && turn > 200) throw new Error(`${action}: the app never listened.`);
          if (!app.link) await sleep(50);
        }
        app.link.link.write(`${JSON.stringify({ action, ...request })}\n`);
        const { value, done } = await app.link.lines.next();
        // What was pressed may have ended it, before it could answer.
        if (done && /^(click|press|choose)$/.test(action)) return undefined;
        if (done) throw new Error(`${action}: the app has ended.`);
        const { result, error } = JSON.parse(value);
        if (error) throw new Error(`${action}: ${error}`);
        return result;
      }));
  };
  const own = (action, request) => ask(current, action, request);
  return {
    /** Starts a program and tells its process id. */
    start: async (program, folderOf, args = []) => {
      const socket = join(folder, `${apps.size}.sock`);
      const child = spawn(program, args, {
        cwd: folderOf,
        env: { ...env, DYLD_INSERT_LIBRARIES: library, MAC_DESKTOP_SOCKET: socket },
        stdio: ['ignore', 'inherit', 'inherit'],
      });
      const app = { socket };
      child.once('exit', (code, signal) => (app.ended = { code, signal }));
      child.once('error', () => (app.ended = {}));
      apps.set(child.pid, app);
      return child.pid;
    },
    /**
     * Starts the app `bundle` as the Finder does, in the home `folderOf`, and tells its process id. One that starts
     * itself again is known by `follow`.
     */
    open: async (bundle, folderOf, args = []) => {
      const socket = join(folder, `${apps.size}.sock`);
      const own = {
        HOME: folderOf,
        DYLD_INSERT_LIBRARIES: library,
        MAC_DESKTOP_SOCKET: socket,
        MAC_DESKTOP_FOLLOWS: '1',
      };
      const given = Object.entries(own).flatMap(([name, value]) => ['--env', `${name}=${value}`]);
      execFileSync('/usr/bin/open', [
        '-n',
        ...given,
        bundle,
        ...(args.length ? ['--args', ...args] : []),
      ]);
      return met(socket);
    },
    /** The process id of what the app `process` started in its own place as it ended. */
    follow: async (process) => {
      const { socket, link } = apps.get(process);
      link?.link.destroy();
      // The one that ends answers there as well, until the other listens in its place.
      for (let turn = 0; turn < 600; turn++) {
        const id = await met(socket).catch(() => undefined);
        if (id && id !== process) return id;
        apps.get(id)?.link?.link.destroy();
        await sleep(100);
      }
      throw new Error(`The app ${process} started none in its place.`);
    },
    /** How an app ended, once it did. */
    ended: (process) => over(apps.get(process)),
    /** The windows of a process, those that are hidden or in the Dock among them. */
    windows: async (process) => {
      current = process;
      return ask(process, 'windows').catch((error) => {
        if (over(apps.get(process))) return [];
        throw error;
      });
    },
    activate: (window) => own('activate', { window }),
    type: (window, text, every = 40) => own('type', { window, text, every }),
    /** Presses a key by Windows' virtual code of it, with others held, such as 17 for what Ctrl is there. */
    press: async (window, key, held = []) => {
      const code = KEYS[key] ?? LETTERS[String.fromCharCode(key)];
      const unknown = [...(code === undefined ? [key] : []), ...held.filter((own) => !HELD[own])];
      if (unknown.length)
        throw new Error(`press: no key of a Mac is known for ${unknown.join(', ')}.`);
      return own('press', { window, key: code, held: [...new Set(held.map((own) => HELD[own]))] });
    },
    picture: (window, path) => own('picture', { window, path }),
    click: (x, y, more) => own('click', { x, y, ...more }),
    wheel: (x, y, notches) => own('wheel', { x, y, notches }),
    parts: async (window) => {
      let told = await own('parts', { window });
      // The first time wakes it in the app, which then tells it with its next frame.
      for (let turn = 0; told.length < 12 && turn < 20; turn++) {
        await sleep(100);
        told = await own('parts', { window });
      }
      return told.map(named);
    },
    place: (window, x, y, width, height) => own('place', { window, x, y, width, height }),
    /** Anything else of mac-desktop.m, of the app `process` or the one asked last. */
    ask: (action, request, process = current) => ask(process, action, request),
    close: () => {
      for (const { link } of apps.values()) link?.link.destroy();
      rmSync(folder, { recursive: true, force: true });
    },
  };
}
