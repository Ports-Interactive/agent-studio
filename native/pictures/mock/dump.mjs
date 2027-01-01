// What the design's page holds at a place, as the native side can draw it again: every element with
// its tag, classes, attributes and text, and where Edge laid it out (native/markup/examples/shoot.rs).
//
//   node native/pictures/mock/dump.mjs <page folder> <out folder> [place,…|all] [look] [width x height]
//
// A look is one of looks.json by its name, or what it changes as JSON.
import { createServer } from 'node:http';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { extname, join } from 'node:path';
import process from 'node:process';
import { chromium } from 'playwright';
import { kinds } from './kinds.mjs';
import * as prints from './prints.mjs';

/** Shows a chat of what replies show of each kind. */
const kind = (id) => `(${kinds})();openChat("${id}",{focus:false})`;

/** Shows the page of a sub-agent, by the name its chat's agent gave it. */
const helper = (name) => `openAgent(chatOf('tide').crew.find((h) => h.name === ${JSON.stringify(name)}).id)`;
/** Opens the menu behind `button`, once it is there. */
const opens = (button) => `setTimeout(()=>mount.querySelector(${JSON.stringify(button)}).click(),150)`;

/** More chats in tabs of their own than have room above the page. */
const MANY = 'for(const id of ["week","map","forecast","icon","offline","last","export","readings","radio","photos"]){openChat(id,{tab:true,focus:false});drawNow()}openChat("forecast",{focus:false})';

/** Customize on a part of the window: its templates, or a tab of its choices. */
const custom = (part, tab) => `customize("${part}");setD({view:"in",half:"${tab ? 'choices' : 'templates'}",tab:{${part}:"${tab ?? ''}"}})`;
/** The part by itself rather than in its window. */
const alone = (part) => `customize("${part}");setD({view:"alone",half:"templates"})`;
/** What there is to choose, at its end. */
const toEnd = 'setTimeout(()=>mount.querySelector(".choice-in").scrollTo(0,99999),700)';

