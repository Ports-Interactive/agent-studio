// The simulation. A reply is a list of beats (think, say, read, edit, test, ask, write to another chat…) and the engine
// plays them ten times a second while the window can be seen. Nobody answers here: every beat is written beforehand
// (chats.js) or made up from the words that were typed.

// ---------- the beats ----------
const B = {
  think: (text, secs = 5) => ({ b: 'think', text, secs }),
  say: (text) => ({ b: 'say', text }),
  read: (what, secs = 2.6) => ({ b: 'read', what, secs }),
  find: (what, hits = 5, secs = 3.2) => ({ b: 'find', what, hits, secs }),
  edit: (what, add, del, lines, secs = 6) => ({ b: 'edit', what, add, del, lines, secs }),
  fresh: (what, add, lines, secs = 7) => ({ b: 'edit', what, add, del: 0, lines, secs, fresh: true }),
  run: (what, secs = 5, out, bad, why) => ({ b: 'run', what, secs, out, bad, why }),
  test: (what, n, secs = 12, bad = 0) => ({ b: 'test', what, n, secs, bad }),
  build: (what, secs = 14, n = 340) => ({ b: 'build', what, secs, n }),
  show: (id, secs = 7) => ({ b: 'show', id, secs }),
  flow: (flow, words) => ({ b: 'flow', flow, words, secs: 1.4 }),
  web: (what, pages, secs = 6) => ({ b: 'web', what, pages, secs }),
  agents: (list) => ({ b: 'agents', list, secs: 1 }),
  join: () => ({ b: 'join' }),
  back: (what) => ({ b: 'back', what }),
  plan: (steps) => ({ b: 'plan', steps }),
  tick: () => ({ b: 'tick' }),
  ask: (list, then) => ({ b: 'ask', list, then }),
  approve: (title, steps, then) => ({ b: 'approve', title, steps, then }),
  mail: (to, text, then) => ({ b: 'mail', to, text, then, secs: 1.6 }),
  make: (ids, lines = 180) => ({ b: 'make', ids: [].concat(ids), lines, secs: 6 }),
  pr: (id) => ({ b: 'pr', id, secs: 3 }),
  start: (chat) => ({ b: 'start', chat, secs: 1.5 }),
  hold: (why, secs = 30, more) => ({ b: 'hold', why, secs, ...more }),
  limit: (more) => ({ b: 'limit', ...more }),
  compact: (from, to = 41) => ({ b: 'compact', from, to, secs: 9 }),
  fail: (text, then) => ({ b: 'fail', text, then }),
};
// How each kind of work is told: while it goes on, once it is done, counted, and where its seconds go.
const KIND = {
  think: ['brain', 'Thinking', 'Thought', '', 'model'], read: ['file-text', 'Reading', 'Read', 'file', 'model'], find: ['search', 'Searching', 'Searched', 'time', 'model'], edit: ['file-pen', 'Editing', 'Edited', 'file', 'model'],
  run: ['terminal', 'Running', 'Ran', 'command', 'tools'], test: ['flask-conical', 'Testing', 'Tested', 'command', 'tools'], build: ['hammer', 'Building', 'Built', 'command', 'tools'], web: ['globe', 'Looking up', 'Looked up', 'page', 'model'],
  agents: ['bot', 'Starting', 'Started', '', 'model'], mail: ['arrow-up-right', 'Writing to', 'Wrote to', 'chat', 'model'], make: ['app-window', 'Making', 'Made', '', 'model'], pr: ['git-pull-request', 'Opening a pull request', 'Opened a pull request', '', 'tools'], start: ['message-circle', 'Starting a chat', 'Started a chat', '', 'model'], show: ['chart-column', 'Drawing', 'Drew', '', 'model'], flow: ['workflow', 'Starting a workflow', 'Started a workflow', '', 'model'], join: ['bot', 'Waiting for its agents', 'Its agents are back', '', 'hold'], compact: ['fold-vertical', 'Compacting', 'Compacted', '', 'rest'],
};

const CHATS = [];
/** A chat, or a sub-agent of one (subs.js). */
const chatOf = (id = S.sub || S.chat) => CHATS.find((c) => c.id === id) || agentChat(id);
const chats = () => CHATS.filter((c) => c.in === 'chats');
const lit = (k) => chats().filter((c) => c.state === k && !c.under);
const replyOf = (c) => c.log.findLast((x) => x.k === 'reply');
const touch = (c) => { const r = replyOf(c); if (r) r.v = (r.v || 0) + 1; stir = 2; };
let muted = false, stir = 0;

