// Customize, which Settings has under Look and behavior: a part of the window is drawn over chats nobody has, in the window
// it belongs to or by itself, where a chat stands. Beside it, where that has its side panel, are its templates and all that
// can be chosen of it (studio.js), and the parts are in the list of Settings. `D` says which part it is and how it is shown.
const NAMED_PARTS = ['window', 'sidebar', 'row', 'footer', 'tabs', 'header', 'messages', 'composer', 'panel', 'now', 'do'];
const D = { view: 'in', part: 'window', wide: 0, tab: {}, half: 'templates', play: 'end', tries: null, turn: 0 };
const setD = (more) => { Object.assign(D, more); draw(); };
const shownNow = () => (S.peekLook ? merge(DEFAULT, { do: own.do, keys: own.keys }) : D.tries || own);
/** Shows a look on the sample for as long as the pointer, or the keyboard, is on what stands for it. */
const trying = (look) => { const on = () => { D.tries = look(); draw(); }, off = () => { if (D.tries) { D.tries = null; draw(); } }; return { onPointerEnter: (e) => e.pointerType === 'mouse' && on(), onPointerLeave: off, onFocus: (e) => e.currentTarget.matches(':focus-visible') && on(), onBlur: off }; };
/** Its children are drawn in another look, and whatever comes after it in the page's own again. */
const InLook = ({ look, children }) => { cfg = look; return children; }, Again = () => { cfg = own; return null; };
const dressed = (inner, more) => { const look = shownNow(); return html`<${InSample}><${InLook} look=${look}>${rootOf(look, inner, more)}</${InLook}><${Again} /></${InSample}><${OfWindow} />`; };
// ---------- the sample chats, a few more than the design's page has ----------
const deskWorld = () => {
  makeWorld(); S.alerts = []; muted = true;
  const goes = (o, asked, beats, since) => { const c = live(o, null, asked, beats, 14); c.since = since; return c; };
  goes({ id: 'phone', title: 'Larger hours on a phone', p: 'tidepool', m: 'sonnet', a: 'a5', ctx: 44 }, 'Make the hours larger on a phone.', [B.plan(['Read the page', 'Make the hours larger', 'Take pictures', 'Test it']), B.read('src/lib/tide.ts', 2), B.tick(), B.edit('src/lib/TideChart.svelte', 12, 4, null, 5), B.tick(), B.run('npm run pictures', 1400, ['12 pictures'])], 1408);
  goes({ id: 'flicker', title: 'The lamp flickers at dawn', p: 'lantern', m: 'astra', a: 'c1', lvl: 'High', ctx: 71 }, 'Why does the lamp flicker at dawn?', [B.read('src/light.rs', 2), B.run('cargo test dawn', 1700, ['ok'])], 662);
  goes({ id: 'words', title: 'Find words in old entries', p: 'logbook', m: 'opus', a: 'a3', ctx: 90 }, 'Find words in old entries.', [B.plan(['Read the entries', 'Build an index', 'Search it', 'Show what was found', 'Test it']), B.read('src/entry.ts', 2), B.tick(), B.edit('src/entry.ts', 40, 2, null, 4), B.tick(), B.run('npm run index', 1900, ['4,102 entries'])], 5060);
  live({ id: 'dates', title: 'Dates in two languages', p: 'logbook', m: 'opus', a: 'a1', ctx: 33 }, (c) => { told(c, '10:55', 'Write the dates in both languages.', [W(call('read', 'src/week.svelte'), call('edit', 'src/week.svelte', { add: 12, del: 4 })), P('Every date stands in both languages now, the one of the reader first.')], { took: 96, files: 1, add: 12, del: 4 }); c.state = 'done'; });
  live({ id: 'sort', title: 'Sort the stations from north to south', p: 'tidepool', m: 'haiku', a: 'a2', ctx: 21 }, (c) => told(c, '8:48', 'Sort the stations from north to south.', [W(call('edit', 'src/lib/stations.ts', { add: 6, del: 2 })), P('They go from north to south now, in the list and on the map.')], { took: 40, files: 1, add: 6, del: 2 }));
  live({ id: 'certs', title: 'Certificates of the harbour server', p: 'harbour', m: 'sol', a: 'c5', lvl: 'High', ctx: 30 }, (c) => told(c, 'Yesterday 10:20', 'When do the certificates end?', [P('In 61 days. They renew by themselves a month before.')], { took: 22 }));
  // Three that no list shows: what the messages are drawn with.
  live({ id: 'told', title: 'Round the heights to a tenth', p: 'tidepool', m: 'opus', a: 'a1', hidden: true, ctx: 40 }, (c) => told(c, '11:42', 'Round every height the page shows to a tenth.', [T('Five places write a height. One function for all of them is shorter than five changes.', 6), H('Find where a height is written'), W(call('find', 'toFixed', { hits: 5 }), call('read', 'src/lib/tide.ts')), H('Write them all one way'), W(call('edit', 'src/lib/tide.ts', { add: 5, del: 5, lines: [' export const heightOf = (meters: number) =>', '-  meters.toFixed(2);', '+  meters.toFixed(1);'] }), call('test', 'npm test', { n: 44, took: 9 })), P('Every height has one digit after the point now. The readings themselves keep all of theirs, so nothing is lost.')], { took: 96, files: 1, add: 5, del: 5, cost: 0.21 }));
  const c = goes({ id: 'goes', title: 'Mend the last line of a week', p: 'logbook', m: 'opus', a: 'a5', hidden: true, ctx: 52 }, 'The export cuts the last line of a week.', [B.find('pageHeight', 4, 1), B.read('export/pdf.ts', 1), B.think('The height of the footer is never taken off.', 2), B.edit('export/pdf.ts', 6, 2, ['   const lines = week.flatMap(linesOf);', '-  const room = page.height - margin;', '+  const room = page.height - margin - footer.height;'], 3), B.test('npm test', 31, 4000)], 74);
  c.under = 'told';
  live({ id: 'both', title: 'Round every height to a tenth', p: 'tidepool', m: 'opus', a: 'a1', hidden: true, ctx: 40 }, (x) => told(x, '11:42', 'Round every height to a tenth.', [W(call('read', 'src/lib/tide.ts'), call('test', 'npm test', { n: 44, took: 9 })), P('Every height has one digit after the point now.')], { took: 26 }), 'Now show the wind too.', [B.plan(['Read what the chart draws today', 'Draw the wind']), B.read('src/lib/TideChart.svelte', 2), B.read('src/lib/tide.ts', 2), B.tick(), B.edit('src/lib/Wind.svelte', 48, 0, null, 4), B.test('npm test', 31, 4000)], 14);
  S.tabs.push({ id: 't2', page: 'chat', chat: 'forecast', used: true }, { id: 't3', page: 'chat', chat: 'offline', used: true });
  chatOf('neap').typed = ''; chatOf('certs').typed = 'Renew them a week earlier, and tell me when it is done.'; muted = false; stir = 2;
};