/** What the page is told to show, by the name of the place. */
export const PLACES = {
  chat: '',
  ended: 'startOver(); for (let i = 0; i < 2600 && chatOf("tide").run; i++) beatOf(0.1); S.alerts = []; S.toast = null; showTab("work")',
  history: 'set({list:"history"})',
  snoozed: 'archive("names");for(const id of ["forecast","radio","neap","photo","left"])snooze(id);S.toast=null;set({list:"history"})',
  back: 'for(const id of ["forecast","radio","neap","photo","left"]){snooze(id);const c=chatOf(id);c.asleep=false;c.back_="Snoozed until now"}S.toast=null;openChat("tide",{focus:false})',
  screens: 'set({list:"screens"});go("screen",{screen:SCREEN_LIST[0].id})',
  flows: 'set({list:"flows"});go("flow",{flow:"ship"})',
  settings: 'go("settings")',
  agents: 'go("settings",{setting:"agents"})',
  look: 'go("settings",{setting:"look"})',
  sought: `${custom('messages')};S.findSetting="mess";draw()`,
  alerts: 'go("settings",{setting:"alerts"})',
  machine: 'go("settings",{setting:"computer"})',
  data: 'go("settings",{setting:"data"})',
  about: 'go("settings",{setting:"about"})',
  update: 'S.update="ready";S.shown["v2.1.1"]=true;go("settings",{setting:"about"})',
  signin: 'go("settings");dialog("signin",{a:"c2",p:"vps"})',
  addaccount: 'go("settings");dialog("addaccount")',
  addcomputer: 'go("settings");dialog("addcomputer")',
  pair: 'go("settings",{setting:"data"});dialog("pair")',
  import: 'go("settings",{setting:"data"});dialog("import")',
  space: 'go("settings",{setting:"data"});dialog("space",{s:SPACES[1]})',
  usage: 'go("usage")',
  costs: 'go("usage",{usage:"costs"})',
  time: 'go("usage",{usage:"time"})',
  computer: 'go("usage",{usage:"computer"})',
  now: 'go("now")',
  wayback: 'S.tabs.splice(1);go("now");openChat("forecast",{focus:false});setTimeout(()=>mount.querySelector(".tt-back").dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true})),150)',
  sidebar: custom('sidebar'),
  sidebarof: custom('sidebar', 'look'),
  sidebaralone: alone('sidebar'),
  rows: custom('row'),
  rowsalone: alone('row'),
  working: custom('row', 'work'),
  finished: custom('row', 'mark'),
  read: custom('row', 'read'),
  lights: custom('row', 'light'),
  states: custom('row', 'colors'),
  rowof: custom('row', 'row'),
  behavior: custom('do'),
  looks: custom('window'),
  colors: custom('window', 'colors'),
  letters: custom('window', 'letters'),
  shape: custom('window', 'shape'),
  box: custom('composer'),
  boxof: custom('composer', 'look'),
  boxalone: alone('composer'),
  arrange: `${custom('composer', 'look')};change((c)=>{c.tools=["plus","templates","attach"]})`,
  heads: custom('header'),
  headsalone: alone('header'),
  foot: custom('footer'),
  footof: custom('footer', 'look'),
  beside: custom('panel'),
  besideof: custom('panel', 'look'),
  besidealone: alone('panel'),
  atnow: custom('now'),
  atnowof: custom('now', 'look'),
  atnowalone: alone('now'),
  own: `${custom('window', 'colors')};change((c)=>{c.dark={theme:"nord",contrast:0,colors:{accent:"#fca864"}}});${toEnd}`,
  keys: `${custom('do')};${toEnd}`,
  start: 'newStart()',
  folder: 'dialog("folder",{run(){}})',
  templates: 'dialog("templates")',
  account: 'dialog("account",{a:"a1"})',
  engine: 'newStart();setTimeout(()=>mount.querySelector(".engine").click(),150)',
  who: 'openChat("forecast");setTimeout(()=>mount.querySelector(".engine").click(),150)',
  other: 'openChat("tide");showTab("details");setTimeout(()=>[...mount.querySelectorAll(".panel dd .link")].at(-1).click(),200)',
  images: 'newStart();dialog("images")',
  undo: 'const c=chatOf("tide");c.run=null;S.shown={};showTab("changes");dialog("undo",{c:"tide"})',
  undone: 'const c=chatOf("tide");c.run=null;c.changes.at(-1).undone=true;showTab("changes");tell("1 file as before.",{name:"Bring back",run(){}});draw()',
  compare: 'newStart();startCompare()',
  runs: 'newStart();startCompare();startRuns(S.start,"Round the heights to a tenth");for(let i=0;i<900&&chatOf().runs.some((r)=>chatOf(r).run);i++)chatOf().runs.forEach((r)=>beatOf(0.1));chatOf().picked=chatOf().runs[0];draw()',
  queue: 'const c=chatOf("tide");c.queue=[{id:"q1",text:"Then do the same for the phone"},{id:"q2",text:"And tell me what it cost"}];setText(c,"Take the wind of the station");draw()',
  slash: 'openChat("forecast");setText(chatOf(),"/");S.offered=true;draw()',
  menu: 'setTimeout(()=>mount.querySelector(".main > .head [aria-label=\\"More\\"]").click(),100)',
  palette: 'palette()',
  details: 'showTab("details")',
  results: 'showTab("results")',
  changes: 'showTab("changes")',
  pr: 'showTab("results",{kind:"pr",id:209})',
  question: 'openChat("map",{focus:false})',
  plan: 'openChat("offline",{focus:false})',
  limit: 'openChat("last",{focus:false})',
  failed: 'openChat("server",{focus:false})',
  map: 'S.changesAs="map";showTab("changes")',
  'tile-time': 'showTab("work",{kind:"time"})',
  'tile-context': 'showTab("work",{kind:"context"})',
  'tile-limits': 'showTab("work",{kind:"limits"})',
  agent: helper('Gaps in the wind'),
  agentmenu: `${helper('Gaps in the wind')};${opens('.main > .head [aria-label="More"]')}`,
  crewmenu: `${helper('Gaps in the wind')};${opens('.whose-steps .quiet')}`,
  agenttold: `${helper('Gaps in the wind')};chatOf().log[0].parts.splice(2,0,mine("Only from May on."));chatOf().told.push({id:"t",text:"Leave out the hours before sunrise.",images:[]});draw()`,
  agentover: helper('Heights against the table'),
  agentwith: `${helper('Heights against the table')};chatOf().passing.push({id:"t",text:"Does that hold at spring tide?"});draw()`,
  agenttyped: `${helper('Heights against the table')};chatOf().typed="Does that hold at spring tide?";draw()`,
  agenttabs: `${helper('Gaps in the wind')};S.tabs[0].used=true;for(const id of ["forecast","review","icon","offline","last","export"]){openChat(id,{tab:true,focus:false});drawNow()}`,
  agentpassed: '{const c=chatOf("tide"),h=c.crew.find((x)=>x.name==="Heights against the table");put(c,mine("Does that hold at spring tide?",{by:`About ${h.name}`,icon:"bot"}));put(c,{k:"mail",id:"l",way:"out",with:h.id,text:"Compare at spring tide too"});draw()}',
  subchat: 'openChat("review",{focus:false})',
  crew: 'S.shown["crew"+chatOf().id]=true;draw()',
  page: 'showTab("results",{kind:"result",id:"notes"})',
  source: 'showTab("results",{kind:"result",id:"notes",view:"source"})',
  viewer: 'showTab("results");viewer("before",["before","after","novo","farol"])',
  table: 'showTab("results");viewer("stations")',
  file: 'showTab("changes",{kind:"file",id:"src/lib/TideChart.svelte"})',
  servers: 'showTab("context",{kind:"reads",id:"Servers"})',
  skills: 'showTab("context",{kind:"reads",id:"Skills"})',
  messages: custom('messages'),
  messagesof: custom('messages', 'look'),
  messagesalone: alone('messages'),
  tabs: custom('tabs'),
  kept: 'S.tabs[0].keep=true;openChat("map",{focus:false})',
  many: MANY,
  manylist: `${MANY};setTimeout(()=>mount.querySelector(".tt-more").click(),150)`,
  step: 'set({list:"flows"});go("flow",{flow:"ship",run:"",node:"n2"})',
  flowrun: 'set({list:"flows"});go("flow",{flow:"ship",run:"r9",node:""})',
  goal: 'set({list:"flows"});go("flow",{flow:"issues",run:"",node:""})',
  loop: 'set({list:"flows"});go("flow",{flow:"morning",run:"",node:"n3"})',
  timed: 'set({list:"flows"});go("flow",{flow:"morning",run:"",node:"n1"})',
  alarm: 'set({list:"flows"});go("flow",{flow:"alarm",run:"",node:"n5"})',
  flowsteps: 'set({list:"flows"});S.shown["w-more"]=true;go("flow",{flow:"ship",run:"",node:"n3"})',
  flowruns: 'set({list:"flows"});S.opts.wTab="runs";go("flow",{flow:"ship",run:"",node:""})',
  flowchat: 'set({list:"flows"});S.opts.wTab="chat";go("flow",{flow:"issues",run:"",node:""})',
  one: kind('one'),
  five: kind('five'),
  tables: kind('tables'),
  files: kind('files'),
  document: `${kind('files')};viewer("plan")`,
  model: `${kind('files')};viewer("lantern")`,
  readings: `${kind('tables')};viewer("readings",["stations","readings"])`,
  mine: kind('mine'),
  making: kind('making'),
  several: `${kind('several')};for(const own of ["Below the chart","On the map"])pickIn(chatOf().ask,0,own);draw()`,
  prints: prints.onPage(false),
  printed: prints.onPage(true),
  testing: prints.testsOnPage(),
};

