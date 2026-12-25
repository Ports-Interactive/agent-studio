// Workflows: a graph that arranges itself, cards that say what each step does, and runs played over the same graph. How a
// step is set up stands in steps.js.

// ---------- kinds of steps ----------
/** Icon, name and family of every kind; the family gives it its color. */
const STEPS = {
  start: ['play', 'Start', 'start'], agent: ['bot', 'Agent', 'agents'], message: ['message-circle', 'Message', 'agents'], read: ['book-open', 'Read a chat', 'agents'],
  ask: ['message-circle-question-mark', 'Ask me', 'you'], confirm: ['circle-check', 'Confirm', 'you'], notify: ['bell', 'Tell me', 'you'],
  if: ['split', 'If', 'order'], loop: ['repeat', 'For each', 'order'], merge: ['git-merge', 'Wait for all', 'order'], wait: ['hourglass', 'Wait', 'order'], values: ['braces', 'Values', 'order'], end: ['flag', 'End', 'order'],
  command: ['terminal', 'Command', 'computer'], screen: ['layout-dashboard', 'Screen', 'computer'], flow: ['workflow', 'Workflow', 'computer'],
  goal: ['target', 'Goal', 'start'], lead: ['waypoints', 'Leads', 'order'], task: ['bot', 'Task', 'agents'],
};
const FAMILIES = [['agents', 'Agents'], ['you', 'You'], ['order', 'Order'], ['computer', 'Computer'], ['start', 'Another start']];
/** What can start a workflow. */
const START = { hand: ['play', 'By hand'], time: ['clock', 'Time'], chat: ['message-square', 'Chat'], flow: ['workflow', 'Workflow'], hook: ['webhook', 'Web call'], pc: ['laptop', 'Computer'], limit: ['gauge', 'Limit'], watch: ['terminal', 'Command'] };
const famOf = (n) => STEPS[n.k][2], signFor = (n) => (n.k === 'start' ? START[n.set.by][0] : STEPS[n.k][0]);
const flowNow = () => FLOWS.find((f) => f.id === S.flow);
const stepIn = (f, id) => f.nodes.find((n) => n.id === id);
const leads = (f, id, way) => f.lines.filter((l) => l[0] === id && (way === undefined || (l[2] || '') === way));
/** The ways out of a step: the first goes straight down, the second to the side. */
const waysOf = (n) => (n.k === 'end' ? [] : n.k === 'if' ? [['yes', 'Yes'], ['no', 'No']] : n.k === 'loop' ? [['done', 'After all'], ['each', 'Each one']] : n.k === 'confirm' ? [['yes', n.set.yes || 'Approve'], ['no', n.set.no || 'Reject']] : n.set.fail === 'way' ? [['', ''], ['fail', 'Fails']] : [['', '']]);

// ---------- values: what a step gives to those after it ----------
/** [key, name] of what a step gives. */
function givesOf(n) {
  const s = n.set; if (n.k === 'start') return s.by === 'hand' ? (s.asks || []).map((a) => [a.id, a.name]) : { time: [['at', 'When it began']], chat: [['title', 'Name of the chat'], ['reply', 'Its last answer']], flow: [['out', 'What it gave']], hook: [['body', 'What was sent'], ['from', 'Who sent it']], pc: [['at', 'When it came']], limit: [['who', 'Whose limit']], watch: [['out', 'What it printed']] }[s.by];
  return { agent: [['reply', 'Its answer'], ...(s.gives === 'fields' ? (s.fields || []).map((x) => [x.id, x.name]) : [])], message: s.wait === false ? [] : [['reply', 'Its answer']], read: [['text', 'What it read']], command: [['out', 'What it printed'], ['code', 'Exit code']], loop: [['item', 'This one'], ['n', 'Its number'], ['all', 'What came of all']], ask: [['choice', 'Your answer']], values: (s.list || []).map((x) => [x.id, x.name]), screen: [['link', 'The screen']], flow: [['out', 'What it gave']] }[n.k] || [];
}
const VALUE = /\{\{([\w.]+)\}\}/g;
const RUN_GIVES = [['run.date', 'Today’s date'], ['run.time', 'Time of the run'], ['run.name', 'Name of the workflow'], ['run.before', 'What the run before gave']];
/** The name of a value and the step it comes from. */
function valueSays(f, ref) { const [id, key] = String(ref).split('.'), n = stepIn(f, id), had = id === 'run' ? RUN_GIVES.find((x) => x[0] === ref) : n && givesOf(n).find((x) => x[0] === key); return { n, name: had?.[1] || 'Gone', gone: !had, from: n?.name || 'This run' }; }
const plainOf = (v) => (Array.isArray(v) ? v.join(', ') : v === undefined || v === null ? '' : String(v));
/** What a value is in a run, or was the last time its step ran. */
function valueNow(f, r, ref) {
  const [id, key] = String(ref).split('.'); if (id === 'run') return { date: 'Dec 24, 2026', time: r?.at?.split(' ').at(-1) || hm(), name: f.name, before: 'Nothing left open.' }[key];
  const n = stepIn(f, id); if (!n) return undefined; if (n.tried && !r) return n.tried.out[key];
  for (const x of r ? [r] : f.runs) { const e = logOf(f, x).findLast((y) => y.id === id && y.out && y.out[key] !== undefined); if (e) return e.out[key]; } return r ? undefined : n.gave[0]?.[key];
}
/** A text with its values filled in. */
const filled = (f, r, text) => String(text || '').replace(VALUE, (_, ref) => plainOf(valueNow(f, r, ref)) || '…');
const ValueChip = ({ v }) => html`<i class=${cx('w-val', v.n ? 'f-' + famOf(v.n) : 'f-order', v.gone && 'gone')} title=${`${v.from}: ${v.name}`}>${v.name}</i>`;
/** A text with its values as small marks, or in a run as what they were. */
const Said = ({ f, r, text }) => String(text || '').replace(/\n{2,}/g, '\n').split(/(\{\{[\w.]+\}\})/).map((t) => { const ref = /^\{\{([\w.]+)\}\}$/.exec(t)?.[1]; return !ref ? t : r ? html`<b>${plainOf(valueNow(f, r, ref)) || '…'}</b>` : html`<${ValueChip} v=${valueSays(f, ref)} />`; });

// ---------- comparing ----------
const TESTS = [['has', 'contains'], ['hasnt', 'does not contain'], ['is', 'is'], ['isnt', 'is not'], ['starts', 'begins with'], ['match', 'matches the pattern'], ['more', 'is more than'], ['less', 'is less than'], ['empty', 'is empty'], ['full', 'is not empty'], ['true', 'is yes']], ALONE = /^(empty|full|true)$/;
function passes(left, op, right, exact) {
  let a = plainOf(left), b = plainOf(right); if (!exact) (a = a.toLowerCase()), (b = b.toLowerCase());
  try { return { has: () => a.includes(b), hasnt: () => !a.includes(b), is: () => a.trim() === b.trim(), isnt: () => a.trim() !== b.trim(), starts: () => a.startsWith(b), match: () => new RegExp(b, exact ? '' : 'i').test(a), more: () => parseFloat(a) > parseFloat(b), less: () => parseFloat(a) < parseFloat(b), empty: () => !a.trim(), full: () => !!a.trim(), true: () => /^(true|yes|1)$/i.test(a.trim()) }[op](); } catch { return false; }
}
const testSays = (n) => TESTS.find((x) => x[0] === n.set.op)?.[1] || 'is';