// ---------- the parts, what each can be, and its templates ----------
const NAMES = { window: ['Whole window', 'app-window'], sidebar: ['Sidebar', 'menu'], row: ['Chats in the list', 'message-square'], footer: ['Foot of the sidebar', 'panel-bottom'], tabs: ['Tabs above', 'folder'], header: ['Head of the chat', 'type'], messages: ['Messages', 'scroll-text'], composer: ['Message box', 'text-cursor-input'], panel: ['Side panel', 'panel-right'], now: ['Now', 'inbox'], do: ['Behavior', 'keyboard'] };
const optionOf = (part, name) => PARTS[part].options.find((o) => o.name === name);
const GROUPS = {
  window: [{ id: 'colors', name: 'Colors', options: WHOLE.colors }, { id: 'letters', name: 'Letters', options: WHOLE.letters }, { id: 'shape', name: 'Shape', options: WHOLE.shape }],
  row: [{ id: 'work', name: 'At work', ways: 'work' }, { id: 'mark', name: 'Finished', ways: 'mark' }, { id: 'read', name: 'Read', ways: 'read' }, { id: 'light', name: 'Light', ways: 'light' }, { id: 'colors', name: 'Colors', states: true }, { id: 'row', name: 'Row', options: PARTS.row.options }, { id: 'does', name: 'Press', does: PARTS.row.does }],
  do: BEHAVES.map(([name, does]) => ({ id: name, name, does })),
};
const groupsOf = (part) => GROUPS[part] || [{ id: 'look', name: 'Look', options: PARTS[part].options }, ...(PARTS[part].does?.length ? [{ id: 'does', name: 'What it does', does: PARTS[part].does }] : [])];
const groupNow = (part) => groupsOf(part).find((g) => g.id === D.tab[part]) || groupsOf(part)[0];
/** What of a look a part is made of. */
const pathsIn = (part) => (part === 'window' ? Object.keys(DEFAULT).filter((k) => k !== 'do' && k !== 'keys') : part === 'do' ? ['do'] : [...new Set([...(part === 'row' ? ['row.way'] : []), ...PARTS[part].options.map((o) => o.path || o.bar).filter(Boolean)])]);
const with_ = (look, part, set) => { const out = clone(look), whole = merge(DEFAULT, set); for (const path of pathsIn(part)) putAt(out, path, clone(get(whole, path))); return out; };
const alike = (a, b, part) => pathsIn(part).every((path) => JSON.stringify(get(a, path)) === JSON.stringify(get(b, path)));
const way_ = (set, o) => ({ row: { way: { work: ['soft'], mark: [], read: [], light: [], sides: ['left'], power: 60, reach: 60, colors: colorsOf(SETS.find(([name]) => name === set)[1]), ...o } } });
const TEMPLATES_OF = {
  window: LOOKS.map((l) => ({ name: l.name, set: l.cfg })),
  row: [
    { name: 'Studio', set: {} },
    { name: 'Mint', set: way_('Green and blue', { work: ['full', 'sweep'], mark: ['tag', 'badge'], read: ['same'], light: ['strip'], sides: ['right'], reach: 35 }) },
    { name: 'Quiet', set: way_('Blue and green', { read: ['check'] }) },
    { name: 'Lamps', set: way_('Teal and violet', { mark: ['badge'], light: ['halo'], power: 75, read: ['same'] }) },
    { name: 'Headlines', set: way_('Blue and white', { work: ['soft', 'white'], mark: ['says', 'tag'], read: ['time'] }) },
    { name: 'Outlined', set: way_('Violet and pink', { work: ['tint'], light: ['rim'], read: ['same'], reach: 70 }) },
    { name: 'Progress', set: way_('Yellow and green', { work: ['soft', 'line'], mark: ['edge', 'name'], read: ['edge'] }) },
    { name: 'Beacon', set: way_('Grey and orange', { work: ['soft', 'sweep'], mark: ['tag'], light: ['wash', 'breath'], power: 75, reach: 45, read: ['time'] }) },
    { name: 'As in 2.0.4', set: way_('Lime and blue', { work: ['grey', 'faded'], mark: ['ground'] }) },
  ],
  sidebar: [{ name: 'Projects', set: {} }, { name: 'By state', set: { side: { group: 'state' } } }, { name: 'One list', set: { side: { group: 'none', find: 'icon', lights: false } } }, { name: 'Rail', set: { side: { kind: 'rail' } } }],
  footer: [{ name: 'Short', set: {} }, { name: 'Everything', set: { foot: ['meters', 'gauge', 'usage', 'accounts', 'time', 'gap', 'power', 'customize', 'settings'] } }, { name: 'Bare', set: { foot: ['gap', 'settings'] } }],
  tabs: [{ name: 'Tabs', set: {} }, { name: 'None', set: { top: { tabs: false } } }],
  header: [{ name: 'Short', set: {} }, { name: 'Everything', set: { head: ['pr', 'find', 'time', 'context', 'pin', 'snooze', 'fork', 'archive', 'more', 'panel'] } }, { name: 'Bare', set: { head: ['more'], headProject: false } }],
  messages: [{ name: 'To read', set: {} }, { name: 'Answers only', set: { chat: { work: 'line', thoughts: 'hidden', strip: false } } }, { name: 'Every step', set: { chat: { work: 'all', folds: 'never' } } }, { name: 'Book', set: { chat: { width: 'narrow', mine: 'plain', marks: 'name', work: 'line', thoughts: 'hidden', strip: false }, chatFont: 'Source Serif 4', chatText: 16 } }, { name: 'Summed up', set: { chat: { width: 'wide', marks: 'tile', work: 'steps', thoughts: 'grouped' }, chatText: 13 } }],
  composer: [{ name: 'Tall', set: {} }, { name: 'Card', set: { composer: 'card' } }, { name: 'One line', set: { composer: 'line', tools: ['plus'], limits: 'off' } }, { name: 'Ring', set: { composer: 'card', tools: ['plus', 'mode', 'fast'], limits: 'ring' } }, { name: 'Everything', set: { tools: ['plus', 'mode', 'fast', 'attach', 'templates', 'compare'], engine: 'two', limits: 'bars' } }],
  panel: [{ name: 'Beside', set: {} }, { name: 'Below', set: { panel: { at: 'bottom' } } }, { name: 'Two tabs', set: { tabs: ['work', 'changes'], tiles: ['context', 'limits'] } }, { name: 'Closed', set: { panel: { open: false } } }],
  now: [{ name: 'Columns', set: {} }, { name: 'List', set: { now: { kind: 'list' } } }, { name: 'Bare', set: { now: { kind: 'list', computer: false, accounts: false, feed: false } } }],
};
const keptOf = (part) => (part === 'window' ? ownLooks().map((l) => ({ name: l.name, set: l.cfg, mine: true })) : (store.get('kept') || {})[part] || []);
const templatesOf = (part) => [...(TEMPLATES_OF[part] || []), ...keptOf(part)];
const isWorn = (part, t) => alike(own, with_(own, part, t.set), part);
const wear = (part, t) => { D.tries = null; change((c) => Object.assign(c, with_(c, part, t.set))); };
const keepIt = (part) => { const mine = keptOf(part), set_ = {}; if (part === 'window') return keepLook(mine.length ? `Mine ${mine.length + 1}` : 'Mine'); for (const path of pathsIn(part)) { const keys = path.split('.'), last = keys.pop(); let o = set_; for (const k of keys) o = o[k] ||= {}; o[last] = clone(get(own, path)); } store.put('kept', { ...(store.get('kept') || {}), [part]: [...mine, { name: mine.length ? `Mine ${mine.length + 1}` : 'Mine', set: set_, mine: true }] }); draw(); };
const nameIt = (part, t) => dialog('name', { title: 'Rename the template', value: t.name, yes: 'Rename', run: (name) => { if (part === 'window') { S.opts.looks = ownLooks().map((l) => (l.name === t.name ? { ...l, name } : l)); store.put('looks', S.opts.looks); return draw(); } store.put('kept', { ...(store.get('kept') || {}), [part]: keptOf(part).map((x) => (x.name === t.name ? { ...x, name } : x)) }); draw(); } });
const dropIt = (part, t) => { if (part === 'window') { S.opts.looks = ownLooks().filter((l) => l.name !== t.name); store.put('looks', S.opts.looks); return draw(); } store.put('kept', { ...(store.get('kept') || {}), [part]: keptOf(part).filter((x) => x.name !== t.name) }); draw(); };

