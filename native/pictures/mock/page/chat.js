// A chat: its messages, what runs right now, what it asks, and the message box.

// ---------- a look inside a step ----------
const Tests = ({ k }) => { const n = Math.min(k.n, 64), done = Math.round(k.part * n), bad = k.bad ? Math.min(k.bad, 3) : 0; return html`<div class="look-tests">${Array.from({ length: n }, (_, i) => html`<i class=${i < done ? (bad && i % Math.floor(n / bad) === 5 ? 'bad' : 'ok') : i === done && k.state === 'run' ? 'now' : ''} />`)}</div>`; };
/** What a step looks at, writes or gets back. While it runs the lines come one by one, in a frame that keeps its height. */
function LookIn({ k, whole }) {
  const some = (list) => list.slice(0, whole ? list.length : Math.max(1, Math.ceil(k.part * list.length))), f = (s) => html`<span>${s}</span>`;
  if (k.t === 'think') return html`<p class="look-think">${whole ? k.text : k.text.slice(0, Math.ceil(k.part * 1.25 * k.text.length))}</p>`;
  if (k.t === 'edit') return html`<pre class="diff">${some(k.lines || []).map((l) => html`<span class=${l[0] === '+' ? 'add' : l[0] === '-' ? 'del' : ''}>${l || ' '}</span>`)}</pre>`;
  if (k.t === 'read') return html`<pre class="look-code">${snipOf(k.what).slice(0, 4).map((l, i) => html`<span><i>${i + 1}</i>${l || ' '}</span>`)}</pre>`;
  if (k.t === 'find') return html`<pre class="look-code">${some(Array.from({ length: Math.min(4, k.hits) }, (_, i) => i)).map((i) => html`<span><i>${12 + i * 31}</i>${snipOf('x.ts')[(i * 2) % 3]}</span>`)}</pre>`;
  if (k.t === 'test') return html`<${Tests} k=${k} />`;
  if (k.t === 'web') return html`<ul class="look-pages">${some(k.pages || []).map(([name, site]) => html`<li><${Icon} n="globe" s=${13} /><span>${name}</span><small>${site}</small></li>`)}</ul>`;
  if (k.t === 'build') return html`<div class="look-build"><span class="meter" data-tone="plain"><i style=${`width:${k.part * 100}%`} /></span><small>${Math.round(k.part * k.n)} of ${k.n} modules</small></div>`;
  if (k.t === 'run') return html`<pre class="look-out">${(k.out || []).length ? some(k.out).map(f) : f('…')}</pre>`;
  return null;
}
const countOf = (k) => (k.t === 'test' ? `${Math.round(k.part * k.n)} of ${k.n}` : k.t === 'find' ? many(Math.round(k.part * k.hits), 'place') : k.t === 'make' ? '' : '');

// ---------- finished work, in one line ----------
function sumOf(calls) {
  const said = [], n = (t) => new Set(calls.filter((k) => k.t === t).map((k) => k.what)).size, add = (v, text) => v && said.push(text(v));
  add(n('read'), (v) => `read ${many(v, 'file')}`); add(calls.filter((k) => k.t === 'find').length, (v) => (v > 1 ? `searched ${v} times` : 'searched')); add(n('web'), () => 'looked it up'); add(n('edit'), (v) => `edited ${many(v, 'file')}`); add(calls.filter((k) => /run|build/.test(k.t)).length, (v) => `ran ${many(v, 'command')}`);
  const tests = calls.filter((k) => k.t === 'test'); if (tests.length) said.push(tests.at(-1).bad ? `tested, ${tests.at(-1).bad} failed` : 'tested'); if (calls.some((k) => k.t === 'agents')) said.push('started agents'); if (!said.length) said.push('thought');
  const text = said.length > 1 ? said.slice(0, -1).join(', ') + ' and ' + said.at(-1) : said[0]; return text[0].toUpperCase() + text.slice(1);
}
const Call = ({ k, c }) => { const [icon, now, done] = KIND[k.t], open = S.shown[k.id]; return html`<li class=${cx('call', k.state === 'bad' && 'bad')}><button type="button" aria-expanded=${!!open} onClick=${() => flipIn(c, k.id, !open)}><${Icon} n=${icon} s=${14} /><span>${k.state === 'run' ? now : done}</span>${k.what && html`<code>${k.what}</code>`}${k.t === 'edit' && html`<${Nums} add=${k.add} del=${k.del} />`}${k.bad && html`<span class="nums"><b class="del">${typeof k.bad === 'number' ? many(k.bad, 'failure') : 'Failed'}</b></span>`}<time>${time(Math.max(1, k.took))}</time></button>${open && html`<div class="call-in"><${LookIn} k=${k} whole /></div>`}</li>`; };
const reKey = (c) => { for (const r of c.log) if (r.k === 'reply') r.v++; };
const Work = ({ p, c }) => {
  const list = p.calls.filter((k) => k.state !== 'run'), how = cfg.chat.work, open = S.shown[p.id] ?? how === 'all'; if (!list.length || how === 'line') return null;
  return html`<div class="work"><button type="button" class="work-sum" aria-expanded=${open} onClick=${() => flipIn(c, p.id, !open)}><${Icon} n=${KIND[list.find((k) => k.t === 'edit')?.t || list.at(-1).t][0]} s=${15} /><span>${sumOf(list)}</span><${Icon} n="chevron-right" s=${13} c=${cx('turn', open && 'down')} /></button>${open && html`<ul>${list.map((k) => html`<${Call} key=${k.id} k=${k} c=${c} />`)}</ul>`}</div>`;
};

