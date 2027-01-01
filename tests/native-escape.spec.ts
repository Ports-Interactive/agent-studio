// What Escape does in a page inside the native window (native/web/src/inside.js, which runs in the frame of every
// visual, artifact and screen): the page has it where something comes of it there, and else it is told on, which closes
// what the page fills.
import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { build } from 'vite';
import config from '../native/web/vite.config.mjs';

const inside = ['older.js', 'inside.js'].map((name) =>
  readFileSync(`native/web/src/${name}`, 'utf8'),
);
const field = '<input id="field" value="Riverside">';
const box = '<div id="box" class="open">Box</div>';
const onEscape = (does: string) =>
  `<script>document.addEventListener('keydown', ({ key }) => { if (key === 'Escape') { ${does} } });</script>`;

/** Shows `source` as the window does: written into a frame of its own, whose page is heard by the one around it. */
async function open(page: Page, source: string) {
  await page.addInitScript({ content: inside.join('\n') });
  await page.route('http://*.localhost/**', (route) => {
    const around = new URL(route.request().url()).hostname === 'studio-app.localhost';
    const written = JSON.stringify(`<!doctype html>${source}`).replaceAll('</', '<\\/');
    const body = around
      ? `<script>told = 0; addEventListener('message', ({ data }) => { if (data?.type === 'studio-escape') told++; });</script>
         <iframe sandbox="allow-scripts" src="http://studio-artifact.localhost/page" width="600" height="400"></iframe>`
      : `<script>addEventListener('load', () => { document.open(); document.write(${written}); document.close(); });</script>`;
    return route.fulfill({ contentType: 'text/html', body });
  });
  await page.goto('http://studio-app.localhost/');
  await page.frameLocator('iframe').locator('#field').click();
}

/** Whether Escape is told on, each time it is pressed, or heard as `comes` has it. */
async function escapes(page: Page, times = 2, comes = () => page.keyboard.press('Escape')) {
  const all: boolean[] = [];
  let before = 0;
  for (let press = 0; press < times; press++) {
    await comes();
    // The page around it hears what the frame says of a press before it answers this.
    await page.frames()[1].evaluate(() => new Promise((done) => setTimeout(done, 20)));
    const now = await page.evaluate(() => (window as unknown as { told: number }).told);
    all.push(now > before);
    before = now;
  }
  return all;
}