// ---------- the parts drawn by themselves ----------
/** The parts ask how large the window is: that of a sample is. */
const Sized = ({ w = 1280, h = 800, children }) => { S.w = w; S.h = h; return children; };
const rowsOf = (...ids) => ids.map((id) => chatOf(id)).filter(Boolean).map((c) => html`<${Row} key=${c.id} c=${c} />`);
const listed = (inner) => html`<div class="side s-list"><div class="scroll"><div class="rows">${inner}</div></div></div>`;
const boxOf_ = (c) => html`<div class="s-box"><div class="below"><div class="col"><${Composer} c=${c} /><${Limits} e=${c} c=${c} /></div></div></div>`;
const chatIn = (c) => { const r = replyOf(c); if (r.end) S.shown['trail' + r.id] = cfg.chat.folds !== 'end'; return chatOf_(c); };
const chatOf_ = (c) => html`<div class="chat s-chat"><div class="col"><${Messages} c=${c} /></div></div>`;
const PIECE_OF = {
  list: () => listed(html`<${Wires} /><${ChatList} />`),
  four: () => listed(rowsOf('phone', 'map', 'forecast', 'names')), three: () => listed(rowsOf('words', 'forecast', 'names')),
  work: () => listed(rowsOf('phone', 'flicker')), mark: () => listed(rowsOf('forecast', 'map')), read: () => listed(rowsOf('forecast', 'names')), light: () => listed(rowsOf('forecast', 'map')),
  subs: () => listed(html`${rowsOf('tide')}<${Under} c=${chatOf('tide')} />`),
  sidebar: () => html`<div class="side-box"><${Side} /></div>`,
  footer: () => html`<div class="side s-foot"><footer class="foot" data-part="footer"><${Bar} id="foot" list=${cfg.foot} /></footer></div>`,
  top: () => html`<div class="s-top">${tabbed() && html`<${TopTabs} />`}<main class="main"><${Head} /></main></div>`,
  messages: () => chatIn(chatOf('told')), going: () => chatIn(chatOf('goes')), folds: () => chatOf_(chatOf('both')),
  box: () => boxOf_(chatOf('names')), written: () => boxOf_(chatOf('certs')), running: () => boxOf_(chatOf('goes')),
  panel: () => html`<div class="panel-box s-panel"><${Panel} /></div>`,
  now: () => html`<main class="main s-now"><${Now} /></main>`,
  past: () => { S.list = 'history'; return html`<div class="side-box"><${Side} /></div>`; },
  few: () => listed(rowsOf('phone', 'map', 'forecast', 'flicker', 'words', 'names', 'server')),
};
const pieceNow = (part) => ({ row: 'list', tabs: 'top', header: 'top', messages: D.play === 'run' ? 'going' : 'messages', composer: { run: 'running', text: 'written' }[D.play] || 'box' }[part] || part);

/** The root of a sample in a look of its own, with all that the sheet goes by. */
const rootOf = (look, inner, more) => { const v = varsOf(look); return html`<div class=${cx('as', look.game > 0 && 'px', more)} style=${v} data-base=${v.base} data-game=${look.game} data-lines=${look.lines} data-frame=${look.frame} data-density=${look.density} data-motion=${look.motion} data-side=${look.side.at} data-tabs=${look.top.tabs ? '' : undefined} data-panel=${look.panel.at} ...${waysData(look.row.way)}>${inner}</div>`; };
/** A piece in another look, as it is drawn now: its elements alone, which only move as the sheet has them. */
const snap = (...of) => inSample(() => snapped(...of));
function snapped(look, what, wide, small) {
  const host = document.createElement('div'), was = [cfg, own, S.w, S.h, S.page, S.list], c = chatOf(), had = c && { ...c }; host.className = 'snap'; host.style.width = wide + 'px'; document.body.append(host);
  try { cfg = own = look; S.w = 1280; S.h = 800; S.page = 'chat'; render(what === 'window' ? html`<${App} more="in-shot whole" />` : rootOf(look, PIECE_OF[what](), cx('in-shot', small && 'in-card')), host); const out = host.firstElementChild.cloneNode(true); out.setAttribute('inert', ''); out.tops = [...host.querySelectorAll('.chat')].map((el) => el.scrollTop); for (const el of out.querySelectorAll('[data-part], [data-bar], [data-chat], [title]')) for (const k of ['data-part', 'data-bar', 'data-chat', 'title']) el.removeAttribute(k); return out; }
  finally { render(null, host); host.remove(); [cfg, own, S.w, S.h, S.page, S.list] = was; if (had) { for (const k of Object.keys(c)) if (!(k in had)) delete c[k]; Object.assign(c, had); } }
}
const LATER = new Set(), TURNS = []; let laterAt = 0, turning = false;
/** What takes long is drawn one after the other, so that nothing waits for all of it. */
const inTurn = (fn) => { TURNS.push(fn); if (turning) return; turning = true; const go_ = () => { const from = performance.now(); while (TURNS.length && performance.now() - from < 9) TURNS.shift()(); if (TURNS.length) return setTimeout(go_, 12); turning = false; inStep(); }; setTimeout(go_, 20); };
const SLOW_SNAPS = /^(window|messages|going|folds|sidebar|past|now|top)$/, ON_PAGE = /^(messages|going|folds|written|now)$/;
/** Drawn small. It is drawn anew as its look changes, a moment after a slider has come to rest. */
function Shot({ look, what, wide, k, high, y = 0, x = 0, c, full, fit }) {
  const el = useRef(), key = JSON.stringify([look, what, wide]), had = useRef('');
  useLayoutEffect(() => { const put_ = () => { if (!el.current || had.current === key) return; had.current = key; const it = snap(look, what, wide, k < 1); el.current.replaceChildren(it); [...it.querySelectorAll('.chat')].forEach((x, i) => { x.scrollTop = it.tops[i]; }); }; const heavy = SLOW_SNAPS.test(what); if (!had.current) return heavy ? inTurn(put_) : put_(); const it = { put_: heavy ? () => inTurn(put_) : put_ }; LATER.add(it); clearTimeout(laterAt); laterAt = setTimeout(() => { for (const one of LATER) one.put_(); LATER.clear(); inStep(); }, 140); return () => LATER.delete(it); }, [key]);
  useLayoutEffect(() => { if (!fit) return; const box = el.current.parentElement, see = () => { const to = box.clientWidth / wide; if (to > 0) { el.current.style.zoom = to; el.current.style.margin = `${-y}px 0 0 ${-x}px`; } }; see(); const sees = new ResizeObserver(see); sees.observe(box); return () => sees.disconnect(); }, [wide, y, x]);
  if (fit) return html`<span class=${cx('shot', ON_PAGE.test(what) && 'on-page', c)} style=${`aspect-ratio:${wide}/${high}`} aria-hidden="true"><span ref=${el} style=${`width:${wide}px`} /></span>`;
  return html`<span class=${cx('shot', ON_PAGE.test(what) && 'on-page', c)} style=${high ? `height:${high}px` : undefined} aria-hidden="true"><span ref=${el} style=${`width:${full ? '100%' : wide + 'px'};zoom:${k};margin:${-y}px 0 0 ${-x}px`} /></span>`;
}
/** Everything that pulses or passes goes by one clock, as in the app. */
const inStep = () => { for (const a of document.getAnimations()) if (/^(breathe|sweep|dims)$/.test(a.animationName || '') && a.startTime !== 0) a.startTime = 0; };