// ---------- a run plays ----------
const SECS = { agent: 16, message: 10, command: 8, if: 1.2, loop: 2, notify: 1.5, wait: 9, read: 3, screen: 6, flow: 9, start: 0.6, end: 0.8, merge: 0.6, values: 0.6 };
const REAL = { agent: [180, 620], message: [70, 240], command: [18, 96], ask: [60, 1500], confirm: [40, 900], wait: [600, 600], read: [3, 8], screen: [30, 90], flow: [100, 500] };
const startsOf = (f) => f.nodes.filter((n) => n.k === 'start' || n.k === 'goal');
/** What a step brings in this run: the sample's own, or something plausible for a step one has made. */
function cameOf(f, n, r) {
  const again = (r?.log || []).filter((x) => x.id === n.id).length, g = r?.gave?.[n.id] || n.gave[Math.min(again, n.gave.length - 1)];
  if (n.k === 'start') return { ...(g || Object.fromEntries(givesOf(n).map(([k]) => [k, n.set.asks?.find((a) => a.id === k)?.first || '']))), ...(r?.asked || {}) };
  if (n.k === 'if') { const left = valueNow(f, r, n.set.left); return { left: plainOf(left), is: passes(left, n.set.op, filled(f, r, n.set.right), n.set.exact) }; }
  if (n.k === 'values') return Object.fromEntries((n.set.list || []).map((x) => [x.id, filled(f, r, x.value)]));
  if (g) return g;
  return { agent: { reply: 'Done as asked. Nothing is left open.', ...Object.fromEntries((n.set.fields || []).map((x) => [x.id, { List: ['one', 'two'], Number: 3, 'Yes or no': 'yes' }[x.kind] || 'Done'])) }, message: { reply: 'Taken in, and done.' }, read: { text: 'Its last answer: everything passes.' }, command: { out: 'done', code: 0 }, ask: { choice: n.set.choices?.[0] || 'Yes' }, screen: { link: n.set.name || 'Screen' }, flow: { out: 'Completed' }, loop: { item: 'one', n: 1, all: 'one: done\ntwo: done' } }[n.k] || {};
}
const wayOut = (f, n, r, out) => (n.k === 'if' ? (out.is ? 'yes' : 'no') : n.k === 'confirm' ? r.answer || 'yes' : n.k === 'loop' ? (leads(f, n.id, 'each').length ? 'each' : 'done') : '');
/** Where a run goes after a step: along the way it took, to another branch that waits, back to its loop, or to its end. */
function nextOf(f, r, n, way) {
  r.loops ||= []; r.todo ||= []; const lines = leads(f, n.id, way); if (n.k === 'loop' && way === 'each') r.loops.push(n.id);
  if (lines.length) { r.todo.push(...lines.slice(1).map((l) => l[1])); const to = stepIn(f, lines[0][1]); return to?.k === 'merge' && r.todo.length ? stepIn(f, r.todo.shift()) : to; }
  if (r.todo.length) return stepIn(f, r.todo.shift()); const loop = r.loops.pop(); return loop ? nextOf(f, r, { id: loop, k: '' }, 'done') : null;
}
/** What a run has done, step by step. For the runs of the sample it is worked out from the graph as it stands. */
function logOf(f, r) {
  if (r.log || f.dynamic) return (r.log ||= []); r.log = []; let n = startsOf(f)[0], turns = 0;
  while (n && turns++ < 40) {
    if (n.id === r.now) break; const out = cameOf(f, n, r), way = wayOut(f, n, r, out), [low, high] = REAL[n.k] || [0, 1.4]; r.log.push({ id: n.id, out, way, took: low + ((seedOf(r.id + n.id + f.id) % 100) / 100) * (high - low) }); n = nextOf(f, r, n, way);
  }
  const slow = r.log.filter((x) => REAL[stepIn(f, x.id).k]), sum = slow.reduce((s, x) => s + x.took, 0) || 1; if (r.long && r.state !== 'needs') for (const x of slow) x.took *= r.long / sum; else r.long = sum; return r.log;
}
function flowBeat(f, r, dt) {
  logOf(f, r); r.t = (r.t || 0) + dt; r.long = (r.long || 0) + dt; if (f.dynamic) return goalBeat(f, r); const n = stepIn(f, r.now); if (!n) return endRun(f, r, 'done');
  if (/^(ask|confirm)$/.test(n.k) && !r.said) { r.state = 'needs'; stir = 2; flowTold(f, 'waits for you'); return; }
  if (r.t < (SECS[n.k] || 2)) return; const out = { ...cameOf(f, n, r), ...(n.k === 'ask' && r.answer ? { choice: r.answer } : {}) }, way = wayOut(f, n, r, out); r.log.push({ id: n.id, out, way, took: r.said ? 0 : r.t }); r.t = 0; r.said = false; stir = 2;
  if (n.k === 'notify') flowTold(f, `told you: ${filled(f, r, n.set.title)}`);
  const next_ = nextOf(f, r, n, way); r.answer = ''; if (next_) r.now = next_.id; else endRun(f, r, n.k === 'end' && n.set.as === 'Failed' ? 'bad' : 'done');
}
/** One that pursues a goal takes the next task by itself, and finds new ones for a while. */
function goalBeat(f, r) {
  const n = stepIn(f, r.now); r.cost = (r.cost || 0) + 0.002; if (n && r.t < 14) return; if (n) r.log.push({ id: n.id, took: r.t * 24, out: { reply: pickFrom(['Answered, with the test that shows it.', 'It is the same as issue 27. Said so, and linked it.', 'Answered: a line in the readme was missing. It is there now.'], r.log.length) } }); r.t = 0; stir = 2;
  let to = f.nodes.find((x) => x.k === 'task' && !r.log.some((y) => y.id === x.id)); if (!to && f.nodes.length < 11) { to = step_(uid('t'), 'task', `Issue ${32 + f.nodes.length}`, { m: pickFrom(f.goal.hands, f.nodes.length) }); f.nodes.push(to); f.lines.push(['lead', to.id]); }
  if (to) r.now = to.id; else endRun(f, r, 'done');
}
function endRun(f, r, state) { r.state = state; r.now = state === 'bad' ? r.now : ''; r.ended = S.clock; stir = 2; flowTold(f, state === 'bad' ? 'has failed' : f.dynamic ? 'has reached its goal' : 'has finished'); }
/** A line in Now, and an alert where nobody looks at it. */
function flowTold(f, text) { if (muted) return; S.feed.unshift({ id: uid('f'), at: S.clock, icon: 'workflow', c: '', f: f.id, text, name: f.name }); if (cfg.do.alerts && opt('onFlow', true) && !(S.page === 'flow' && S.flow === f.id)) S.alerts = [...S.alerts.slice(-1), { id: uid('a'), f: f.id, title: f.name, text: text[0].toUpperCase() + text.slice(1) + '.', at: S.clock }]; }
/** Begins a run. A chat that starts one keeps it among what it started. */
function runFlow(f, words, by) { const first = startsOf(f)[0], asked = typeof words === 'string' ? { [first?.set.asks?.[0]?.id || 'words']: words } : words, r = { id: uid('r'), at: hm(), state: 'work', now: f.dynamic ? f.nodes.find((n) => n.k === 'task')?.id : first.id, log: [], t: 0, long: 0, asked, by: by?.id, began: S.clock }; f.runs.unshift(r); return r; }
function startFlow(f, words) { const r = runFlow(f, words); S.opts.wTab = 'step'; set({ run: f.dynamic ? '' : r.id, node: '', page: 'flow', flow: f.id }); keepTab(); }
/** Answers a run that waits: an approval, or a choice. */
function flowAnswer(f, r, said) { const n = stepIn(f, r.now); logOf(f, r); r.answer = said; r.said = true; r.state = 'work'; r.t = 99; S.feed.unshift({ id: uid('f'), at: S.clock, icon: 'check', c: '', f: f.id, text: `goes on: ${n.k === 'confirm' ? (said === 'yes' ? n.set.yes || 'Approve' : n.set.no || 'Reject') : said}`, name: f.name }); draw(); }
/** What a run asks you, wherever it is shown. */
function RunAsk({ f, r }) {
  const n = stepIn(f, r.now); if (!n) return null; const s = n.set;
  if (n.k === 'confirm') return html`<div class="ask"><p>${filled(f, r, s.ask) || n.name}</p>${s.text && html`<small>${filled(f, r, s.text)}</small>`}<div class="acts"><button type="button" class="go" onClick=${() => flowAnswer(f, r, 'yes')}>${s.yes || 'Approve'}</button><button type="button" class="soft" onClick=${() => flowAnswer(f, r, 'no')}>${s.no || 'Reject'}</button></div></div>`;
  return html`<div class="ask"><p>${filled(f, r, s.ask) || n.name}</p><div class="opts">${(s.choices || []).map((o) => html`<button type="button" key=${o} aria-pressed=${r.pick === o} class=${r.pick === o ? 'on' : ''} onClick=${() => { r.pick = o; draw(); }}><i class="tick" /><span>${o}</span></button>`)}</div><div class="acts"><button type="button" class="go" disabled=${!r.pick} onClick=${() => flowAnswer(f, r, r.pick)}>Send</button></div></div>`;
}

