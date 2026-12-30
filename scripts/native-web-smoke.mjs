// Native check of the 2.0 window as the system has it: real windows, on a Windows desktop of their own
// (hidden-desktop.mjs) or on a Mac's screen, what a user does sent as the system sends it. The app's
// window over the sample world (`whole`): what moves and sizes it and its own buttons, an input method,
// menus, a page beneath what opens, and displays of other scales. A chat whose reply goes on while its
// window is covered, minimized or hidden, which is at its end as that comes back (`returns`). Then its web
// content, with artifacts, visuals, screens, a model and a video in web views beneath windows: colors, the
// pointer, the keyboard, the wheel, stills under dialogs and out of sight, whether pages made with the kit
// follow another look, how a long chat of visuals scrolls, a visual that its reply takes along, a page that
// opens as large as the window, one that comes back once its reader closed it and one on a claude.ai served
// here that another chat publishes (`opens`), what the files of a reply do, how soon a video plays once it is
// pressed, and how long a photo of 24 megapixels takes to show (native/pictures/window/checks.rs).
//
//   node scripts/native-web-smoke.mjs [frame] [whole] [returns] [colors] [pages] [made] [chat] [opens]
//     [files] [photo] [pace] [--scale 1.5] [--built]
//
// `pace` measures frames: run it with nothing else at work on the computer. NATIVE_PROFILE=dev runs a
// development build, for what is not measured.
//
// On a Mac the windows show on the screen and have the keyboard, so nobody can work there meanwhile. `whole` and
// `returns` are left out, which are of Windows' own (native-window-smoke.mjs has the window there), and there are
// six more: two fingers over pages (`strokes`), a menu over one (`covered`), presses on a video and the full
// screen (`films`), Undo with a field in each of two pages (`fields`), a hundred pages that come and go
// (`many`), and what a page of a site has saved (`saves`). The windows show everything smaller, for the scenes to fit a laptop's screen: `--scale` says in how
// many of the display's pixels one of a scene shows. The samples are made with Edge: NATIVE_SAMPLES names a folder
// of them that another computer made (artifacts/native-samples).
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer as createProxy } from 'node:http';
import { createServer } from 'node:https';
import { connect } from 'node:net';
import { homedir, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { makeSamples } from '../native/pictures/samples.mjs';
import { hiddenDesktop } from './hidden-desktop.mjs';

const onMac = process.platform === 'darwin';
if (!onMac && process.platform !== 'win32') throw new Error('This check needs Windows or a Mac.');
const root = resolve(import.meta.dirname, '..');
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'native/target');
const profile = process.env.NATIVE_PROFILE ?? 'pictures';
const out = join(root, 'artifacts/native-web-qa');
const args = process.argv.slice(2);
const at = args.indexOf('--scale');
const scale = at < 0 ? (onMac ? '1.3' : '1.5') : args.splice(at, 2)[1];
const built = args.includes('--built');
const checks = args.filter((name) => name !== '--built');
/** How long it may all take, in milliseconds. */
const LONGEST = 600_000;

/** Deletes a folder, once the browser that had it open has ended: that of the run before this one as well. */
async function gone(folder) {
  for (let left = 40; ; left--) {
    try {
      return rmSync(folder, { recursive: true, force: true });
    } catch (error) {
      if (!left) throw error;
      await new Promise((next) => setTimeout(next, 250));
    }
  }
}

if (!built)
  execFileSync(
    'cargo',
    ['build', '--profile', profile, '--features', 'checks', '--bin', 'native-checks'],
    { cwd: join(root, 'native'), stdio: 'inherit' },
  );
await gone(out);
mkdirSync(out, { recursive: true });