// ---------- templates, and the library that has them large ----------
const VIEW = { row: ['four', 262], sidebar: ['sidebar', 284], footer: ['footer', 284, 1], tabs: ['top', 430, 1], header: ['top', 430, 1], messages: ['messages', 340], composer: ['written', 300, 1], now: ['now', 860] };
const LARGE = { row: ['few'], sidebar: ['sidebar', 420], footer: ['footer', 84], tabs: ['top', 110], header: ['top', 110], messages: ['messages', 380], composer: ['written', 176] };
/** The whole window in a look. */
const Win = ({ look, c }) => html`<${Shot} look=${look} what="window" wide=${1280} high=${800} fit c=${cx('win-shot', c)} />`;
const TView = ({ part, look }) => { const v = VIEW[part]; return part === 'window' || part === 'panel' ? html`<${Win} look=${look} />` : html`<${Shot} look=${look} what=${v[0]} wide=${v[1]} high=${Math.round(v[1] / 1.75)} fit c=${v[2] ? 'mid' : ''} />`; };
/** The template that is on, or none where its reader has changed something of it. */
const wornOf = (part) => templatesOf(part).find((t) => isWorn(part, t));
/** Keeps what its reader made of a part as a template of their own. */
const Keep_ = ({ part }) => !wornOf(part) && templatesOf(part).length > 0 && html`<button type="button" class="soft small keep-it" title="Keep it as a template" onClick=${() => keepIt(part)}>Keep</button>`;
/** All templates of a part, large. The sample wears the one the pointer rests on, and keeps the one that is pressed. */
function Large({ part }) {
  const v = LARGE[part];
  return html`<div class=${cx('d-large', 'l-' + part)}>${templatesOf(part).map((t) => html`<span class=${cx('large-box', t.mine && 'mine')} key=${t.name}><button type="button" class="large-one" aria-pressed=${isWorn(part, t)} onClick=${() => wear(part, t)} ...${trying(() => with_(own, part, t.set))}><b>${t.name}</b>${v ? html`<${Shot} look=${with_(own, part, t.set)} what=${v[0]} wide=${420} k=${1} high=${v[1]} full />` : part === 'now' ? html`<${Shot} look=${with_(own, part, t.set)} what="now" wide=${960} high=${640} fit c="by-fit" />` : html`<${Win} look=${with_(own, part, t.set)} />`}</button>${t.mine && html`<${IB} n="pencil" s=${13} t="Rename" c="tp-x tp-name" click=${() => nameIt(part, t)} /><${IB} n="x" s=${13} t="Delete" c="tp-x" click=${() => dropIt(part, t)} />`}</span>`)}</div>${part === 'window' && html`<div class="acts"><button type="button" class="soft" onClick=${() => copyText(lookText())}>Copy as text</button><button type="button" class="soft" onClick=${() => dialog('paste')}>Paste a look</button></div>`}`;
}