// ---------- the graph arranges itself ----------
const WIDE = 232, ASIDE = 60, BELOW = 54, TASK = 172;
/** Puts every step below the ones that lead to it: the first way straight down, the second to the side. What one has
    dragged stands as far from there as one has put it. */
function layOut(f, H, wide) {
  const h = (id) => H[id] || 90, at = {}, back = new Set(), row = {}, order = [], seen = {}, home = [];
  if (f.dynamic) {
    const tasks = f.nodes.filter((n) => n.k === 'task'), cols = wide >= 640 ? 3 : 2; at.goal = { x: 0, y: 0, w: 380 }; at.lead = { x: 0, y: h('goal') + BELOW, w: WIDE }; let y = at.lead.y + h('lead') + BELOW + 6;
    for (let i = 0; i < tasks.length; i += cols) { const line = tasks.slice(i, i + cols); line.forEach((t, k) => { at[t.id] = { x: (k - (line.length - 1) / 2) * (TASK + 24), y, w: TASK, first: !i }; }); y += Math.max(...line.map((t) => h(t.id))) + BELOW - 12; }
  } else {
    // A line that leads back up is found by walking down from the starts; it pushes nothing.
    const walk = (id) => { seen[id] = 1; for (const [way] of waysOf(stepIn(f, id))) for (const l of leads(f, id, way)) { if (!stepIn(f, l[1])) continue; if (seen[l[1]] === 1) back.add(l); else if (!seen[l[1]]) walk(l[1]); } seen[id] = 2; order.unshift(id); };
    const roots = f.nodes.filter((n) => !f.lines.some((l) => l[1] === n.id)); [...roots].reverse().forEach((n) => walk(n.id)); f.nodes.forEach((n) => !seen[n.id] && walk(n.id));
    const x = {}, step = WIDE + ASIDE; let lone = 0;
    for (const id of order) {
      const ins = f.lines.filter((l) => l[1] === id && !back.has(l) && stepIn(f, l[0])); row[id] = Math.max(0, ...ins.map((l) => row[l[0]] + 1)); if (!ins.length) { x[id] = lone++ * step; continue; }
      const wants = ins.map((l) => { const ways = waysOf(stepIn(f, l[0])), side = ways.length > 1 && (l[2] || '') === ways[1][0], twins = leads(f, l[0], l[2] || ''), i = twins.indexOf(l); return x[l[0]] + (side ? step : 0) + (twins.length > 1 ? (i - (twins.length - 1) / 2) * step : 0); }), low = Math.min(...wants); x[id] = low < -1 && wants.length > 1 ? wants.reduce((a, b) => a + b, 0) / wants.length : low;
    }
    const rows = []; for (const id of order) (rows[row[id]] ||= []).push(id); let y = 0;
    for (const line of rows) { if (!line) continue; line.sort((a, b) => x[a] - x[b]); line.forEach((id, i) => { if (i && x[id] < x[line[i - 1]] + step) x[id] = x[line[i - 1]] + step; at[id] = { x: x[id], y, w: WIDE }; }); y += Math.max(...line.map(h)) + BELOW; }
    // The last step of a loop's body leads home to the loop.
    const inside = (id, loop, had) => { if (had.has(id) || id === loop) return; had.add(id); const next_ = f.lines.filter((l) => l[0] === id); if (!next_.length) home.push([id, loop]); next_.forEach((l) => inside(l[1], loop, had)); }; for (const n of f.nodes) if (n.k === 'loop') for (const l of leads(f, n.id, 'each')) inside(l[1], n.id, new Set());
  }
  for (const n of f.nodes) if (at[n.id]) { at[n.id].h = h(n.id); at[n.id].x += n.dx || 0; at[n.id].y += n.dy || 0; }
  return { at, back, home };
}
const boxAround = (at) => { const all = Object.values(at); return all.length ? { l: Math.min(...all.map((p) => p.x - p.w / 2)), r: Math.max(...all.map((p) => p.x + p.w / 2)), t: Math.min(...all.map((p) => p.y)), b: Math.max(...all.map((p) => p.y + p.h)) } : { l: 0, r: 1, t: 0, b: 1 }; };
/** A line through some points with its corners rounded. */
const bent = (pts, r = 11) => pts.reduce((d, [x, y], i) => { if (!i) return `M${x} ${y}`; if (i === pts.length - 1) return `${d}L${x} ${y}`; const [a, b] = pts[i - 1], [c, e] = pts[i + 1], u = Math.hypot(x - a, y - b) || 1, v = Math.hypot(c - x, e - y) || 1, p = Math.min(r, u / 2), q = Math.min(r, v / 2); return `${d}L${x - ((x - a) / u) * p} ${y - ((y - b) / u) * p}Q${x} ${y} ${x + ((c - x) / v) * q} ${y + ((e - y) / v) * q}`; }, '');
/** The points of a line, where its + stands, and which way its tip looks. */
function routeOf(f, l, { at, back }) {
  const a = at[l[0]], b = at[l[1]], ways = waysOf(stepIn(f, l[0])), side = ways.length > 1 && (l[2] || '') === ways[1][0], sy = a.y + a.h / 2, ax = a.x + a.w / 2, y0 = a.y + a.h, my = b.y - BELOW / 2;
  if (back.has(l)) { const low = Math.min(a.y, b.y), high = Math.max(y0, b.y + b.h), lane = Math.max(...Object.values(at).filter((p) => p.y < high && p.y + p.h > low).map((p) => p.x + p.w / 2)) + 26, ty = b.y + b.h / 2; return { pts: [[ax, sy], [lane, sy], [lane, ty], [b.x + b.w / 2, ty]], plus: [lane, (sy + ty) / 2], tip: 'left' }; }
  if (side) { if (b.x > ax + 8 && b.y > sy + 12) return { pts: [[ax, sy], [b.x, sy], [b.x, b.y]], plus: [b.x, (sy + b.y) / 2 + 4], tip: 'down' }; return { pts: [[ax, sy], [ax + 24, sy], [ax + 24, my], [b.x, my], [b.x, b.y]], plus: [ax + 24, (sy + my) / 2], tip: 'down' }; }
  if (Math.abs(a.x - b.x) < 2 && !(f.dynamic && l[0] === 'lead' && !b.first)) return { pts: [[a.x, y0], [b.x, b.y]], plus: [a.x, (y0 + b.y) / 2 + (ways.length > 1 ? 8 : 0)], tip: 'down' };
  // Further rows of tasks are reached between the cards of those above.
  if (f.dynamic && l[0] === 'lead' && !b.first) { const lane = b.x + (b.x < 0 ? 1 : -1) * (b.w / 2 + 12), top = y0 + BELOW / 2; return { pts: [[a.x, y0], [a.x, top], [lane, top], [lane, my + 6], [b.x, my + 6], [b.x, b.y]], plus: [lane, top], tip: 'down' }; }
  return { pts: [[a.x, y0], [a.x, my], [b.x, my], [b.x, b.y]], plus: [(a.x + b.x) / 2, my], tip: 'down' };
}
const homeRoute = ([id, loop], { at }) => { const a = at[id], b = at[loop], x = a.x - a.w / 2 - 13, y = a.y + a.h / 2; return { pts: [[a.x - a.w / 2, y], [x, y], [x, b.y + b.h - 13], [b.x + b.w / 2, b.y + b.h - 13]], tip: 'left' }; };
const tipOf = ([x, y], way) => (way === 'left' ? `M${x + 6} ${y - 4.5}L${x + 1} ${y}L${x + 6} ${y + 4.5}` : `M${x - 4.5} ${y - 6}L${x} ${y - 1}L${x + 4.5} ${y - 6}`);

