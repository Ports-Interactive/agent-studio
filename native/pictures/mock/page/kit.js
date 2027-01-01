// The ground every part stands on: the state, the draw, Undo, and the small controls all parts share.
const { html, render, useRef, useEffect, useLayoutEffect, useState } = htmPreact;
const cx = (...names) => names.filter(Boolean).join(' ');
const QUIET = matchMedia('(prefers-reduced-motion: reduce)').matches;
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
let made = 0;
const uid = (p = 'n') => p + ++made;

const S = {
  page: 'chat', chat: 'tide', list: 'chats', deep: true, w: 1294, h: 860, visible: true,
  menu: null, dialogs: [], palette: null, edit: null, drag: null, toast: null, alerts: [], focus: '', peek: null, peekLook: false,
  panels: {}, scope: 'reply', folded: {}, shown: {}, find: null, sheet: false, drawer: false, naming: false,
  tabs: [{ id: 't0', page: 'chat', chat: 'tide', used: true }, { id: 't1', page: 'chat', chat: 'map', used: true }], tab: 't0',
  usage: 'limits', period: '7 days', costBy: 'Accounts', costOf: 'cost', costOnly: '', setting: 'accounts', flow: 'ship', screen: 'road', node: '', run: '',
  start: null, drafts: [], wires: [], feed: [], opts: {}, power: false, update: '', pace: 1, clock: 0,
};
const store = { get: (k) => { try { return JSON.parse(localStorage.getItem('revamp2-' + k)); } catch { return null; } }, put: (k, v) => { try { localStorage.setItem('revamp2-' + k, JSON.stringify(v)); } catch {} } };
let own = merge(DEFAULT, broughtUp(store.get('look'))), past = [], ahead = [], cfg = own;
// A look kept from before: one theme and one accent became a theme for the dark and one for the light.
function broughtUp(l) {
  if (!l) return l; const o = JSON.parse(JSON.stringify(l)); if (o.theme || o.accent || o.contrast) { const t = o.theme ? THEME.presetTheme(o.theme) : null, m = t?.mode === 'light' ? 'light' : 'dark'; o.mode = m; o[m] = { ...(t ? { theme: t.id } : {}), ...(o.contrast ? { contrast: o.contrast } : {}), ...(o.accent ? { colors: { accent: o.accent } } : {}) }; } for (const k of ['theme', 'accent', 'contrast']) delete o[k];
  if (o.game) o.game = 1; if (o.game && o.font === 'Saira') delete o.font; if (/desk|street/.test(o.now?.kind)) delete o.now.kind; if (o.do?.follow !== undefined && !/^(end|page|off)$/.test(o.do.follow)) o.do.follow = o.do.follow === false ? 'off' : 'end'; if (o.panel) delete o.panel.wide; return o;
}

let mount, queued = false;
function draw() {
  if (queued || !mount) return;
  queued = true;
  // With the next picture of the screen, or shortly after where the browser holds those back.
  const go = () => { if (!queued) return; queued = false; cfg = own; render(html`<${S.edit ? Desk : App} />`, mount); };
  requestAnimationFrame(go); setTimeout(go, 100);
}
/** Draws at once, for what has to be measured before the next picture. */
function drawNow() { queued = false; cfg = own; render(html`<${S.edit ? Desk : App} />`, mount); }
const set = (more) => { Object.assign(S, more); draw(); };
const looked = () => { store.put('look', differs(own)); draw(); document.dispatchEvent(new Event('look')); };
/** A change of the look or the behavior, which Undo takes back. */
function change(fn) { past.push(clone(own)); ahead = []; const next = clone(own); fn(next); own = next; looked(); }
/** The same while something is still being dragged: Undo goes back to where the drag began. */
const begun = () => { past.push(clone(own)); ahead = []; };
const drift = (fn) => { const next = clone(own); fn(next); own = next; looked(); };
const undo = () => { if (past.length) { ahead.push(own); own = past.pop(); looked(); } };
const redo = () => { if (ahead.length) { past.push(own); own = ahead.pop(); looked(); } };

let toasting;
/** One line at the bottom of the window, with a way back where there is one. */
const tell = (text, act) => { set({ toast: { text, act } }); clearTimeout(toasting); toasting = setTimeout(() => set({ toast: null }), act ? 6000 : 3200); };