/** A line of what happened, for Now. */
function note(icon, c, text) { if (muted) return; S.feed.unshift({ id: uid('f'), at: S.clock, icon, c: c.id, text }); S.feed.length = Math.min(S.feed.length, 30); }
let lastAlert = -99;
/** What the computer would tell while you look elsewhere. */
function alertOf(c, title, text, always) {
  if (muted || !cfg.do.alerts || watched(c) || (!always && S.clock - lastAlert < 14)) return;
  lastAlert = S.clock; S.alerts = [...S.alerts.slice(-1), { id: uid('a'), c: c.id, title, text, at: S.clock }]; if (cfg.do.chime) chime();
}
let sound;
function chime() { try { sound ||= new AudioContext(); [[660, 0], [880, 0.13]].forEach(([f, at]) => { const o = sound.createOscillator(), g = sound.createGain(), t = sound.currentTime + at; o.frequency.value = f; o.type = 'sine'; g.gain.setValueAtTime(0, t); g.gain.linearRampToValueAtTime(0.09, t + 0.02); g.gain.exponentialRampToValueAtTime(0.0001, t + 0.7); o.connect(g).connect(sound.destination); o.start(t); o.stop(t + 0.75); }); } catch {} }
const watched = (c) => S.page === 'chat' && (S.sub || S.chat) === c.id && S.deep && S.visible;

// ---------- a chat ----------
/** A chat with everything the window asks of it. */
const newChat = (o) => ({ in: 'chats', state: '', why: '', since: 0, log: [], run: null, queue: [], typed: '', images: [], ctx: 24, cost: 0, spent: { model: 0, tools: 0, hold: 0, rest: 0 }, changes: [], made: [], prs: [], steps: null, helpers: [], crew: [], back: [], branch: 'main', lvl: 'Max', replies: 0, ...o });
const mine = (text, more) => ({ k: 'me', id: uid('m'), text, at: hm(), ...more });

/** Starts a reply that plays these beats. */
function begin(c, beats, more = {}) {
  if (c.run) return;
  c.run = { beats: [...beats], b: null, t: 0, add: 0, del: 0, files: new Set(), cost: 0 };
  Object.assign(c, { state: 'work', bad: false, since: 0, why: 'Thinking', steps: null, helpers: [], in: c.in === 'history' && !c.keepIn ? 'chats' : c.in });
  c.log.push({ k: 'reply', id: uid('r'), m: c.m, a: c.a, lvl: c.lvl, fast: c.fast, at: hm(), parts: [], v: 0, end: null, line: [], earlier: callsOf(c), ...more });
  stir = 2;
}
const partOf = (c) => replyOf(c).parts.at(-1);
const put = (c, part) => { part.from ??= c.since; replyOf(c).parts.push(part); touch(c); return part; };
/** Every step of a chat so far: the same command the last time it ran is among them. */
const callsOf = (c) => c.log.flatMap((l) => (l.k === 'reply' ? l.parts.filter((p) => p.k === 'work').flatMap((p) => p.calls) : []));
/** Adds a stretch of time to what a reply went to; one that goes on is only made longer. */
const spend = (r, family, from, to) => { const last = r.line.at(-1); if (last && last[0] === family && from - last[2] < 0.3) last[2] = to; else r.line.push([family, from, to]); };
/** A step of the plan begins: the history reads by them. */
const chapter = (c, title) => { const r = replyOf(c), was = r.parts.findLast((p) => p.k === 'chapter'); if (was && was.to === undefined) was.to = c.since; if (title) put(c, { k: 'chapter', id: uid('e'), title }); };
const work = (c) => (partOf(c)?.k === 'work' ? partOf(c) : put(c, { k: 'work', id: uid('w'), calls: [] }));
const callNow = (c) => c.run?.call;