// ---------- changing the graph ----------
/** Keeps the graph as it is, so that it can be taken back. */
const markFlow = (f) => { (f.before ||= []).push(clone({ nodes: f.nodes, lines: f.lines })); };
const unmarkFlow = (f) => { const was = f.before?.pop(); if (!was) return; f.nodes = was.nodes; f.lines = was.lines; if (!stepIn(f, S.node)) S.node = ''; draw(); };
/** Whatever a press or a word has changed in a workflow, wherever it was made, can be taken back as well. */
function watchFlow(e) {
  const f = S.page === 'flow' && !S.run && flowNow(); if (!f || f.dynamic) return; const as = () => JSON.stringify({ nodes: f.nodes, lines: f.lines }), was = as(), deep = f.before?.length || 0;
  setTimeout(() => { if (as() === was || (f.before?.length || 0) !== deep) return; const words = e.type === 'input', now_ = performance.now(), goes = words && now_ - (f.wrote || -9999) < 1500; f.wrote = words ? now_ : 0; if (!goes) { (f.before ||= []).push(JSON.parse(was)); draw(); } });
}
/** What a new step is set to: whatever can be told from the steps before it. */
const FIRST_SET = {
  start: () => ({ by: 'hand', asks: [] }), agent: (f) => ({ p: f.nodes.find((n) => n.set.p !== undefined)?.set.p ?? 'tidepool', m: 'opus', a: 'least', lvl: 'Max', say: '', again: 'new', gives: 'text' }), message: (f, up) => ({ to: up.findLast((n) => n.k === 'agent')?.id || '', say: '', how: 'next', wait: true }), read: (f, up) => ({ to: up.findLast((n) => n.k === 'agent')?.id || '', what: 'Its last answer' }),
  ask: () => ({ ask: '', choices: ['Yes', 'No'] }), confirm: () => ({ ask: 'Go on?', yes: 'Approve', no: 'Reject' }), notify: (f) => ({ title: f.name, text: '' }), if: (f, up) => { const n = up.findLast((x) => givesOf(x).length); return { left: n ? `${n.id}.${givesOf(n)[0][0]}` : 'run.before', op: 'has', right: '' }; }, loop: (f, up) => { const n = up.findLast((x) => givesOf(x).length); return { items: n ? `${n.id}.${givesOf(n).at(-1)[0]}` : 'run.before', once: 3 }; }, merge: () => ({}), wait: () => ({ how: 'for', n: 10, unit: 'minutes', at: '08:00' }), values: () => ({ list: [{ id: 'v1', name: 'Value', value: '' }] }), end: () => ({ as: 'Completed', out: '' }),
  command: (f) => ({ on: f.on, p: f.nodes.find((n) => n.set.p)?.set.p ?? '', shell: 'bash', script: '', stop: '30 minutes' }), screen: () => ({ does: 'make', name: 'New screen', say: '' }), flow: (f) => ({ id: FLOWS.find((x) => x !== f)?.id, wait: true }),
};
/** The steps that have run before one: those a value can come from. */
function beforeStep(f, id) { const had = new Set(), go_ = (x) => { for (const l of f.lines) if (l[1] === x && !had.has(l[0])) { had.add(l[0]); go_(l[0]); } }; go_(id); had.delete(id); return f.nodes.filter((n) => had.has(n.id)); }
/** Adds a step: behind a way out, into a line, or wherever one points. */
function addStep(f, k, { after, way = '', on, x, y } = {}) {
  markFlow(f); const from = on ? on[0] : after, near = from ? [...beforeStep(f, from), stepIn(f, from)] : f.nodes, n = step_(uid('s'), k, STEPS[k][1], FIRST_SET[k](f, near)), first = waysOf(n)[0]?.[0]; f.nodes.push(n);
  if (on) { const l = f.lines.find((z) => z.join() === on.join()), to = l[1]; l[1] = n.id; if (first !== undefined) f.lines.push([n.id, to, ...(first ? [first] : [])]); } else if (after && k !== 'start') f.lines.push([after, n.id, ...(way ? [way] : [])]);
  if (x !== undefined) { const spot = layOut(f, S.opts.wH || {}, 900).at[n.id]; if (spot) (n.dx = Math.round(x - spot.x)), (n.dy = Math.round(y - spot.y)); }
  S.opts.wNew = S.opts.wWrite = n.id; S.opts.wTab = 'step'; showBeside(true); set({ node: n.id }); return n;
}
/** Takes a step out; what led to it leads on to what came after it. */
function dropStep(f, id) {
  markFlow(f); const n = stepIn(f, id), main = waysOf(n)[0]?.[0], out = f.lines.find((l) => l[0] === id && (l[2] || '') === main), kept_ = []; for (const l of f.lines) { if (l[0] === id) continue; if (l[1] === id) { if (out && out[1] !== l[0]) kept_.push([l[0], out[1], ...(l[2] ? [l[2]] : [])]); continue; } kept_.push(l); }
  f.nodes = f.nodes.filter((x) => x.id !== id); f.lines = kept_; if (S.w < 900) S.opts.wOpen = false; set({ node: '' }); tell(`“${n.name}” is gone.`, { name: 'Undo', run: () => unmarkFlow(f) });
}
function twinStep(f, n) { markFlow(f); const c = clone(n), way = waysOf(n)[0]?.[0]; c.id = uid('s'); c.name += ' 2'; delete c.tried; f.nodes.push(c); f.lines.push([n.id, c.id, ...(way ? [way] : [])]); set({ node: c.id }); }
function joinSteps(f, from, way, to) { if (from === to || f.lines.some((l) => l[0] === from && l[1] === to && (l[2] || '') === way)) return draw(); markFlow(f); f.lines.push([from, to, ...(way ? [way] : [])]); draw(); }