const KINDS = { '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html', '.webp': 'image/webp' };

/** Serves the folder the page is in, answering its address and how to end it. */
export async function servePage(folder) {
  const server = createServer(async (request, response) => {
    const path = decodeURIComponent(new URL(request.url, 'http://x').pathname);
    const file = await readFile(join(folder, path === '/' ? 'test.html' : path)).catch(() => null);
    if (!file) return response.writeHead(404).end();
    response.writeHead(200, { 'Content-Type': KINDS[extname(path)] ?? 'application/octet-stream' }).end(file);
  });
  await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
  return { address: `http://127.0.0.1:${server.address().port}/`, close: () => server.close() };
}

/** Opens the page as it is at `place`, at rest and standing still. */
export async function openAt(page, address, { place, look, size: [width, height] }) {
  await page.goto(`${address}test.html`);
  await page.waitForTimeout(350);
  await page.evaluate(
    ([look, width, height]) => {
      S.pace = 0;
      startOver(true);
      if (look) own = merge(DEFAULT, look);
      own.do.pace = 'live';
      own.motion = 'off';
      document.querySelector('#box').style.cssText = `width:${width}px;height:${height}px`;
      looked();
    },
    [look ?? null, width, height],
  );
  await page.waitForTimeout(150);
  if (PLACES[place]) await page.evaluate(PLACES[place]);
  await page.waitForTimeout(450);
  await page.evaluate(async () => {
    await document.fonts.ready;
    const el = document.querySelector('.main .chat');
    for (let top = -1, still = 0; el && still < 5; still = el.scrollTop === top ? still + 1 : 0, top = el.scrollTop)
      await new Promise((next) => setTimeout(next, 50));
  });
}

