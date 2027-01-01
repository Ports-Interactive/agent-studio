// How the chats of the list look: the ways there are for each of their states, the colors, and the light. A look keeps
// them under `row.way`, any number of ways at once. Drawn by ways.css, and in the window by src/look/ways.rs and
// src/sidebar/rows/face.rs.

const clone_ = (o) => JSON.parse(JSON.stringify(o));
const WAYS = {
  work: [['grey', 'Grey'], ['soft', 'Soft white'], ['white', 'White'], ['tint', 'In its color'], ['full', 'In full color'], ['sweep', 'Moving light'], ['line', 'Line of steps'], ['faded', 'Faded icons']],
  mark: [['ground', 'Colored row'], ['edge', 'Edge'], ['name', 'Colored name'], ['tag', 'Tag with its time'], ['says', 'What it says'], ['badge', 'On its icon'], ['bold', 'Bold']],
  read: [['same', 'The same, quieter'], ['check', 'Hollow check'], ['time', 'Since when'], ['name', 'Tinted name'], ['edge', 'Thin edge'], ['ground', 'Faint row']],
  light: [['wash', 'Soft row'], ['strip', 'Strip at the edge'], ['halo', 'Lamp'], ['rim', 'Lit outline'], ['line', 'Line below'], ['letters', 'On the letters'], ['breath', 'Fading in and out']],
};
const STATES_OF = { work: 'Working', name: 'Name at work', sweep: 'Moving light', wait: 'Waiting', done: 'Finished', read: 'Read', asks: 'Question', bad: 'Failed' };
// The same names of colors in the dark and in the light, where they have to be darker to be read.
const HUES = {
  dark: { white: '#ececee', grey: '#8b8b94', red: '#f4877d', orange: '#fca864', amber: '#f2bd6b', yellow: '#eed469', lime: '#c4e88c', green: '#7cdd93', mint: '#acfdd1', aqua: '#77e8dc', teal: '#5fd3cf', blue: '#8ebdf5', violet: '#aa94fd', pink: '#f79cd0' },
  light: { white: '#1d1d21', grey: '#76767f', red: '#cf3f34', orange: '#c4600a', amber: '#a86a00', yellow: '#8b7000', lime: '#578514', green: '#1f8a4b', mint: '#059864', aqua: '#009fac', teal: '#0b8782', blue: '#2b6fd2', violet: '#6b4fdc', pink: '#bb3a87' },
};
// The colors of working, waiting, finished, a question and failed, and where they have their own those of names at work and
// of the light over them. Read has that of finished until it gets one of its own, and the last two that of working.
const SETS = [['Blue and green', 'blue grey green amber red'], ['Green and blue', 'green grey blue amber red mint aqua'], ['Lime and blue', 'lime grey blue amber red'], ['White and lime', 'white grey lime amber red'], ['Teal and violet', 'teal grey violet yellow red'], ['Yellow and green', 'yellow grey green violet red'], ['Grey and orange', 'grey grey orange pink red'], ['Blue and white', 'blue grey white amber red'], ['Violet and pink', 'violet grey pink yellow red']];
const colorsOf = (set) => { const [work, wait, done, asks, bad, name = '', sweep = ''] = set.split(' '); return { work, name, sweep, wait, done, read: '', asks, bad }; };
/** What a color that has none of its own follows. */
const FOLLOWS = { read: 'done', name: 'work', sweep: 'work' };
/** The rows as they are from the start: the user's pick of 2026-12-28. */
const WAY_FIRST = { work: ['grey', 'tint', 'sweep'], mark: ['tag', 'badge'], read: ['same'], light: ['strip'], sides: ['right'], power: 60, reach: 35, colors: colorsOf(SETS[0][1]) };