// ---------- what a reply shows ----------
const Mine = ({ m, c, last }) => html`<div class=${cx('mine-row', m.steer && 'steered')}>${m.by && html`<small class="by"><${Icon} n=${m.icon || 'workflow'} s=${13} />${m.icon ? html`<button type="button" class="link">${m.by}</button>` : m.by}</small>`}${m.steer && html`<small class="by"><${Icon} n="ship-wheel" s=${13} />Steered</small>`}<div class=${cx('mine', cfg.chat.mine)}>${m.images?.length > 0 && html`<span class="mine-pics">${m.images.map((i) => html`<${Pic1} i=${i} />`)}</span>`}<p><${Rich} text=${m.text} q=${S.find?.q} /></p></div>${c && !m.steer && html`<span class="mine-acts"><${IB} n="copy" s=${14} t="Copy" click=${() => copyText(m.text)} />${!c.run && html`<${IB} n="undo-2" s=${14} t="Rewind here" click=${() => rewind(c, m)} />`}</span>`}</div>`;
const Pic1 = ({ i }) => (typeof i === 'string' && i.startsWith('data:') ? html`<img src=${i} alt="" />` : html`<${Drawn} id=${i} />`);
const Who = ({ r }) => (cfg.chat.marks === 'none' ? null : html`<div class="who">${cfg.chat.marks === 'print' && html`<${Print} m=${r.m} s=${16} />`}<b>${MODELS[r.m].name}</b><time>${r.at}</time></div>`);
const Mail = ({ p, item }) => { const o = chatOf(p.with); return html`<button type="button" class=${cx('mail', p.way, item && 'as-item')} onClick=${() => o && (o.agent ? openAgent(o.id) : openChat(o.id))}><${Icon} n=${p.way === 'out' ? 'arrow-up-right' : 'mail'} s=${15} /><span><small>${p.way === 'out' ? 'To' : 'From'} <b>${o?.title || 'a chat that is gone'}</b></small><span><${Rich} text=${p.text} /></span></span>${o && html`<${Print} m=${o.m} a=${o.agent ? undefined : o.a} s=${17} />`}</button>`; };
function Made({ p, c }) {
  const list = p.ids.map((id) => ({ id, ...RESULTS[id] })), busy = p.lines >= 0, first = list[0]; if (!first) return null;
  if (busy) return html`<div class="card busy"><i class="light work" /><b>${list.length > 1 ? `${list.length} ${first.kind}s` : first.name}</b><small>${first.kind === 'page' ? `Writing, ${many(p.lines, 'line')}` : 'Drawing'}</small></div>`;
  if (first.kind === 'picture') return html`<div class="pics-row">${list.map((x) => html`<button type="button" key=${x.id} onClick=${() => viewer(x.id, p.ids)}><${Drawn} id=${x.id} /><small>${x.name}</small></button>`)}</div>`;
  if (first.kind === 'model') return html`<div class="card-3d"><${Lantern3D} /></div>`;
  if (first.kind === 'table') return html`<button type="button" class="card-table" onClick=${() => viewer(first.id)}><${Sheet} rows=${first.rows.slice(0, 5)} /><small>${first.name}, ${first.size}</small></button>`;
  return html`<button type="button" class="card" onClick=${() => (first.kind === 'page' ? showTab('results', { kind: 'result', id: first.id }) : viewer(first.id))}><${Icon} n=${first.kind === 'page' ? 'app-window' : 'file-text'} /><b>${first.name}</b><small>${first.kind === 'page' ? 'Page' : 'Document'}</small></button>`;
}
const PrCard = ({ p }) => { const pr = PRS[p.pr], k = checksOf(pr); return html`<button type="button" class="card pr-card" onClick=${() => showTab('results', { kind: 'pr', id: pr.id })}><${PrMark} p=${pr} /><b>${pr.title}</b><small class="pr-no">#${pr.id}</small><${Nums} add=${pr.add} del=${pr.del} /><small>${pr.state === 'merged' ? 'Merged' : pr.state === 'closed' ? 'Closed' : k.bad ? 'A check failed' : k.on ? `${k.ok} of ${k.n} checks` : 'Checks passed'}</small></button>`; };
const Started = ({ p }) => { const c = chatOf(p.with); return c ? html`<button type="button" class="card" onClick=${() => openChat(c.id)}><${Print} m=${c.m} a=${c.a} s=${18} /><b>${c.title}</b><small>${c.run ? doing(c).verb : c.state === 'needs' ? 'Needs you' : 'Finished'}</small>${c.run ? html`<time>${time(c.since)}</time>` : ''}<${Light} c=${c} /></button>` : null; };
const RunCard = ({ p }) => { const f = FLOWS.find((x) => x.id === p.flow), r = f?.runs.find((x) => x.id === p.run); return f && r ? html`<button type="button" class="card" onClick=${() => go('flow', { flow: f.id, run: r.id, node: '' })}><${Icon} n=${f.dynamic ? 'target' : 'workflow'} s=${17} /><b>${f.name}</b><small>${{ work: stepIn(f, r.now)?.name || 'Running', needs: 'Waits for you', held: 'Paused', done: 'Completed', bad: 'Failed' }[r.state]}</small>${runLight[r.state] && html`<${Light} c=${runLight[r.state]} />`}</button>` : null; };
const Hold = ({ p, c }) => { const by = p.by && chatOf(p.by), b = c.run?.b; if (p.done) return html`<p class="aside"><${Icon} n="hourglass" s=${14} />${p.why.replace('Waits', 'Waited')}</p>`; return html`<div class="hold"><${Light} c=${c} /><span><b>${p.why}</b>${p.what && html`<code>${p.what}</code>`}<small>${by ? html`${by.title} builds now` : 'The first in line'}</small></span><button type="button" class="soft" onClick=${() => go('usage', { usage: 'computer' })}>What runs</button><button type="button" class="soft" onClick=${() => { c.run.t = b.secs; draw(); }}>Run it now</button></div>`; };
function Limited({ p, c }) {
  const a = ACCOUNTS[p.a]; if (p.done) return html`<p class="aside"><${Icon} n="gauge" s=${14} /><span>${p.name} limit of <${Dot} a=${p.a} /> ${a.name} reached.${ACCOUNTS[p.done] ? html` Went on with <${Dot} a=${p.done} /> ${ACCOUNTS[p.done].name}.` : p.done === 'later' ? ` Waits until ${p.back}.` : ' Went on.'}</span></p>`;
  return html`<div class="hold is-limit"><${Light} c=${c} /><span><b>${p.name} limit reached</b><small><${Dot} a=${p.a} /> ${a.name}, goes on by itself ${p.back}</small></span><button type="button" class="go" aria-haspopup="menu" onClick=${(e) => menu('accounts', e, { c: c.id, end: true })}>Use another account<${Icon} n="chevron-down" s=${13} /></button>${p.name.startsWith('Fable') && html`<button type="button" class="soft" onClick=${(e) => menu('pick', e, { list: modelsOf('Claude').filter((m) => m !== 'fable').map((m) => [m, MODELS[m].name]), label: 'Model', choose: (m) => { useModel(c, m); p.done = 'model'; goOn(c, c.run.b.then || []); } })}>Another model</button>`}<button type="button" class="soft" onClick=${() => stop(c)}>Stop here</button></div>`;
}
const Compacting = ({ p }) => (p.part >= 1 ? html`<p class="aside"><${Icon} n="fold-vertical" s=${14} />Compacted, ${tokens(p.from)} to ${tokens(p.to)}</p>` : html`<div class="hold compacting"><i class="light work" /><span><b>Compacting</b><small>${tokens(p.from - (p.from - p.to) * p.part)} of ${tokens(p.from)}</small></span><span class="meter" data-tone="plain"><i style=${`width:${100 - (1 - p.to / p.from) * 100 * p.part}%`} /></span></div>`);
const Failed = ({ p, c, small }) => (p.done ? html`<p class="aside"><${Icon} n="circle-alert" s=${14} />${p.text}</p>` : html`<div class="ask bad"><p>${p.text}</p><div class="acts"><button type="button" class="go" onClick=${() => retry(c)}>Try again</button><button type="button" class="soft" onClick=${() => (small ? openChat(c.id, { focus: true }) : focusBox())}>${small ? 'Open' : 'Answer'}</button></div></div>`);
const focusBox = () => { S.focus = 'message'; draw(); };
const planBack = (c, small) => { if (small) openChat(c.id, { focus: true }); S.opts.back = c.id; focusBox(); };
const Approve = ({ p, c, small }) => (p.done === 'ok' || p.done === 'back' ? html`<p class="aside"><${Icon} n="list-checks" s=${14} />${p.done === 'ok' ? 'Plan approved' : 'Plan sent back'}: ${p.title.toLowerCase()}</p>` : html`<div class="ask"><b>${p.title}</b><ol>${p.steps.map((s) => html`<li>${s}</li>`)}</ol><div class="acts"><button type="button" class="go" onClick=${() => approve(c, true)}>Approve</button><button type="button" class="soft" onClick=${() => planBack(c, small)}>Change it</button></div></div>`);
/** Whether every question has a choice or words of one's own, and what is sent then. */
const saidOf = (p, i) => p.picks[i].join(', ') || p.own[i].trim();
const answered = (p) => p.list.every((_, i) => saidOf(p, i));
const sendAnswers = (c) => { const p = c.ask; if (p?.k === 'ask' && answered(p)) answer(c, p.list.map((_, i) => saidOf(p, i))); };
/** Goes on to the first question without an answer: the digits choose there. */
const nextAsked = (p) => { const free = p.list.findIndex((_, i) => !saidOf(p, i)); if (free >= 0) p.at = free; };
const pickIn = (p, i, o) => { const q = p.list[i], had = p.picks[i]; p.at = i; p.picks[i] = q.several ? (had.includes(o) ? had.filter((x) => x !== o) : [...had, o]) : had.includes(o) ? [] : [o]; p.own[i] = ''; if (!q.several) nextAsked(p); };
/** A question. What one presses is only marked: any of it can be changed until Send, and nothing in the card moves. */
function Question({ p, c, small }) {
  if (p.done) return html`<div class="answered">${p.list.map((q, i) => html`<p><small>${q.ask}</small><b>${p.done[i] || 'Skipped'}</b></p>`)}</div>`;
  const at = p.at, ready = answered(p), changed = () => { touch(c); draw(); };
  // The cursor stands in the message box after a press, so that Enter sends and does not press the same choice again.
  const choose = (i, o) => { pickIn(p, i, o); if (!small && typing()) S.focus = 'message'; if (own.do.answers === 'once' && !p.list[i].several && answered(p)) return sendAnswers(c); changed(); };
  return html`<div class=${cx('ask', p.list.some((q) => q.pics) && 'with-pics', p.list.length > 1 && 'several')} data-ask>${p.list.map((q, i) => html`<div class="asked" key=${i} data-now=${i === at ? '' : undefined}><p>${q.ask}</p>
      <div class=${q.pics && !small ? 'opts-pics' : 'opts'} role=${q.several ? 'group' : 'radiogroup'} aria-label=${q.ask}>${q.options.map(([o, why], n) => { const on = p.picks[i].includes(o); return html`<button type="button" key=${o} role=${q.several ? 'checkbox' : 'radio'} aria-checked=${on} class=${on ? 'on' : ''} onClick=${() => choose(i, o)}>${q.pics && !small && html`<${Drawn} id=${q.pics[n]} />`}<i class=${cx('tick', q.several && 'box')} /><span>${o}${why && !small && html`<small>${why}</small>`}</span>${!small && own.do.digits && html`<kbd class=${i === at ? '' : 'off_'}>${n + 1}</kbd>`}</button>`; })}</div>
      ${!small && html`<input class="field own" placeholder="Or in your own words" aria-label=${`Your own answer to: ${q.ask}`} value=${p.own[i]} onFocus=${() => { p.at = i; }} onInput=${(e) => { p.own[i] = e.currentTarget.value; p.picks[i] = []; changed(); }} onKeyDown=${(e) => { if (e.key === 'Enter') { e.preventDefault(); sendAnswers(c); } }} />`}</div>`)}
    <div class="acts">${!small && html`<button type="button" class="quiet" onClick=${() => { p.picks = p.list.map((_, i) => (saidOf(p, i) ? p.picks[i] : ['up to you'])); sendAnswers(c); }}>${p.picks.some((x) => x.length) && !ready ? 'Decide the rest yourself' : 'Decide yourself'}</button>`}<span class="sends">${p.list.length > 1 && !ready && html`<small>${p.list.filter((_, i) => saidOf(p, i)).length} of ${p.list.length} answered</small>`}<button type="button" class="go" disabled=${!ready} onClick=${() => sendAnswers(c)}>Send</button></span></div></div>`;
}
const PARTS_OF = {
  say: ({ p }) => html`<p class="prose" data-en=${p.id}><${Rich} text=${p.text} q=${S.find?.q} /></p>`, work: Work, made: Made, pr: PrCard, ask: Question, approve: Approve, mail: Mail, chat: Started, flow: RunCard, show: ({ p, c }) => html`<${Visual} p=${p} c=${c} />`, hold: Hold, limit: Limited, compact: Compacting, fail: Failed, me: ({ p }) => html`<${Mine} m=${p} />`, switch: () => null,
};
/** What a finished reply took, in one quiet line. */
const After = ({ r, c }) => { const e = r.end, open = (fn) => () => fn(); return html`<div class="after">${e.how === 'stopped' && html`<span class="stopped">Stopped</span>`}<button type="button" title="Time and cost" onClick=${open(() => showTab('work', { kind: 'time' }))}>${time(e.took)}<span>${dollars(e.cost)}</span></button>${e.files > 0 && html`<button type="button" title="Its changes" onClick=${open(() => { S.scope = 'reply'; S.scopeOf = e.n; showTab('changes'); })}>${many(e.files, 'file')} <b class="add">+${e.add}</b>${e.del > 0 && html` <b class="del">−${e.del}</b>`}</button>`}${e.steps && html`<button type="button" title="Its plan" onClick=${open(() => showTab('work'))}>Plan ${e.steps.filter((s) => s[1] === 'done').length}/${e.steps.length}</button>`}<span class="hovered">${html`<${IB} n="copy" s=${14} t="Copy" click=${() => copyText(r.parts.filter((p) => p.k === 'say').map((p) => p.full).join('\n\n'))} /><${IB} n="git-fork" s=${14} t="Fork from here" click=${() => fork(c)} />`}${e.files > 0 && html`<${IB} n="undo-2" s=${14} t="Undo edits" click=${() => dialog('undo', { c: c.id, n: e.n })} />`}</span></div>`; };
/** A finished reply in two: the work that folds, and what stays in sight, which is what it said at the end with the
    visuals among it, and below that a card for all it made. The chats it started are part of its work. A message that
    steered it begins another stretch. */