// What a beat does as it starts (in), at each step (go, true once it is over) and as it ends (out).
const tool = (more = {}) => ({
  in: (c, b, r) => { r.call = { t: b.b, id: uid('k'), what: b.what || '', text: b.text, lines: b.lines, out: b.out, hits: b.hits, n: b.n, bad: b.bad, pages: b.pages, add: b.add, del: b.del, fresh: b.fresh, why: b.why, from: c.since, part: 0, took: 0, state: 'run' }; work(c).calls.push(r.call); c.why = [KIND[b.b][1], shortOf(b.what)].filter(Boolean).join(' '); more.in?.(c, b, r); touch(c); },
  go: (c, b, r) => { const k = r.call; k.took = r.t; k.part = Math.min(1, r.t / b.secs); return k.part >= 1; },
  out: (c, b, r) => { r.call.state = b.bad ? 'bad' : 'ok'; r.call.part = 1; r.last = r.call; r.call = null; more.out?.(c, b, r); touch(c); },
});
const shortOf = (what = '') => (/^[\w./+-]+\/[\w.+-]+$/.test(what) ? what.split('/').pop() : what);
const ACTS = {
  think: tool(), read: tool(), find: tool(), web: tool(), run: tool(), test: tool(),
  build: tool(),
  edit: tool({ in: (c, b, r) => { r.call.lines = b.lines || madeUpLines(b.what, b.add, b.del); }, out: (c, b, r) => { r.add += b.add; r.del += b.del; r.files.add(b.what); const had = c.changes.find((f) => f.path === b.what); if (had) { had.add += b.add; had.del += b.del; had.reply = c.replies; had.lines = [...(b.lines || madeUpLines(b.what, b.add, b.del))]; } else c.changes.unshift({ path: b.what, add: b.add, del: b.del, fresh: b.fresh, lines: b.lines || madeUpLines(b.what, b.add, b.del), reply: c.replies }); } }),
  do: { in: (c, b) => b.fn(c), go: () => true },
  say: { in: (c, b, r) => { r.part = put(c, { k: 'say', id: uid('s'), text: '', full: b.text }); c.why = 'Writing'; }, go: (c, b, r) => { const n = Math.floor(r.t * 74); if (n !== r.part.text.length) { r.part.text = b.text.slice(0, n); touch(c); } return n >= b.text.length; }, out: (c, b, r) => { r.part.text = b.text; r.part = null; c.last = b.text; } },
  plan: { in: (c, b) => { c.steps = b.steps.map((name, i) => [name, i ? 'next' : 'now']); chapter(c, b.steps[0]); touch(c); }, go: () => true },
  tick: { in: (c) => { const i = (c.steps || []).findIndex((s) => s[1] === 'now'); if (i >= 0) { c.steps[i][1] = 'done'; if (c.steps[i + 1]) c.steps[i + 1][1] = 'now'; chapter(c, c.steps[i + 1]?.[0]); } touch(c); }, go: () => true },
  agents: { ...tool(), in: (c, b, r) => { ACTS.read.in(c, { ...b, what: many(b.list.length, 'agent') }, r); r.call.t = 'agents'; c.why = 'Starting agents'; const list = b.list.map((h) => ({ t: 0, ...h, id: uid('h'), reply: replyOf(c).id, at: S.clock })); c.helpers.push(...list); c.crew.unshift(...[...list].reverse()); } },
  show: { in: (c, b, r) => { r.part = put(c, { k: 'show', id: uid('v'), show: b.id, part: 0 }); r.call = { t: 'show', id: uid('k'), what: SHOWN[b.id].name, part: 0, from: c.since, took: 0, state: 'run' }; c.why = `Drawing ${SHOWN[b.id].name}`; }, go: (c, b, r) => { r.part.part = r.call.part = Math.min(1, r.t / b.secs); touch(c); return r.t >= b.secs; }, out: (c, b, r) => { r.part.part = 1; r.last = null; r.call = null; } },
  flow: { in: (c, b, r) => { r.call = { t: 'flow', id: uid('k'), what: '', part: 0, from: c.since, took: 0, state: 'run' }; c.why = 'Starting a workflow'; }, go: (c, b, r) => r.t >= b.secs, out: (c, b, r) => { r.call = null; const f = FLOWS.find((x) => x.id === b.flow); if (!f) return; const run = runFlow(f, b.words, c); put(c, { k: 'flow', id: uid('g'), flow: f.id, run: run.id }); note('workflow', c, `started “${f.name}”`); } },
  join: { in: (c, b, r) => { c.why = 'Waiting for its agents'; }, go: (c) => c.helpers.every((h) => h.t >= h.secs) },
  back: { in: (c, b) => { c.back.push({ id: uid('b'), name: b.what, t: 0 }); touch(c); }, go: () => true },
  ask: { in: (c, b, r) => { r.still = true; c.state = 'needs'; c.why = b.list[0].ask; c.ask = put(c, { k: 'ask', id: uid('q'), list: b.list, at: 0, picks: b.list.map(() => []), own: b.list.map(() => ''), done: null }); note('message-circle-question-mark', c, 'asks you'); alertOf(c, c.title, b.list[0].ask, true); }, go: () => false },
  approve: { in: (c, b, r) => { r.still = true; c.state = 'needs'; c.why = 'A plan to approve'; c.ask = put(c, { k: 'approve', id: uid('q'), title: b.title, steps: b.steps, done: null }); note('list-checks', c, 'has a plan to approve'); alertOf(c, c.title, 'A plan to approve', true); }, go: () => false },
  mail: { in: (c, b, r) => { const to = chatOf(b.to); c.why = `Writing to ${to ? to.title : 'another chat'}`; r.call = { t: 'mail', id: uid('k'), what: to?.title || '', part: 0, from: c.since, took: 0, state: 'run' }; }, go: (c, b, r) => r.t >= b.secs, out: (c, b, r) => { r.call = null; put(c, { k: 'mail', id: uid('l'), way: 'out', with: b.to, text: b.text, at: hm() }); carry(c.id, b.to, b.text, b.then); } },
  make: { in: (c, b, r) => { r.part = put(c, { k: 'made', id: uid('d'), ids: b.ids, lines: 0 }); const it = RESULTS[b.ids[0]]; c.why = `Making ${b.ids.length > 1 ? many(b.ids.length, it.kind) : it.name}`; r.call = { t: 'make', id: uid('k'), what: b.ids.length > 1 ? many(b.ids.length, it.kind) : it.name, part: 0, from: c.since, took: 0, state: 'run' }; }, go: (c, b, r) => { const n = Math.round(Math.min(1, r.t / b.secs) * b.lines); if (n !== r.part.lines) { r.part.lines = n; r.call.part = r.t / b.secs; touch(c); } return r.t >= b.secs; }, out: (c, b, r) => { r.part.lines = -1; r.call = null; for (const id of b.ids) { RESULTS[id].when = hm(); c.made = [id, ...c.made.filter((x) => x !== id)]; } opensBy(c, b.ids[0]); } },
  pr: { in: (c, b, r) => { r.call = { t: 'pr', id: uid('k'), what: '', part: 0, from: c.since, took: 0, state: 'run' }; c.why = 'Opening a pull request'; }, go: (c, b, r) => r.t >= b.secs, out: (c, b, r) => { r.call = null; const p = PRS[b.id]; Object.assign(p, { open: true, when: hm() }); c.prs = [b.id, ...c.prs.filter((x) => x !== b.id)]; c.branch = p.branch; put(c, { k: 'pr', id: uid('p'), pr: b.id }); } },
  start: { in: (c, b, r) => { c.why = 'Starting a chat'; }, go: (c, b, r) => r.t >= b.secs, out: (c, b) => { const { beats, asked, ...o } = b.chat; const x = newChat({ under: c.id, by: c.id, p: c.p, born: S.clock, ...o }); if (chatOf(x.id)) x.id = uid('x'); CHATS.splice(CHATS.indexOf(c) + 1, 0, x); x.log.push({ k: 'mail', id: uid('l'), way: 'in', with: c.id, text: asked, at: hm() }); begin(x, beats); put(c, { k: 'chat', id: uid('c'), with: x.id }); note('message-circle', c, `started “${x.title}”`); } },
  hold: { in: (c, b, r) => { c.state = 'wait'; c.why = b.why; c.left = 1; r.hold = put(c, { k: 'hold', id: uid('o'), why: b.why, what: b.what, by: b.by }); }, go: (c, b, r) => { c.left = 1 - Math.min(1, r.t / b.secs); return r.t >= b.secs; }, out: (c, b, r) => { r.hold.done = true; r.hold = null; c.state = 'work'; touch(c); } },
  limit: { in: (c, b, r) => { const a = ACCOUNTS[c.a], l = b.of ? limitsOf(a).find((x) => x.id === b.of) : tightest(a, c.m) || { name: 'Weekly', reset: 'Thu 14:00' }; if (l.id) a.used[l.id] = 100; r.still = true; c.state = 'wait'; c.limited = true; c.why = `${l.name} limit, back ${l.reset}`; c.left = 0.72; c.ask = put(c, { k: 'limit', id: uid('q'), name: l.name, a: c.a, back: l.reset, done: null }); note('hourglass', c, `reached the ${l.name.replace(/^W/, 'w')} limit of ${a.name}`); alertOf(c, c.title, c.why); }, go: () => false },
  compact: { in: (c, b, r) => { r.part = put(c, { k: 'compact', id: uid('f'), from: b.from || c.ctx, to: b.to, part: 0 }); r.call = { t: 'compact', id: uid('k'), what: '', part: 0, from: c.since, took: 0, state: 'run' }; c.why = 'Compacting'; }, go: (c, b, r) => { r.part.part = r.call.part = Math.min(1, r.t / b.secs); touch(c); return r.t >= b.secs; }, out: (c, b, r) => { r.part.part = 1; c.ctx = b.to; r.call = null; } },
  fail: { in: (c, b, r) => { r.still = true; c.state = 'needs'; c.bad = true; c.why = b.text; c.ask = put(c, { k: 'fail', id: uid('q'), text: b.text, done: null }); note('circle-alert', c, 'failed'); alertOf(c, `Failed: ${c.title}`, b.text, true); }, go: () => false },
};
function next(c) {
  const r = c.run; if (r.b) ACTS[r.b.b].out?.(c, r.b, r);
  if (r.steer) { const text = r.steer; r.steer = null; put(c, mine(text, { steer: true })); r.beats.unshift(...improvise(c, text, true)); }
  if (r.read) { const { from, text, then, seen } = r.read; r.read = null; c.mailed = false; if (!seen) put(c, { k: 'mail', id: uid('l'), way: 'in', with: from, text, at: hm() }); if (then) r.beats.unshift(...then); }
  r.b = r.beats.shift(); r.t = 0; if (!r.b) return finish(c);
  if (c.state !== 'work') c.state = 'work';
  ACTS[r.b.b].in?.(c, r.b, r);
}
const RATE = { opus: 0.011, fable: 0.021, sonnet: 0.005, haiku: 0.0012, astra: 0.012, sol: 0.004, luna: 0.002, terra: 0.002, neon: 0.003, carbon: 0.001, hydrogen: 0.001 };
function finish(c, how = 'ok') {
  beforeEnd(c);
  const r = c.run, reply = replyOf(c); chapter(c); reply.end = { took: c.since, files: r.files.size, add: r.add, del: r.del, cost: r.cost, how, week: Math.max(0.1, r.cost * 0.9), n: c.replies, steps: c.steps };
  for (const p of reply.parts) if (p.k === 'work') for (const k of p.calls) if (k.state === 'run') k.state = 'cut';
  for (const h of c.helpers) if (h.t < h.secs) h.cut = true;
  c.run = null; c.replies++; c.cost += r.cost; c.helpers = []; c.bad = false; c.ask = null; c.limited = false; if (!c.watch) c.back = [];
  c.state = how !== 'ok' || watched(c) || (c.under && !c.mine) ? '' : 'done'; c.why = how === 'ok' ? 'Finished' : 'Stopped'; c.ended = S.clock;
  if (c.watch) { c.state = 'wait'; c.why = c.watch; c.left = undefined; }
  if (how === 'ok') { note('circle-check', c, 'has finished'); if (c.mine) alertOf(c, c.title, c.last || 'Its answer is ready.'); }
  c.ends = true; touch(c); if (c.once) { c.in = 'history'; c.done = true; }
  if (c.queue.length && how === 'ok') { const q = c.queue.shift(); send(c, q.text, { images: q.images }); }
}
/** Goes on after an answer, an approval, another account or a second try. */
function goOn(c, beats = []) {
  const r = c.run; if (!r) return; Object.assign(c, { state: 'work', bad: false, ask: null, limited: false, left: undefined, mine: true, why: 'Goes on' });
  r.still = false; r.beats.unshift(...beats); r.b = null; next(c); draw();
}
function step(c, dt) {
  const r = c.run; if (!r) return;
  c.since += dt; r.t += dt;
  for (const h of c.helpers) if (h.t < h.secs) { h.t += dt; if (h.t >= h.secs) { h.ended = S.clock; touch(c); } }
  for (const b of c.back) b.t += dt;
  const family = r.still || r.b?.b === 'hold' ? 'hold' : r.b ? KIND[r.b.b]?.[4] || 'model' : 'rest'; spend(replyOf(c), family, c.since - dt, c.since);
  if (r.still) { c.spent.hold += dt; return; }
  r.cost += dt * (RATE[c.m] || 0.004) * (c.fast ? 2 : 1); c.ctx = Math.min(367, c.ctx + dt * 0.22); c.spent[family] += dt;
  if (!r.b || ACTS[r.b.b].go(c, r.b, r, dt)) next(c);
}