const told = [true, true];
const first = [false, true];
const never = [false, false];
for (const [name, source, wants] of [
  ['a field', field, told],
  ['a page that hears it and does nothing', field + onEscape('window.last = key;'), told],
  [
    'a page that hides again what is hidden',
    field + onEscape("field.classList.remove('open');"),
    told,
  ],
  [
    'a page that draws the same anew',
    `${field}<div id="all"></div>${onEscape("all.innerHTML = '<p>All</p>';")}`,
    first,
  ],
  ['a box it hides', field + box + onEscape('box.hidden = true;'), first],
  ['a box it closes by a class', field + box + onEscape("box.classList.remove('open');"), first],
  [
    'a box a framework takes out',
    field + box + onEscape('Promise.resolve().then(() => box.remove());'),
    first,
  ],
  ['a field it leaves', field + onEscape('field.blur();'), first],
  ['a field it empties', field + onEscape("field.value = '';"), first],
  [
    'a page that keeps it',
    `${field}<script>addEventListener('keydown', (e) => e.preventDefault());</script>`,
    never,
  ],
  [
    'a page that ends it',
    `${field}<script>field.addEventListener('keydown', (e) => e.stopPropagation());</script>`,
    never,
  ],
  [
    'a dialog that its own script closes',
    `${field}<dialog id="own"><button>Yes</button></dialog><script>field.onclick = () => own.showModal();</script>${onEscape('own.close();')}`,
    first,
  ],
  [
    'a dialog',
    `${field}<dialog id="own"><button>Yes</button></dialog><script>field.onclick = () => own.showModal();</script>`,
    first,
  ],
  ['a dialog that stands beside the rest', `${field}<dialog open>A note</dialog>`, told],
  [
    'a popover',
    `${field}<div id="own" popover>Pop</div><script>field.onclick = () => own.showPopover();</script>`,
    first,
  ],
  [
    'a popover that stays',
    `${field}<div id="own" popover="manual">Pop</div><script>field.onclick = () => own.showPopover();</script>`,
    told,
  ],
  [
    'a popover that its own script closes',
    `${field}<div id="own" popover="manual">Pop</div><script>field.onclick = () => own.showPopover();</script>${onEscape('own.matches(":popover-open") && own.hidePopover();')}`,
    first,
  ],
  [
    'a dialog in a shadow',
    `${field}<div id="host"></div><script>host.attachShadow({ mode: 'open' }).innerHTML = '<dialog><button>Yes</button></dialog>'; field.onclick = () => host.shadowRoot.firstChild.showModal();</script>`,
    first,
  ],
  [
    'a box in a shadow, with the keyboard elsewhere',
    `${field}<div id="host"></div><script>host.attachShadow({ mode: 'open' }).innerHTML = '<div>Box</div>';</script>${onEscape('host.shadowRoot.firstChild?.remove();')}`,
    first,
  ],
  [
    'a panel that a checked box opens',
    `<style>#on:not(:checked) + p { display: none; }</style>${field}<input id="on" type="checkbox"><p>Panel</p><script>field.onclick = () => (on.checked = true);</script>${onEscape('on.checked = false;')}`,
    first,
  ],
  [
    'another field it empties',
    `${field}<input id="other" value="July">${onEscape("other.value = '';")}`,
    first,
  ],
  [
    'a form it draws the same anew',
    `${field}<form id="own"></form><script>const draw = () => { own.innerHTML = '<input type="checkbox" checked><input type="radio" checked><select><option>June</option><option>July</option></select>'; }; draw();</script>${onEscape('draw();')}`,
    told,
  ],
  [
    'a page that draws all of itself anew, the field that has the keyboard too',
    `<main id="all">${field}</main>${onEscape('all.innerHTML = all.innerHTML; all.firstChild.focus();')}`,
    told,
  ],
  [
    'a choice it takes back',
    `${field}<select id="own"><option>June</option><option>July</option></select><script>field.onclick = () => (own.selectedIndex = 1);</script>${onEscape('own.selectedIndex = 0;')}`,
    first,
  ],
  [
    'a box in a shadow that it draws anew without it',
    `${field}<div id="all"></div><script>const draw = (inner) => { all.innerHTML = '<div></div>'; all.firstChild.attachShadow({ mode: 'open' }).innerHTML = inner; }; draw('<div>Box</div>');</script>${onEscape("draw('');")}`,
    first,
  ],
] as const)
  test(`Escape in a frame of the native window: ${name} @webkit`, async ({ page }) => {
    await open(page, source);
    expect(await escapes(page)).toEqual(wants);
  });

test('Escape in a frame of the native window: a search field with text', async ({ page }) => {
  // WebKit empties one on a Mac alone.
  await open(page, '<input id="field" type="search" value="Riverside">');
  expect(await escapes(page)).toEqual(first);
});

test('Escape in a frame of the native window: a page that never stands still @webkit', async ({
  page,
}) => {
  const moves =
    'let at = 0; const step = () => { now.textContent = at++; requestAnimationFrame(step); }; step();';
  await open(page, `${field}<p id="now"></p><script>${moves}</script>`);
  expect(await escapes(page, 20)).toEqual(Array(20).fill(true));
});

// The keyboard goes over to a frame that is pressed, which is a process of its own, and on a full computer that takes its
// time: a key pressed soon after is heard by the page around it, which knows the frame for what has the keyboard already.
test('Escape in a frame of the native window: one that the page around it heard @webkit', async ({
  page,
}) => {
  const built = await build({ ...config, build: { ...config.build, write: false } });
  const { output } = built as { output: { fileName: string; code?: string }[] };
  const host = output.find(({ fileName }) => /index[^/]*\.js$/.test(fileName))!;
  await open(page, field + box + onEscape('box.hidden = true;'));
  // The window's own page, in the place of the one that stands in for it here.
  await page.evaluate(() => {
    const said: { type: string }[] = [];
    const webview = { postMessage: (it: { type: string }) => said.push(it), addEventListener() {} };
    Object.assign(window, { said, chrome: { webview } });
  });
  await page.addScriptTag({ type: 'module', content: host.code! });
  const around = async () => {
    const has = await page.evaluate(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
      return document.activeElement?.tagName;
    });
    expect(has).toBe('IFRAME');
  };
  expect(await escapes(page, 2, around)).toEqual(first);
  const said = await page.evaluate(() => (window as unknown as { said: { type: string }[] }).said);
  expect(said.map(({ type }) => type)).toEqual(['ready']);
});