// ---------- what the sheet needs of them ----------
const mix_ = (a, share, b) => `color-mix(in srgb, ${a} ${+share.toFixed(2)}%, ${b})`;
/** Several colors in one, each by the same share. */
const blend = (list) => list.reduce((had, one, i) => (had ? mix_(one, 100 / (i + 1), had) : one), '');
/** What a color comes to on a ground: where it would not read there, or on what lies on it, it is lighter or darker. */
function readsOn(ground, ink) {
  const [white, black] = ['#fff', '#000'].map((own) => THEME.parseColor(own)), best = (on) => Math.max(...[white, black].map((end) => Math.min(...on.map((own) => THEME.contrast(end, own)))));
  const both = [ground, THEME.mix(ground, ink, 0.08)], grounds = best(both) >= 4.5 ? both : [ground], ratio = Math.min(4.5, 0.75 * best(grounds));
  return (own) => THEME.toHex(THEME.readable(THEME.parseColor(THEME.toHex(own)), grounds, ratio));
}
function waysVars(w, base, shows) {
  const [ground, page, ink, faint] = [shows.sidebar, shows.background, shows.text, shows.muted].map((own) => THEME.parseColor(own)), reads = readsOn(ground, ink), isDark = THEME.luminance(ground) < 0.179;
  const of = w.colors, css = (state) => THEME.parseColor(HUES[base][of[state] || of[FOLLOWS[state]]]), hue = (state) => reads(css(state)), onPage = (state) => readsOn(page, ink)(css(state)), works = hue('work'), names = hue('name'), read = hue('read'), light = hue('sweep'), T = 'var(--text)', S2 = 'var(--text-secondary)', M = 'var(--text-muted)', Q = 'var(--text-quiet)';
  // For a name at work, one that waits, one under another chat, and the time.
  const inks = { grey: [Q, Q, Q, Q], soft: [S2, S2, M, M], white: [T, T, S2, M], tint: [mix_(names, 55, S2), S2, mix_(names, 40, M), mix_(names, 40, M)], full: [names, mix_(S2, 50, Q), names, Q] };
  const own = w.work.filter((way) => inks[way]); if (!own.length) own.push('soft');
  const [work, wait, below, when] = [0, 1, 2, 3].map((i) => blend(own.map((way) => inks[way][i])));
  // The light over names has its own color. Where they show that very one it is brighter, or nothing of it would be seen, and
  // so it is where it goes in the color of what works over names that show none.
  const is = own.includes('tint') || own.includes('full') ? names : works, [band, core] = light !== is ? [light, light] : [own.includes('tint') ? mix_(light, 50, isDark ? '#ececee' : '#101014') : light, mix_(light, 45, isDark ? '#ffffff' : '#000000')];
  return {
    '--row-work': works, '--row-done': hue('done'), '--c-work': onPage('work'), '--c-done': onPage('done'), '--c-wait': hue('wait'), '--c-rest': mix_(hue('wait'), 70, 'var(--bg-sidebar)'), '--c-read': read, '--c-dim': reads(THEME.mix(faint, THEME.parseColor(read), 0.66)), '--c-asks': hue('asks'), '--c-bad': hue('bad'),
    '--works': work, '--waits': wait, '--below': below, '--when': when, '--when-on': reads(faint), '--open': own.every((way) => way === 'grey') ? S2 : T,
    '--band': band, '--core': core,
  };
}
const waysData = (w) => ({ 'data-work': w.work.join(' '), 'data-mark': w.mark.join(' '), 'data-read': w.read.join(' '), 'data-light': w.light.join(' ') });

/** A light as it fades: fast at first, then slowly to nothing. */
const fades = (share, reach, curve) => Array.from({ length: 13 }, (_, i) => `color-mix(in srgb, var(--is) ${(share * (1 - i / 12) ** curve).toFixed(1)}%, transparent) ${((reach * i) / 12).toFixed(1)}%`).join(', ');
const LIT = new Map();
/** The lights of a row, each with its own part of the sheet: how strong they are and how far they go are its reader's. */
function lit_(w) {
  const key = JSON.stringify([w.light, w.sides, w.power, w.reach, w.mark.includes('tag')]); if (LIT.has(key)) return LIT.get(key);
  const p = w.power / 100, r = w.reach / 100, on = (side) => w.sides.includes(side), has = (way) => w.light.includes(way), lamp = has('halo') || (has('breath') && w.light.every((way) => way === 'breath' || way === 'letters')), out = [], add = (kind, style) => out.push([kind, style]);
  const along = (share, far, curve) => w.sides.map((side) => `linear-gradient(${side === 'left' ? 90 : 270}deg, ${fades(Math.min(100, share), far, curve)})`).join(', ');
  const long = 50 + 380 * r, wide = 60 + 150 * r, high = 50 + 70 * r;
  if (has('rim')) { add('rim', `background:${along(130 * p, 25 + 110 * r, 1.6)}`); add('rim-in', `background:${along(24 * p, 20 + 85 * r, 1.8)}, var(--under)`); }
  if (has('wash')) add('wash', `background:${along(52 * p, 25 + 100 * r, 2.1)}`);
  if (has('line')) { add('line-up', `background:${w.sides.map((side) => `radial-gradient(${20 + 75 * r}% 100% at ${side === 'left' ? '0' : '100%'} 100%, ${fades(Math.min(100, 55 * p), 100, 2)})`).join(', ')}`); add('line', `background:${along(165 * p, 25 + 110 * r, 1.5)}`); }
  for (const side of w.sides) {
    if (has('strip')) add('strip ' + side, `width:${long}px;height:68px;background:radial-gradient(${long}px 34px at ${side === 'left' ? '0' : '100%'} 50%, ${fades(Math.min(100, 72 * p), 100, 2.1)})`);
    // What comes and goes is a light: the lamp where there is none beside it but the letters, which stay to be read.
    if (lamp) { const tag = side === 'right' && w.mark.includes('tag'), wider = tag ? wide + 50 : wide; add('halo ' + side, `width:${wider}px;height:${high}px;${side}:${tag ? 36 - wide / 2 - 25 : (side === 'left' ? 16.5 : 15) - wide / 2}px;background:radial-gradient(closest-side, ${fades(Math.min(100, 100 * p), 100, 2.5)})`); }
  }
  // On the letters, from both sides each goes no further than the middle.
  const both = on('left') && on('right'), lit = `color-mix(in srgb, var(--is) ${Math.min(100, 40 + 100 * p)}%, var(--text))`, half = `color-mix(in srgb, var(--is) ${20 + 65 * p}%, var(--text))`;
  const [halves, ends] = both ? [(6 + 42 * r) / 2, Math.min(50, (20 + 95 * r) / 2)] : [6 + 42 * r, 20 + 95 * r];
  const stops = [lit, `${half} ${halves}%`, `var(--text) ${ends}%`, ...(both ? [`var(--text) ${100 - ends}%`, `${half} ${100 - halves}%`, lit] : [])];
  const letters = has('letters') ? `background-image:linear-gradient(${on('left') ? 90 : 270}deg, ${stops.join(', ')})` : '';
  const from = w.sides.length > 1 ? 'inset(0 50%)' : on('left') ? 'inset(0 100% 0 0)' : 'inset(0 0 0 100%)', made_ = { list: out, letters, from };
  LIT.set(key, made_); return made_;
}