// ---------- words and numbers ----------
const time = (s) => (s < 60 ? Math.floor(s) + 's' : s < 3600 ? Math.floor(s / 60) + 'm ' + String(Math.floor(s % 60)).padStart(2, '0') + 's' : Math.floor(s / 3600) + 'h ' + (Math.floor(s / 60) % 60) + 'm');
const many = (n, one, more = one + 's') => `${n.toLocaleString('en-US')} ${n === 1 ? one : more}`;
const dollars = (v) => '$' + (v < 100 ? v.toFixed(2) : Math.round(v).toLocaleString('en-US'));
const tokens = (k) => (k >= 1000 ? (k / 1000).toFixed(1) + 'M' : k >= 100 ? Math.round(k) + 'K' : (Math.round(k * 10) / 10) + 'K');
/** The time of day in the sample world: it starts shortly before noon and goes on by itself. */
const hm = (ago = 0) => { const m = 11 * 60 + 58 + Math.floor((S.clock - ago) / 60); return `${Math.floor(m / 60) % 24}:${String(((m % 60) + 60) % 60).padStart(2, '0')}`; };

// ---------- small things ----------
const dotPaths = {};
function dotPath(name) {
  if (dotPaths[name]) return dotPaths[name];
  const raw = atob(DOTS[name]), on = (x, y) => (raw.charCodeAt((y * 24 + x) >> 3) >> (7 - ((y * 24 + x) & 7))) & 1;
  let d = '';
  for (let y = 0; y < 24; y++) for (let x = 0; x < 24; x++) if (on(x, y)) { let u = 1; while (x + u < 24 && on(x + u, y)) u++; d += `M${x} ${y}h${u}v1h-${u}z`; x += u; }
  return (dotPaths[name] = d);
}
const Icon = ({ n, s = 16, c }) =>
  cfg.game >= 1 && DOTS[n]
    ? html`<svg class=${cx('ic', c)} width=${s} height=${s} viewBox="0 0 24 24" fill="currentColor" shape-rendering="crispEdges" aria-hidden="true"><path d=${dotPath(n)} /></svg>`
    : html`<svg class=${cx('ic', c)} width=${s} height=${s} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" dangerouslySetInnerHTML=${{ __html: LINES[n] || '' }} />`;