// ---------- what a card says ----------
const hourSays = (at) => String(at || '07:00').replace(/^0/, ''), WEEK = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
/** When a workflow starts, in words. */
function startSays(n) {
  const s = n.set, on = (s.days || []).map((d, i) => (d ? i : -1)).filter((i) => i >= 0);
  if (s.by === 'hand') return s.asks?.length ? `Asks: ${s.asks.map((a, i) => (i ? a.name.toLowerCase() : a.name)).join(', ')}` : 'When you press Run';
  if (s.by === 'time') { if (/minute|hour/.test(s.unit)) return `Every ${s.every > 1 ? `${s.every} ${s.unit}s` : s.unit}`; const said = s.unit === 'day' ? (s.every > 1 ? `Every ${s.every} days` : 'Every day') : { '0,1,2,3,4': 'Every weekday', '5,6': 'Every weekend', '0,1,2,3,4,5,6': 'Every day' }[on.join()] || `Every ${on.map((i) => WEEK[i]).join(', ') || 'week'}`; return `${said} at ${hourSays(s.at)}`; }
  if (s.by === 'chat') return `When a chat ${s.p ? `in ${projectOf(s.p).name} ` : ''}${{ done: 'has finished', ask: 'asks something', bad: 'has failed' }[s.what || 'done']}`;
  if (s.by === 'flow') return `When “${FLOWS.find((f) => f.id === s.flow)?.name || 'a workflow'}” has ${{ done: 'finished', bad: 'failed' }[s.what || 'done']}`;
  if (s.by === 'hook') return 'When its address is called'; if (s.by === 'pc') return `When ${PLACES[s.on || 'vps'].name} ${s.what === 'off' ? 'goes away' : 'is there again'}`; if (s.by === 'limit') return `When the ${(s.what || 'Weekly').toLowerCase()} limit of ${ACCOUNTS[s.a || 'a1'].name} starts again`; return `When ${s.script || 'a command'} prints something new`;
}
/** The next times it starts by itself. */
function nextTimes(n, count = 3) {
  const s = n.set, now_ = new Date(2026, 11, 24, 11, 58), out = [], day0 = (d) => new Date(d).setHours(0, 0, 0, 0), name = (d) => { const days = Math.round((day0(d) - day0(now_)) / 864e5); return `${days === 0 ? 'Today' : days === 1 ? 'Tomorrow' : WEEK[(d.getDay() + 6) % 7]} ${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`; };
  if (/minute|hour/.test(s.unit)) { const by = (s.unit === 'hour' ? 60 : 1) * (s.every || 1), d = new Date(now_); d.setMinutes(Math.ceil((d.getMinutes() + 1) / by) * by, 0, 0); for (let i = 0; i < count; i++) { out.push(name(d)); d.setMinutes(d.getMinutes() + by); } return out; }
  const [h, m] = String(s.at || '07:00').split(':').map(Number), d = new Date(now_); d.setHours(h, m, 0, 0); for (let i = 0, k = 0; i < 40 && out.length < count; i++) { if (d > now_ && (s.unit === 'day' ? k++ % (s.every || 1) === 0 : (s.days || [])[(d.getDay() + 6) % 7])) out.push(name(d)); d.setDate(d.getDate() + 1); } return out;
}
const WhoWorks = ({ m, p, tree }) => html`<span class="w-who"><${Print} m=${m} s=${15} /><span>${MODELS[m].name}</span>${p !== undefined && p !== '' && html`<${Icon} n=${tree ? 'folder-git-2' : projectOf(p).icon} s=${13} /><span>${projectOf(p).name}</span>`}</span>`;
const stepName = (f, id) => stepIn(f, id)?.name || chatOf(id)?.title || 'a chat';
const waitSays = (n) => (n.set.how === 'for' ? `For ${n.set.n} ${n.set.n === 1 ? n.set.unit.replace(/s$/, '') : n.set.unit}` : n.set.how === 'limit' ? 'Until a limit starts again' : `Until ${hourSays(n.set.at)}`);
/** What each kind of step says about itself on its card. */
const CARD = {
  start: ({ n }) => html`<p>${startSays(n)}</p>`,
  agent: ({ f, n, r }) => html`<p class="w-text">${n.set.say ? html`<${Said} f=${f} r=${r} text=${n.set.say} />` : html`<em>What should it do?</em>`}</p><${WhoWorks} ...${n.set} />`,
  message: ({ f, n, r }) => html`<small>To ${stepName(f, n.set.to)}</small><p class="w-text">${n.set.say ? html`<${Said} f=${f} r=${r} text=${n.set.say} />` : html`<em>What should it say?</em>`}</p>`,
  read: ({ f, n }) => html`<p>${n.set.what} from ${stepName(f, n.set.to)}</p>`,
  ask: ({ f, n, r }) => html`<p class="w-text">${n.set.ask ? html`<${Said} f=${f} r=${r} text=${n.set.ask} />` : html`<em>What do you want to know?</em>`}</p><span class="w-pills">${(n.set.choices || []).map((c) => html`<i key=${c}>${c}</i>`)}</span>`,
  confirm: ({ f, n, r }) => html`<p class="w-text"><${Said} f=${f} r=${r} text=${n.set.ask} /></p>`,
  notify: ({ f, n, r }) => html`<p class="w-text"><${Said} f=${f} r=${r} text=${[n.set.title, n.set.text].filter(Boolean).join('\n')} /></p>`,
  if: ({ f, n }) => html`<p class="w-test"><${ValueChip} v=${valueSays(f, n.set.left)} /> ${testSays(n)} ${!ALONE.test(n.set.op) && html`<b>${n.set.right ? html`<${Said} f=${f} text=${n.set.right} />` : '…'}</b>`}</p>`,
  loop: ({ f, n }) => html`<p class="w-test">In <${ValueChip} v=${valueSays(f, n.set.items)} />, ${n.set.once === 99 ? 'all' : n.set.once} at once</p>`,
  merge: () => html`<p>Goes on once every branch is here</p>`, wait: ({ n }) => html`<p>${waitSays(n)}</p>`, values: ({ n }) => html`<p class="w-text">${(n.set.list || []).map((x) => x.name).join(', ')}</p>`,
  command: ({ n }) => html`<pre class="w-code">${(n.set.script || '# what to run').split('\n').slice(0, 3).join('\n')}</pre>${n.set.on && !PLACES[n.set.on].here && html`<small>${PLACES[n.set.on].name}</small>`}`,
  screen: ({ n }) => html`<p>${{ make: 'Makes', press: 'Presses a button of', keep: 'Keeps values in' }[n.set.does]} “${n.set.name}”</p>`, flow: ({ n }) => html`<p>${FLOWS.find((f) => f.id === n.set.id)?.name || 'Which one?'}</p>`, end: ({ n }) => html`<p>${n.set.as}</p>`,
  goal: ({ f }) => html`<p class="w-goal">${f.goal.say}</p>${f.goal.done.length > 0 && html`<ul class="w-done">${f.goal.done.map((d) => html`<li key=${d}><i class="tick box" />${d}</li>`)}</ul>`}`, lead: ({ f }) => html`<${WhoWorks} ...${f.goal.lead} /><small>Hands out ${f.goal.once} at once</small>`, task: ({ n }) => html`<${WhoWorks} m=${n.set.m} />`,
};
/** What came of it in a run, in the same place. */
const CAME = {
  start: ({ n, e }) => html`<p class="w-text">${givesOf(n).map(([k]) => plainOf(e.out[k])).filter(Boolean).join(', ') || startSays(n)}</p>`, agent: ({ n, e }) => html`<p class="w-text">${e.out.reply}</p><${WhoWorks} ...${n.set} />`, message: ({ e }) => html`<p class="w-text">${e.out.reply}</p>`, command: ({ e }) => html`<pre class="w-code">${plainOf(e.out.out).split('\n').slice(-2).join('\n')}</pre>`,
  if: ({ n, e }) => html`<p class="w-test"><b>${e.out.left.split('\n').at(-1) || 'Nothing'}</b> ${testSays(n)} ${!ALONE.test(n.set.op) && html`<b>${n.set.right}</b>`}</p>`, ask: ({ e }) => html`<p><b>${e.out.choice}</b></p>`, confirm: ({ n, e }) => html`<p><b>${e.way === 'no' ? n.set.no || 'Reject' : n.set.yes || 'Approve'}</b></p>`, notify: ({ f, n, r }) => html`<p class="w-text">${filled(f, r, n.set.title)}</p>`, loop: ({ e }) => html`<p>${many(Math.max(1, plainOf(e.out.all).split('\n').length), 'entry', 'entries')}</p>`, task: ({ e }) => html`<p class="w-text">${e.out.reply}</p>`,
};
const brief = (s) => (s < 60 ? time(s) : s < 3600 ? Math.round(s / 60) + 'm' : time(s));
/** How a step stands in a run. */
const stateIn = (f, r, n) => (r.now === n.id && r.state !== 'done' ? { work: 'now', needs: 'asks', bad: 'bad', held: 'held' }[r.state] : /goal|lead/.test(n.k) ? '' : logOf(f, r).some((x) => x.id === n.id) ? 'done' : 'ahead');
function FlowNode({ f, n, r, p, edits }) {
  const log = r ? logOf(f, r).filter((x) => x.id === n.id) : [], e = log.at(-1), st = r ? stateIn(f, r, n) : S.opts.trying === n.id ? 'now' : '', ways = waysOf(n), Says = st === 'done' && CAME[n.k] ? CAME[n.k] : CARD[n.k], sel = S.node === n.id, taken = log.map((x) => x.way).filter(Boolean);
  const grab = (ev) => { if (ev.button || !edits || ev.target.closest('button')) return; const z = S.opts.wView?.z || 1, k = zoomOf(), from = [n.dx || 0, n.dy || 0], x0 = ev.clientX, y0 = ev.clientY; follow(ev, { start: () => markFlow(f), move: (m) => { const at = stepIn(f, n.id); at.dx = Math.round((from[0] + (m.clientX - x0) / k / z) / 4) * 4; at.dy = Math.round((from[1] + (m.clientY - y0) / k / z) / 4) * 4; S.moving = n.id; draw(); }, end: (moved) => { S.moving = ''; if (moved) S.dropped = performance.now(); draw(); } }); };
  const pick = () => { if (justDropped()) return; S.opts.wTab = 'step'; showBeside(true); if (r && !f.dynamic) S.shown['w' + r.id + n.id] = !sel || !S.shown['w' + r.id + n.id]; if (S.w < 640) { const v = S.opts.wView; S.opts.wViews[f.id + (r && !f.dynamic ? '/' + r.id : '')] = { ...v, y: 46 - p.y * v.z }; } set({ node: n.id }); };
  return html`<div class=${cx('w-node', 'f-' + famOf(n), 'is-k-' + n.k, sel && 'on', st, S.moving === n.id && 'moving', S.opts.wNew === n.id && 'fresh')} data-node=${n.id} role="button" tabindex="0" aria-label=${n.name} aria-pressed=${sel} style=${`left:${p.x - p.w / 2}px;top:${p.y}px;width:${p.w}px`} onPointerDown=${grab} onClick=${(ev) => !ev.target.closest('button') && pick()} onKeyDown=${(ev) => { if (ev.target !== ev.currentTarget) return; if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); pick(); } if ((ev.key === 'Delete' || ev.key === 'Backspace') && edits && f.nodes.length > 1) { ev.preventDefault(); dropStep(f, n.id); } }} onContextMenu=${(ev) => edits && menuHere('flownode', ev, { f: f.id, n: n.id })}>
    <span class="w-head"><span class="w-ic"><${Icon} n=${signFor(n)} s=${14} /></span><b>${n.name}</b>${st === 'now' ? html`<time>${r ? time(r.t || 0) : ''}</time><i class="light work" />` : st === 'asks' ? html`<i class="light needs">?</i>` : st === 'bad' ? html`<i class="light needs bad">!</i>` : st === 'held' ? html`<${Icon} n="pause" s=${13} />` : st === 'done' ? html`${log.length > 1 ? html`<small>${log.length}×</small>` : e.took >= 2 && n.k !== 'task' && html`<time>${brief(e.took)}</time>`}<${Icon} n="check" s=${14} c="w-ok" />` : ''}</span>
    <div class="w-in"><${Says} f=${f} n=${n} r=${st === 'ahead' ? null : r} e=${e} /></div>${st === 'asks' && n.k === 'confirm' && html`<div class="acts w-acts"><button type="button" class="go small" onClick=${() => flowAnswer(f, r, 'yes')}>${n.set.yes || 'Approve'}</button><button type="button" class="soft small" onClick=${() => flowAnswer(f, r, 'no')}>${n.set.no || 'Reject'}</button></div>`}${st === 'bad' && r.why && html`<small class="w-why">${r.why}</small>`}
    ${ways.length > 1 && ways.map(([way, name], i) => html`<span key=${i} class=${cx('w-way', i ? 'to-side' : 'to-down', !name && 'bare', taken.length > 0 && (taken.includes(way) ? 'took' : 'not'))}>${name}</span>`)}</div>`;
}