// ---------- a row ----------
/** Which of its states a chat is in, for the way it looks. */
const isOf = (c) => (c.state === 'needs' ? (c.bad ? 'bad' : 'asks') : c.state || (c.run ? 'work' : 'read'));
// Since when it is so: the ones of the sample from before it begins, in minutes.
const BEFORE = { forecast: 7, dates: 63, map: 0, offline: 0, server: 0, names: 78, neap: 138, left: 900, week: 4400, sort: 190, certs: 1500 }, SINCE = new WeakMap();
function sinceOf(c) { const is = isOf(c), had = SINCE.get(c); if (had?.is === is) return S.clock - had.at; const read = is === 'read' && had?.is === 'done'; SINCE.set(c, { is, at: read ? had.at : had ? S.clock : -(BEFORE[c.id] ?? 5) * 60, just: !!had && !read }); return sinceOf(c); }
const agoOf = (secs) => (secs < 60 ? 'now' : secs < 3600 ? `${Math.floor(secs / 60)}m ago` : secs < 86400 ? `${Math.floor(secs / 3600)}h ago` : `${Math.floor(secs / 86400)}d ago`);
const saidBy = (c, is) => (is === 'asks' || is === 'bad' ? c.why : lastLine(c)).replace(/[*`]/g, '');
const MARK_OF = { done: (s) => html`<${Icon} n="check" s=${s} />`, read: (s) => html`<${Icon} n="check" s=${s} />`, asks: () => html`<b>?</b>`, bad: () => html`<b>!</b>` };
const Shines = ({ w }) => lit_(w).list.map(([kind, style]) => html`<i class=${'shine l-' + kind} key=${kind} style=${style} />`);
/** All that a row shows of how its chat stands: its classes, its mark, its name and what is at its end. */
function standsAs(c, sub) {
  const r = cfg.row, w = r.way, is = isOf(c), read = is === 'read', marked = /done|asks|bad/.test(is) || (read && w.read.includes('same')), just = sinceOf(c) < 1 && SINCE.get(c)?.just, ago = agoOf(sinceOf(c)), steps = r.plan && c.run ? stepAt(c) : null;
  const says = marked && !sub && w.mark.includes('says'), tagged = marked && w.mark.includes('tag'), on = w.mark.includes('badge'), letters = marked && lit_(w).letters;
  return {
    w, marked, says: says && saidBy(c, is), row: cx('is-' + is, marked && 'new', read && marked && 'dim', steps && 'planned', marked && just && 'just'), style: `--from:${lit_(w).from}${steps ? `;--at:${(steps[0] / steps[1]) * 100}%` : ''}`,
    print: (own) => (marked && on ? html`<span class="print-box">${own}<i class="light mark on-print">${MARK_OF[is](9)}</i></span>` : own),
    name: html`<span style=${letters || undefined} class=${letters ? 'lit-name' : undefined}>${c.title}</span>`,
    end: /work|wait/.test(is) ? (c.limited || !w.work.includes('line') ? html`<${Light} c=${c} />` : html`<${Goes} waits=${is === 'wait'} why=${c.why} />`)
      : tagged ? html`<span class="tag">${!(on && r.print) && MARK_OF[is](10)}<span>${ago}</span></span>`
      : html`${marked && !(on && r.print) && html`<i class="light mark">${MARK_OF[is](9)}</i>`}${read && w.read.includes('time') && html`<span class="since">${ago}</span>`}${read && !marked && w.read.includes('check') && html`<i class="light mark">${MARK_OF.read(9)}</i>`}`,
  };
}