// ---------- choices ----------
const SHOTS = {
  'row.lines': ['three', 230, 150], density: ['three', 230, 128], 'row.subs': ['subs', 270, 132],
  'side.group': ['sidebar', 284, 300, 96], 'side.find': ['sidebar', 284, 110], 'side.past': ['past', 284, 300, 96], 'side.kind': 'window', 'side.at': 'window', 'panel.at': 'window', frame: 'window', game: ['written', 300, 190],
  composer: ['written', 300, 190], engine: ['written', 360, 228], limits: ['written', 360, 228],
  'chat.width': ['messages', 1000, 420], 'chat.mine': ['messages', 340, 150], 'chat.marks': ['messages', 340, 170, 84], 'chat.work': ['messages', 340, 330, 100], 'chat.folds': ['folds', 340, 360], 'chat.thoughts': ['messages', 340, 210, 100], 'chat.live': ['going', 340, 300, 84], 'now.kind': ['now', 860, 480],
  corners: ['written', 300, 190], lines: 'window',
};
const isIn = (list, x) => list.includes(x), turned = (list, x, all) => { const next = isIn(list, x) ? list.filter((y) => y !== x) : [...list, x]; return all.map(([id]) => id).filter((id) => next.includes(id)); };
const Tick = () => html`<span class="d-tick"><${Icon} n="check" s=${11} /></span>`;
/** The ways of one state, any number of them at once. */
function Ways({ of }) {
  const w = own.row.way, all = WAYS[of], put_ = (id) => { change((c) => { c.row.way[of] = turned(c.row.way[of], id, all); }); };
  const alone = (id) => { const look = clone(own), x = look.row.way; x[of] = [id]; if (of === 'mark') x.light = []; if (of === 'light') x.mark = []; return look; };
  return html`<div class="d-cards">${all.map(([id, name]) => html`<button type="button" class="card-way" key=${id} aria-pressed=${isIn(w[of], id)} onClick=${() => put_(id)}><span class="d-cap">${name}<${Tick} /></span><${Shot} look=${alone(id)} what=${of} wide=${236} k=${0.7} full /></button>`)}</div>
    ${of === 'light' && html`<div class=${cx('knobs', !w.light.length && 'is-off')}><div class="tabs evenly" role="group" aria-label="From">${['left', 'right'].map((side) => html`<button type="button" key=${side} aria-pressed=${isIn(w.sides, side)} onClick=${() => change((c) => { const s = c.row.way.sides, to = isIn(s, side) ? s.filter((x) => x !== side) : ['left', 'right'].filter((x) => x === side || isIn(s, x)); c.row.way.sides = to.length ? to : [side === 'left' ? 'right' : 'left']; })}>${side === 'left' ? 'From the left' : 'From the right'}</button>`)}</div>${[['power', 'Strength'], ['reach', 'Reach']].map(([k, name]) => html`<label class="slide" key=${k}><span>${name}<b>${w[k]}</b></span><input type="range" min="10" max="100" step="5" value=${w[k]} style=${`--at:${((w[k] - 10) / 90) * 100}%`} onPointerDown=${begun} onInput=${(e) => { const x = +e.currentTarget.value; drift((c) => { c.row.way[k] = x; }); }} /></label>`)}</div>`}`;
}
/** The color of every state: several at once, or one by one. */
function States() {
  const w = own.row.way, base = modeOf(own), all = HUES[base], of = w.colors, put_ = (state, hue) => { change((c) => { c.row.way.colors[state] = hue === c.row.way.colors[FOLLOWS[state]] ? '' : hue; }); }, idle = (state) => (state === 'name' && !w.work.includes('tint') && !w.work.includes('full')) || (state === 'sweep' && !w.work.includes('sweep'));
  const dots = (set) => { const c = colorsOf(set); return html`<span class="dots5">${['work', 'wait', 'done', 'asks', 'bad'].map((k) => html`<i key=${k} style=${`background:${all[c[k]]}`} />`)}</span>`; };
  const same = (set) => { const c = colorsOf(set); return Object.keys(c).every((k) => (c[k] || '') === (of[k] || '')); };
  return html`<div class="d-sets">${SETS.map(([name, set]) => html`<button type="button" key=${name} aria-pressed=${same(set)} onClick=${() => change((c) => { c.row.way.colors = colorsOf(set); })}>${dots(set)}<span>${name}</span></button>`)}</div>
    <div class="hues">${Object.entries(STATES_OF).map(([k, name]) => html`<div class=${cx(idle(k) && 'is-off')} role="group" aria-label=${name} key=${k}><span>${name}</span><p>${Object.entries(all).map(([hue, color]) => html`<button type="button" key=${hue} title=${hue[0].toUpperCase() + hue.slice(1)} aria-label=${`${name}: ${hue}`} aria-pressed=${(of[k] || of[FOLLOWS[k]]) === hue} onClick=${() => put_(k, hue)}><i style=${`background:${color}`} /></button>`)}</p></div>`)}</div>`;
}
/** All a bar can have: what it has as that stands there, and before what stands at its end what it has not. */
const allOf = (bar) => { const has = own[bar].filter((p) => PIECES[p]), more = Object.keys(PIECES).filter((p) => PIECES[p].in.includes(bar) && !has.includes(p)), at = has.indexOf('gap'); has.splice(at < 0 ? has.length : at, 0, ...more); return has; };
/** The buttons a bar can have: those it has are lit, and a press puts one in where it stands or takes it out. */
function Pieces({ o }) {
  const kept_ = useRef(null), on = own[o.bar], has = on.filter((p) => PIECES[p]); if (kept_.current?.filter((p) => on.includes(p)).join() !== has.join()) kept_.current = allOf(o.bar); const list = kept_.current;
  return html`<fieldset class="choice"><legend>${o.name}</legend><div class="d-chips with-ic">${list.map((p) => html`<button type="button" key=${p} aria-pressed=${on.includes(p)} onClick=${() => change((c) => { const l = on.includes(p) ? on.filter((x) => x !== p) : [...on, p]; c[o.bar] = list.filter((x) => l.includes(x)); })}><${Icon} n=${PIECES[p].icon} s=${15} />${PIECES[p].name}</button>`)}</div></fieldset>`;
}
/** One thing to choose. Each of its values is drawn as the part would look with it, or stands there by its name. */
function One({ o, part }) {
  const v = o.path && get(own, o.path), put_ = (x) => { change((c) => { putAt(c, o.path, x); if (o.path === 'panel.open') for (const p of Object.values(S.panels)) p.open = x; }); }, next = (x) => () => { const look = clone(own); putAt(look, o.path, x); return look; };
  if (o.kind === 'pieces') return html`<${Pieces} o=${o} />`;
  if (o.kind === 'flag') return html`<label class="switch"><input type="checkbox" checked=${!!v} onChange=${() => put_(!v)} /><span>${o.name}</span></label>`;
  if (o.kind !== 'pick' || o.font) return html`<${Option} o=${o} />`;
  if (o.plain) return html`<fieldset class="choice by-name"><legend>${o.name}</legend><div class="d-chips one-of" role="radiogroup" aria-label=${o.name}>${o.values.map(([x, name]) => html`<button type="button" role="radio" key=${x} aria-checked=${v === x} onClick=${() => put_(x)}>${name}</button>`)}</div></fieldset>`;
  const s = SHOTS[o.path];
  return html`<fieldset class="choice"><legend>${o.name}</legend><div class=${cx('d-cards', o.values.length === 3 && 'three', !s && 'pics-cards')}>${o.values.map(([x, name]) => html`<button type="button" class="card-way" key=${x} aria-pressed=${v === x} onClick=${() => put_(x)}>${s ? (s === 'window' ? html`<${Win} look=${next(x)()} />` : html`<${Shot} look=${next(x)()} what=${s[0]} wide=${s[1]} high=${s[2]} y=${s[3]} fit c=${/^(written|footer)$/.test(s[0]) ? 'mid' : ''} />`) : html`<${PicOf} path=${o.path} v=${x} />`}<span class="d-cap">${name}</span></button>`)}</div></fieldset>`;
}
const Named = ({ list, part }) => list.filter((o) => !o.when || o.when(own)).map((o) => html`<${One} key=${o.name + (o.path || '')} o=${o} part=${part} />`);
const Group_ = ({ g, part }) => (g.ways ? html`<${Ways} of=${g.ways} />` : g.states ? html`<${States} />` : g.does ? html`<${Named} part=${part} list=${g.does.map((k) => (g.id === 'does' && DOES[k].long ? { ...DOES[k], name: DOES[k].long } : DOES[k]))} />` : html`<${Named} part=${part} list=${g.options} />`);
/** All that can be chosen of a part, in tabs. What the window does has few choices in many groups: one below the other. */
function Choices({ part }) {
  const groups = groupsOf(part), now = groupNow(part), list = part === 'do';
  return html`${!list && groups.length > 1 && html`<div class="choice-tabs"><${Tabs} label=${NAMES[part][0]} value=${now.id} list=${groups.map((g) => [g.id, g.name])} pick=${(id) => setD({ tab: { ...D.tab, [part]: id } })} /></div>`}
    <div class="scroll choice-in" key=${part + (list ? '' : now.id)}>${list ? groups.map((g) => html`<section class="part-of" key=${g.id}><h4>${g.name}</h4><${Group_} g=${g} part=${part} /></section>`) : html`<${Group_} g=${now} part=${part} />`}${list && html`<section class="part-of" ref=${(own) => own && D.seeks && requestAnimationFrame(() => { D.seeks = false; own.scrollIntoView(); })}><${Keys} /></section>`}</div>`;
}