// ---------- the canvas ----------
const PAD = 30;
function FlowCanvas({ f, r, edits }) {
  const el = useRef(), [H, setH] = useState({}), key = f.id + (r && !f.dynamic ? '/' + r.id : ''), views = (S.opts.wViews ||= {}), [[cw, ch], setSize] = useState([0, 0]), lay_ = layOut(f, H, cw), box = boxAround(lay_.at), wire = S.wiring;
  // The height of each card is measured before anything is seen, so that the lines meet them.
  useLayoutEffect(() => { const h = {}; for (const e of el.current.querySelectorAll('.w-node')) h[e.dataset.node] = e.offsetHeight; if (JSON.stringify(h) !== JSON.stringify(H)) { S.opts.wH = h; setH(h); } });
  useLayoutEffect(() => { const e = el.current, look = () => setSize([e.clientWidth, e.clientHeight]); look(); const o = new ResizeObserver(look); o.observe(e); return () => o.disconnect(); }, []);
  const right = Math.max(box.r + (lay_.back.size ? 30 : 0), ...(edits ? f.nodes.filter((n) => lay_.at[n.id] && waysOf(n).length > 1 && !leads(f, n.id, waysOf(n)[1][0]).length).map((n) => lay_.at[n.id].x + 170) : [])), low = box.b + (edits ? 44 : 0), fits = () => { const all = (cw - 2 * PAD) / (right - box.l), z = clamp(Math.min(all, (ch - 2 * PAD) / (low - box.t)), Math.min(0.74, all), 1), room = ch - (low - box.t) * z; return { x: cw / 2 - ((box.l + right) / 2) * z, y: Math.max(PAD, Math.min(room / 2, 96)) - box.t * z, z }; };
  const v = views[key] || (cw ? fits() : { x: 0, y: 0, z: 1 }); S.opts.wView = v;
  const put = (x, y, z = S.opts.wView.z) => { const span = (a, b, all) => [Math.min(PAD - a * z, all - PAD - b * z), Math.max(PAD - a * z, all - PAD - b * z)]; views[key] = S.opts.wView = { x: clamp(x, ...span(box.l, right, cw)), y: clamp(y, ...span(box.t, low, ch)), z }; draw(); return views[key]; };
  const zoomAt = (by, x = cw / 2, y = ch / 2) => { const at = S.opts.wView, z = clamp(at.z * by, 0.4, 1.5); put(x - ((x - at.x) / at.z) * z, y - ((y - at.y) / at.z) * z, z); }; S.opts.wPut = put; S.opts.wZoom = zoomAt;
  // The wheel moves the graph while there is more of it to see, and zooms with Ctrl.
  useEffect(() => { const e = el.current, wheel = (ev) => { const q = e.getBoundingClientRect(), k = zoomOf(), was = { ...S.opts.wView }; if (ev.ctrlKey || ev.metaKey) { ev.preventDefault(); return S.opts.wZoom(Math.exp(-ev.deltaY * 0.0022), (ev.clientX - q.left) / k, (ev.clientY - q.top) / k); } const got = S.opts.wPut(was.x - (ev.shiftKey ? ev.deltaY : ev.deltaX), was.y - (ev.shiftKey ? 0 : ev.deltaY)); if (Math.abs(got.x - was.x) + Math.abs(got.y - was.y) > 0.5) ev.preventDefault(); }; e.addEventListener('wheel', wheel, { passive: false }); return () => e.removeEventListener('wheel', wheel); }, []);
  const at = (ev) => { const q = el.current.getBoundingClientRect(), k = zoomOf(); return [((ev.clientX - q.left) / k - v.x) / v.z, ((ev.clientY - q.top) / k - v.y) / v.z]; };
  const pan = (ev) => { if (ev.button || ev.target.closest('.w-node, button, .w-hit, .port')) return; const from = { ...v }, x0 = ev.clientX, y0 = ev.clientY, k = zoomOf(); el.current.classList.add('panning'); follow(ev, { move: (m) => put(from.x + (m.clientX - x0) / k, from.y + (m.clientY - y0) / k), end: (moved) => { el.current?.classList.remove('panning'); if (!moved) { if (S.w < 900) S.opts.wOpen = false; set({ node: '' }); } } }); };
  // Pulled from a way out to another step, or into the open for a new one.
  const pull = (ev, n, way) => { if (ev.button) return; ev.preventDefault(); ev.stopPropagation(); const b = ev.currentTarget; follow(ev, { move: (m) => { const [x, y] = at(m); set({ wiring: { from: n.id, way, x, y } }); }, end: (moved, m) => { const w = S.wiring; S.wiring = null; if (!moved || !w) return menu('steps', b, { f: f.id, after: n.id, way }); const over = f.nodes.find((o) => { const p = lay_.at[o.id]; return o !== n && Math.abs(p.x - w.x) < p.w / 2 + 6 && w.y > p.y - 10 && w.y < p.y + p.h + 10; }); if (over) joinSteps(f, n.id, way, over.id); else menuHere('steps', m, { f: f.id, after: n.id, way, x_: w.x, y_: w.y - 20 }); } }); };
  const ends_ = edits ? f.nodes.flatMap((n) => { const p = lay_.at[n.id]; return p ? waysOf(n).map(([way, name], i) => ({ n, way, out: name.length * 2.9 + 27, side: i > 0, free: !leads(f, n.id, way).length, x: i ? p.x + p.w / 2 : p.x, y: i ? p.y + p.h / 2 : p.y + p.h })) : []; }) : [], from = wire && ends_.find((s) => s.n.id === wire.from && s.way === wire.way);
  const Plus = ({ x, y, line, s }) => html`<button type="button" class=${cx('edge-add', line && 'on-line')} style=${`left:${x}px;top:${y}px`} title="Add a step" aria-label="Add a step" onPointerDown=${s && ((ev) => pull(ev, s.n, s.way))} onClick=${(ev) => { if (line) menu('steps', ev, { f: f.id, on: line }); else if (ev.detail === 0) menu('steps', ev, { f: f.id, after: s.n.id, way: s.way }); }}><${Icon} n="plus" s=${12} /></button>`;
  const Way = ({ l, route, c, hit }) => html`<g class=${cx('w-line', c)}><path d=${bent(route.pts)} /><path class="w-tip" d=${tipOf(route.pts.at(-1), route.tip)} />${hit && html`<path class="w-hit" d=${bent(route.pts)} onClick=${(ev) => menuHere('flowline', ev, { f: f.id, l: l.join() })} />`}</g>`;
  const ran = (l) => { if (!r) return ''; if (f.dynamic) return stateIn(f, r, stepIn(f, l[1])) === 'ahead' ? 'ahead' : 'done'; const log = logOf(f, r); return log.some((x, i) => x.id === l[0] && (!l[2] || x.way === l[2]) && (log[i + 1]?.id === l[1] || (i === log.length - 1 && r.now === l[1]) || (l[2] === 'done' && (log.some((y) => y.id === l[1]) || r.now === l[1])))) || (l[2] === 'done' && (log.some((y) => y.id === l[1]) || r.now === l[1])) ? 'done' : 'ahead'; };
  return html`<div class="w-canvas" ref=${el} onPointerDown=${pan} onContextMenu=${(ev) => { if (!edits || ev.target.closest('.w-node')) return; const [x, y] = at(ev); menuHere('steps', ev, { f: f.id, x_: x, y_: y }); }} style=${`background-position:${v.x}px ${v.y}px;background-size:${22 * v.z}px ${22 * v.z}px;touch-action:${S.fill ? 'none' : 'pan-y'}`}><div class="w-world" style=${`transform:translate(${v.x}px,${v.y}px) scale(${v.z});${cw ? '' : 'visibility:hidden'}`}>
    <svg width="1" height="1" aria-hidden="true">${f.lines.map((l) => lay_.at[l[0]] && lay_.at[l[1]] && html`<${Way} key=${l.join()} l=${l} route=${routeOf(f, l, lay_)} c=${ran(l)} hit=${edits} />`)}${lay_.home.map((h) => html`<${Way} key=${'h' + h.join()} l=${h} route=${homeRoute(h, lay_)} c=${cx('home', r && (logOf(f, r).some((x) => x.id === h[0]) ? 'done' : 'ahead'))} />`)}${ends_.filter((s) => s.free).map((s) => html`<path key=${s.n.id + s.way} class="w-stub" d=${s.side ? `M${s.x} ${s.y}h${s.out - 11}` : `M${s.x} ${s.y}v20`} />`)}${from && html`<path class="w-new" d=${`M${from.x} ${from.y}L${wire.x} ${wire.y}`} />`}</svg>
    ${f.nodes.map((n) => lay_.at[n.id] && html`<${FlowNode} key=${n.id} f=${f} n=${n} r=${r} p=${lay_.at[n.id]} edits=${edits} />`)}
    ${edits && f.lines.map((l) => { if (!lay_.at[l[0]] || !lay_.at[l[1]]) return null; const [x, y] = routeOf(f, l, lay_).plus; return html`<${Plus} key=${'+' + l.join()} x=${x} y=${y} line=${l} />`; })}${ends_.map((s) => (s.free ? html`<${Plus} key=${'s' + s.n.id + s.way} x=${s.side ? s.x + s.out : s.x} y=${s.side ? s.y : s.y + 30} s=${s} />` : html`<i key=${'p' + s.n.id + s.way} class="port" style=${`left:${s.x}px;top:${s.y}px`} title="Drag to another step" onPointerDown=${(ev) => pull(ev, s.n, s.way)} />`))}</div>
    <div class="cv-tools"><${IB} n="minus" s=${14} t="Smaller" click=${() => zoomAt(0.85)} /><button type="button" class="w-zoom" title="Show all of it" onClick=${() => { delete views[key]; draw(); }}>${Math.round(v.z * 100)}%</button><${IB} n="plus" s=${14} t="Larger" click=${() => zoomAt(1.18)} />${edits && html`<${IB} n="undo-2" s=${14} t="Undo" c=${f.before?.length ? '' : 'dim'} click=${() => unmarkFlow(f)} />`}${edits && f.nodes.some((n) => n.dx || n.dy) && html`<${IB} n="layers" s=${14} t="Arrange" click=${() => { markFlow(f); for (const n of f.nodes) (n.dx = 0), (n.dy = 0); delete views[key]; draw(); }} />`}</div></div>`;
}

