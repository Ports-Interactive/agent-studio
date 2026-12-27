// Opt-in check, in a real window, of the artifacts a reply opens by itself (docs/CAPABILITIES.md,
// docs/VERIFICATION.md, 2026-12-07): as it makes one, changes it and makes another, while the
// reader types, with the chat out of sight, and with the window unfocused, minimized or hidden.
// Run it with the executable of the isolated QA build of scripts/native-artifact-opens.tauri.json:
//   node scripts/artifact-opens-native-smoke.mjs <target>/debug/agent-studio.exe
// Everything else is its own: a desktop that never shows (hidden-desktop.mjs), a home folder that
// holds the app's data, Claude Code and Codex played by artifact-opens-cli-fixture.mjs, no WSL
// distribution, and a claude.ai served here. It publishes nothing and reads no account or chat.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { copyFile, mkdir, mkdtemp, rename, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:https';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { hiddenDesktop } from './hidden-desktop.mjs';
import { nativePage } from './native-page.mjs';

const identifier = 'com.vinicius.agentstudio.artifact-opens-qa';
const output = resolve('artifacts/artifact-opens');
const built = resolve(process.argv[2] ?? '');
assert(built.endsWith('.exe') && existsSync(built), 'Name the executable of the QA build.');
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(what, check, ms = 30000) {
  for (const deadline = Date.now() + ms; ; await sleep(50)) {
    const found = await check();
    if (found) return found;
    assert(Date.now() < deadline, `Timed out: ${what}`);
  }
}

// The app keeps its data under the home folder, whose real path it checks as it starts.
const root = realpathSync.native(await mkdtemp(join(tmpdir(), 'studio-artifact-opens-')));
const at = (...path) => join(root, ...path);
const project = at('project');
const local = at('home/AppData/Local');
for (const folder of ['app', 'cli', 'steps', 'project', 'home/Documents', 'home/AppData/Roaming'])
  await mkdir(at(folder), { recursive: true });
await mkdir(local);
await mkdir(output, { recursive: true });
await copyFile(built, at('app/agent-studio.exe'));
// Windows looks beside the app first: a wsl.exe that knows no distribution.
await copyFile(process.execPath, at('app/wsl.exe'));
const fixture = JSON.stringify(new URL('artifact-opens-cli-fixture.mjs', import.meta.url).href);
for (const [name, entry] of [
  ['claude', '@anthropic-ai/claude-code'],
  ['codex', '@openai/codex'],
]) {
  const folder = at('cli/node_modules', entry);
  await mkdir(folder, { recursive: true });
  await writeFile(at('cli', `${name}.cmd`), '');
  await writeFile(join(folder, 'package.json'), JSON.stringify({ bin: { [name]: 'cli.mjs' } }));
  await writeFile(join(folder, 'cli.mjs'), `import { ${name} } from ${fixture};\nawait ${name}();`);
}
const git = (...args) => execFileSync('git', ['-C', project, ...args], { stdio: 'pipe' });
git('init', '-q', '-b', 'main');
await writeFile(join(project, 'README.md'), '# Orders\n');
git('add', '-A');
git('-c', 'user.name=QA', '-c', 'user.email=qa@localhost', 'commit', '-qm', 'first');

// claude.ai: each artifact is a page that takes the keyboard as it loads, as a sign-in page does.
const drawing = (title, version) => `<!doctype html><meta charset="utf-8"><title>${title}</title>
<style>
  :root { color-scheme: light dark; }
  body { font: 15px/1.5 system-ui; margin: 0; padding: 28px; background: light-dark(#fff, #15161a); }
  h1 { margin: 0 0 4px; font-size: 24px; }
  p { margin: 0 0 20px; opacity: 0.7; }
  div { display: flex; align-items: end; gap: 10px; height: 180px; }
  i { flex: 1; border-radius: 6px 6px 0 0; background: #7aa2ff; }
  input { font: inherit; margin-top: 20px; padding: 8px 10px; width: 100%; box-sizing: border-box; }
</style>
<h1>${title}</h1><p>Version ${version}</p>
<div>${[46, 62, 38, 74, 88, 69]
  .map((height, month) => `<i style="height:${month < 2 + version ? height : 12}%"></i>`)
  .join('')}</div>
<input aria-label="Filter" placeholder="Filter">
<script>document.querySelector('input').focus()</script>`;
const artifact = (title, artifact_id) => ({
  title,
  artifact_id,
  url: `https://claude.ai/code/artifact/${artifact_id}`,
});
const report = artifact('Quarterly report', '00000000-0000-4000-8000-000000000001');
const roadmap = artifact('Roadmap', '00000000-0000-4000-8000-000000000002');
/** How often each was published, and every load of a version of one. */
const versions = { [report.title]: 0, [roadmap.title]: 0 };
const loads = [];
const tools = resolve(execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim(), '../..');
execFileSync(
  join(tools, 'bin/openssl.exe'),
  [
    ...['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-subj', '/CN=claude.ai'],
    ...['-keyout', at('key.pem'), '-out', at('certificate.pem')],
  ],
  { stdio: 'pipe' },
);
const site = createServer(
  { key: readFileSync(at('key.pem')), cert: readFileSync(at('certificate.pem')) },
  (request, response) => {
    const { title } = [report, roadmap].find(({ url }) => url.endsWith(request.url)) ?? {};
    if (!title) return response.writeHead(404).end();
    loads.push(`${title} ${versions[title]}`);
    response.writeHead(200, { 'content-type': 'text/html' });
    response.end(drawing(title, versions[title]));
  },
);
await new Promise((ready) => site.listen(0, '127.0.0.1', ready));