// ---------- what a person does ----------
function send(c, text, more = {}) {
  if (c.run) { c.queue.push({ id: uid('u'), text, images: more.images }); draw(); return; }
  if (c.ask) c.ask = null;
  c.aside = null; c.mine = true; c.away = false; c.jump = 'mine'; c.log.push(mine(text, { images: more.images, plan: S.opts.plan })); if (c.in !== 'chats') c.in = 'chats';
  const cmd = /^\/(\w+)/.exec(text)?.[1];
  begin(c, cmd === 'compact' ? [B.compact(c.ctx)] : c.flowEdit ? flowTalk(c, text) : improvise(c, text)); draw();
}
function steer(c, text) { if (!c.run) return send(c, text); c.turned = 0; if (c.run.still) return goOn(c, [{ b: 'say', text: '' }, ...improvise(c, text, true)]); c.run.steer = text; if (/think|say|read|find|edit|run|test|build|web/.test(c.run.b?.b)) next(c); draw(); }
function stop(c) { if (!c.run) return; c.queue.length && tell('What waited stands in the message box again.'); if (c.queue.length) { c.typed = [c.queue.map((q) => q.text).join('\n'), c.typed].filter(Boolean).join('\n'); c.queue = []; } finish(c, 'stopped'); draw(); }
/** Sends an answer of a question card back: one list of choices for each question. */
function answer(c, answers) {
  const p = c.ask; if (!p) return; p.done = answers; touch(c); const b = c.run.b; note('check', c, 'goes on with your answer');
  goOn(c, typeof b.then === 'function' ? b.then(answers) : b.then || [B.say(`Good, **${answers[0]}**.`), B.think('That settles it.', 3), B.edit(FILES[c.p][0], 12, 3)]);
}
function approve(c, ok, words) {
  const p = c.ask; if (!p) return; p.done = ok ? 'ok' : 'back'; touch(c); const b = c.run.b;
  if (!ok) { put(c, mine(words, { steer: true })); return goOn(c, [B.think('The plan changes.', 4), B.say('Then this way:'), B.approve(b.title, [...b.steps.slice(0, -1), words.length > 60 ? words.slice(0, 57) + '…' : words, b.steps.at(-1)], b.then)]); }
  note('check', c, 'works on its plan'); goOn(c, b.then || [B.plan(b.steps), ...b.steps.flatMap((s, i) => [B.edit(FILES[c.p][i % FILES[c.p].length], 14 + i * 9, 3 + i), B.tick()]), B.test('npm test', 48, 9), B.say('Done as planned.')]);
}
const retry = (c) => { const b = c.run.b; c.ask.done = 'again'; touch(c); goOn(c, typeof b.then === 'function' ? b.then() : b.then || [B.run('ssh deploy@harbour true', 4, ['Welcome to harbour']), B.say('This time it let me in.')]); };
function switchAccount(c, id, quiet) {
  const from = c.a; if (from === id) return; c.a = id; if (MODELS[c.m].agent !== ACCOUNTS[id].agent) { useModel(c, modelsOf(ACCOUNTS[id].agent)[0]); }
  if (c.limited && c.ask) { c.ask.done = id; put(c, { k: 'switch', id: uid('z'), a: id }); goOn(c, c.run.b.then || []); if (!quiet) tell(`Goes on with ${ACCOUNTS[id].name}.`); }
  else if (c.log.length && !quiet) tell(`${c.run ? 'The next message goes' : 'Goes'} to ${ACCOUNTS[id].name}.`);
  draw();
}