// ---------- the page ----------
const RUN_LOOK = { work: 'Running', needs: 'Waits for you', held: 'Paused', done: 'Completed', bad: 'Failed' };
/** The last runs as bars: how long each took, and how it ended. */
function RunBars({ f, most = 16, press }) { const list = f.runs.slice(0, most).reverse(), long = (r) => (logOf(f, r), r.long || 1), top = Math.max(1, ...list.map(long)); return html`<span class="w-bars">${list.map((r) => html`<button type="button" key=${r.id} class=${cx('r-' + r.state, S.run === r.id && 'on')} title=${`${r.at}, ${RUN_LOOK[r.state].toLowerCase()}, ${time(long(r))}`} aria-label=${`Run of ${r.at}`} onClick=${() => press(r)}><i style=${`height:${Math.round(22 + 78 * Math.sqrt(long(r) / top))}%`} /></button>`)}</span>`; }
/** The panel beside the graph: there as long as nobody closes it; in a small window over the graph once it is asked for. */
const besideOpen = () => (S.w >= 900 ? !S.opts.wShut && rightFits() : !!S.opts.wOpen), showBeside = (on) => { if (S.w >= 900) S.opts.wShut = !on; S.opts.wOpen = on; if (S.edit) S.edit.beside = on; draw(); };
const openRun = (r) => { S.opts.wTab = 'step'; showBeside(true); set({ run: r.id, node: '' }); };
/** Pauses, resumes or stops a run. */
const RunKeys = ({ r }) => html`${r.state === 'work' && html`<button type="button" class="soft small" onClick=${() => { r.state = 'held'; draw(); }}><${Icon} n="pause" s=${13} />Pause</button>`}${r.state === 'held' && html`<button type="button" class="go small" onClick=${() => { r.state = 'work'; draw(); }}><${Icon} n="play" s=${13} />Resume</button>`}${/work|held|needs/.test(r.state) && html`<button type="button" class="soft small" onClick=${() => sure({ title: 'Stop this run?', text: 'Replies it runs stop too.', yes: 'Stop', danger: true, run: () => { r.why = 'Stopped by you'; r.state = 'bad'; draw(); } })}><${Icon} n="circle-stop" s=${13} />Stop</button>`}`;
function Flow() {
  const f = flowNow(); if (!f) return html`<${PageHead} name="Workflow" /><div class="page"><p class="none">This workflow is gone.</p></div>`;
  // What the runs of the sample did is worked out before anything about the graph changes.
  for (const x of f.runs) logOf(f, x);
  const seen = S.run && f.runs.find((x) => x.id === S.run), live = !seen && f.dynamic && f.runs[0], r = seen || live, wide = S.w >= 900, open = besideOpen(), small = S.w < 640, first = startsOf(f)[0], busy = r && /work|held|needs/.test(r.state);
  const go_ = () => (first?.set.asks?.length ? dialog('flowrun', { f: f.id }) : startFlow(f));
  return html`<div class=${cx('w-page', wide && 'wide')}><div class="w-main"><header class="head">${!tabbed() && !(seen && small) && html`<${ToList} />`}${seen ? html`<${IB} n="arrow-left" t="Back to the workflow" click=${() => set({ run: '', node: '' })} />` : ''}<div class="title">${seen ? html`<b class="named">${f.name}</b><em>/</em><span>${small ? RUN_LOOK[r.state] : `${RUN_LOOK[r.state]}, ${r.at}`}</span>` : html`<input class="named flow-name" aria-label="Name" value=${f.name} onInput=${(e) => { f.name = e.currentTarget.value; draw(); }} />`}</div>
      ${!small && !seen && !f.dynamic && f.runs.length > 0 && html`<${RunBars} f=${f} press=${openRun} />`}${r && html`<${RunKeys} r=${r} />`}${seen && !busy && html`<button type="button" class="soft small" onClick=${() => startFlow(f, r.asked)}><${Icon} n="play" s=${13} />Run again</button>`}${!seen && !(live && busy) && html`<button type="button" class="go small" onClick=${go_}><${Icon} n="play" s=${13} />Run</button>`}
      <${IB} n="panel-right" t="Side panel" on=${open} click=${() => showBeside(!open)} />${!(wide && open) && ends()}</header><${FlowCanvas} key=${f.id + (seen?.id || '')} f=${f} r=${r} edits=${!r && !f.dynamic} /></div>${open && html`<${FlowSide} f=${f} r=${seen} live=${live} wide=${wide} />`}</div>`;
}