const system = process.env.SystemRoot;
const env = Object.fromEntries(
  Object.entries(process.env).filter(
    ([name]) => !/^(path$|claude|anthropic|codex|openai|agent_studio)/i.test(name),
  ),
);
Object.assign(env, {
  PATH: [
    ...[at('cli'), dirname(process.execPath), resolve(tools, '../cmd')],
    ...[join(system, 'System32'), system],
  ].join(';'),
  HOME: at('home'),
  USERPROFILE: at('home'),
  LOCALAPPDATA: local,
  APPDATA: at('home/AppData/Roaming'),
  STUDIO_FIXTURE: at('steps'),
  // For every WebView2 of the app, each with a debugging port of its own. Windows draws no GPU
  // surface on a desktop that never shows.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: [
    '--remote-debugging-port=0 --disable-gpu --ignore-certificate-errors',
    '--disable-features=CalculateNativeWinOcclusion',
    `--host-resolver-rules="MAP claude.ai 127.0.0.1:${site.address().port}"`,
  ].join(' '),
});
const desktop = hiddenDesktop(env);
const app = await desktop.start(at('app/agent-studio.exe'), root);
/** The page that the WebView2 with this data folder shows. */
const attach = (folder, url) =>
  until(url, async () => {
    const port = join(folder, 'EBWebView/DevToolsActivePort');
    if (existsSync(port))
      return nativePage(readFileSync(port, 'utf8').split('\n')[0], url).catch(() => {});
  });

