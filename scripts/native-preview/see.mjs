// Looks at the preview (build.sh, data.mjs) on a desktop nobody sees: node scripts/native-preview/see.mjs <folder> step …
// Pictures and lists of parts go into artifacts/preview/<folder>; they show the user's own chats, and stay there.
// A step is one of these:
//   pic:<name>    pictures the window            parts:<name>   writes what assistive technology is told of it
//   click:<name>  clicks what is called so, or begins so      key:<code>[+<held>]  presses a key, as 75+17 for Ctrl K
//   type:<text>   wait:<ms>   wheel:<notches>, up where positive   size:<w>x<h>, in the display's pixels
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { hiddenDesktop } from '../hidden-desktop.mjs';

const [folder, ...steps] = process.argv.slice(2);
const root = resolve(import.meta.dirname, '../../artifacts/preview');
const out = join(root, folder);
mkdirSync(out, { recursive: true });
// Nothing of the session this runs in reaches the app.
const own = /^(CLAUDE|ANTHROPIC|CODEX|AGENT_STUDIO|GEMINI|GOOGLE|WSLENV|TAURI|CARGO|NATIVE_)/i;
const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !own.test(name)));
const desktop = hiddenDesktop(env);
const began = Date.now();
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const says = (...what) =>
  console.log(((Date.now() - began) / 1000).toFixed(1).padStart(6), ...what);
const app = await desktop.start(join(root, 'agent-studio-revamp-preview.exe'), root);
let size = [1820, 1815];

const DOES = {
  async pic(id, name) {
    await desktop.picture(id, join(out, `${name}.png`));
    says('pictured', name);
  },
  async parts(id, name) {
    const all = await desktop.parts(id);
    const place = (part) => `[${part.x},${part.y} ${part.width}x${part.height}]`;
    const line = (part) =>
      `${'  '.repeat(part.depth ?? 0)}${part.role} ${part.name ?? ''} ${place(part)}`;
    writeFileSync(join(out, `${name}.txt`), all.map(line).join('\n'));
    says('parts', all.length);
  },
  async click(id, name) {
    const all = (await desktop.parts(id)).filter((part) => part.width > 0);
    const to =
      all.find((part) => part.name === name) ?? all.find((part) => part.name?.startsWith(name));
    if (!to) return says('there is no', name);
    await desktop.click(Math.round(to.x + to.width / 2), Math.round(to.y + to.height / 2));
    await sleep(900);
    says('clicked', to.role, to.name.slice(0, 60));
  },
  async key(id, what) {
    const [key, ...held] = what.split('+').map(Number);
    await desktop.activate(id);
    await desktop.press(id, key, held);
    await sleep(400);
  },
  // Only a window with the keyboard hears what is typed, which nothing gives it on that desktop.
  async type(id, text) {
    await desktop.activate(id);
    await desktop.type(id, text);
  },
  wait: (_, ms) => sleep(Number(ms)),
  async wheel(_, notches) {
    await desktop.wheel(Math.round(size[0] / 2), Math.round(size[1] / 2), Number(notches));
    await sleep(700);
  },
  async size(id, to) {
    size = to.split('x').map(Number);
    await desktop.place(id, 0, 0, ...size);
    await sleep(600);
  },
};

try {
  let window;
  while (!window) {
    window = (await desktop.windows(app)).find((one) => one.visible && /Preview/.test(one.title));
    if (!window && Date.now() - began > 60_000) throw new Error('no window');
    if (!window) await sleep(150);
  }
  says('window', window.title, `${window.width}x${window.height}`);
  await desktop.place(window.window, 0, 0, ...size);
  await desktop.activate(window.window);
  await sleep(2500);
  for (const step of steps) {
    const [kind, ...rest] = step.split(':');
    await DOES[kind](window.window, rest.join(':'));
  }
} catch (error) {
  says('FAILED', error.message);
  process.exitCode = 1;
} finally {
  // The app this started, and no other.
  try {
    process.kill(app);
  } catch {
    // It ended by itself.
  }
  desktop.close();
}