const artOf = (m) => [0, 1, 2, 3, 4].map((k) => `--k${k}:${THEME.art[`--art-${m}-${k}`] || 'transparent'}`).join(';');
const Print = ({ m, s = 18, a, c }) => {
  // Drawn in pixels it takes the nearest of the sizes that cover whole pixels.
  const dots = cfg.game >= 1 && PRINT_DOTS[m], g = dots ? [10, 15, 21, 24].reduce((x, y) => (Math.abs(y / 0.75 - s) < Math.abs(x / 0.75 - s) ? y : x)) : 64, px = dots ? g / 0.75 : s;
  return html`<span class=${cx('print', c)} style=${`width:${px}px;height:${px}px;${a ? `--of:${ACCOUNTS[a].color}` : ''}`} data-framed=${a ? '' : undefined}><svg viewBox=${`0 0 ${g} ${g}`} style=${artOf(m)} shape-rendering=${dots ? 'crispEdges' : undefined} aria-hidden="true" dangerouslySetInnerHTML=${{ __html: `<rect class="k0" width="${g}" height="${g}"/>${dots ? dots[g] : PRINTS[m] || ''}` }} /></span>`;
};
const Dot = ({ a, s }) => html`<i class="dot" style=${`background:${typeof a === 'string' ? ACCOUNTS[a]?.color || a : a.color}${s ? `;width:${s}px;height:${s}px` : ''}`} />`;
const IB = ({ n, t, on, click, s, c, ...rest }) => html`<button type="button" class=${cx('ib', on && 'is-on', c)} title=${t} aria-label=${t} aria-pressed=${on === undefined ? undefined : !!on} onClick=${click} ...${rest}><${Icon} n=${n} s=${s} /></button>`;
const Bars = ({ used, tone }) => html`<span class="meter" data-tone=${tone}><i style=${`width:${Math.min(100, used)}%`} /></span>`;
/** A limit: gray up to where what is used and what is expected by now agree, then the color of the pace, solid where too much is used and clear where there is room. */
const Pace = ({ l }) => { const full = l.used >= 100, both = full ? 100 : Math.min(l.used, l.to), gap = Math.abs(l.used - l.to); return html`<span class="pace" data-tone=${stands(l)}><s style=${`width:${both}%`} />${!full && (l.used > l.to ? html`<u class="over" style=${`left:calc(${both}% + 1.334px);width:calc(${gap}% - 1.334px)`} />` : html`<u class="room" style=${`left:${both}%;width:${gap}%`} />`)}</span>`; };
/** The same of what nothing is expected of, as a chat's context: gray, or all of it in the color it warns in. */
const Filled = ({ used, tone }) => html`<span class="pace alone" data-tone=${tone}><s style=${`width:${Math.min(100, used)}%`} /></span>`;
/** How far off it is, in words. */
const ByPace = ({ l, whole }) => html`<em class="by-pace" data-tone=${stands(l)}>${whole ? pacedBy(l) : offBy(l)}</em>`;
/** The same with what is expected written at its place under the bar. */
const PaceAt = ({ l }) => html`<div class="pace-at"><${Pace} l=${l} /><small style=${`left:${l.to}%;translate:${-l.to}% 0`}>${Math.round(l.to)}% expected</small></div>`;
/** The limit that would stop it first, as a ring. */
const Ring = ({ l }) => l && html`<button type="button" class=${cx('ring', l.used > l.to && 'over')} data-tone=${stands(l)} style=${`--both:${Math.min(l.used, l.to)}%;--to:${Math.max(l.used, l.to)}%`} title=${`${l.name}: ${inWords(l)}`} onClick=${() => go('usage', { usage: 'limits' })} />`;
/** Told whole, in a card. */
const LimitCard = ({ l, more }) => html`<div class="limit paced" data-tone=${stands(l)}><span><b>${l.name}</b><small>${l.used >= 100 ? 'Back' : 'Resets'} ${l.reset}</small></span><${PaceAt} l=${l} /><span><b>${Math.round(l.used)}% used</b><${ByPace} l=${l} whole />${more && html`<small>${more}</small>`}</span></div>`;
const Tabs = ({ label, value, list, pick, c }) => html`<div class=${cx('tabs', c)} role="tablist" aria-label=${label}>${list.map(([id, name, more]) => html`<button type="button" role="tab" key=${id} aria-selected=${value === id} title=${typeof name === 'string' ? name : undefined} onClick=${() => pick(id)}>${name}${more !== undefined && html`<small>${more}</small>`}</button>`)}</div>`;
const Switch = ({ name, note, on, set, off }) => html`<label class=${cx('switch', off && 'is-off')}><input type="checkbox" checked=${!!on} disabled=${!!off} onChange=${(e) => set(e.currentTarget.checked)} /><span>${name}${note && html`<small>${note}</small>`}</span></label>`;
const Opt = ({ name, note, children }) => html`<div class="opt"><span>${name}${note && html`<small>${note}</small>`}</span>${children}</div>`;
const Nums = ({ add, del }) => html`<span class="nums"><b class="add">+${add}</b>${del > 0 && html` <b class="del">−${del}</b>`}</span>`;
/** One choice of a list, opened as a menu: a check on the chosen, arrows and letters to move, a field where it is long. */
const Pick = ({ value, list, label, set: choose, wide, icon }) => { const at = list.find((x) => (Array.isArray(x) ? x[0] : x) === value), name = Array.isArray(at) ? at[1] : at ?? value; return html`<button type="button" class=${cx('soft pick', wide && 'wide')} aria-label=${label ? `${label}: ${name}` : undefined} aria-haspopup="listbox" onClick=${(e) => menu('pick', e, { list, value, choose, label })}>${icon && html`<${Icon} n=${icon} s=${14} />`}<span>${name}</span><${Icon} n="chevron-down" s=${13} /></button>`; };
const Field = ({ value, set: put, label, area, rows = 3, enter, ...rest }) => (area ? html`<textarea class="field" rows=${rows} aria-label=${label} value=${value} onInput=${(e) => put(e.currentTarget.value)} ...${rest} />` : html`<input class="field" aria-label=${label} value=${value} onInput=${(e) => put(e.currentTarget.value)} onKeyDown=${(e) => e.key === 'Enter' && enter && enter()} ...${rest} />`);
/** Marks the words being looked for. */
const marked = (text, q) => { if (!q) return text; const out = [], low = text.toLowerCase(), w = q.toLowerCase(); let i = 0, at; while ((at = low.indexOf(w, i)) >= 0) { if (at > i) out.push(text.slice(i, at)); out.push(html`<mark>${text.slice(at, at + w.length)}</mark>`); i = at + w.length; } out.push(text.slice(i)); return out; };
/** Text as an answer writes it: `code`, **strong**, and nothing else. */
const Rich = ({ text, q }) => text.split(/(`[^`]*`?|\*\*[^*]*(?:\*\*)?)/).map((t) => (t[0] === '`' ? html`<code>${marked(t.replace(/`/g, ''), q)}</code>` : t.startsWith('**') ? html`<b>${marked(t.replace(/\*\*/g, ''), q)}</b>` : marked(t, q)));

// ---------- edges to drag ----------
/** An edge between two parts: drag it, double click it to go back, or move it with the arrows. */
function Grip({ of, at, low, high, first, put, shut, side = 'x', flip }) {
  const press = (e) => {
    if (e.button) return; e.preventDefault(); e.stopPropagation(); const el = e.currentTarget, from = side === 'x' ? e.clientX : e.clientY, box = mount.firstElementChild, k = box.getBoundingClientRect().width / box.offsetWidth || 1, was = at(); let moved = false; begun(); document.documentElement.classList.add('is-sizing', side);
    const move = (ev) => { const by = (((side === 'x' ? ev.clientX : ev.clientY) - from) / k) * (flip ? -1 : 1); if (!moved && Math.abs(by) < 3) return; moved = true; const want = was + by; if (shut && shut(want)) return; put(Math.round(clamp(want, low, high()))); };
    const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); removeEventListener('pointercancel', up); document.documentElement.classList.remove('is-sizing', side); if (!moved) past.pop(); el.blur(); draw(); };
    addEventListener('pointermove', move); addEventListener('pointerup', up); addEventListener('pointercancel', up);
  };
  const keys = (e) => { const go = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[e.key]; if (go) { e.preventDefault(); put(clamp(at() + go * (flip ? -1 : 1) * (e.shiftKey ? 50 : 10), low, high())); } if (e.key === 'Enter') put(first); };
  return html`<div class=${cx('grip', side === 'y' && 'flat')} role="separator" tabindex="0" aria-label=${`Width of the ${of}`} aria-orientation=${side === 'x' ? 'vertical' : 'horizontal'} aria-valuenow=${at()} title="Drag, or double click to go back" onPointerDown=${press} onDblClick=${() => { begun(); put(first); }} onKeyDown=${keys} />`;
}