const checked = [];
let page, main, failure;
try {
  page = await attach(join(local, identifier), 'http://tauri.localhost/');
  await page.waitFor(() => !!window.__TAURI_INTERNALS__?.invoke);
  assert.equal(await page.invoke('plugin:app|identifier'), identifier);
  await page.quitOnClose();
  // Alerts would show and ring for whoever uses the computer.
  await page.invoke('set_desktop_notifications', { enabled: false, sound: false });
  const workspace = () => page.invoke('load_workspace');
  await until('the CLIs', async () => (await workspace())?.fleet.connections.length);
  await page.waitFor(() => !document.body.innerText.includes('Checking this computer'));
  main = (await desktop.windows(app)).find((w) => w.class === 'Tauri Window').window;

  /** The WebView2 the app's page is in, and the claude.ai pane over it. */
  async function views() {
    const all = (await desktop.children(main)).filter((w) => w.class === 'WRY_WEBVIEW');
    const [own, pane] = all.sort((one, other) => other.width - one.width);
    return { own, pane };
  }
  const paneShown = async () => (await views()).pane?.visible ?? false;
  /** Whether what is typed goes to the pane. */
  async function paneHasKeyboard() {
    const { pane } = await views();
    return (await desktop.focused(main)).some((w) => w.window === pane?.window);
  }
  /** The pane lies over its place in the panel. */
  const inPlace = () =>
    until('the pane in its place', async () => {
      const { own, pane } = await views();
      const slot = await page.evaluate(() => {
        const box = document.querySelector('.page-slot').getBoundingClientRect();
        return [box.x, box.y, box.width, box.height].map((length) => length * devicePixelRatio);
      });
      if (!pane?.visible) return false;
      const place = [pane.x - own.x, pane.y - own.y, pane.width, pane.height];
      return place.every((length, side) => Math.abs(length - slot[side]) < 2);
    });
  const panel = () =>
    page.evaluate(() => {
      const open = document.querySelector('#claude-page-viewer[open], #artifact-viewer[open]');
      if (!open) return 'none';
      return `${open.querySelector('h2').innerText}${open.matches('.docked') ? '' : ', undocked'}`;
    });
  const shows = (title, ms) =>
    until(`${title} beside the chat`, async () => (await panel()) === title, ms);
  let seen = 0;
  /** claude.ai was asked for this version and for nothing else since the last time. */
  async function loaded({ title }) {
    await until(`${title} loaded`, () => loads.length > seen);
    await sleep(300);
    assert.deepEqual(loads.slice(seen), [`${title} ${versions[title]}`]);
    seen = loads.length;
  }
  const picture = async (name) => {
    await sleep(800);
    await desktop.picture(main, join(output, `${name}.png`));
  };

  const taken = {};
  /** Has the reply to [steps:name] do something. */
  async function step(name, what) {
    taken[name] = (taken[name] ?? 0) + 1;
    await mkdir(at('steps', name), { recursive: true });
    const file = at('steps', name, `${taken[name]}.json`);
    await writeFile(`${file}.part`, JSON.stringify(what));
    await rename(`${file}.part`, file);
  }
  const publish = (artifact) => {
    const updated = versions[artifact.title]++ > 0;
    return step('report', { publish: { ...artifact, path: join(project, 'page.html'), updated } });
  };
  const draft = () => page.evaluate(() => document.querySelector('[aria-label="Message"]').value);
  const pick = (label, text) =>
    page.evaluate(
      async (label, text) => {
        const wait = () => new Promise((resolve) => setTimeout(resolve, 300));
        document.querySelector(`[role="combobox"][aria-label="${label}"]`).click();
        await wait();
        const options = [...document.querySelectorAll('[role="option"]')];
        const option = options.find((o) => o.textContent.includes(text));
        if (!option) throw new Error(`No ${label} option ${text}`);
        option.click();
        await wait();
      },
      label,
      text,
    );
  const enter = (label, text) =>
    page.evaluate(
      (label, text) => {
        const input = document.querySelector(`[aria-label="${label}"]`);
        input.value = text;
        input.dispatchEvent(new Event('input', { bubbles: true }));
      },
      label,
      text,
    );
  const enabled = (label) =>
    page.waitFor((label) => {
      const named = (b) => (b.getAttribute('aria-label') ?? b.innerText).trim() === label;
      return [...document.querySelectorAll('button')].find(named)?.disabled === false;
    }, label);
  async function send(text) {
    await enter('Message', text);
    await enabled('Send message');
    await page.button('Send message');
    await enabled('Stop response');
  }
  // The button that stops or queues while a reply runs sends again.
  const ended = () => page.waitFor(() => !!document.querySelector('[aria-label="Send message"]'));
  const sentence = 'Then compare the two quarters and list what changed between them. ';
  /** What the reader has written in the message by now. */
  let written = '';
  /** They type sentence after sentence until something happened, and the message holds all of it. */
  async function typingThrough(happens) {
    await page.evaluate(() => document.querySelector('[aria-label="Message"]').focus());
    written = await draft();
    let happened = false;
    const typing = (async () => {
      do {
        written += sentence;
        await desktop.type(main, sentence, 70);
      } while (!happened);
    })();
    await sleep(500);
    await happens().finally(() => (happened = true));
    await typing;
    await until('every sentence', async () => (await draft()) === written);
    assert.equal(await paneHasKeyboard(), false);
    assert.equal(await page.evaluate(() => document.hasFocus()), true);
    await inPlace();
  }

  // A chat in the project's folder, in a git worktree of its own.
  await pick('Folder', 'Browse folders');
  await enabled('Edit path');
  await page.button('Edit path');
  await page.waitFor(() => document.querySelector('[aria-label="Folder path"]'));
  await enter('Folder path', project);
  await page.evaluate(() =>
    document.querySelector('[aria-label="Folder path"]').closest('form').requestSubmit(),
  );
  await sleep(1000);
  await enabled('Use this folder');
  await page.button('Use this folder');
  await page.waitFor(() => document.querySelector('[role="combobox"][aria-label="Branch"]'));
  await pick('Agent', 'Claude');
  await page.click('[role="combobox"][aria-label="Branch"]');
  await page.waitFor(() => document.querySelector('.worktree-choice input'));
  await page.click('.worktree-choice input');
  await page.click('[role="combobox"][aria-label="Branch"]');
  await send('Publish the quarterly report [steps:report]');
  await step('report', { say: 'The figures are in. I am publishing the report.' });

  // Nobody is in the window: the artifact opens beside its chat and leaves the keyboard alone.
  assert.equal(await page.evaluate(() => document.hasFocus()), false);
  const keyboard = await desktop.focused(main);
  await publish(report);
  await shows('Quarterly report');
  await loaded(report);
  await inPlace();
  await sleep(1000);
  assert.deepEqual(await desktop.focused(main), keyboard);
  assert.equal(await page.evaluate(() => document.hasFocus()), false);
  const [chat] = (await workspace()).conversations;
  assert.equal(chat.worktree.folder, project);
  assert.match(chat.location.path, /[\\/]worktrees[\\/]/);
  checked.push('A chat in a worktree opens its artifact, in a window that has no focus');
  await picture('1-made');

  // The reader types on: every character is theirs while it changes and while another opens.
  await desktop.activate(main);
  await until('focus', () => page.evaluate(() => document.hasFocus()));
  await typingThrough(async () => {
    await publish(report);
    await loaded(report);
    await shows('Quarterly report');
  });
  checked.push('It loads its new version while the reader types');
  await typingThrough(async () => {
    await publish(roadmap);
    await shows('Roadmap');
    await loaded(roadmap);
  });
  checked.push('Another takes its place while the reader types');
  await picture('2-another');

  // What is typed does go to the page once the reader clicks it, so the above would notice.
  const { accountId } = (await workspace()).fleet.connections.find(
    (c) => c.id === chat.settings.connectionId,
  );
  const inside = await attach(join(local, identifier, 'claude-ai', accountId), roadmap.url);
  const { pane } = await views();
  const [input] = await desktop.children(pane.window);
  await desktop.activate(input.window);
  await until('the keyboard in the pane', paneHasKeyboard);
  await desktop.type(main, 'margin');
  await until('the filter', () =>
    inside.evaluate(() => document.querySelector('input').value === 'margin'),
  );
  inside.close();
  assert.equal(await draft(), written);

  // Closed, it goes, and opens again with its next version, as the reader types on.
  await page.button('Close artifact');
  await step('report', { say: 'The roadmap has new dates.' });
  await page.waitFor(() => document.body.innerText.includes('The roadmap has new dates.'));
  await sleep(1000);
  assert.equal(await panel(), 'none');
  assert.equal(await paneShown(), false);
  assert.equal(loads.length, seen);
  await desktop.activate(main);
  await page.button('Steer');
  await until('the steer', async () => (await draft()) === '');
  for (const next of [roadmap, roadmap, report]) {
    await typingThrough(async () => {
      await publish(next);
      await shows(next.title);
      await loaded(next);
    });
    await page.button('Close artifact');
    await until('it closed', async () => (await panel()) === 'none' && !(await paneShown()));
    await desktop.activate(main);
  }
  await typingThrough(async () => {
    await publish(roadmap);
    await shows('Roadmap');
    await loaded(roadmap);
  });
  checked.push('Closed, it opens again as it changes or another is made, while the reader types');

  // With Settings on screen, it waits with its chat.
  await page.button('Settings');
  await until('a hidden pane', async () => !(await paneShown()));
  await publish(report);
  await sleep(1000);
  assert.equal(await panel(), 'none');
  assert.equal(await paneShown(), false);
  await page.button('Settings');
  await shows('Quarterly report');
  await loaded(report);
  await inPlace();
  checked.push('Made while its chat is out of sight, it is there when the chat returns');

  // A minimized window, or one hidden in the tray, stays so.
  for (const [name, command, next] of [
    ['minimized', 7, roadmap],
    ['hidden', 0, report],
  ]) {
    const away = async () => {
      const { visible, minimized } = (await desktop.windows(app)).find((w) => w.window === main);
      return command ? minimized : !visible;
    };
    await desktop.show(main, command);
    await until(`a ${name} window`, away);
    await publish(next);
    await sleep(1500);
    assert(await away(), `The artifact showed the ${name} window`);
    await desktop.show(main, 4);
    await shows(next.title);
    await loaded(next);
    await inPlace();
    checked.push(`It leaves a ${name} window as it is, and is there once the window returns`);
  }

  // A pane whose WebView2 cannot start (2026-12-08: making one held the window thread for 65
  // seconds, then left its empty window over the page for good): the window answers meanwhile,
  // nothing lies over the panel, the panel says why, and once it can start its page shows.
  const write = async (text) => {
    await desktop.activate(main);
    await enter('Message', text);
    await page.button('Steer');
    await until('the steer', async () => (await draft()) === '');
  };
  const profile = join(local, identifier, 'claude-ai', accountId.toLowerCase(), 'EBWebView');
  await page.button('Close artifact');
  // Its browser lets the folder go once the pane closed.
  await until(
    'the profile let go',
    () =>
      rename(profile, `${profile}.kept`).then(
        () => true,
        () => false,
      ),
    60000,
  );
  await writeFile(profile, 'not a folder');
  await write('Publish it once more');
  await publish(report);
  await shows('Quarterly report');
  const answers = () =>
    page.evaluate(async () => {
      const asked = performance.now();
      await window.__TAURI_INTERNALS__.invoke('plugin:window|is_maximized', { label: 'main' });
      return performance.now() - asked;
    });
  assert((await answers()) < 1000, 'The window waited for WebView2');
  const reason = () =>
    page.evaluate(() => document.querySelector('#claude-page-viewer .page-slot').innerText);
  await until(
    'the reason',
    async () => (await reason()).startsWith('claude.ai did not start'),
    120000,
  );
  assert.equal((await views()).pane, undefined);
  await page.button('Close artifact');
  await sleep(500);
  assert.equal((await views()).pane, undefined);
  await rm(profile, { force: true });
  await rename(`${profile}.kept`, profile);
  await write('Try again');
  await publish(report);
  await shows('Quarterly report');
  await loaded(report);
  await inPlace();
  checked.push(
    'One whose WebView2 cannot start leaves the window free, says why, and shows once it can',
  );
  await step('report', { end: 'Both are published.' });
  await ended();

  // A page in the answer itself opens once the reply is complete.
  await send('Sketch the next one here [steps:sketch]');
  await step('sketch', { end: `\`\`\`html Sketch\n${drawing('Sketch', 1)}\n\`\`\`` });
  await shows('Sketch');
  await until('no pane over it', async () => !(await paneShown()));
  checked.push('A page in the answer opens once the reply is complete');

  // Codex shows a page from a file, then that file as it changed, then another.
  await page.click('button[aria-label^="New conversation in project"]');
  await pick('Agent', 'Codex');
  await send('Show me the orders [steps:orders]');
  for (const [title, version] of [
    ['Orders', 1],
    ['Orders', 2],
    ['Returns', 1],
  ]) {
    const path = join(project, `${title}.html`);
    await writeFile(path, drawing(title, version));
    await step('orders', { show: { id: title.toLowerCase(), title, path } });
    // The app pictures it first, in a browser it gives half a minute to start.
    await shows(title, 90000);
    // Its page is out of reach in its sandbox, and its source is not.
    await until(`${title}, version ${version}`, () =>
      page.evaluate(async (version) => {
        const [preview, source] = document.querySelectorAll('#artifact-viewer [role="tab"]');
        source.click();
        await new Promise((resolve) => setTimeout(resolve, 100));
        const text = document.querySelector('#artifact-viewer code').innerText;
        preview.click();
        return text.includes(`Version ${version}`);
      }, version),
    );
    if (version === 2) await picture('3-codex');
  }
  await step('orders', { end: 'Both pages are beside the chat.' });
  await ended();
  checked.push('The pages Codex shows open, change and give way to another');
  assert.equal(
    await page.evaluate(() => document.querySelector('.error-banner')?.innerText ?? null),
    null,
  );
  assert.deepEqual(page.errors, []);
} catch (error) {
  failure = error;
  if (main) await desktop.picture(main, join(output, 'failure.png')).catch(() => {});
}

// Closing the window ends the app and the CLIs it keeps, and its desktop goes with it.
await page?.button('Close window').catch(() => {});
await until('the end of the app', async () => !(await desktop.windows(app)).length).catch(() => {
  failure ??= new Error('The app did not end when its window closed.');
  // One that has ended can linger until Windows lets go of it, which taskkill takes for an error.
  try {
    execFileSync(join(system, 'System32/taskkill.exe'), ['/PID', `${app}`, '/T', '/F']);
  } catch {}
});
desktop.close();
site.close();
console.log(JSON.stringify({ checked, loads, ...(failure ? { root } : {}) }, null, 2));
if (failure) throw failure;
await rm(root, { recursive: true, force: true, maxRetries: 20, retryDelay: 500 });
process.exit(0);
