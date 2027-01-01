// The work of a reply as something to read, brought over from the prototype with game elements (2026-12-24) and made
// one with the rest: every step stays in the chat with what came of it, on a line that hangs from the model's print,
// under headings from the plan. It works in every look. The chat moves up slowly by what is new, never while one reads
// further up, and a strip over the message box shows where the time went so far. What is done folds: a step of the plan once it is
// out of sight, and all of it under “Work history” once the reply has ended.

// ---------- code in colors ----------
const WORDS_OF_CODE = /\b(import|from|export|const|let|var|function|return|if|else|for|of|in|while|new|class|type|interface|extends|async|await|true|false|null|undefined|pub|fn|use|mod|impl|struct|enum|match|self|mut|Ok|Err|Some|None|set|server|listen|location)\b/;
const TOKEN = /(\/\/.*$|#(?![0-9a-fA-F]{3,8}\b)[ !].*$|<!--.*?-->)|('(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*"|`(?:[^`\\]|\\.)*`)|(<\/?[A-Za-z][\w-]*|\/?>)|\b(\d[\d_.]*)\b|([A-Za-z_$][\w$]*)(?=\()|([A-Za-z_$][\w$]*)|([^\w\s'"`<]+|\s+|.)/g;
/** A line of code in the colors of the theme: words, letters in quotes, numbers, calls, tags, remarks. */
const tinted = new Map();
function tint(line) {
  if (tinted.has(line)) return tinted.get(line); const out = []; let plain = '';
  const flush = () => { if (plain) out.push(plain); plain = ''; };
  for (const [all, note_, text, tag, number, called, word] of line.matchAll(TOKEN)) { const k = note_ ? 'c' : text ? 's' : tag ? 't' : number ? 'n' : called ? (WORDS_OF_CODE.test(called) ? 'k' : 'f') : word && WORDS_OF_CODE.test(word) ? 'k' : ''; if (!k) { plain += all; continue; } flush(); out.push(html`<span class=${'tk-' + k}>${all}</span>`); }
  flush(); if (tinted.size > 3000) tinted.clear(); tinted.set(line, out); return out;
}
/** The lines a change is about, each with its number. */
function Diff({ lines, from = 1, most, more, part = 1 }) {
  let old = from, now_ = from; const rows = (lines || []).map((l) => { const mark = l[0]; return { mark, no: mark === '-' ? old++ : (mark !== '+' && old++, now_++), text: l.slice(1) }; }), some = most ? rows.slice(0, most) : rows, shown = part < 1 ? some.slice(0, Math.max(1, Math.ceil(part * some.length))) : some;
  return html`<div class="dl">${shown.map((r, i) => html`<div key=${i} class=${r.mark === '+' ? 'add' : r.mark === '-' ? 'del' : ''}><i>${r.no}</i><b>${r.mark === '+' ? '+' : r.mark === '-' ? '−' : ''}</b><code>${tint(r.text || ' ')}</code></div>`)}${rows.length > shown.length && part >= 1 && html`<button type="button" class="dl-more" onClick=${more}>${many(rows.length - shown.length, 'more line')}</button>`}</div>`;
}
const lineOf = (what, k) => 12 + ((seedOf(String(what)) + (k?.add || 0) * 7) % 180);

// ---------- what came of a step ----------
/** Which of the tests that are through failed, by their places. */
const badOf = (k) => Array.from({ length: k.bad || 0 }, (_, i) => Math.floor(((2 * i + 1) * k.n) / (2 * k.bad))).filter((i) => i < Math.round(k.part * k.n));
/** Tests as squares: one for each, in two or three rows. */
function Squares({ k }) {
  const n = k.n, done = Math.round(k.part * n), bad = new Set(badOf(k));
  return html`<div class=${cx('sq', k.state === 'run' && 'going')} style=${`--q:${n > 90 ? 7 : n > 60 ? 9 : 11}px`}>${Array.from({ length: n }, (_, i) => html`<i class=${i < done ? (bad.has(i) ? 'bad' : 'ok') : ''} />`)}</div>`;
}
const FAILS = { tidepool: [['is as high as both charts', 'expected 180, got 260'], ['keeps room for the hours', 'expected 196, got 276'], ['marks the turn at midnight', 'expected 00:12, got 23:58']], logbook: [['a week of 58 lines', 'expected 57 lines, got 58'], ['a week across', 'expected 40 lines, got 41'], ['the footer of a page', 'expected 804, got 776']], '': [['reads a file without an end', 'expected 288, got 287'], ['keeps the order of the readings', 'expected 12:04, got 12:01'], ['an empty list', 'expected 0, got null']] };
/** The same command the last time it ran in this chat: how far it had come, and whether it is faster now. */
const ghostOf = (r, k) => { if (!/run|test|build/.test(k.t)) return null; for (const x of [...(r.earlier || [])].reverse()) if (x.id !== k.id && x.t === k.t && x.what === k.what && x.state !== 'run' && x.took > 1) return x; return null; };
const against = (r, k) => { const g = ghostOf(r, k); if (!g || k.state === 'run') return ''; const by = Math.round(g.took - k.took); return Math.abs(by) < 1 ? 'as fast as last time' : `${Math.abs(by)}s ${by > 0 ? 'faster' : 'slower'} than last time`; };
function Came({ k, r, p, open, more }) {
  const running = k.state === 'run', calm = running && cfg.do.pace !== 'live', g = running && ghostOf(r, k), track = g && html`<div class="lasttime" title=${`Last time ${time(g.took)}`}><i style=${`width:${Math.min(100, (k.took / g.took) * 86)}%`} /><u style="left:86%" /><small>${time(g.took)} last time</small></div>`;
  // Read calmly, a change and what a command prints come whole, once they are there; tests keep their place and fill it.
  if (k.t === 'edit') return calm ? null : html`<${Diff} lines=${k.lines} from=${k.fresh ? 1 : lineOf(k.what)} most=${open ? undefined : 11} more=${more} part=${running ? k.part : 1} />`;
  if (k.t === 'test') { const done = Math.round(k.part * k.n), bad = badOf(k).length; return html`${track}<${Squares} k=${k} /><p class=${cx('score', running && 'going')}><b class="add">${done - bad} passed</b>${bad > 0 && html`<b class="del">${bad} failed</b>`}${running && html`<span>of ${k.n}</span>`}</p>${bad > 0 && !running && html`<div class="printed">${(FAILS[p] || FAILS['']).slice(0, Math.min(bad, 3)).map(([name, why]) => html`<div class="no">✗ ${name}</div><div class="why">${why}</div>`)}</div>`}`; }
  if (k.t === 'build') return running ? html`${track}<p class="score"><span>${Math.round(k.part * k.n)} of ${k.n} modules</span></p>` : html`<div class="printed"><div>✓ ${k.n} modules in ${time(Math.max(1, k.took))}</div></div>`;
  if (k.t === 'run') { const out = k.out || [], list = calm ? [] : running ? out.slice(0, Math.ceil(k.part * out.length)) : out; return html`${track}${list.length > 0 && html`<div class="printed">${(open ? list : list.slice(-5)).map((l) => html`<div class=${/^✗|denied|refused|ETIMEDOUT|error/i.test(l) && !/\b0 errors/.test(l) ? 'no' : /^✓|ok$|successful$/.test(l) ? 'ok' : ''}>${l}</div>`)}</div>`}`; }
  if (k.t === 'find') return running ? null : html`<${Places} k=${k} p=${p} open=${open} more=${more} />`;
  if (k.t === 'web') return calm ? null : html`<ul class="found-pages">${(k.pages || []).slice(0, running ? Math.ceil(k.part * k.pages.length) : 3).map(([name, site]) => html`<li key=${name}><b>${name}</b><span>${site}</span></li>`)}</ul>`;
  return null;
}
/** What a search found, in the sample projects: the file, the line and what stands there. */
const SEEN_AT = {
  windAt: [['src/lib/stations.ts', 41, 'export const windAt = (s: Station, day: Day) =>'], ['src/lib/forecast.ts', 18, 'const next = windAt(station, tomorrow);'], ['src/routes/harbour/+page.svelte', 12, "import { windAt } from '$lib/stations';"], ['src/routes/harbour/+page.svelte', 47, '{#each windAt(station, day) as [hour, speed]}'], ['tests/stations.test.ts', 9, 'expect(windAt(barra, monday)).toHaveLength(24);'], ['tests/stations.test.ts', 22, 'expect(windAt(alta, monday)[2]).toEqual([2, null]);']],
  getUTCHours: [['src/lib/stations.ts', 42, 's.wind.map((w) => [w.at.getUTCHours(), w.speed]);'], ['src/lib/forecast.ts', 31, 'const hour = reading.at.getUTCHours();'], ['tests/stations.test.ts', 14, 'expect(first.at.getUTCHours()).toBe(3);']],
  pageHeight: [['export/pdf.ts', 28, 'const pageHeight = 842;'], ['export/pdf.ts', 61, 'const room = pageHeight - margin;'], ['export/pdf.ts', 77, 'if (y > pageHeight - margin) nextPage();'], ['tests/export.test.ts', 40, 'expect(last.y).toBeLessThan(pageHeight);']],
  turns: [['src/lib/tide.ts', 2, 'export const turns = (s: Station) => s.turns;'], ['src/lib/tide.ts', 19, 'const next = turns(s).find((turn) => turn.at > now);'], ['src/routes/harbour/+page.svelte', 8, "import { turns } from '$lib/tide';"], ['src/routes/harbour/+page.svelte', 33, '{#each turns(station) as turn}'], ['tests/tide.test.ts', 6, 'expect(turns(barra)).toHaveLength(4);']],
  'harbour.jpg': [['README.md', 12, '![The harbour at low water](docs/harbour.jpg)']],
  forecast: [['src/lib/forecast.ts', 1, 'export async function forecast(station: Station) {'], ['src/lib/forecast.ts', 9, "const answer = await fetch(forecastUrl(station));"], ['src/routes/+layout.ts', 14, 'await forecast(station);'], ['tests/forecast.test.ts', 5, "test('reads the forecast once a day', async () => {"]],
  TODO: [['README.md', 48, 'TODO: the map'], ['src/lib/forecast.ts', 3, '// TODO: twice a day'], ['src/routes/harbour/+page.svelte', 2, '<!-- TODO: fits no phone yet -->']],
};
const LIKE = { rs: [(w) => `pub ${w}: String,`, (w) => `let ${w} = line.next()?;`, (w) => `fn ${w}_of(r: &Reading) -> &str {`, (w) => `assert_eq!(r.${w}, "B1");`, (w) => `// the ${w} comes with every reading`], ts: [(w) => `export const ${w}Of = (s: Station) => s.${w};`, (w) => `const ${w} = ${w}Of(station);`, (w) => `${w}: string;`, (w) => `expect(${w}Of(barra)).toBe(first);`, (w) => `// ${w}: as the readings have it`], svelte: [(w) => `let ${w} = $derived(${w}Of(station));`, (w) => `<dd>{${w}}</dd>`, (w) => `{#if ${w}}`], '': [(w) => `# ${w}`, (w) => `- ${w}: see the notes of December`, (w) => `The ${w} is written down here.`] };
const foundBy = new Map();
function foundOf(k, p) {
  if (foundBy.has(k.id)) return foundBy.get(k.id); const out = (SEEN_AT[k.what] || []).slice(0, k.hits), files = FILES[p] || FILES[''], word = String(k.what); let line = 6 + (seedOf(word) % 20);
  for (let i = 0; out.length < k.hits; i++) { const file = files[Math.floor(i / 2) % files.length], like = LIKE[file.split('.').pop()] || LIKE['']; line = i % 2 ? line + 17 + (i % 5) * 9 : 6 + ((seedOf(word) + i * 13) % 60); out.push([file, line, like[(i + (seedOf(word) % 3)) % like.length](word)]); }
  if (foundBy.size > 400) foundBy.clear(); foundBy.set(k.id, out); return out;
}
/** A line with the word that was looked for. */
const wordIn = (text, word) => { const at = text.toLowerCase().indexOf(word.toLowerCase()); return at < 0 ? text : html`${text.slice(0, at)}<mark>${text.slice(at, at + word.length)}</mark>${text.slice(at + word.length)}`; };
function Places({ k, p, open, more }) {
  const all = foundOf(k, p), list = open ? all : all.slice(0, all.length === 6 ? 6 : 5); return html`<div class="printed places-found">${list.map(([file, line, text], i) => html`<div key=${i} title=${`${file}:${line}`}><b>${list[i - 1]?.[0] === file ? '' : file.split('/').pop()}</b><i>${line}</i><code>${wordIn(text, String(k.what))}</code></div>`)}${all.length > list.length && html`<button type="button" class="dl-more" onClick=${more}>${all.length - list.length} more</button>`}</div>`;
}
const WHY = { test: 'Run the tests', build: 'Build it' };
const shownPath = (what) => { const at = String(what).lastIndexOf('/') + 1; return at ? html`<i>${what.slice(0, at)}</i>${what.slice(at)}` : what; };
/** What a look brought, in a few words. */
const brought = (k) => (k.t === 'read' ? `${1}–${40 + (seedOf(k.what) % 160)}` : k.t === 'find' && k.state !== 'run' ? many(k.hits, 'place') : '');
function StepLine({ k, r, c, open, toggle }) {
  const [, now_, done] = KIND[k.t], cmd = /run|test|build/.test(k.t), verb = k.state === 'run' ? (k.t === 'edit' && k.fresh ? 'Writing' : now_) : k.t === 'edit' && k.fresh ? 'Wrote' : done, less = against(r, k);
  return html`<button type="button" class="st-head" aria-expanded=${!!open} onClick=${toggle}><span class="st-what">${cmd && (k.why || WHY[k.t]) ? html`<b>${k.why || WHY[k.t]}</b><code>${k.what}</code>` : html`<span>${verb}</span><code class="st-path">${shownPath(k.what)}</code>${brought(k) && html`<small>${brought(k)}</small>`}`}</span><span class="st-meta">${k.t === 'edit' && html`<${Nums} add=${Math.round(k.add * (k.state === 'run' ? k.part : 1))} del=${Math.round((k.del || 0) * (k.state === 'run' ? k.part : 1))} />`}${k.state === 'bad' && html`<b class="del">${typeof k.bad === 'number' ? '' : 'failed'}</b>`}${k.state === 'cut' && html`<span>stopped</span>`}${less && html`<span class="less">${less}</span>`}${k.took >= 1 && html`<time>${time(k.took)}</time>`}</span></button>`;
}

// ---------- a reply, set into what one reads ----------
/** Its words, its thoughts and its steps in their order. Files read one after the other share an entry, and so do the changes of one file. */
function itemsOf(r, how) {
  const out = [], plain = cfg.chat.thoughts !== 'grouped'; let group = null;
  const push = (x) => { group = null; out.push(x); };
  for (const p of r.parts) {
    if (p.k === 'chapter') { if (how === 'read') push({ k: 'chapter', id: p.id, p }); continue; }
    if (p.k !== 'work') { push({ k: p.k, id: p.id, p }); continue; }
    for (const k of p.calls) {
      if (k.t === 'think' && (plain || how === 'read')) { if (cfg.chat.thoughts !== 'hidden') push({ k: 'thought', id: k.id, call: k }); continue; }
      if (how === 'read') { const look = k.t === 'read', last = out.at(-1); if (look && last?.k === 'looks') { last.calls.push(k); continue; } if (k.t === 'edit' && last?.k === 'step' && last.calls[0].t === 'edit' && last.calls[0].what === k.what) { last.calls.push(k); continue; } out.push({ k: look ? 'looks' : 'step', id: k.id, calls: [k] }); continue; }
      if (!group) out.push((group = { k: 'group', id: 'g' + k.id, calls: [] })); group.calls.push(k);
    }
  }
  return out;
}
/** A text still being written, up to where its last sentence ends, so that no half of one is read. */
const wholeWords = (t) => { const end = Math.max(...['. ', '? ', '! ', ': '].map((m) => t.lastIndexOf(m))); return end < 0 ? '' : t.slice(0, end + 1); };
const Thought = ({ k }) => { const running = k.state === 'run', text = running ? k.text.slice(0, Math.ceil(k.part * 1.25 * k.text.length)) : k.text; return html`<p class="thought"><${Rich} text=${text} q=${S.find?.q} /></p>`; };
const signOf = (icon, more) => html`<span class=${cx('sg', more)}>${icon === 'light' ? html`<i class="light work" />` : icon ? html`<i class="sg-in"><${Icon} n=${icon} s=${15} /></i>` : ''}</span>`;
/** What stays in sight when a step of the plan folds: what you have said, and what still waits. */
const staysOut = (p) => p.k === 'me' || (/^(ask|approve|fail|limit|hold)$/.test(p.k) && !p.done) || (p.k === 'compact' && p.part < 1);
/** Opens or closes something in a chat. What one opens is being read: where it puts the end out of sight, the chat stops following. */
const flipIn = (c, id, on) => { S.shown[id] = on ?? !S.shown[id]; c.toggled = true; reKey(c); touch(c); draw(); };
/** One entry on the line: a sign, and beside it what it is about. */
function Entry_({ x, r, c, free }) {
  const flip = (id) => flipIn(c, id), first = x.calls?.[0] || x.call || x.p, own_ = { 'data-en': x.id, 'data-from': first.from };
  if (x.k === 'thought') { const k = x.call, folded = cfg.chat.thoughts === 'grouped', open = S.shown[k.id]; return html`<section class="en" ...${own_}>${signOf('brain', cx('faint', k.state === 'run' && 'going'))}${folded ? html`<div><button type="button" class="st-head" aria-expanded=${!!open} onClick=${() => flip(k.id)}><span class="st-what"><span>${k.state === 'run' ? 'Thinking' : 'Thought'}</span></span><span class="st-meta">${k.took >= 1 && html`<time>${time(k.took)}</time>`}</span></button>${open && html`<${Thought} k=${k} />`}</div>` : html`<${Thought} k=${k} />`}</section>`; }
  if (x.k === 'looks') {
    const run = x.calls.some((k) => k.state === 'run'), own_id = 'l' + x.id, open = S.shown[own_id], many_ = x.calls.length > 1, k = x.calls[0], names = x.calls.map((y) => shortOf(y.what)), took = x.calls.reduce((n, y) => n + y.took, 0);
    return html`<section class="en" ...${own_}>${signOf(many_ ? 'files' : KIND.read[0], run && 'going')}<div>${many_ ? html`<button type="button" class="st-head" aria-expanded=${!!open} onClick=${() => flip(own_id)}><span class="st-what"><span>${run ? 'Reading' : 'Read'} ${many(x.calls.length, 'file')}</span>${!open && html`<code>${names.join(', ')}</code>`}</span><span class="st-meta">${took >= 1 && html`<time>${time(took)}</time>`}</span></button>${open && html`<ul class="looked">${x.calls.map((y) => html`<li key=${y.id}><button type="button" aria-expanded=${!!S.shown[y.id]} onClick=${() => flip(y.id)}><${Icon} n=${KIND[y.t][0]} s=${13} /><code class="st-path">${shownPath(y.what)}</code><small>${brought(y)}</small></button>${S.shown[y.id] && html`<${LookIn} k=${y} whole />`}</li>`)}</ul>`}` : html`<${StepLine} k=${k} r=${r} c=${c} open=${S.shown[k.id]} toggle=${() => flip(k.id)} />${S.shown[k.id] && html`<${LookIn} k=${k} whole />`}`}</div></section>`;
  }
  if (x.k === 'step') { const k = x.calls[0], run = x.calls.some((y) => y.state === 'run'), open = S.shown[k.id], all = x.calls.length > 1 ? { ...x.calls.at(-1), id: k.id, add: x.calls.reduce((n, y) => n + Math.round(y.add * (y.state === 'run' ? y.part : 1)), 0), del: x.calls.reduce((n, y) => n + (y.del || 0), 0), took: x.calls.reduce((n, y) => n + y.took, 0), part: 1 } : k; if (k.t === 'agents') return html`<section class="en" ...${own_}>${signOf('bot', run && 'going')}<div><p class="en-sum">Started ${k.what}</p><${Crew} c=${c} r=${r} /></div></section>`; return html`<section class="en" ...${own_}>${signOf(KIND[k.t][0], cx(run && 'going', x.calls.some((y) => y.state === 'bad' && typeof y.bad !== 'number') && 'bad'))}<div><${StepLine} k=${all} r=${r} c=${c} open=${open} toggle=${() => flip(k.id)} />${x.calls.map((y) => html`<${Came} key=${y.id} k=${y} r=${r} p=${c.p} open=${open} more=${() => flip(k.id)} />`)}</div></section>`; }
  const View = PARTS_OF[x.k]; if (!View) return null;
  if (x.k === 'say') { const text = !r.end && x.p.text !== x.p.full ? wholeWords(x.p.text) : x.p.text; return text ? html`<section class=${cx('en says-en', free && 'free')} ...${own_}><span /><p class="prose"><${Rich} text=${text} q=${S.find?.q} /></p></section>` : null; }
  return html`<section class=${cx('en card-en', free && 'free')} ...${own_}><span /><div><${View} p=${x.p} c=${c} /></div></section>`;
}
/** The sub-agents a reply started, where it started them: what each does, or found. */
const Crew = ({ c, r }) => { const all = c.crew.filter((h) => h.reply === r.id).reverse(); return html`<ul class="looked">${all.map((h) => html`<li key=${h.id}><button type="button" onClick=${() => openAgent(h.id)}><${Print} m=${h.m} s=${14} /><span class="crew-name">${h.name}</span><small>${helperNow(h)}</small></button></li>`)}</ul>`; };
const EVERY = 3200, STAYS = 12000, KEEPS = 0.36;
const paced = new Map(), entries = new Map();
/** An entry that will not change any more is drawn once. */
function entryOf(x, r, c) {
  const calls = x.calls || (x.call ? [x.call] : []), settled = calls.length > 0 && calls.every((k) => k.state !== 'run' && k.t !== 'agents');
  const node = () => html`<${Entry_} key=${x.id} x=${x} r=${r} c=${c} />`; if (!settled) return node();
  const key = `${calls.length}|${!!S.shown['l' + x.id]}|${calls.filter((k) => S.shown[k.id]).length}|${cfg.game > 0}|${S.find?.q || ''}`, had = entries.get(x.id); if (had?.key === key) return had.node;
  if (entries.size > 2000) entries.clear(); const it = { key, node: node() }; entries.set(x.id, it); return it.node;
}
// ---------- what is done folds ----------
/** The entries in stretches: one for each step of the plan, and one for what has no plan. */
function stretchesOf(items) { const out = []; for (const x of items) { if (x.k === 'chapter' || !out.length) out.push({ id: x.k === 'chapter' ? x.id : 'first', head: x.k === 'chapter' ? x.p : null, items: [] }); if (x.k !== 'chapter') out.at(-1).items.push(x); } return out; }
/** How many of its entries are folded: by the reader's press, or while it runs by what has gone out of sight. */
const foldedIn = (r, s) => { const told_ = S.shown['st' + r.id + s.id]; return told_ !== undefined ? (told_ ? 0 : s.items.length) : r.end || cfg.chat.folds !== 'steps' ? 0 : Math.min(r.cuts?.[s.id] || 0, s.items.length); };
/** Every step of the plan that is done, as one opens a chat that still runs. */
const foldDone = (c) => { const r = c.run && !c.away && replyOf(c); if (!r) return; r.cuts ||= {}; for (const s of stretchesOf(itemsOf(r, 'read'))) if (s.head && s.head.to !== undefined) r.cuts[s.id] = 1e6; };
/** Folds what stands above a line of the page; true where that changes anything. */
function foldAbove(el, c, top) {
  const r = replyOf(c); if (!c.run || !r || cfg.chat.folds !== 'steps' || cfg.chat.work !== 'read') return false; r.cuts ||= {}; let did = false;
  for (const s of stretchesOf(itemsOf(r, 'read'))) {
    const had = r.cuts[s.id] || 0, whole = s.head && s.head.to !== undefined; let n = Math.min(had, s.items.length); if (S.shown['st' + r.id + s.id]) continue;
    for (; n < s.items.length; n++) { const e = el.querySelector(`[data-en="${s.items[n].id}"]`); if (!e || topIn(el, e) + e.offsetHeight > top + 6) break; }
    if (n > had && (n - had > 2 || (whole && n === s.items.length))) { r.cuts[s.id] = whole && n === s.items.length ? 1e6 : n; did = true; }
  }
  return did;
}
/** One step of the plan: open, or folded to what it came to. */
function Stretch({ s, r, c }) {
  const n = foldedIn(r, s), id = 'st' + r.id + s.id, gone = s.items.slice(0, n).filter((x) => !(x.p && staysOut(x.p))), kept = [...s.items.slice(0, n).filter((x) => x.p && staysOut(x.p)), ...s.items.slice(n)], calls = gone.flatMap((x) => x.calls || (x.call ? [x.call] : [])), over = s.head && s.head.to !== undefined, all = over && n >= s.items.length && gone.length > 0;
  const ends_ = gone.at(-1), from = gone[0] && (gone[0].calls?.[0] || gone[0].call || gone[0].p).from, till = ends_ && ((k) => (k ? k.from + k.took : ends_.p.from))(ends_.calls?.at(-1) || ends_.call), toggle = () => flipIn(c, id, n > 0);
  return html`${s.head && html`<section class=${cx('en chapter', all && 'folded')} key=${s.id} data-en=${s.id} data-from=${s.head.from}>${signOf(over ? 'check' : 'flag', over && 'ok')}${over ? html`<button type="button" class="ch-head" aria-expanded=${!all} onClick=${toggle}><b>${s.head.title}</b>${all && html`<span>${sumOf(calls)}</span>`}<${Icon} n="chevron-right" s=${13} c=${cx('turn', !all && 'down')} /><time>${time(Math.max(1, s.head.to - s.head.from))}</time></button>` : html`<h4 class="ch-head"><b>${s.head.title}</b></h4>`}</section>`}${!all && gone.length > 0 && html`<section class="en folded" key=${s.id + 'sum'} data-from=${from}>${signOf('chevron-right', 'faint')}<button type="button" class="ch-head" aria-expanded="false" onClick=${toggle}><span>${sumOf(calls)}</span><time>${time(Math.max(1, till - from))}</time></button></section>`}${kept.map((x) => entryOf(x, r, c))}`;
}
/** The line that hangs from the print. While it runs, what is new comes every few seconds at most, and only at its end. */
function Trail({ c, r }) {
  const live = !r.end, running = live && c.run && !c.run.still && c.state === 'work', all = itemsOf(r, 'read'), now_ = performance.now(); let n = all.length;
  if (running && cfg.do.pace !== 'live') { let p = paced.get(r.id); if (!p) paced.set(r.id, (p = { n, at: now_ })); if (now_ - p.at >= EVERY / Math.max(1, S.pace)) { p.n = n; p.at = now_; } n = Math.min(n, p.n); } else paced.delete(r.id);
  const shown = all.slice(0, n), k = running && callNow(c), seen = k && shown.some((x) => x.calls?.includes(k) || x.call === k), d = running && !seen && doing(c);
  return html`<div class="trail">${stretchesOf(shown).map((s) => html`<${Stretch} key=${s.id} s=${s} r=${r} c=${c} />`)}${d && html`<section class="en head-en" key="head">${signOf('light')}<p class="en-sum">${d.verb}${d.what && !/Writing|Thinking/.test(d.verb) ? html` <code>${d.what}</code>` : ''}<time>${time(c.run.t)}</time></p></section>`}</div>`;
}
const stepsOf = (r) => r.parts.filter((p) => p.k === 'work').reduce((n, p) => n + p.calls.filter((k) => k.t !== 'think').length, 0);

// ---------- the chat moves up by itself, slowly ----------
const topIn = (el, x) => yIn(el, x) + el.scrollTop, yIn = (el, x) => (x.getBoundingClientRect().top - el.getBoundingClientRect().top) / zoomOf();
const SOFT = 2.4, FAST = 260, rides = new WeakMap(), atOnce = () => QUIET || cfg.motion === 'off';
// While a button of the mouse is down nothing moves under it, so that a press meets what it was meant for.
let pressing = false; addEventListener('pointerdown', () => { pressing = true; }, true); for (const k of ['pointerup', 'pointercancel', 'blur']) addEventListener(k, () => { pressing = false; }, true);
/** Moves the chat to where it should stand (c.pageTop): it sets off softly, goes no faster than one can follow, and stops
    softly. What comes meanwhile only moves the goal, and the reader's own scrolling ends it. */
function ride(el, c) {
  if (rides.has(el)) return; const it = { x: el.scrollTop, set: el.scrollTop, v: 0, t: 0 }; rides.set(el, it);
  const go_ = (now_) => {
    if (rides.get(el) !== it) return; const off = el.scrollTop - it.set;
    if (!el.isConnected || el.dataset.of !== c.id || c.away || Math.abs(off) > 3) { rides.delete(el); if (off < -3 && !c.away && el.isConnected) { c.away = true; draw(); } return; }
    if (pressing) { it.t = now_; it.v = 0; return requestAnimationFrame(go_); }
    // A spring that does not swing over; where the end is far ahead it may go faster.
    const dt = it.t ? Math.min(0.04, (now_ - it.t) / 1000) : 0, left = c.pageTop - it.x, most = Math.max(FAST, Math.abs(left) - el.clientHeight * 0.7); it.t = now_; it.v = clamp(it.v + (SOFT * SOFT * left - 2 * SOFT * it.v) * dt, -most, most); it.x += it.v * dt;
    if (Math.abs(left) < 0.6 && Math.abs(it.v) < 5) { it.x = c.pageTop; rides.delete(el); } el.scrollTop = it.x; it.set = el.scrollTop; if (rides.has(el)) requestAnimationFrame(go_);
  };
  requestAnimationFrame(go_);
}
/** Moves the chat at once by so much, a ride on its way too: what one looks at keeps its place while something above or below it changes. */
function shift(el, c, by) {
  const it = rides.get(el), end = el.querySelector('.chat-end'), to = (it ? it.x : c.pageTop) + by; c.pageTop = Math.max(0, Math.round(c.pageTop + by)); el.querySelector('.chat-blank').style.height = Math.max(0, Math.ceil(c.pageTop + el.clientHeight - end.offsetTop)) + 'px';
  el.scrollTop = to; if (it) (it.x = to), (it.set = el.scrollTop); c.top = el.scrollTop;
}
/** Nothing moves while there is room below. Then the chat is tied to its end and moves up by what is new; or, if one
    prefers, by a page that stays twelve seconds, or not by itself. */
function keepPage(el, c, how) {
  const end = el.querySelector('.chat-end'), blank = el.querySelector('.chat-blank'); if (!end || !blank) return; c.pageTop ||= 0;
  const room = el.clientHeight, at = end.offsetTop, mode = cfg.do.follow, now_ = performance.now(), low = Math.max(0, Math.round(at - room + 10)), space = () => { blank.style.height = Math.max(0, Math.ceil(c.pageTop + room - at)) + 'px'; };
  const fit = (top) => { c.pageTop = Math.max(0, Math.round(top)); space(); rides.delete(el); el.scrollTop = c.pageTop; }, // More than a view of it at once is not ridden through: only the last piece of the way is.
  slide = (top) => { if (atOnce()) return fit(top); if (top - (rides.get(el)?.x ?? el.scrollTop) > room) { fit(top); el.scrollTop = c.pageTop - 420; } c.pageTop = Math.max(0, Math.round(top)); space(); ride(el, c); };
  // A message box that grows by a line takes the end along, and gives the room back.
  const more = c.room === undefined || how || c.away ? 0 : room - c.room; c.room = room; if (more) { const by = more < 0 ? Math.min(-more, Math.max(0, at - c.pageTop - room + 10)) : -Math.min(more, Math.max(0, c.pageTop - low)); shift(el, c, by); }
  if (how) c.turned = now_; else if (c.toggled) { const out = at - el.scrollTop > room - 4; if (out !== !!c.away && (out || c.opened)) { c.away = c.opened = out; setTimeout(draw); } } c.toggled = false; if (!c.away) c.opened = false;
  if (how === 'end') return fit(low);
  if (how === 'down') { if (low - el.scrollTop > 420) { fit(low); el.scrollTop = low - 420; } return slide(low); }
  if (how === 'mine') { if (mode !== 'page') return slide(Math.max(c.pageTop, low)); const said = [...el.querySelectorAll('.col > .mine-row')].at(-1); return slide(at <= room * 0.55 || !said ? 0 : said.offsetTop - 20); }
  space(); if (c.away) return; if (c.run && mode !== 'off' && now_ - (c.foldedAt || 0) > 1200) { c.foldedAt = now_; setTimeout(() => foldBehind(el, c)); }
  if ((!c.run && !c.ends) || at - c.pageTop <= room - 4) return; const asks = c.run?.still;
  if (mode === 'off') { c.away = true; c.ends = false; setTimeout(draw); return; }
  if (mode === 'page' && c.run && !asks) { if (now_ - (c.turned || 0) < STAYS / Math.max(1, S.pace)) return; c.turned = now_; return slide(at - room * KEEPS); }
  // A text longer than the view is shown from where it begins.
  c.ends = !!c.run; const last = [...el.querySelectorAll('.says-en, .outs > div, .reply .prose')].at(-1); slide(Math.max(c.pageTop, last && last.offsetHeight > room - 60 ? Math.min(low, topIn(el, last) - 24) : low));
}
/** What is done and has gone out of sight folds, and what one reads does not move by it. */
function foldBehind(el, c) {
  if (!el.isConnected || el.dataset.of !== c.id || c.away || !c.run) return; const keep = [...el.querySelectorAll('[data-en]')].find((x) => yIn(el, x) > -4), was = keep && yIn(el, keep); if (!keep || !foldAbove(el, c, el.scrollTop - 30)) return;
  drawNow(); const now_ = el.querySelector(`[data-en="${keep.dataset.en}"]`); if (!now_) return; const by = yIn(el, now_) - was; if (by) shift(el, c, by);
}
/** As a reply ends its history folds. Who reads it just then goes on reading; otherwise its last words keep their place. */
function beforeEnd(c) {
  const el = !muted && S.page === 'chat' && S.chat === c.id && mount?.querySelector(`.main .chat[data-of="${c.id}"]`), r = replyOf(c); if (!el || cfg.chat.folds === 'never') return;
  if (c.away) c.unfolded = r.id; else holdAt(el, c, r);
}
const holdAt = (el, c, r, still_) => { const at = el.querySelector(`[data-en="${toldOf(r).at(-1).answer}"]`), end = el.querySelector('.chat-end'); c.hold = { id: r.id, y: at ? yIn(el, at) : Math.min(yIn(el, end), el.clientHeight * 0.6), still: still_ }; };
/** Folded: the answer stands where it stood. Only where nothing is left above it, it moves up to its heading; and the
    cards below it come into view. */
function settle(el, c) {
  const h = c.hold, box = el.querySelector(`[data-reply="${h.id}"]`), first = box?.querySelector('[data-answer]') || box?.querySelector('.after'), end = el.querySelector('.chat-end'), blank = el.querySelector('.chat-blank'); c.hold = null; c.ends = false; rides.delete(el); if (!first) return keepPage(el, c, 'end');
  const room = el.clientHeight, at = topIn(el, first), top = Math.max(0, Math.round(at - h.y)), space = () => { blank.style.height = Math.max(0, Math.ceil(c.pageTop + room - end.offsetTop)) + 'px'; }; c.pageTop = top; space(); el.scrollTop = top; c.top = el.scrollTop; c.turned = performance.now(); const dy = h.y - yIn(el, first);
  if (!atOnce() && Math.abs(dy) > 3) box.querySelectorAll('.outs, .after').forEach((e) => e.animate([{ transform: `translateY(${clamp(dy, -room, room)}px)` }, { transform: 'none' }], { duration: clamp(Math.abs(dy) / 0.4, 500, 1400), easing: 'cubic-bezier(0.4, 0, 0.2, 1)' }));
  const goal = Math.round(Math.min(end.offsetTop - room + 10, at - 24)); if (h.still || c.away || goal <= top + 2) return; c.pageTop = goal; space(); if (atOnce()) el.scrollTop = goal; else ride(el, c);
}
/** Brings the entry of a moment of the reply into view, unfolding what it takes. */
function goToMoment(el, r, t) {
  if (!el) return; const c = chatOf(el.dataset.of); c.away = true; if (r.end) toldOf(r).forEach((_, i) => { S.shown['trail' + r.id + (i || '')] = true; }); else { const s = stretchesOf(itemsOf(r, 'read')).findLast((x) => ((x.head || x.items[0]?.p || x.items[0]?.calls?.[0] || x.items[0]?.call)?.from ?? 0) <= t); if (s && foldedIn(r, s)) S.shown['st' + r.id + s.id] = true; } reKey(c); drawNow();
  const all = [...el.querySelectorAll(`[data-reply="${r.id}"] .trail [data-from]`)], x = all.findLast((e) => +e.dataset.from <= t) || all[0] || el.querySelector(`[data-reply="${r.id}"]`); if (!x) return; el.scrollTo({ top: topIn(el, x) - 40, behavior: QUIET ? 'auto' : 'smooth' });
}
const zoomOf = () => { const box = mount.firstElementChild; return box.getBoundingClientRect().width / box.offsetWidth || 1; };

// ---------- where the time went so far ----------
const FAMILY = { model: ['Model', 't1'], tools: ['Commands', 't2'], hold: ['Waiting', 't3'], rest: ['The rest', 't4'] };
const SCALES = [60, 90, 120, 180, 300, 420, 600, 900, 1200, 1800, 2700, 3600, 5400, 7200, 14400];
/** A reply's time as a bar: each stretch in the color of what it went to, with a mark where a step of the plan began. */
function TimeBar({ r, took, scale, go: press, view, tall }) {
  const [over, setOver] = useState(null), all = scale || SCALES.find((s) => s >= took * 1.04) || took, chapters = r.parts.filter((p) => p.k === 'chapter' && p.from > 0), at = (e) => { const q = e.currentTarget.getBoundingClientRect(); return clamp(((e.clientX - q.left) / q.width) * all, 0, took); };
  const said = (t) => { const p = r.parts.filter((x) => x.k === 'work').flatMap((x) => x.calls).findLast((k) => k.from <= t); return p ? `${KIND[p.t][2]} ${shortOf(p.what)}`.trim() : 'Began'; };
  return html`<div class=${cx('tb', tall && 'tb-tall')} role=${press ? 'button' : undefined} aria-label="Go to a moment of this reply" onPointerMove=${(e) => press && setOver(at(e))} onPointerLeave=${() => setOver(null)} onClick=${(e) => press?.(at(e))}><span class="tb-line">${(r.line || []).map(([f, a, b], i) => html`<i key=${i} class=${FAMILY[f][1]} style=${`left:${(a / all) * 100}%;width:${Math.max(0.15, ((Math.min(b, took) - a) / all) * 100)}%`} />`)}</span>${chapters.map((p) => html`<u key=${p.id} style=${`left:${(p.from / all) * 100}%`} />`)}${view && html`<b class="tb-view" style=${`left:${(view[0] / all) * 100}%;width:${Math.max(0.8, ((view[1] - view[0]) / all) * 100)}%`} />`}${over !== null && html`<span class=${cx('tb-tip', over > all * 0.6 && 'left')} style=${`left:${(over / all) * 100}%`}><b>${time(over)}</b> ${said(over)}</span>`}</div>`;
}
/** One quiet line over the message box: the last reply's time, whether it still runs or not, so that nothing moves when
    it ends. What the side panel already tells is not said twice. */
function Strip({ c }) {
  const r = replyOf(c), run = c.run, took = run ? c.since : r?.end?.took || 0, [view, setView] = useState(null), p = panelOf(c), beside = S.w >= 900 && p.open && p.tab === 'work' && !p.at, at = stepAt(c), follows = run && !c.away;
  useEffect(() => { const box = mount.querySelector('.main .chat'); if (!box || !r || follows) { setView(null); return; } const look = () => { const b = box.getBoundingClientRect(), all = [...box.querySelectorAll(`[data-reply="${r.id}"] .trail [data-from]`)], seen = all.filter((e) => { const q = e.getBoundingClientRect(); return q.bottom > b.top + 8 && q.top < b.bottom - 8; }), end = c.run ? c.since : r.end?.took || 0; setView(seen.length && seen.length < all.length ? [+seen[0].dataset.from, +(all[all.indexOf(seen.at(-1)) + 1]?.dataset.from ?? end)] : null); }; look(); box.addEventListener('scroll', look, { passive: true }); return () => box.removeEventListener('scroll', look); }, [follows, c.id, r?.id, took > 0]);
  if (!r || !cfg.chat.strip) return null; const e = r.end, files = run ? run.files.size : e?.files, steps = run ? at : e?.steps && [e.steps.filter((s) => s[1] === 'done').length, e.steps.length, 'Its plan'];
  return html`<div class="strip-time"><button type="button" class="st-total" title="Time and cost" onClick=${() => showTab('work', { kind: 'time' })}>${time(took)}</button><${TimeBar} r=${r} took=${took} view=${view} go=${(t) => goToMoment(mount.querySelector('.main .chat'), r, t)} />${!beside && html`<span class="st-facts">${files > 0 && html`<button type="button" title="Its changes" onClick=${() => { S.scope = 'reply'; S.scopeOf = undefined; showTab('changes'); }}><${Icon} n="file-pen" s=${14} />${files}<${Nums} add=${run ? run.add : e.add} del=${run ? run.del : e.del} /></button>`}${steps && html`<button type="button" title=${steps[2]} onClick=${() => showTab('work')}><${Icon} n="flag" s=${14} />${steps[0]}/${steps[1]}</button>`}</span>`}</div>`;
}