// ---------- the stage ----------
const working = () => chats().filter((c) => c.run && !c.run.still && c.state === 'work' && !c.under && !c.hidden && !(S.chat === c.id));
const endOne = () => inSample(() => { const l = working(); if (l.length < 2) { makeWorld(); return draw(); } const c = l[D.turn++ % l.length]; c.run.beats = []; c.last = c.last || 'Done. Everything passes.'; const h = c.helpers; c.helpers = []; for (const x of CHATS) if (x.under === c.id && x.run) finish(x); finish(c); c.helpers = []; void h; stir = 2; draw(); });
const askOne = () => inSample(() => { const l = working(); if (l.length < 2) { makeWorld(); return draw(); } const c = l[D.turn++ % l.length]; c.run.beats.unshift(B.ask([{ ask: pickFrom(['Which way should it go?', 'May I clear the old builds?', 'How narrow may it get?'], D.turn), options: [['The short way'], ['The thorough way']] }])); next(c); draw(); });
const PLAYS = { messages: [['end', 'Finished'], ['run', 'At work']], composer: [['end', 'Empty'], ['text', 'Written'], ['run', 'At work']] };
/** What one can have happen in a sample. */
const Plays = ({ part }) => (part === 'row' || part === 'sidebar' ? html`<div class="d-plays"><button type="button" class="soft small" onClick=${endOne}>Finish one</button><button type="button" class="soft small" onClick=${askOne}>Have one ask</button></div>` : PLAYS[part] ? html`<div class="d-plays"><${Tabs} label="Sample" value=${PLAYS[part].some(([k]) => k === D.play) ? D.play : 'end'} list=${PLAYS[part]} pick=${(k) => { D.play = k; showChat(); setD({}); }} /></div>` : null);
const Sample = ({ part }) => html`<${Sized}>${(PIECE_OF[pieceNow(part)] || (() => null))()}</${Sized}>`;
const isAsIs = (part) => alike(own, DEFAULT, part);
const Back = ({ part }) => html`<${IB} n="rotate-ccw" s=${14} t="As it was" c=${cx('back-it', isAsIs(part) && 'dim')} click=${() => { change((c) => { for (const path of pathsIn(part)) putAt(c, path, clone(get(DEFAULT, path))); }); }} />`;
/** The part alone, or in the window it belongs to. */
const Views = () => html`<div class="tabs evenly views" role="tablist" aria-label="Shown">${[['in', 'app-window', 'Window'], ['alone', 'scan', 'Focused']].map(([id, icon, name]) => html`<button type="button" role="tab" key=${id} aria-selected=${D.view === id} onClick=${() => setD({ view: id })}><${Icon} n=${icon} s=${14} />${name}</button>`)}</div>`;
const viewsOf = (part) => part !== 'window' && part !== 'do' && html`<${Views} />`;
function Stage({ part }) {
  const alone = D.view === 'alone' && part !== 'window';
  return html`<section class=${cx('d-stage', 'of-' + part)} aria-label="Sample"><div class="d-floor">${alone ? dressed(html`<${Sample} part=${part} />`, 'worn') : html`<${Scene} part=${part} />`}${alone && html`<div class="d-below"><${Plays} part=${part} /></div>`}</div></section>`;
}