/** The page's window as data. */
export const read = () => {
  const root = document.querySelector('#window .as');
  const base = root.getBoundingClientRect();
  const zoom = base.width / root.offsetWidth || 1;
  const at = (box) => [box.left - base.left, box.top - base.top, box.width, box.height].map((v) => Math.round((v / zoom) * 1000) / 1000);
  const keep = /^(data-|aria-|role$|type$|hidden$|id$|open$|dir$|rows$)/;
  const one = (node) => {
    if (node.nodeType === 3) {
      const range = document.createRange();
      range.selectNodeContents(node);
      return { x: node.data, r: at(range.getBoundingClientRect()), n: range.getClientRects().length };
    }
    if (node.nodeType !== 1) return null;
    const tag = node.localName;
    const out = { t: tag, r: at(node.getBoundingClientRect()) };
    const classes = [...node.classList];
    if (classes.length) out.c = classes;
    const attributes = {};
    for (const { name, value } of node.attributes) if (keep.test(name)) attributes[name] = value;
    if (Object.keys(attributes).length) out.a = attributes;
    const style = node.getAttribute('style');
    if (style) out.s = style;
    if (node.checked) out.checked = true;
    if (node.disabled) out.disabled = true;
    if (node.scrollLeft || node.scrollTop) out.scrolled = [node.scrollLeft, node.scrollTop];
    if (tag === 'svg') {
      out.svg = node.outerHTML;
      return out;
    }
    if (tag === 'canvas') return out;
    if (tag === 'input' || tag === 'textarea') {
      out.value = node.type === 'checkbox' || node.type === 'range' ? undefined : node.value;
      if (node.placeholder) out.placeholder = node.placeholder;
      return out;
    }
    const inside = [...node.childNodes].map(one).filter(Boolean);
    if (inside.length) out.k = inside;
    return out;
  };
  return { zoom, size: [root.offsetWidth, root.offsetHeight], root: one(root) };
};

async function main() {
  const [folder, out, only, look, size = '1294x860'] = process.argv.slice(2);
  const [width, height] = size.split('x').map(Number);
  const places = only && only !== 'all' ? only.split(',') : Object.keys(PLACES);
  const served = await servePage(folder);
  // The scale is the display's, as WebView2 has it: a page whose scale is emulated lays text out in
  // whole CSS pixels, which one on such a display does not.
  const args = ['--force-color-profile=srgb', '--force-device-scale-factor=1.5'];
  const browser = await chromium.launch({ channel: 'msedge', args });
  await mkdir(out, { recursive: true });
  const named = JSON.parse(await readFile(new URL('looks.json', import.meta.url)));
  const looks = look ? (named[look] ?? JSON.parse(look)) : null;
  await Promise.all(
    Array.from({ length: 5 }, async () => {
      const context = await browser.newContext({ viewport: null, colorScheme: 'dark', reducedMotion: 'reduce', locale: 'en-US' });
      const page = await context.newPage();
      const session = await context.newCDPSession(page);
      await session.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false });
      page.on('pageerror', (error) => console.log('page', String(error).slice(0, 300)));
      for (let place; (place = places.shift()); ) {
        await openAt(page, served.address, { place, look: looks, size: [width, height] });
        await writeFile(join(out, `${place}.json`), JSON.stringify(await page.evaluate(read)));
        await page.screenshot({ path: join(out, `${place}.page.png`) });
      }
      await context.close();
    }),
  );
  await browser.close();
  served.close();
}
if (process.argv[1]?.endsWith('dump.mjs')) await main();