// claude.ai, whose page is painted with the other color each time it loads (opens.rs). Its certificate is
// this run's own, and so is the browser profile of the account that shows it.
const own = mkdtempSync(join(tmpdir(), 'native-web-qa-'));
const [key, certificate] = ['key.pem', 'certificate.pem'].map((name) => join(own, name));
const git = () => execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim();
execFileSync(
  onMac ? '/usr/bin/openssl' : join(resolve(git(), '../..'), 'bin/openssl.exe'),
  [
    ...['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-subj', '/CN=claude.ai'],
    ...['-keyout', key, '-out', certificate],
  ],
  { stdio: 'pipe' },
);
let loads = 0;
/** What the browser calls itself to the site. */
let browser = '';
/** A file the site's page has saved, full of its own name: one comes slowly, and another breaks off halfway. */
function save(name, response) {
  const bytes = Buffer.from(name.repeat(20_000));
  response.writeHead(200, { 'content-type': 'text/csv', 'content-length': bytes.length });
  response.write(bytes.subarray(0, bytes.length / 2));
  const breaks = name.startsWith('Breaks');
  setTimeout(
    () => (breaks ? response.destroy() : response.end(bytes.subarray(bytes.length / 2))),
    1500,
  );
}
const site = createServer(
  { key: readFileSync(key), cert: readFileSync(certificate) },
  (request, response) => {
    browser = request.headers['user-agent'];
    if (request.url.startsWith('/saves/'))
      return save(decodeURIComponent(request.url.slice('/saves/'.length)), response);
    if (request.url === '/saves') {
      const own = `const save = (name) => { const link = document.createElement('a');
        link.href = '/saves/' + encodeURIComponent(name); link.download = name; link.click(); }`;
      response.writeHead(200, { 'content-type': 'text/html' });
      return response.end(`<!doctype html><title>Saves</title><script>${own}</script>Files`);
    }
    if (!request.url.startsWith('/code/artifact/')) return response.writeHead(404).end();
    const color = loads++ % 2 ? 'rgb(40,190,90)' : 'rgb(190,40,200)';
    response.writeHead(200, { 'content-type': 'text/html' });
    response.end(`<!doctype html><title>Painted</title><style>html{background:${color}}</style>`);
  },
);
await new Promise((ready) => site.listen(0, '127.0.0.1', ready));
// WebKit is led there by a proxy, for whatever it asks (native/src/web/webkit/played.rs).
const proxy = createProxy((_, response) => response.writeHead(404).end());
proxy.on('connect', (_, asks) => {
  const played = connect(site.address().port, '127.0.0.1', () => {
    asks.write('HTTP/1.1 200 Connection Established\r\n\r\n');
    played.pipe(asks).pipe(played);
  });
  for (const end of [asks, played]) end.on('error', () => (asks.destroy(), played.destroy()));
});
if (onMac) await new Promise((ready) => proxy.listen(0, '127.0.0.1', ready));
const account = `native-web-qa-${process.pid}`;
// What the browser keeps of the account that shows it: on a Mac all that WebKit keeps of this program.
const sessions = onMac
  ? ['WebKit/native-checks', 'Caches/native-checks', 'Preferences/native-checks.plist'].map((own) =>
      join(homedir(), 'Library', own),
    )
  : [join(tmpdir(), 'agent-studio-pictures/claude-ai', account)];
const env = {
  ...process.env,
  NATIVE_SAMPLES: process.env.NATIVE_SAMPLES ?? (await makeSamples()),
  NATIVE_SITE_ACCOUNT: account,
  ...(onMac
    ? { NATIVE_SITE_PORT: String(proxy.address().port), TMPDIR: `${own}/` }
    : {
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
          '--ignore-certificate-errors',
          `--host-resolver-rules="MAP claude.ai 127.0.0.1:${site.address().port}"`,
        ].join(' '),
      }),
};
const desktop = onMac ? undefined : hiddenDesktop(env);
/** How the program ended, where that is told. */
let ended;
try {
  const folder = join(target, profile === 'dev' ? 'debug' : profile);
  const given = [out, scale, ...checks];
  const start = async () => {
    // What went wrong where the program itself could not say so.
    const own = { cwd: join(root, 'native'), env, stdio: ['ignore', 'ignore', 'inherit'] };
    const child = spawn(join(folder, 'native-checks'), given, own);
    // It is there until somebody has asked how it ended.
    ended = new Promise((tells) => child.on('exit', (code, signal) => tells(code ?? signal)));
    return child.pid;
  };
  const id = onMac
    ? await start()
    : await desktop.start(
        join(folder, 'native-checks.exe').replaceAll('/', '\\'),
        join(root, 'native'),
        given,
      );
  const runs = () => {
    try {
      return process.kill(id, 0);
    } catch {
      return false;
    }
  };
  const deadline = Date.now() + LONGEST;
  while (runs() && Date.now() < deadline) await new Promise((next) => setTimeout(next, 100));
  if (runs()) process.kill(id);
} finally {
  desktop?.close();
  for (const server of [site, proxy]) {
    server.close();
    server.closeAllConnections();
  }
  // What happened in the window is told all the same.
  for (const folder of [own, ...sessions])
    await gone(folder).catch(() => console.log(`${folder} is still in use, and stays.`));
}
const log = readFileSync(join(out, 'window.log'), 'utf8').trimEnd();
console.log(log);
assert(log.endsWith('all went well'), 'something did not go well');
// It says so before it ends, which can go wrong as well.
if (onMac) {
  assert.equal(await ended, 0, 'it did not end well');
  if (browser)
    assert.match(browser, /Version\/[\d.]+ Safari\/[\d.]+$/, 'a site takes it for no Safari');
}
if (!checks.length || checks.includes('opens'))
  assert.equal(loads, 4, 'claude.ai was loaded more often than was due');