// ---------- the window around it ----------
const WIN_W = 1280, WIN_H = 800, NEAR = { sidebar: '.side-box', row: '.side .scroll', footer: '.side .foot', tabs: '.toptabs', header: '.main > .head', messages: '.main > .chat', composer: '.main > .below', panel: '.panel-box', now: '.side .fleet' };
const useSize = (el) => { const [size, put_] = useState(null); useLayoutEffect(() => { const see = () => el.current && put_((was) => (was?.w === el.current.clientWidth && was.h === el.current.clientHeight ? was : { w: el.current.clientWidth, h: el.current.clientHeight })); see(); const sees = new ResizeObserver(see); sees.observe(el.current); return () => sees.disconnect(); }, []); return size; };
// Where one looks at the window from: how large it is drawn, and where its corner lies. `own`: its reader moved it.
const CAM = { of: '', k: 0.5, x: 0, y: 0, own: false };
/** The place from which a part of the window is seen as large as it is, or as it fits, with as much of the rest as has room. */
function seen([x, y, w, h], { w: W, h: H }) {
  const pad = 20, k = clamp(Math.min((W - pad * 2) / w, (H - pad * 2) / h), 0.05, 1), along = (from, long, room, whole) => (whole * k <= room - pad * 2 ? (room - whole * k) / 2 : clamp(room / 2 - (from + long / 2) * k, room - pad - whole * k, pad));
  return { k, x: along(x, w, W, WIN_W), y: along(y, h, H, WIN_H) };
}
/** The whole window over its sample chats, with the part that is customized in the light. The wheel makes it larger and smaller, and a drag moves it. */
function Scene({ part }) {
  const box = useRef(), inner = useRef(), says = useRef(), size = useSize(box), [lies, setLies] = useState({}), near = part === 'window' ? '' : part;
  useLayoutEffect(() => { const all = inner.current.getBoundingClientRect(), k = all.width / WIN_W, found = {}; for (const [id, sel] of Object.entries(NEAR)) { const el = inner.current.querySelector(id === 'now' && D.part === 'now' ? '.main' : sel); if (!el) continue; const r = el.getBoundingClientRect(); if (r.width) found[id] = [(r.left - all.left) / k, (r.top - all.top) / k, r.width / k, r.height / k].map((v) => Math.round(v)); } if (JSON.stringify(found) !== JSON.stringify(lies)) setLies(found); });
  const at = lies[near]; if (CAM.of !== part) { CAM.of = part; CAM.own = false; box.current?.classList.remove('by-hand'); } if (size && !CAM.own && (at || !near)) Object.assign(CAM, seen(at || [0, 0, WIN_W, WIN_H], size));
  const place = () => { const s = inner.current.style; s.transform = `translate(${CAM.x.toFixed(1)}px,${CAM.y.toFixed(1)}px) scale(${CAM.k.toFixed(4)})`; s.setProperty('--k', (1 / CAM.k).toFixed(4)); says.current.textContent = Math.round(CAM.k * 100) + ' %'; };
  useLayoutEffect(place);
  // Moved by hand it follows at once, without drawing the page anew for it.
  const paint = () => { const W = box.current.clientWidth, H = box.current.clientHeight; CAM.x = clamp(CAM.x, 70 - WIN_W * CAM.k, W - 70); CAM.y = clamp(CAM.y, 70 - WIN_H * CAM.k, H - 70); CAM.own = true; place(); };
  const zoomAt = (by, px = box.current.clientWidth / 2, py = box.current.clientHeight / 2) => { const k = clamp(CAM.k * by, 0.2, 4); CAM.x = px - ((px - CAM.x) / CAM.k) * k; CAM.y = py - ((py - CAM.y) / CAM.k) * k; CAM.k = k; paint(); };
  const still = (on) => box.current?.classList.toggle('by-hand', on);
  useEffect(() => { const el = box.current, wheel = (e) => { if (roomOf(part).short && !e.ctrlKey) return; e.preventDefault(); const r = el.getBoundingClientRect(), by = e.deltaY * (e.deltaMode ? 24 : 1); still(true); zoomAt(Math.exp(-by * (e.ctrlKey ? 0.008 : 0.0016)), e.clientX - r.left, e.clientY - r.top); }; el.addEventListener('wheel', wheel, { passive: false }); return () => el.removeEventListener('wheel', wheel); }, []);
  const touches = useRef(new Map()).current;
  const down = (e) => {
    if (e.button || e.target.closest('.d-below')) return; touches.set(e.pointerId, [e.clientX, e.clientY]); const from = { x: CAM.x, y: CAM.y }, x0 = e.clientX, y0 = e.clientY; let moved = false;
    const move = (ev) => {
      if (!touches.has(ev.pointerId)) return; const was = [...touches.values()]; touches.set(ev.pointerId, [ev.clientX, ev.clientY]); const now = [...touches.values()], r = box.current.getBoundingClientRect(), far = ([a, b]) => Math.hypot(a[0] - b[0], a[1] - b[1]);
      if (now.length === 2 && ev.pointerId === e.pointerId) { moved = true; still(true); return zoomAt(far(now) / Math.max(1, far(was)), (now[0][0] + now[1][0]) / 2 - r.left, (now[0][1] + now[1][1]) / 2 - r.top); }
      if (now.length > 1 || (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5)) return; if (!moved) { moved = true; still(true); box.current.classList.add('is-held'); } CAM.x = from.x + ev.clientX - x0; CAM.y = from.y + ev.clientY - y0; paint();
    };
    // The press that ends a drag chooses no part.
    const up = (ev) => { touches.delete(ev.pointerId); if (ev.pointerId !== e.pointerId) return; for (const [k, fn] of [['pointermove', move], ['pointerup', up], ['pointercancel', up]]) removeEventListener(k, fn); box.current?.classList.remove('is-held'); if (moved) { const stop_ = (c) => { c.preventDefault(); c.stopPropagation(); }; addEventListener('click', stop_, true); setTimeout(() => removeEventListener('click', stop_, true), 60); } };
    for (const [k, fn] of [['pointermove', move], ['pointerup', up], ['pointercancel', up]]) addEventListener(k, fn);
  };
  const step = (by) => { still(false); zoomAt(by); }, fits = () => { still(false); CAM.own = false; draw(); };
  const keys = (e) => { if (e.target !== e.currentTarget || e.ctrlKey || e.metaKey) return; const go_ = { ArrowLeft: [60, 0], ArrowRight: [-60, 0], ArrowUp: [0, 60], ArrowDown: [0, -60] }[e.key]; if (go_) { e.preventDefault(); still(false); CAM.x += go_[0]; CAM.y += go_[1]; paint(); } else if (/^[+=]$/.test(e.key)) step(1.25); else if (e.key === '-') step(0.8); else if (e.key === '0') fits(); };
  return html`<div class="scene" ref=${box} tabindex="0" role="group" aria-label="The window" onPointerDown=${down} onKeyDown=${keys}><div class="scene-in" ref=${inner} style=${`width:${WIN_W}px;height:${WIN_H}px`}><${InSample}><${InLook} look=${shownNow()}><${Sized} w=${WIN_W} h=${WIN_H}><${App} more="in-scene" /></${Sized}></${InLook}><${Again} /></${InSample}><${OfWindow} />
    ${at && html`<i class="dims" style=${`left:${at[0]}px;top:${at[1]}px;width:${at[2]}px;height:${at[3]}px`} />`}</div>
    <div class="d-below"><div class="cv-tools"><${IB} n="minus" s=${14} t="Smaller" click=${() => step(0.8)} /><span class="w-zoom" ref=${says} /><${IB} n="plus" s=${14} t="Larger" click=${() => step(1.25)} /><i /><${IB} n="locate" s=${15} t="Center" click=${fits} /></div><${Plays} part=${part} /></div></div>`;
}