const splits = new WeakMap(), CARDS_ = /^(made|pr|flow)$/;
function toldOf(r) {
  if (r.end && splits.has(r)) return splits.get(r); const segs = [{ me: null, all: [] }]; for (const p of r.parts) if (p.k === 'me') segs.push({ me: p, all: [] }); else segs.at(-1).all.push(p);
  segs.forEach((s, i) => {
    const at = s.all.findLastIndex((p) => /^(work|mail|hold|limit|compact|approve|ask)$/.test(p.k)), said = (p) => p.k === 'say' && p.full, cards = s.all.filter((p) => CARDS_.test(p.k)), last = i === segs.length - 1;
    let tail = last ? s.all.slice(at + 1).filter((p) => said(p) || p.k === 'show') : []; if (last && !tail.some(said)) tail = [s.all.findLast(said), ...tail].filter(Boolean); if (r.end) tail.push(...s.all.filter((p) => p.k === 'fail' && !p.done));
    s.outs = [...tail, ...cards]; s.past = s.all.filter((p) => !s.outs.includes(p) && p.k !== 'switch' && (p.k !== 'say' || p.full)); if (!s.past.some((p) => /^(work|mail)$/.test(p.k))) { s.outs = s.all.filter((p) => !/^(chapter|switch|chat)$/.test(p.k) && (p.k !== 'say' || p.full)); s.past = []; } s.answer = s.outs.find(said)?.id;
  });
  if (r.end) splits.set(r, segs); return segs;
}
/** Whether a word one looks for stands in what is folded. */
const foldedHas = (past, q) => q && past.some((p) => [p.full, p.title, ...(p.calls || []).flatMap((k) => [k.text, k.what])].some((x) => x && String(x).toLowerCase().includes(q.toLowerCase())));
const stepsList = (r, c) => itemsOf(r, 'steps').map((x) => { if (x.k === 'thought') return html`<${Thought} key=${x.id} k=${x.call} />`; if (x.k === 'group') return html`<${Work} key=${x.id} p=${x} c=${c} />`; const View = PARTS_OF[x.k]; return View && html`<${View} key=${x.id} p=${x.p} c=${c} />`; });
function Settled({ c, r, reads }) {
  return toldOf(r).map((s, i) => {
    const id = 'trail' + r.id + (i || ''), open = S.shown[id] ?? (cfg.chat.folds === 'never' || c.unfolded === r.id || foldedHas(s.past, S.find?.q)), flip = () => flipIn(c, id, !open), past = { ...r, parts: s.past };
    // Folded from below, the answer stays where it is read.
    const close = (e) => { const el = e.currentTarget.closest('.chat'); if (el) holdAt(el, c, r, true); flip(); };
    return html`${s.me && html`<${Mine} m=${s.me} />`}${s.past.length > 0 && cfg.chat.work !== 'line' && html`<div class="past"><button type="button" class="past-head" aria-expanded=${open} onClick=${flip}><span class="sg"><${Icon} n="chevron-right" s=${14} c=${cx('turn', open && 'down')} /></span>Work history</button>${open && html`${reads ? html`<${Trail} c=${c} r=${past} />` : html`<div class="past-in">${stepsList(past, c)}</div>`}<button type="button" class="past-end" onClick=${close}><span class="sg"><${Icon} n="chevron-up" s=${14} /></span>Collapse<i /></button>`}</div>`}
      ${s.outs.length > 0 && html`<div class="outs">${s.outs.map((p) => html`<div key=${p.id} data-answer=${p.id === s.answer ? '' : undefined}>${reads ? html`<${Entry_} x=${{ k: p.k, id: p.id, p }} r=${r} c=${c} free />` : html`<${PARTS_OF[p.k]} p=${p} c=${c} />`}</div>`)}</div>`}`;
  });
}
const drawn = new Map();
function ReplyOf({ c, r, narrow }) {
  const live_ = !r.end, reads = cfg.chat.work === 'read' && !narrow, key = `${r.v}|${JSON.stringify(cfg.chat)}|${cfg.game}|${S.find?.q || ''}|${narrow || ''}|${c.unfolded === r.id}|${!!c.run}|${r.parts.some((p) => p.k === 'chat' || p.k === 'pr') ? Math.floor(S.clock) : ''}`, had = drawn.get(r.id);
  if (!live_ && had?.key === key) return had.node;
  const tile = cfg.chat.marks === 'tile' && !narrow;
  const node = html`<article class=${cx('reply', tile && 'tiled')} data-reply=${r.id}>${tile && html`<span class="tile"><${Print} m=${r.m} s=${28} /><small>${MODELS[r.m].v}</small></span>`}<div class=${reads ? 'story' : ''}><${Who} r=${r} />${r.end ? html`<${Settled} c=${c} r=${r} reads=${reads} />${c.agent ? html`<${Ended} r=${r} />` : html`<${After} r=${r} c=${c} />`}` : reads ? html`<${Trail} c=${c} r=${r} />` : html`${stepsList(r, c)}${c.run && !c.run.still && c.state === 'work' && html`<${Live} c=${c} narrow=${narrow} />`}`}</div></article>`;
  if (!live_) { if (drawn.size > 300) drawn.clear(); drawn.set(r.id, { key, node }); }
  return node;
}