// ---------- menus ----------
MENUS.steps = ({ m }) => {
  const f = FLOWS.find((x) => x.id === m.f), [q, setQ] = useState(''), want = q.trim().toLowerCase(), add = (k) => { set({ menu: null }); addStep(f, k, { after: m.after, way: m.way, on: m.on, x: m.x_, y: m.y_ }); }, kinds = (fam) => Object.entries(STEPS).filter(([k, s]) => s[2] === fam && !/goal|lead|task/.test(k) && (!want || s[1].toLowerCase().includes(want))), open = FAMILIES.filter(([id]) => (id !== 'start' || !m.on) && kinds(id).length);
  return html`<label class="w-find"><${Icon} n="search" s=${14} /><input class="menu-find" placeholder="Add a step" aria-label="Find a step" value=${q} onInput=${(e) => setQ(e.currentTarget.value)} onKeyDown=${(e) => { if (e.key === 'Enter' && open[0]) { e.preventDefault(); add(kinds(open[0][0])[0][0]); } }} /></label><div class="menu-list w-kinds">${open.map(([id, name]) => html`<section key=${id} class=${'f-' + id}><h5>${name}</h5><div>${kinds(id).map(([k, [icon, title]]) => html`<button type="button" key=${k} class="item w-kind" role="menuitem" onClick=${() => add(k)}><span class="w-ic"><${Icon} n=${icon} s=${14} /></span><span>${title}</span></button>`)}</div></section>`)}${!open.length && html`<p class="none">Nothing found.</p>`}</div>`;
};
MENUS.flownode = ({ m }) => { const f = FLOWS.find((x) => x.id === m.f), n = stepIn(f, m.n); return html`<${Item} icon="sliders-horizontal" name="Settings" click=${() => { S.opts.wTab = 'step'; showBeside(true); set({ node: n.id }); }} />${canTry(n) && html`<${Item} icon="play" name="Try it" click=${() => { set({ node: n.id }); tryStep(f, n); }} />`}<${Item} icon="copy" name="Duplicate" off=${n.k === 'start'} click=${() => twinStep(f, n)} /><hr /><${Item} icon="trash" name="Delete" danger off=${f.nodes.length < 2} click=${() => dropStep(f, n.id)} />`; };
MENUS.flowline = ({ m }) => { const f = FLOWS.find((x) => x.id === m.f), l = f.lines.find((x) => x.join() === m.l); return html`<${Item} icon="plus" name="Add a step here" stay click=${(e) => menuHere('steps', e, { f: f.id, on: l })} /><${Item} icon="trash" name="Delete this line" danger click=${() => { markFlow(f); f.lines = f.lines.filter((x) => x !== l); draw(); }} />`; };
MENUS.flowrow = ({ m }) => { const f = FLOWS.find((x) => x.id === m.f); return html`<${Item} icon="play" name="Run" click=${() => (startsOf(f)[0]?.set.asks?.length ? dialog('flowrun', { f: f.id }) : startFlow(f))} /><${Item} icon="copy" name="Duplicate" click=${() => { const x = clone(f); x.id = uid('flow'); x.name += ' (copy)'; x.runs = []; x.before = []; FLOWS.push(x); go('flow', { flow: x.id, run: '', node: '' }); }} /><hr /><${Item} icon="trash" name="Delete" danger click=${() => askDropFlow(f)} />`; };
const askDropFlow = (f) => sure({ title: `Delete “${f.name}”?`, text: 'Its runs and their chats stay.', yes: 'Delete', danger: true, run: () => { FLOWS.splice(FLOWS.indexOf(f), 1); S.tabs = S.tabs.filter((t) => t.flow !== f.id); go('now'); } });

// ---------- made by a chat ----------
/** The chat that builds the workflow: tell it what should change, and the steps change. */
function flowTalk(c, text) {
  const f = FLOWS.find((x) => x.id === c.flowEdit); if (!f) return [B.say('This workflow is gone.')]; if (f.dynamic) return [B.think('That belongs to the goal.', 3), { b: 'do', fn: () => { f.goal.done.push(text.replace(/[.!]\s*$/, '')); stir = 2; } }, B.say('It is among what must be true at the end now.')];
  let last = startsOf(f)[0]; const on = (n) => leads(f, n.id, waysOf(n)[0]?.[0])[0]; for (let i = 0; i < 30; i++) { const l = on(last), n = l && stepIn(f, l[1]); if (!n || n.k === 'end' || n.k === 'notify') break; last = n; }
  const [k, name, more] = /approv|confirm|ask me|before/i.test(text) ? ['confirm', 'Go on?', {}] : /tell|notif|alert|say when/i.test(text) ? ['notify', 'Tell me', {}] : /test|check|run|build|command/i.test(text) ? ['command', 'Run the tests', { script: 'npm test' }] : /wait|later|minute|hour/i.test(text) ? ['wait', 'Wait', {}] : ['agent', text.split(/[.!?\n]/)[0].slice(0, 26), { say: text }];
  // “Before the pull request”, “after the checks”: the step it names says where.
  const [, side, words] = /\b(before|after)\s+(.+)/i.exec(text) || [], named = words && f.nodes.find((n) => n.k !== 'start' && (words.toLowerCase().match(/[a-z]{4,}/g) || []).some((w) => n.name.toLowerCase().includes(w))), ahead_ = named && /before/i.test(side), line = ahead_ ? f.lines.find((l) => l[1] === named.id) : on(named || last), at = named || last;
  return [B.think('Where does that step belong?', 3), B.say('I’ll add a step for that.'), { b: 'do', fn: () => { const tab = S.opts.wTab, n = addStep(f, k, line ? { on: line } : { after: at.id, way: waysOf(at)[0]?.[0] }); n.name = name; Object.assign(n.set, more); S.opts.wTab = tab; stir = 2; } }, B.say(`There it is: **${name}**, ${ahead_ ? 'before' : 'after'} “${at.name}”. Press it to change it.`)];
}
const helperOf = (f) => { let c = chatOf('wf' + f.id); if (!c) { c = newChat({ id: 'wf' + f.id, title: f.name, p: '', m: 'opus', a: 'a1', hidden: true, in: 'aside', flowEdit: f.id }); CHATS.push(c); } return c; };
/** A workflow made of what a chat did: its message, its commands and a word at the end. */
function flowFrom(c, name, dynamic) {
  const cmds = c ? callsOf(c).filter((k) => /run|test|build/.test(k.t)).slice(0, 2) : [], said = c?.log.find((l) => l.k === 'me')?.text, p = c?.p ?? 'tidepool';
  const nodes = dynamic ? [step_('goal', 'goal', 'Goal'), step_('lead', 'lead', 'Leads')] : [step_('n1', 'start', 'Start', { by: 'hand', asks: [{ id: 'what', name: 'What to do', kind: 'Long text', first: said || '' }] }), step_('n2', 'agent', c ? c.title : 'Do the work', { p, m: c?.m || 'opus', a: 'least', lvl: c?.lvl || 'Max', say: '{{n1.what}}', again: 'new', gives: 'text' }), ...cmds.map((k, i) => step_('c' + i, 'command', k.t === 'test' ? 'Test' : 'Run a command', { on: projectOf(p).on, p, shell: 'bash', script: k.what, stop: '30 minutes' }, k.out ? { out: k.out.join('\n'), code: 0 } : [])), step_('n9', 'notify', 'Tell me', { title: name, text: '{{n2.reply}}' })];
  const f = { id: uid('flow'), name, about: c ? `Made of the chat “${c.title}”.` : '', on: c ? projectOf(p).on : 'win', auto: true, still: 'another', dynamic, ...(dynamic ? { goal: { say: name, done: [], lead: { m: 'fable', a: 'least', lvl: 'Max', p }, hands: ['sonnet'], once: 3, spend: 20, hours: 24, asks: [] } } : {}), nodes, lines: nodes.slice(1).map((n, i) => [nodes[i].id, n.id]), runs: [] };
  FLOWS.unshift(f); S.list = 'flows'; S.opts.wTab = 'step'; go('flow', { flow: f.id, run: '', node: '' }, { keep: true }); tell('The workflow is made. Run it, or change its steps.');
}