// ---------- the page ----------
// In the window the message box and the messages are those of the chat that shows what was asked for.
const CHAT_FOR = { composer: { end: 'names', text: 'certs', run: 'tide' }, messages: { end: 'dates', run: 'tide' } };
const showChat = () => inSample(() => { const id = CHAT_FOR[D.part]?.[D.play] || 'tide'; S.page = D.part === 'now' ? 'now' : 'chat'; if (S.chat !== id) { S.chat = id; const t = S.tabs.find((x) => x.chat === id); if (t) S.tab = t.id; else { const own_ = S.tabs.find((x) => x.id === 't0'); own_.chat = id; S.tab = 't0'; } } });
const choosePart_ = (part) => { D.tries = null; D.part = part; D.play = part === 'messages' ? 'run' : 'end'; showChat(); setD({}); };
const OF_WHOLE = ['mode', 'dark', 'light', 'font', 'codeFont', 'text', 'codeText', 'leading', 'ligatures', 'game', 'corners', 'lines', 'frame', 'zoom', 'motion'];
const isTouched = (part) => (part === 'window' ? OF_WHOLE.some((path) => !sameAs(path)) : !isAsIs(part));
/** The parts as the list of Settings has them: those whose name holds `q`. */
const partsNamed = (q) => NAMED_PARTS.filter((id) => NAMES[id][0].toLowerCase().includes(q));
const PartEntries = ({ list }) => html`<div class="set-parts">${list.map((id) => { const on = isLook() && D.part === id; return html`<button type="button" key=${id} class=${cx(on && 'on', (id === 'do' || id === 'sidebar') && 'd-apart')} aria-current=${on ? 'true' : undefined} onClick=${() => customize(id)}><${Icon} n=${NAMES[id][1]} s=${15} /><span>${NAMES[id][0]}</span>${isTouched(id) && html`<i class="d-touched" title="Changed" />`}</button>`; })}</div>`;
/** How the page is divided: the sample, and beside it the choices, or below it where that leaves too little of either. */
function roomOf(part) {
  const page = S.room.w - (S.room.w < 640 ? 0 : own.side.width + (own.frame === 'inset' ? 7 : 0)), has = part !== 'do', most = page - 360, beside = has && most >= 330 && S.room.h >= 300 ? Math.round(clamp(D.wide || clamp(page * 0.36, 330, 920), 330, most)) : 0;
  return { page, beside, most, short: has && !beside && S.room.h < 450, narrow: page - beside - (beside || tabbed() ? 0 : 138) < (part === 'window' || part === 'do' ? 360 : 560) };
}
const Steps = ({ part }) => html`<${IB} n="undo-2" t="Undo" c=${past.length ? '' : 'dim'} click=${undo} /><${IB} n="redo-2" t="Redo" c=${ahead.length ? '' : 'dim'} click=${redo} />${part !== 'do' && html`<${IB} n="eye" t="Hold for the original" on=${S.peekLook} onPointerDown=${() => set({ peekLook: true })} onPointerUp=${() => set({ peekLook: false })} onPointerLeave=${() => S.peekLook && set({ peekLook: false })} />`}`;
/** The templates, and the choices one goes on with. */
const halves = (c) => html`<${Tabs} label="Customize" c=${c} value=${D.half} list=${[['templates', 'Templates'], ['choices', 'Choices']]} pick=${(half) => { D.tries = null; setD({ half }); }} />`;
const Half = ({ part }) => (D.half === 'templates' ? html`<div class="scroll in-column" key=${part}><${Large} part=${part} /></div>` : html`<${Choices} part=${part} />`);
/** The page of Look and behavior: the part as a chat stands, and below it the choices where they have no room beside it. */
function DeskPage() {
  const part = D.part, r = roomOf(part), about = html`<${Back} part=${part} /><${Keep_} part=${part} />`;
  useLayoutEffect(inStep);
  return html`<div class="desk-top"><header class="head desk-head">${!tabbed() && html`<${ToList} />`}<div class="title"><${Icon} n=${NAMES[part][1]} s=${15} /><b class="named">${NAMES[part][0]}</b></div>${!r.narrow && about}<span class="gap" />${!r.narrow && viewsOf(part)}<${Steps} part=${part} />${!r.beside && ends()}</header></div>
    ${r.narrow && html`<div class="desk-bar"><div class="d-bar">${about}<span class="gap" />${viewsOf(part)}</div></div>`}
    ${part === 'do' ? html`<div class="desk"><div class="d-only"><div class="d-choices"><${Choices} part="do" /></div></div></div>` : html`<div class=${cx('desk', !r.beside && 'low', r.short && 'short')}><${Stage} part=${part} />${!r.beside && html`<div class="d-choices"><div class="d-in"><div class="halves-of">${halves('evenly')}</div><${Half} part=${part} /></div></div>`}</div>`}`;
}
/** The choices beside the page, as wide as they are made there. */
function DeskBox() {
  const part = D.part, r = roomOf(part); if (!r.beside) return null;
  return html`<div class="desk-box" style=${`width:${r.beside}px`}><${Grip} of="choices" flip at=${() => roomOf(part).beside} low=${330} high=${() => r.most} first=${0} put=${(v) => setD({ wide: v })} /><div class="d-in"><header class="head">${halves()}<span class="gap" />${ends()}</header><${Half} part=${part} /></div></div>`;
}

// ---------- the chats of the samples ----------
// They are others than those of the window. While a sample is drawn, or something happens in one, all reads theirs, and the
// window's own wait as they stand.
const OF_WORLD = ['page', 'chat', 'sub', 'list', 'tabs', 'tab', 'panels', 'shown', 'folded', 'drafts', 'wires', 'feed', 'alerts', 'clock', 'pace', 'sheet', 'drawer', 'find', 'scope', 'menu', 'dialogs', 'palette', 'peek', 'toast', 'focus', 'naming', 'deep', 'start', 'w', 'h'];
let within = false, window_ = null, sample_ = null;
const taken_ = () => { const s = {}; for (const k of OF_WORLD) s[k] = S[k]; return { s, chats: [...CHATS] }; }, given_ = ({ s, chats }) => { Object.assign(S, s); CHATS.splice(0, CHATS.length, ...chats); };
function enter() {
  if (within) return false; window_ = taken_(); within = true;
  if (sample_) given_(sample_); else { Object.assign(S, { page: 'chat', chat: 'tide', sub: undefined, list: 'chats', menu: null, palette: null, peek: null, dialogs: [], alerts: [], toast: null, focus: '', naming: false, deep: true, start: null, sheet: false, drawer: false, find: null, shown: {}, folded: {}, panels: {}, drafts: [], tabs: [{ id: 't0', page: 'chat', chat: 'tide', used: true }, { id: 't1', page: 'chat', chat: 'map', used: true }], tab: 't0' }); deskWorld(); }
  return true;
}
function leave() { if (!within) return; sample_ = taken_(); given_(window_); within = false; }
function inSample(fn) { const went = enter(); try { return fn(); } finally { if (went) leave(); } }
const InSample = ({ children }) => { enter(); return children; }, OfWindow = () => { leave(); return null; };
/** Something in a sample that is drawn again by itself would read the window's chats: all is drawn in its place. */
htmPreact.options.debounceRendering = (again) => { setTimeout(() => { drawNow(); again(); }); };
const beatSample = (dt) => { if (isLook() && D.part !== 'do' && sample_) inSample(() => beatOf(dt)); };

// ---------- going there ----------
const isLook = () => S.page === 'settings' && S.setting === 'look';
/** Goes to where a part is customized, or where that was left, and back from there where that is asked for without one. */
function customize(part = null) {
  if (!part && isLook()) return leaveSettings();
  // Words that do not lead there were for something else.
  const sought = soughtSettings((S.findSetting || '').trim().toLowerCase()); if (!(sought.parts ? sought.parts.includes(part || D.part) : sought.list.some((s) => s.id === 'look'))) S.findSetting = '';
  S.setting = 'look'; choosePart_(part === 'do' || part === 'window' ? part : PARTS[part]?.alias ? { live: 'messages', limits: 'composer', lists: 'sidebar' }[part] : PARTS[part] ? part : D.part); go('settings');
}
/** Goes to the part, and to the tab of what one can choose of it: the keys stand below all else the window does, and are in sight then. */
function customizeAt([part, tab]) { if (tab) Object.assign(D, { half: 'choices', tab: { ...D.tab, [part]: tab } }); D.seeks = tab === 'keys'; customize(part); }
/** Goes back from Settings to where one was, or to the list of chats where that of Settings filled the window. */
function leaveSettings() { const list = !S.deep; D.tries = null; S.opts.keying = ''; S.findSetting = ''; goBack(); if (list) set({ deep: false }); }