// ---------- one chat writes to another ----------
function carry(from, to, text, then) {
  const c = chatOf(to), f = chatOf(from); if (!c) return;
  if (muted) return deliver(from, c, text, then);
  S.wires.push({ id: uid('y'), from, to, t: 0, text, then }); note('mail', f, `wrote to “${c.title}”`); stir = 2;
}
function deliver(from, c, text, then) {
  c.mailed = true;
  // Read between two of its steps; one that waits for you shows it at once and takes it up with your answer.
  if (c.run) { c.run.read = { from, text, then, seen: c.run.still }; if (c.run.still) put(c, { k: 'mail', id: uid('l'), way: 'in', with: from, text, at: hm() }); }
  else { c.in = 'chats'; c.log.push({ k: 'mail', id: uid('l'), way: 'in', with: from, text, at: hm() }); c.mailed = false; begin(c, then || [B.think('Another chat writes.', 3), B.say('Read it. Nothing to change here.')]); }
  stir = 2;
}

// ---------- made up from what was typed ----------
const SMALL = new Set('the and for with that this from have what when where which would could should there their about into your please make does dont don’t can you how why are was not all more show only also then them they its it’s has had will just one use tell give let now'.split(' '));
const seedOf = (text) => [...text].reduce((n, ch) => (n * 31 + ch.charCodeAt(0)) % 100003, 7);
const SNIP = { svelte: ['<script lang="ts">', "  import { turns } from './tide';", '  let { station, day } = $props();', '</script>', '<svg viewBox="0 0 720 220" role="img">'], ts: ['export type Turn = { at: number; height: number };', 'export const turns = (s: Station, day: Day) =>', '  s.turns.filter((turn) => isOn(turn.at, day));', '', 'export const highest = (list: Turn[]) =>'], rs: ['pub fn read(path: &Path) -> Result<Vec<Reading>> {', '    let text = fs::read_to_string(path)?;', '    text.lines().map(Reading::parse).collect()', '}', '#[test]'], sh: ['#!/bin/sh', 'set -eu', 'rsync -a site/ "$HOST:/srv/site/"', 'ssh "$HOST" systemctl reload nginx'], md: ['# Notes', '', 'High water comes about 50 minutes later each day.'], csv: ['buoy,time,wind,wave', 'B1,2026-12-24T08:00,6.2,0.9', 'B2,2026-12-24T08:00,5.8,1.1'], conf: ['server {', '  listen 443 ssl;', '  root /srv/site;', '}'], svg: ['<svg viewBox="0 0 512 512">', '  <circle cx="256" cy="250" r="96" />', '</svg>'], html: ['<main>', '  <h1>Harbours</h1>', '</main>'], toml: ['[package]', 'name = "lantern"', 'edition = "2024"'] };
const snipOf = (what) => SNIP[String(what).split('.').pop()] || SNIP.ts;
const madeUpLines = (what, add, del) => { const s = snipOf(what), at = seedOf(what) % Math.max(1, s.length - 2); return [' ' + (s[at] || ''), ...Array.from({ length: Math.min(2, del) }, (_, i) => '-' + (s[(at + 1 + i) % s.length] || '  // was here')), ...Array.from({ length: Math.min(4, add) }, (_, i) => '+' + (s[(at + 2 + i) % s.length] || '  // is here now')), ' ' + (s.at(-1) || '')]; };
/** A plausible reply to anything: it looks for the words, reads, changes what a wish would change, tests and tells. */
function improvise(c, text, short) {
  const words = text.toLowerCase().match(/[\p{L}\d][\p{L}\d-]{3,}/gu)?.filter((w) => !SMALL.has(w)) || [], word = words.sort((a, b) => b.length - a.length)[0] || c.title.split(' ').at(-1).toLowerCase(), n = seedOf(text), files = FILES[c.p] || FILES[''], f = pickFrom(files, n), g = pickFrom(files, n + 1);
  const asks = /\?\s*$/.test(text) || /^(why|what|how|which|who|when|where|is|are|does|do|can|could)\b/i.test(text.trim());
  if (c.p === '') return [B.think(`They ask about ${word}.`, 4), B.web(word, [['A page about ' + word, 'wiki.example'], ['Notes on ' + word, 'notes.example']], 5), B.say(`I looked up **${word}** and read two pages about it. The answer would stand here; this window only plays how one arrives.`)];
  if (asks) return [B.think(`Where is ${word} settled?`, 4), B.find(word, 3 + (n % 6)), B.read(f), ...(short ? [] : [B.read(g)]), B.say(`It is settled in \`${f}\`, and \`${g}\` only reads it. A real agent would explain it here; this window only plays how the answer arrives.`)];
  const add = 6 + (n % 30), del = n % 9;
  return [B.think(`First see where ${word} stands today.`, 4), B.say(short ? 'Yes, I’ll take that in.' : `I’ll look at where **${word}** stands first.`), B.find(word, 2 + (n % 7)), B.read(f), B.edit(f, add, del), ...(short ? [] : [B.edit(g, 3 + (n % 8), 1), B.test(/rs$/.test(f) ? 'cargo test' : 'npm test', 48, 9)]), B.say(`Changed in ${short ? `\`${f}\`` : `two files, and all 48 tests pass`}. No agent has read your message; this is how it would go.`)];
}

// ---------- the clock, and what comes by itself ----------
const flight = 2.3; // How long a message travels along the wire.
/** What else goes on with the clock: jobs of screens, servers of a project. */
const ALSO = [];
function beatOf(dt) {
  S.clock += dt; for (const f of ALSO) f(dt);
  for (const c of [...CHATS]) if (c.run) step(c, dt); else if (c.back.length) for (const b of c.back) b.t += dt;
  for (const w of S.wires) { w.t += dt; if (w.t >= flight && !w.there) { w.there = true; const c = chatOf(w.to); if (c) { c.mailed = true; stir = 2; } } if (w.t >= flight + 1.4) { w.gone = true; const c = chatOf(w.to); if (c) deliver(w.from, c, w.text, w.then); } }
  for (const c of CHATS) if (c.runs) { const on = c.runs.some((id) => chatOf(id)?.run); if (on) c.state = 'work'; else if (c.state === 'work') { c.state = watched(c) ? '' : 'done'; stir = 2; } c.why = on ? 'Compares models' : 'Finished'; }
  if (S.wires.some((w) => w.gone)) S.wires = S.wires.filter((w) => !w.gone);
  for (const p of Object.values(PRS)) if (p.open && p.state === 'open') { const k = p.checks.find((x) => x[1] === 'run' || x[1] === 'wait'); if (k) { k[1] = 'run'; k[3] = (k[3] || 0) + dt; if (k[3] >= k[2]) { k[1] = p.breaks === k[0] ? 'bad' : 'ok'; stir = 2; const c = chatOf(p.chat); if (c && !p.checks.some((x) => x[1] === 'run' || x[1] === 'wait')) note(p.checks.some((x) => x[1] === 'bad') ? 'circle-alert' : 'git-pull-request', c, p.checks.some((x) => x[1] === 'bad') ? `#${p.id}: a check failed` : `#${p.id}: every check passed`); } } }
  if (S.alerts.length && S.clock - S.alerts[0].at > 7) { S.alerts = S.alerts.slice(1); stir = 2; }
  // Readings go up while replies run.
  for (const c of chats()) if (c.state === 'work') { const u = ACCOUNTS[c.a].used; for (const k of ['week', 'fable', 'h5', 'month']) if (u[k] !== undefined && u[k] < 99 && (k !== 'fable' || c.m === 'fable')) u[k] += dt * 0.004; }
  for (const f of FLOWS) for (const r of f.runs) if (r.state === 'work') flowBeat(f, r, dt);
  direct(dt);
}
/** Keeps a few chats at work, so that the window lives while nobody touches it. */
const STORY = []; let wait = 14, at = 0;
function direct(dt) {
  if ((wait -= dt) > 0) return; const busy = CHATS.filter((c) => c.run && !c.run.still).length; wait = busy < 3 ? 4 : 9;
  if (S.power) { if (!chats().some((c) => c.run && !c.run.still) && !S.dialogs.some((d) => d.kind === 'countdown')) dialog('countdown', { left: 60 }); return; }
  if (busy > 4) return;
  for (let i = 0; i < STORY.length; i++) { const s = STORY[(at + i) % STORY.length]; if (s()) { at = (at + i + 1) % STORY.length; wait = busy < 2 ? 5 : 16; return; } }
}
let lastDrawn = 0;
setInterval(() => {
  if (!mount || !S.visible || document.hidden) return;
  if (S.pace) for (let i = 0; i < S.pace; i++) { beatOf(0.1); beatSample(0.1); }
  const open = S.page === 'chat' && chatOf()?.run, now = performance.now();
  // What is being written is drawn at once, everything else once a second.
  if (stir || (open && !open.still && now - lastDrawn > 240) || S.wires.length || now - lastDrawn > 950) { stir = Math.max(0, stir - 1); lastDrawn = now; draw(); }
}, 100);

// ---------- what the window asks of a chat ----------
/** What a chat does right now, for its row, for Now and for the picture beside the step. */
function doing(c) {
  const r = c.run, k = r?.call; if (!r) return { kind: '', icon: 'message-circle', verb: c.why || '', what: '' };
  if (r.still || c.state === 'wait') return { kind: '', icon: 'hourglass', verb: c.why, what: '' };
  if (!k) return { kind: r.b?.b === 'say' ? 'say' : r.b?.b || 'think', icon: r.b?.b === 'say' ? 'pencil' : KIND[r.b?.b]?.[0] || 'brain', verb: r.b?.b === 'say' ? 'Writing' : c.why, what: '' };
  const [icon, now] = KIND[k.t]; return { kind: k.t, icon, verb: now, what: shortOf(k.what), part: k.part, call: k };
}
const lastLine = (c) => c.last || replyOf(c)?.parts.findLast?.((p) => p.k === 'say')?.full || '';
const stepAt = (c) => { const s = c.steps; if (!s) return null; const i = s.findIndex((x) => x[1] === 'now'); return [i < 0 ? s.length : i + 1, s.length, s[i]?.[0] || '']; };
/** A page that was just made opens beside its own chat, also once the reader closed the panel, unless they look at something there or turned that off. */
function opensBy(c, id) { if (muted || !cfg.do.pages || RESULTS[id].kind !== 'page') return; const p = panelOf(c); if (p.open && p.at && !p.at.itself) return; Object.assign(p, { open: true, tab: 'results', at: { kind: 'result', id, itself: true } }); }
/** What stands beside a chat, and beside its sub-agents: each chat keeps its own, or all share one. */
const panelOf = (c = chatOf(S.chat)) => (S.panels[cfg.do.panel === 'each' ? c.id : 'all'] ||= { open: cfg.panel.open, tab: cfg.tabs[0] || 'work', at: null });