// ---------- what runs right now ----------
/** Said once, and moving: the step and a look inside it, the plan, and who helps. */
function Live({ c, narrow }) {
  const d = doing(c), k = d.call?.t === 'think' && cfg.chat.thoughts === 'plain' ? null : d.call, was = c.run.last, at = stepAt(c), helps = c.helpers.filter((h) => h.t < h.secs).length, subs = chats().filter((x) => x.under === c.id && x.run).length, how = cfg.chat.live, line = how === 'line' || narrow;
  const more = [helps + subs > 0 && many(helps + subs, 'agent'), c.back.length > 0 && `${c.back.length} in the background`].filter(Boolean).join(', ');
  return html`<section class=${cx('live', line && 'as-line')} data-part="live" aria-label="Working">
    <div class="live-in"><div class="step"><i class="light work" /><span class="verb" key=${d.verb}>${d.verb}</span>${d.what && html`<code>${d.what}</code>`}${k?.t === 'edit' ? html`<${Nums} add=${Math.round(k.add * k.part)} del=${Math.round(k.del * k.part)} />` : k && countOf(k) && html`<span class="nums">${countOf(k)}</span>`}<time>${time(c.since)}</time></div>
      ${!line && (k || at || was) && html`<div class=${cx('look-in', !k && !at && 'past')} key=${k?.id || 'none'}>${k && KIND[k.t] ? html`<${LookIn} k=${k} />` : d.kind === 'join' ? html`<ul class="look-pages">${c.helpers.slice(0, 4).map((h) => html`<li key=${h.id}><${Print} m=${h.m} s=${14} /><span>${h.name}</span><small>${h.t >= h.secs ? 'Done' : helperNow(h)}</small></li>`)}</ul>` : at ? html`<ul class="look-plan">${c.steps.slice(clamp(at[0] - 2, 0, Math.max(0, c.steps.length - 4)), clamp(at[0] - 2, 0, Math.max(0, c.steps.length - 4)) + 4).map(([name, s]) => html`<li class=${s}><i />${name}</li>`)}</ul>` : was ? html`<${LookIn} k=${was} />` : ''}</div>`}
      ${(at || more) && html`<button type="button" class="plan" onClick=${() => showTab('work')}>${at && html`<span class="segs">${c.steps.map(([, s]) => html`<i class=${s} />`)}</span><span>${at[2]}</span>`}<span class="more">${more}</span></button>`}</div></section>`;
}