// ---------- menus ----------
const MENUS = {}, DIALOGS = {};
const boxOf = (el) => { const box = mount.firstElementChild, r = el.getBoundingClientRect(), b = box.getBoundingClientRect(), k = b.width / box.offsetWidth || 1; return { x: (r.left - b.left) / k, y: (r.top - b.top) / k, w: r.width / k, h: r.height / k }; };
function menu(kind, e, more = {}) {
  const el = e.currentTarget || e, same = S.menu && S.menu.anchor === el;
  set({ menu: same ? null : { kind, anchor: el, ...boxOf(el), ...more }, peek: null });
}
/** A menu where the pointer is, for a right click or a long press. */
function menuHere(kind, e, more = {}) {
  e.preventDefault(); e.stopPropagation(); const box = mount.firstElementChild, b = box.getBoundingClientRect(), k = b.width / box.offsetWidth || 1;
  set({ menu: { kind, anchor: null, x: (e.clientX - b.left) / k, y: (e.clientY - b.top) / k, w: 0, h: 0, ...more }, peek: null });
}
const Item = ({ icon, name, note, keys, on, danger, click, off, children, stay }) => html`<button type="button" class=${cx('item', danger && 'danger')} disabled=${off} role=${on === undefined ? 'menuitem' : 'menuitemradio'} aria-checked=${on} onClick=${(e) => { const was = S.menu; if (!stay) set({ menu: null }); click(e, was); }}>${children || (icon && html`<${Icon} n=${icon} />`)}<span>${name}</span>${note && html`<small>${note}</small>`}${on && html`<${Icon} n="check" s=${14} />`}${keys && html`<kbd>${keys}</kbd>`}</button>`;
MENUS.pick = ({ m }) => {
  const [q, setQ] = useState(''), list = m.list.map((x) => (Array.isArray(x) ? x : [x, x])), found = list.filter(([, name]) => String(name).toLowerCase().includes(q.toLowerCase()));
  return html`${list.length > 9 && html`<input class="field menu-find" placeholder="Find" aria-label="Find" value=${q} onInput=${(e) => setQ(e.currentTarget.value)} />`}<div class="menu-list" role="listbox" aria-label=${m.label}>${found.map(([v, name, note]) => html`<${Item} key=${v} name=${name} note=${note} on=${v === m.value} click=${() => m.choose(v)} />`)}${!found.length && html`<p class="none">Nothing found.</p>`}</div>`;
};
function Menu() {
  const m = S.menu, el = useRef(), View = MENUS[m.kind];
  useLayoutEffect(() => {
    const box = el.current, all = box.offsetParent; if (!box || !all) return;
    const [w, h, W, H] = [box.offsetWidth, box.offsetHeight, all.offsetWidth, all.offsetHeight], up = m.up || (m.y + m.h + h + 12 > H && m.y > h);
    box.style.left = Math.max(8, Math.min(W - w - 8, m.end ? m.x + m.w - w : m.x)) + 'px';
    box.style.top = Math.max(8, Math.min(H - h - 8, up ? m.y - h - 6 : m.y + m.h + (m.anchor ? 6 : 0))) + 'px';
    box.style.visibility = 'visible';
  });
  useLayoutEffect(() => { const has = (s) => el.current.querySelector(s), first = has('.menu-find') || has('.item[aria-checked="true"]') || has('.item'); if (first && !m.calm) first.focus({ preventScroll: true }); }, []);
  const keys = (e) => {
    const list = [...el.current.querySelectorAll('.item:not([disabled])')], at = list.indexOf(document.activeElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { if (e.target.matches('[data-arrows]')) return; e.preventDefault(); list[(at + (e.key === 'ArrowDown' ? 1 : -1) + list.length) % list.length]?.focus(); }
    else if (e.key.length === 1 && /\S/.test(e.key) && !/INPUT|TEXTAREA/.test(e.target.tagName) && !e.ctrlKey) { const next = [...list.slice(at + 1), ...list].find((x) => x.textContent.trim().toLowerCase().startsWith(e.key.toLowerCase())); next?.focus(); }
  };
  return html`<div class=${cx('menu', 'm-' + m.kind)} role="menu" ref=${el} style="visibility:hidden" onKeyDown=${keys}><${View} m=${m} /></div>`;
}

// ---------- dialogs: only for what must be decided or filled in ----------
const dialog = (kind, more = {}) => { S.dialogs.push({ id: uid('d'), kind, ...more }); set({ menu: null, palette: null, peek: null }); };
const shut = () => { S.dialogs.pop(); draw(); };
/** Asks before something that cannot be taken back. */
const sure = (more) => dialog('sure', more);
function Box({ title, size, children, foot, back, quiet }) {
  const el = useRef();
  useLayoutEffect(() => { const box = el.current; (box.querySelector('[data-first]') || box.querySelector('.field, .d-foot button:last-child') || box).focus({ preventScroll: true }); }, []);
  const keys = (e) => { if (e.key !== 'Tab') return; const list = [...el.current.querySelectorAll('button:not([disabled]), input, textarea, [tabindex="0"]')].filter((x) => x.offsetParent), i = list.indexOf(document.activeElement); if (!e.shiftKey && i === list.length - 1) { e.preventDefault(); list[0]?.focus(); } if (e.shiftKey && i <= 0) { e.preventDefault(); list.at(-1)?.focus(); } };
  return html`<div class="veil center" onPointerDown=${(e) => e.target === e.currentTarget && !quiet && shut()}><section class=${cx('dialog', size && 'd-' + size)} role="dialog" aria-modal="true" aria-label=${title} tabindex="-1" ref=${el} onKeyDown=${keys}>
    <header>${back && html`<${IB} n="arrow-left" t="Back" click=${back} />`}<h2>${title}</h2>${!quiet && html`<${IB} n="x" t="Close" click=${shut} />`}</header><div class="d-body scroll">${children}</div>${foot && html`<footer class="d-foot">${foot}</footer>`}</section></div>`;
}
const Cancel = ({ name = 'Cancel' }) => html`<button type="button" class="soft" onClick=${shut}>${name}</button>`;
DIALOGS.sure = ({ d }) => html`<${Box} title=${d.title} size="small" foot=${html`<${Cancel} name=${d.no} /><button type="button" class=${d.danger ? 'go danger' : 'go'} data-first onClick=${() => { shut(); d.run(); }}>${d.yes}</button>`}>${d.text && html`<p>${d.text}</p>`}${d.list && html`<ul class="d-list">${d.list.map((x) => html`<li>${x}</li>`)}</ul>`}</${Box}>`;

// ---------- parts pictured in the bars ----------
const PRESS = {}, SHOWS = {};