// ---------- the messages of a chat ----------
function Messages({ c, narrow }) {
  const log = c.log, from = Math.max(0, log.length - (S.shown['all' + c.id] ? 999 : 14));
  return html`${from > 0 && html`<button type="button" class="older" onClick=${(e) => { const el = e.currentTarget.closest('.chat'), x = el?.querySelector('.mine-row, [data-reply]'), y = x && yIn(el, x); c.away = true; S.shown['all' + c.id] = true; drawNow(); if (x) el.scrollTop += yIn(el, x) - y; }}>${many(from, 'earlier message')}</button>`}${c.agent && html`<${Task} c=${c} />`}${log.slice(from).map((x) => (x.k === 'me' ? html`<${Mine} key=${x.id} m=${x} c=${narrow ? null : c} />` : x.k === 'mail' ? html`<${Mail} key=${x.id} p=${x} item />` : html`<${ReplyOf} key=${x.id} c=${c} r=${x} narrow=${narrow} />`))}`;
}
function Finder({ c }) {
  const el = useRef(), f = S.find, hits = () => [...(mount.querySelectorAll('.chat mark') || [])]; useLayoutEffect(() => { if (S.focus === 'find') { S.focus = ''; el.current.focus({ preventScroll: true }); el.current.select(); } });
  useLayoutEffect(() => { const list = hits(); f.n = list.length; list.forEach((m, i) => m.classList.toggle('at', i === f.i % (list.length || 1))); if (f.q && list.length && f.moved !== f.q + f.i) { f.moved = f.q + f.i; c.away = true; const m = list[f.i % list.length], box = mount.querySelector('.chat'), r = m.getBoundingClientRect(), b = box.getBoundingClientRect(); if (r.top < b.top + 60 || r.bottom > b.bottom - 30) box.scrollTop += r.top - b.top - b.height / 2; } const n = mount.querySelector('.finder-n'); if (n) n.textContent = f.q ? (list.length ? `${(f.i % list.length) + 1} of ${list.length}` : 'None') : ''; });
  const by = (d) => () => { f.i = (f.i + d + (f.n || 1)) % (f.n || 1); draw(); };
  return html`<div class="finder"><${Icon} n="search" s=${14} /><input ref=${el} aria-label="Find in chat" placeholder="Find in chat" value=${f.q} onInput=${(e) => set({ find: { q: e.currentTarget.value, i: 0 } })} onKeyDown=${(e) => { if (e.key === 'Enter') { e.preventDefault(); by(e.shiftKey ? -1 : 1)(); } if (e.key === 'Escape') { e.stopPropagation(); set({ find: null }); } }} /><small class="finder-n" /><${IB} n="arrow-up" s=${14} t="Before" click=${by(-1)} /><${IB} n="arrow-down" s=${14} t="Next" click=${by(1)} /><${IB} n="x" s=${14} t="Close" click=${() => set({ find: null })} /></div>`;
}
function Chat() {
  const c = chatOf(), scroller = useRef(), look = [JSON.stringify(cfg.chat), cfg.chatText, cfg.leading, cfg.text, cfg.codeText, cfg.font, cfg.chatFont, cfg.codeFont, cfg.game, cfg.density].join(); if (!c) return html`<${PageHead} name="Chat" /><div class="chat"><div class="empty"><p>This chat is gone.</p></div></div>`;
  // Room below until everything is measured: a line that gives way to another must not pull the chat down for a moment.
  useLayoutEffect(() => { const b = scroller.current?.querySelector('.chat-blank'); if (b) b.style.height = '3000px'; });
  useLayoutEffect(() => { const el = scroller.current; if (!el) return; c.jump = ''; if (c.away && c.top !== undefined) { keepPage(el, c); el.scrollTop = c.top; } else { c.away = false; keepPage(el, c, 'end'); } }, [c.id, S.w]);
  // A panel that opens or is pulled wider, and a new look, make the text run anew: the line one reads stays where it stood.
  useLayoutEffect(() => {
    const el = scroller.current; if (!el) return; const w = el.clientWidth, a = c.anchor, had = a && a.of === c.id && a.el.isConnected, topOf = (x) => (x.getBoundingClientRect().top - el.getBoundingClientRect().top) / zoomOf();
    // The place is kept from before the first change of width, so that a long pull does not add up what is rounded.
    if (had && (a.w !== w || (a.look !== look && c.away))) { rides.delete(el); el.querySelector('.chat-blank').style.height = el.clientHeight + 'px'; el.scrollTop += topOf(a.el) - a.y; c.pageTop = c.top = a.top = el.scrollTop; a.w = w; a.look = look; return; }
    if (had && Math.abs(el.scrollTop - a.top) < 2) return;
    // The first that begins in view, or else the one that fills it.
    const all = [...el.querySelectorAll('.en, .mine-row, .after, .prose')], top = el.getBoundingClientRect().top, first = all.find((x) => x.getBoundingClientRect().top >= top - 1 && x.getBoundingClientRect().height) || all.find((x) => x.getBoundingClientRect().bottom > top + 4); c.anchor = first && { el: first, y: topOf(first), w, look, of: c.id, top: el.scrollTop };
  });
  useLayoutEffect(() => { const el = scroller.current; if (!el) return; if (c.hold && !c.jump && c.log.some((l) => l.id === c.hold.id && l.end)) return settle(el, c); if (c.jump) c.hold = null; const how = c.jump || (!c.away && c.look !== undefined && c.look !== look ? 'end' : ''); c.jump = ''; c.look = look; keepPage(el, c, how); });
  // At the end again only by going down: the first steps of the way up still stand near it.
  const scrolled = (e) => { const el = e.currentTarget, left = el.scrollHeight - el.clientHeight - el.scrollTop, down = el.scrollTop > (c.top ?? 0); c.top = el.scrollTop; if (left < 24 && c.away && down) { c.away = false; draw(); } };
  const up = (e) => { const el = scroller.current; if ((e.deltaY < 0 || e.type === 'touchmove') && el.scrollHeight > el.clientHeight + 30 && !c.away) { c.away = true; draw(); } };
  if (c.runs) return html`<${Compare} c=${c} />`;
  // While one reads further up, the way to the end counts what has come since.
  const now_ = replyOf(c), had = c.leftAt; if (!c.away) c.leftAt = null; else if (!had) c.leftAt = { id: now_?.id, n: now_ ? stepsOf(now_) : 0 }; const news = c.leftAt && now_ ? stepsOf(now_) - (c.leftAt.id === now_.id ? c.leftAt.n : 0) : 0;
  return html`${topOf(c)}${S.find && html`<${Finder} c=${c} />`}<div class="chat pages" ref=${scroller} data-of=${c.id} onScroll=${scrolled} onWheel=${up} onTouchMove=${up} onDragOver=${(e) => { e.preventDefault(); if (!S.dropping) set({ dropping: true }); }} onDragLeave=${(e) => e.target === e.currentTarget && set({ dropping: false })} onDrop=${(e) => { e.preventDefault(); set({ dropping: false }); takeFiles([...e.dataTransfer.files], c); }}><div class="col" data-part="messages" onContextMenu=${(e) => !getSelection().toString() && menuHere('part', e, { part: 'messages' })}><${Messages} c=${c} /></div><div class="chat-end" /><div class="chat-blank" />${S.dropping && html`<div class="dropping">Drop images here</div>`}</div>
    <div class="below"><div class="col">${c.away && html`<button type="button" class=${cx('to-end', c.run && 'on')} aria-label="To the end" title="To the end" onClick=${() => { c.away = false; c.unfolded = null; c.jump = 'down'; draw(); }}><${Icon} n="arrow-down" s=${15} />${news > 0 && html`<span>${news} new</span>`}</button>`}
      ${c.aside && html`<div class="strip"><span>Rewound. The files stay as they are.</span><button type="button" class="quiet" onClick=${() => { c.log.push(...c.aside); c.typed = ''; c.aside = null; draw(); }}>Undo</button></div>`}<${Strip} c=${c} />${footOf(c)}</div></div>`;
}
/** Takes a message and all after it aside, and puts its words back into the box. */
function rewind(c, m) { const i = c.log.indexOf(m); if (i < 0) return; c.aside = c.log.splice(i); c.typed = m.text; c.images = m.images || []; c.away = false; S.focus = 'message'; draw(); }
async function takeFiles(files, e) { const pics = files.filter((f) => /^image\//.test(f.type)); if (!pics.length) return tell(files.length ? 'Choose a PNG, JPEG or WebP image.' : 'Nothing to take.'); for (const f of pics) await new Promise((done) => { const r = new FileReader(); r.onload = () => { e.images.push(r.result); done(); }; r.onerror = done; r.readAsDataURL(f); }); focusBox(); }

// ---------- who answers ----------
/** The steps of reasoning as stairs, each at its own place and height for every model; what a model has not stays low. */
function Stairs({ e }) {
  const all = MODELS[e.m].levels, el = useRef(), at = all.indexOf(e.lvl), put_ = (l) => { e.want = l; if (e.lvl !== l) { e.lvl = l; draw(); } };
  const over = (ev) => { const b = [...el.current.children].find((x) => { const r = x.getBoundingClientRect(); return ev.clientX >= r.left - 2 && ev.clientX < r.right + 2; }); if (b?.dataset.l) { put_(b.dataset.l); b.focus({ preventScroll: true }); } };
  const down = (ev) => { if (ev.button) return; over(ev); const up = () => { removeEventListener('pointermove', over); removeEventListener('pointerup', up); removeEventListener('pointercancel', up); }; addEventListener('pointermove', over); addEventListener('pointerup', up); addEventListener('pointercancel', up); };
  const keys = (ev) => { const d = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[ev.key]; const to = d ? all[clamp(at + d, 0, all.length - 1)] : ev.key === 'Home' ? all[0] : ev.key === 'End' ? all.at(-1) : ''; if (!to) return; ev.preventDefault(); ev.stopPropagation(); put_(to); el.current.querySelector(`[data-l="${to}"]`).focus(); };
  return html`<div class="stairs" role="radiogroup" aria-label="Reasoning" ref=${el} onPointerDown=${down} onKeyDown=${keys}>${STEPS_OF.map((name, n) => { const l = all.find((x) => stepOf(x) === n), up = `--up:${0.16 + (0.84 * n) / 5}`; return l ? html`<button type="button" role="radio" key=${n} data-l=${l} data-arrows aria-checked=${e.lvl === l} tabindex=${e.lvl === l ? 0 : -1} class=${cx(l === 'Default' && 'own-level', l === 'Persistent' && 'endless', n > 0 && l !== 'Persistent' && e.lvl !== 'Persistent' && n <= stepOf(e.lvl) && 'lit')} onClick=${() => put_(l)} style=${up}><i>${l === 'Persistent' && html`<${Icon} n="infinity" s=${15} />`}</i><span>${l}</span></button>` : html`<span class="no-step" key=${n} title=${`${MODELS[e.m].name} has no “${name}”`}><i /><span>${'\u00a0'}</span></span>`; })}</div>`;
}
const LevelMark = ({ e }) => { const l = MODELS[e.m].levels.filter((x) => x !== 'Default' && x !== 'Persistent'), n = l.indexOf(e.lvl) + 1; return html`<span class=${cx('lvl', e.lvl === 'Default' && 'own-level')} title=${`${e.lvl} reasoning`}>${e.lvl === 'Persistent' ? html`<${Icon} n="infinity" s=${15} />` : l.map((_, i) => html`<i class=${i < n ? 'on' : ''} style=${`height:${4 + (i * 9) / Math.max(1, l.length - 1)}px`} />`)}</span>`; };
const accountOf = (e) => (e.a === 'least' ? leastUsed(projectOf(e.p).on, MODELS[e.m].agent, e.m)?.id || accountsAt(projectOf(e.p).on, MODELS[e.m].agent)[0]?.id || 'a1' : e.a);
const Engine = ({ e }) => {
  const a = accountOf(e), open = (ev) => menu('engine', ev, { up: true, end: true });
  return cfg.engine === 'one'
    ? html`<button type="button" class="engine" title=${`${ACCOUNTS[a].name}, ${MODELS[e.m].name}, ${e.lvl} reasoning`} aria-haspopup="menu" onClick=${open}><${Print} m=${e.m} a=${a} s=${17} /><span>${MODELS[e.m].name}</span><${LevelMark} e=${e} />${e.fast && html`<${Icon} n="zap" s=${13} />`}</button>`
    : html`<button type="button" class="engine" aria-haspopup="menu" onClick=${open}><${Print} m=${e.m} a=${a} s=${17} /><span>${MODELS[e.m].name}</span><${Icon} n="chevron-down" s=${13} /></button><button type="button" class="engine" aria-haspopup="menu" onClick=${(ev) => menu('level', ev, { up: true, end: true })}><${LevelMark} e=${e} /><span>${e.lvl}</span><${Icon} n="chevron-down" s=${13} /></button>`;
};
/** The accounts of a computer, with what is left of each: Weekly and, where it counts, Fable's own week. */
function Accounts({ on, agent, model, value, pick, least, room }) {
  let list = accountsAt(on, agent); if (room) list = [...list].sort((x, y) => (tightest(x, model)?.used ?? 0) - (tightest(y, model)?.used ?? 0));
  // Two columns and as many rows for every agent, so that nothing moves from one to the next.
  const cols = agent === 'Claude' ? ['week', 'fable'] : [list.some((a) => a.used.week !== undefined) ? 'week' : 'month', ...(least ? [''] : [])], best = leastUsed(on, agent, model);
  return html`<div class=${cx('accounts', least && 'steady')} style=${`--n:${cols.length}`}><div class="acc-head" aria-hidden="true"><span /><span />${cols.map((k) => html`<small>${k === 'fable' && S.w < 640 ? 'Fable' : LIMIT_NAMES[k] || ''}</small>`)}</div>
    ${least && best && html`<button type="button" class="item acc" role="menuitemradio" aria-checked=${value === 'least'} onClick=${() => pick('least')}><${Icon} n="sparkles" s=${14} /><span>Least used<small> now ${best.name}</small></span>${cols.map(() => html`<span />`)}</button>`}
    <div class="acc-list">${list.map((a) => { const l = tightest(a, model), full = l && l.used >= 100, other = a.used.month !== undefined && !cols.includes('month') ? 'month' : ''; return html`<button type="button" class=${cx('item acc', full && 'is-full')} key=${a.id} role="menuitemradio" aria-checked=${value === a.id} title=${limitsOf(a).map((x) => `${x.name} ${Math.round(x.used)}%, resets ${x.reset}`).join('\n')} onClick=${() => pick(a.id)}><${Dot} a=${a} /><span>${a.name}</span>${cols.map((k) => { if (!k) return html`<span />`; const v = a.used[k] ?? (k === 'week' && other ? a.used[other] : undefined); return v >= 100 ? html`<span class="acc-back">${S.w < 640 ? '' : 'Back '}${a.reset}</span>` : v === undefined ? html`<span class="none">–</span>` : html`<span class="acc-v" data-tone=${tone(v, a.even)}><${Bars} used=${v} tone=${tone(v, a.even)} /><b>${Math.round(v)}%</b></span>`; })}</button>`; })}</div></div>`;
}
MENUS.engine = ({ m }) => {
  const e = engineOf(), fresh_ = S.page === 'start' || m.fresh, t = m.of || e, on = projectOf(t.p).on, agent = MODELS[t.m].agent, agents = ['Claude', 'Codex', 'Gemini'].filter((x) => accountsAt(on, x).length);
  const model = (id) => { useModel(t, id); draw(); };
  return html`<div class="engine-menu">${fresh_ && agents.length > 1 && html`<${Tabs} label="Agent" c="evenly" value=${agent} list=${agents.map((x) => [x, x])} pick=${(x) => { model(modelsOf(x)[0]); t.a = 'least'; }} />`}
    <${Accounts} on=${on} agent=${agent} model=${t.m} value=${t.a} least=${fresh_} pick=${(a) => { if (fresh_) { t.a = a; draw(); } else switchAccount(t, a, true); }} />
    <div class="models" role="radiogroup" aria-label="Model">${modelsOf(agent).map((id) => html`<button type="button" role="radio" key=${id} aria-checked=${t.m === id} onClick=${() => model(id)}><${Print} m=${id} s=${32} /><span>${MODELS[id].name}</span></button>`)}</div>
    <div class="level"><span>Reasoning<b>${t.lvl}</b></span><${Stairs} e=${t} /></div>
    <${Switch} name="Fast, for more credits" on=${t.fast && MODELS[t.m].fast} off=${!MODELS[t.m].fast} set=${(v) => { t.fast = v; draw(); }} /></div>`;
};
MENUS.level = () => { const e = engineOf(); return html`<div class="engine-menu"><div class="level"><span>Reasoning<b>${e.lvl}</b></span><${Stairs} e=${e} /></div></div>`; };
MENUS.accounts = ({ m }) => { const c = chatOf(m.c); return html`<div class="engine-menu"><${Accounts} on=${projectOf(c.p).on} agent=${MODELS[c.m].agent} model=${c.m} value=${c.a} room pick=${(a) => { if (a === c.a) return; set({ menu: null }); switchAccount(c, a); }} /></div>`; };

/** Context and the limits of the account, in one line that opens Usage. */
const Limits = ({ e, c }) => {
  const how = cfg.limits, a = ACCOUNTS[accountOf(e)]; if (how === 'off' || how === 'ring') return null;
  const list = [...(c ? [{ id: 'ctx', name: 'Context', used: (c.ctx / 400) * 100 }] : []), ...limitsOf(a, cfg.fable === 'always' ? undefined : e.m)];
  return html`<button type="button" class=${cx('limits', how)} data-part="limits" onContextMenu=${(ev) => menuHere('part', ev, { part: 'composer' })} onClick=${() => (S.page === 'chat' ? showTab('work', { kind: 'limits' }) : go('usage', { usage: 'limits' }))} title=${list.map((l) => (l.id === 'ctx' ? `Context ${tokens(c.ctx)} of 400K` : `${l.name} ${Math.round(l.used)}%, resets ${l.reset}`)).join('\n')}>${list.map((l) => { const t = l.id === 'ctx' ? (l.used > 88 ? 'warn' : 'plain') : tone(l.used, l.even); return html`<span key=${l.id} data-tone=${t}><small>${l.name}</small><${Bars} used=${l.used} even=${how === 'bars' ? l.even : undefined} tone=${t} /><b>${Math.round(l.used)}%</b></span>`; })}</button>`;
};

// ---------- the message box ----------
const SLASH = [['new', 'New chat', () => newStart()], ['model', 'Who answers', () => mount.querySelector('.engine')?.click()], ['plan', 'Plan first', () => PRESS.mode()], ['fast', 'Fast', () => PRESS.fast()], ['compact', 'Compact this chat', null], ['rewind', 'Take messages back', (c) => c && dialog('rewind', { c: c.id })], ['undo', 'Undo edits', (c) => c && dialog('undo', { c: c.id })], ['instructions', 'Instructions for this chat', () => showTab('details')], ['context', 'Context', () => showTab('context')], ['usage', 'Usage: limits', () => go('usage', { usage: 'limits' })], ['costs', 'Usage: costs', () => go('usage', { usage: 'costs' })], ['time', 'Time and cost', () => showTab('work', { kind: 'time' })], ['import', 'Bring chats in', () => dialog('import')], ['screens', 'Screens', () => set({ list: 'screens' })], ['settings', 'Settings', () => go('settings')]];
/** What / @ and $ offer at the place where one types. */
function offers(text, e) {
  const m = /(?:^|\s)([/@$])([\w./-]*)$/.exec(text); if (!m || (m[1] === '/' && text.trimStart()[0] !== '/') || (m[1] === '/' && /\s/.test(text.trim()))) return [];
  if (m[1] === '/' && SLASH.some(([n, , fn]) => !fn && text.trim() === '/' + n)) return [];
  const q = m[2].toLowerCase(), cut = text.slice(0, text.length - m[2].length - 1), hit = (s) => s.toLowerCase().includes(q), put_ = (v) => () => { setText(e, cut + v + ' '); };
  if (m[1] === '@') return (FILES[e.p] || []).filter(hit).slice(0, 8).map((f) => ({ group: 'Files', icon: 'file-text', name: f, run: put_('@' + f) }));
  if (m[1] === '$') return MODELS[e.m].agent !== 'Codex' ? [] : [['Linear', 'Issues'], ['Figma', 'Designs'], ['Calendar', 'Dates']].filter(([n]) => hit(n)).map(([n, w]) => ({ group: 'Apps', icon: 'shapes', name: n, note: w, run: put_('$' + n) }));
  return [...SLASH.filter(([n, w]) => hit(n) || hit(w)).map(([n, w, fn]) => ({ group: 'Commands', icon: 'terminal', name: '/' + n, note: w, run: () => { if (!fn) return setText(e, '/' + n); setText(e, ''); fn(S.page === 'chat' ? chatOf() : null); } })), ...TEMPLATES.filter((t) => hit(t.name)).map((t) => ({ group: 'Templates', icon: 'file-text', name: t.name, run: () => { setText(e, ''); useTemplate(t); } })), ...SKILLS.filter(([n, , , on]) => on && hit(n)).map(([n, w]) => ({ group: 'Skills', icon: 'sparkles', name: '/' + n, note: w, run: put_('/' + n) }))];
}
const textOf = (e) => (e === S.start ? e.text : e.typed) || '';
const setText = (e, v) => { if (e === S.start) e.text = v; else e.typed = v; draw(); };
function Composer({ c, big }) {
  const e = c || S.start, text = textOf(e), running = !!c?.run && !c.run.still, asks = c?.ask && c.run?.still, el = useRef(), id = c ? c.id : e.id, list = S.offered === false ? [] : offers(text, e), [at, setAt] = useState(0);
  // While it is measured the chat above has more room for a moment, and must not lose its place by that.
  useLayoutEffect(() => { const box = el.current, chat = mount.querySelector('.main .chat'), top = chat?.scrollTop; box.style.height = 'auto'; box.style.height = Math.min(box.scrollHeight, 260) + 'px'; if (chat && chat.scrollTop !== top) chat.scrollTop = top; }, [text, id, S.w, cfg.chatText, cfg.composer]);
  useLayoutEffect(() => { if (S.focus === 'message' && !S.dialogs.length && !S.palette) { S.focus = ''; const box = el.current; box.focus({ preventScroll: true }); box.setSelectionRange(box.value.length, box.value.length); } });
  const submit = (how) => {
    const said = textOf(e).trim(), pics = e.images; if (!said && !pics.length && !(e.runs?.length > 1)) { if (running) stop(c); return; }
    if (e === S.start) return startChat(e, said);
    setText(e, ''); e.images = []; usedTab(); c.away = false; if (S.opts.plan && c.ask === null) S.opts.plan = S.opts.plan;
    if (S.opts.back === c.id && c.ask?.k === 'approve') { S.opts.back = ''; return approve(c, false, said); }
    if (c.ask?.k === 'ask') { const p = c.ask, now_ = p.at; return answer(c, p.list.map((_, i) => (answered(p) ? saidOf(p, i) + (i === now_ ? `, and: ${said}` : '') : saidOf(p, i) || said))); }
    if (c.ask?.k === 'approve') return approve(c, false, said); if (c.ask?.k === 'fail') { c.ask.done = 'told'; put(c, mine(said, { steer: true })); return goOn(c, improvise(c, said, true)); }
    if (running && (how === 'steer') !== (own.do.working === 'steer') && how !== 'after') return steer(c, said); send(c, said, { images: pics });
  };
  const keys = (ev) => {
    const q_ = c?.run?.still && c.ask?.k === 'ask' ? c.ask : null; // As it is now, not as it was when this was drawn.
    if (list.length) { if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') { ev.preventDefault(); return setAt((at + (ev.key === 'ArrowDown' ? 1 : -1) + list.length) % list.length); } if (ev.key === 'Enter' || ev.key === 'Tab') { ev.preventDefault(); setAt(0); return list[Math.min(at, list.length - 1)].run(); } if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); return set({ offered: false }); } }
    if (q_ && own.do.digits && !text && /^[1-9]$/.test(ev.key)) { const b = [...mount.querySelectorAll('.chat [data-ask] [data-now] :is(.opts, .opts-pics) > button')][+ev.key - 1]; if (b) { ev.preventDefault(); return b.click(); } }
    if (q_ && !text && ev.key === 'Enter' && !ev.shiftKey) { ev.preventDefault(); if (answered(q_)) return sendAnswers(c); nextAsked(q_); touch(c); return draw(); }
    if (ev.key === 'ArrowUp' && !text && c?.queue.length) { ev.preventDefault(); const q = c.queue.pop(); return setText(c, q.text); }
    if (ev.key !== 'Enter' || ev.shiftKey || ev.isComposing) return; const ctrl = ev.ctrlKey || ev.metaKey;
    if (own.do.enter === 'send' ? true : ctrl) { ev.preventDefault(); submit(ctrl && own.do.enter === 'send' ? 'steer' : undefined); }
  };
  const verb = own.do.working === 'steer' ? 'Steers the reply' : 'Goes out after this reply', empty = !text.trim() && !e.images.length;
  return html`<form class=${cx('composer', 'c-' + cfg.composer, big && 'big')} data-part="composer" onSubmit=${(ev) => { ev.preventDefault(); submit(); }} onPaste=${(ev) => { const f = [...ev.clipboardData.files]; if (f.length) { ev.preventDefault(); takeFiles(f, e); } }} onContextMenu=${(ev) => ev.target.tagName !== 'TEXTAREA' && menuHere('part', ev, { part: 'composer' })}>
    ${list.length > 0 && html`<div class="offers" role="listbox">${list.map((o, i) => html`${(i === 0 || list[i - 1].group !== o.group) && html`<h5>${o.group}</h5>`}<button type="button" class=${cx('item', i === Math.min(at, list.length - 1) && 'on')} onPointerDown=${(ev) => { ev.preventDefault(); setAt(0); o.run(); focusBox(); }}><${Icon} n=${o.icon} s=${15} /><span>${o.name}</span>${o.note && html`<small>${o.note}</small>`}</button>`)}</div>`}
    ${c?.queue.length > 0 && html`<ul class="queue">${c.queue.map((q) => html`<li key=${q.id}><small>After this reply</small><span>${q.text}</span><button type="button" class="quiet" onClick=${() => { c.queue = c.queue.filter((x) => x !== q); steer(c, q.text); }}>Steer</button><${IB} n="x" s=${13} t="Back into the box" click=${() => { c.queue = c.queue.filter((x) => x !== q); setText(c, [q.text, c.typed].filter(Boolean).join('\n')); }} /></li>`)}</ul>`}
    ${e.runs && html`<${Runs} e=${e} />`}
    ${(S.opts.plan || S.opts.back === id) && html`<div class="chips">${S.opts.plan && html`<button type="button" class="chip" onClick=${PRESS.mode}><${Icon} n="list-checks" s=${13} />Plan first<span>×</span></button>`}${S.opts.back === id && html`<button type="button" class="chip" onClick=${() => { S.opts.back = ''; draw(); }}><${Icon} n="pencil" s=${13} />Changes the plan<span>×</span></button>`}</div>`}
    ${e.images.length > 0 && html`<div class="thumbs">${e.images.map((i, n) => html`<span key=${n}><${Pic1} i=${i} /><button type="button" aria-label="Take it out" onClick=${() => { e.images.splice(n, 1); draw(); }}>×</button></span>`)}</div>`}
    <textarea ref=${el} rows=${big || cfg.composer === 'tall' ? 3 : 1} value=${text} placeholder=${big ? 'What should it do?' : asks && c.ask.k !== 'limit' ? (c.ask.k === 'approve' ? 'What should change?' : 'Answer, or write something else') : c?.run ? verb : c?.in === 'history' ? 'Write to bring it back' : 'Message'} aria-label="Message" onInput=${(ev) => { S.offered = true; setText(e, ev.currentTarget.value); }} onKeyDown=${keys} />
    <div class="tools"><${Bar} id="tools" list=${cfg.tools} /><span class="gap" />${cfg.limits === 'ring' && html`<button type="button" class="ring" style=${`--v:${tightest(ACCOUNTS[accountOf(e)], e.m)?.used || 0}%`} title=${`${tightest(ACCOUNTS[accountOf(e)], e.m)?.name} ${Math.round(tightest(ACCOUNTS[accountOf(e)], e.m)?.used || 0)}%`} onClick=${() => go('usage', { usage: 'limits' })} />`}<${Engine} e=${e} />
      ${running && !empty && html`<button type="button" class="steer" title=${own.do.working === 'steer' ? 'Waits for the end of this reply (Ctrl Enter)' : 'Into the running reply (Ctrl Enter)'} onClick=${() => submit('steer')}><${Icon} n=${own.do.working === 'steer' ? 'hourglass' : 'ship-wheel'} s=${15} />${own.do.working === 'steer' ? 'After it' : 'Steer'}</button>`}
      <button type="submit" class=${cx('send', running && empty && 'stop')} title=${running && empty ? 'Stop' : running ? verb : 'Send'} aria-label=${running && empty ? 'Stop' : 'Send'}><${Icon} n=${running && empty ? 'circle-stop' : 'arrow-up'} /></button></div></form>`;
}

// ---------- a new chat ----------
function startChat(s, text) {
  if (s.runs?.length > 1) return startRuns(s, text);
  const p = projectOf(s.p), title = text.split('\n')[0].slice(0, 70).replace(/[.!]$/, '') || 'Pictures', c = newChat({ id: uid('mine'), title, p: s.p, m: s.m, a: accountOf(s), lvl: s.lvl, fast: s.fast, ctx: 12, branch: s.tree ? 'agent/' + title.toLowerCase().replace(/[^a-z0-9]+/g, '-').split('-').slice(0, 4).join('-') : s.branch, worktree: s.tree ? 'yes' : '', mine: true });
  CHATS.unshift(c); S.drafts = S.drafts.filter((d) => d.id !== s.id); const tab = S.tabs.find((t) => t.page === 'start' && t.id === S.tab); S.start = { ...fresh(), p: s.p, m: s.m, a: s.a, lvl: s.lvl, fast: s.fast }; if (tab) Object.assign(tab, { page: 'chat', chat: c.id, used: true }); S.list = 'chats';
  if (s.tree) { c.log.push(mine(text, { images: s.images })); begin(c, [B.run(`git worktree add ../worktrees/${p.name}/${c.branch.split('/').pop()}`, 3, ['Preparing worktree', `HEAD is now at ${(seedOf(text) * 7919).toString(16).slice(0, 7)}`]), ...improvise(c, text)]); } else send(c, text, { images: s.images });
  openChat(c.id, { used: true });
}
function Start() {
  const s = S.start, p = projectOf(s.p), more = PROJECTS.length + 1;
  return html`<${PageHead} name="New chat" /><div class="start"><div class="col">
    <div class="places" role="radiogroup" aria-label="Project" style=${`--n:${Math.min(more, 7)}`}>${PROJECTS.map((x) => html`<button type="button" role="radio" key=${x.id} aria-checked=${s.p === x.id} title=${[x.path, pcOf(x.id)].filter(Boolean).join(', ')} onClick=${() => { s.p = x.id; if (s.a !== 'least' && !ACCOUNTS[s.a].on.includes(x.on)) s.a = 'least'; if (!accountsAt(x.on, MODELS[s.m].agent).length) s.m = 'opus'; if (typing()) S.focus = 'message'; draw(); }}><${Icon} n=${x.icon} s=${20} /><span>${x.name}</span><small>${pcOf(x.id)}</small></button>`)}<button type="button" onClick=${() => dialog('folder', { run: (f) => { s.p = f; draw(); } })}><${Icon} n="folder" s=${20} /><span>Browse</span><small /></button></div>
    <${Composer} big /><div class="start-note">${p.path && !s.runs && html`<button type="button" class="soft small" onClick=${(e) => menu('branch', e)}><${Icon} n="git-branch" s=${13} />${s.branch}<${Icon} n="chevron-down" s=${12} /></button><${Switch} name="Worktree" on=${s.tree} set=${(v) => { s.tree = v; draw(); }} />`}<span class="gap" /><span class="start-who"><${Dot} a=${accountOf(s)} />${ACCOUNTS[accountOf(s)].name}</span></div><${Limits} e=${s} /></div></div>`;
}

// ---------- the same message to several models ----------
const startCompare = () => { if (S.page !== 'start') newStart(chatOf()?.p); const s = S.start; s.runs = s.runs ? null : [{ m: s.m, a: 'least', lvl: s.lvl, p: s.p }, { m: s.m === 'opus' ? 'fable' : 'opus', a: 'least', lvl: 'Max', p: s.p }, { m: 'astra', a: 'least', lvl: 'High', p: s.p }]; draw(); };
const Runs = ({ e }) => html`<div class="runs">${e.runs.map((r, i) => { r.p = e.p; return html`<span class="run-chip" key=${i}><button type="button" aria-haspopup="menu" onClick=${(ev) => menu('engine', ev, { up: true, of: r, fresh: true })}><${Print} m=${r.m} a=${accountOf(r)} s=${16} />${MODELS[r.m].name}<${LevelMark} e=${r} /></button><button type="button" aria-label="Take it out" onClick=${() => { e.runs.splice(i, 1); if (!e.runs.length) e.runs = null; draw(); }}>×</button></span>`; })}<button type="button" class="run-chip add" onClick=${() => { e.runs.push({ m: pickFrom(Object.keys(MODELS), e.runs.length * 3 + 2), a: 'least', lvl: 'High', p: e.p }); if (!accountsAt(projectOf(e.p).on, MODELS[e.runs.at(-1).m].agent).length) e.runs.at(-1).m = 'sonnet'; draw(); }}><${Icon} n="plus" s=${14} />Add</button></div>`;
function startRuns(s, text) {
  const said = text || 'Show me how you would do it.', title = said.slice(0, 60), ids = s.runs.map((r, i) => { const c = newChat({ id: uid('run'), title: MODELS[r.m].name, p: s.p, m: r.m, a: accountOf(r), lvl: r.lvl, hidden: true, branch: `compare/${i + 1}`, worktree: 'yes' }); CHATS.push(c); c.log.push(mine(said)); const n = 1 + (seedOf(r.m) % 3); begin(c, [B.think('One way of several.', 3 + n), ...improvise(c, said + ' '.repeat(i)).slice(1, -1), B.say(['A new part of its own; what was there stays untouched.', 'Changed in place, the shortest way I found.', 'Split into two parts, each with a test of its own.', 'As small as it gets: one function, called twice.'][i % 4] + ' No agent has read your message; this is how it would go.')]); return c.id; });
  const c = newChat({ id: uid('cmp'), title, p: s.p, m: s.runs[0].m, a: accountOf(s.runs[0]), runs: ids, asked: said }); CHATS.unshift(c); S.start = fresh(); openChat(c.id, { used: true, focus: false });
}
function Compare({ c }) {
  // The same scale for all, so that one sees at a glance who took how long, and with what.
  const list = c.runs.map(chatOf).filter(Boolean), longest = Math.max(20, ...list.map((r) => replyOf(r)?.end?.took ?? r.since)), scale = [30, 45, ...SCALES].find((s) => s >= longest) || longest;
  return html`<${Head} /><div class="compare"><p class="compare-asked">${c.asked}</p><div class="compare-cols">${list.map((r) => { const e = replyOf(r)?.end, took = e?.took ?? r.since; return html`<section key=${r.id} class=${c.picked === r.id ? 'picked' : ''}><header><${Print} m=${r.m} a=${r.a} s=${20} /><span class="name"><span>${MODELS[r.m].name}</span><small>${r.lvl}</small></span>${r.run ? html`<i class="light work" />` : html`<button type="button" class=${c.picked === r.id ? 'go small' : 'soft small'} aria-pressed=${c.picked === r.id} onClick=${() => { c.picked = c.picked === r.id ? '' : r.id; draw(); }}>${c.picked === r.id ? 'Picked' : 'Pick'}</button>`}</header><dl class="compare-facts"><div><dt>Time</dt><dd>${time(took)}</dd></div><div><dt>Cost</dt><dd>${dollars(e?.cost ?? r.run?.cost ?? 0)}</dd></div><div><dt>Files</dt><dd>${e ? html`${e.files} <b class="add">+${e.add}</b>` : r.run?.files.size || 0}</dd></div></dl>${replyOf(r) && html`<${TimeBar} tall r=${replyOf(r)} took=${took} scale=${scale} />`}<div class="scroll compare-in"><${Messages} c=${r} narrow /></div><footer><button type="button" class="soft small" onClick=${() => { r.hidden = false; r.under = ''; openChat(r.id); }}>Open chat</button>${c.picked === r.id && html`<button type="button" class="go small" onClick=${() => dialog('apply', { c: r.id })}>Apply to ${projectOf(c.p).name}</button>`}</footer></section>`; })}</div></div>`;
}
