// Ways around: which page or chat stands open, the tabs above it, the lists at the side, the wires between chats, and
// the bars made of pieces.

// ---------- going somewhere ----------
const PLACE = ['page', 'chat', 'sub', 'flow', 'screen', 'draft', 'result'];
const placeOf = (o) => ({ page: o.page, chat: o.page === 'chat' ? o.chat : undefined, sub: (o.page === 'chat' && o.sub) || undefined, flow: o.page === 'flow' ? o.flow : undefined, screen: o.page === 'screen' ? o.screen : undefined, draft: undefined, result: o.page === 'result' ? o.result : undefined });
const samePlace = (a, b) => PLACE.every((k) => a[k] === b[k]);
const tabbed = () => cfg.top.tabs && S.w >= 640;
/** Whether a tab stays as another place is gone to: one that is kept open, and one that was used where places are looked into in passing. */
const stays = (t) => t.keep || (t.used && own.do.row !== 'same');
/** Shows a place, in the room of the one that shows, or in a tab of its own where that is asked for or that one stays. */
function place(to, how = {}) {
  const at = placeOf(to);
  if (S.page === 'start' && to.page !== 'start') keepDraft();
  let t = S.tabs.find((x) => samePlace(x, at));
  if (!t) {
    const cur = S.tabs.find((x) => x.id === S.tab), solo = how.tab || own.do.row === 'own', room = !solo && [cur, S.tabs.find((x) => x.id === S.tabLast), ...S.tabs].find((x) => x && !stays(x));
    if (room) t = Object.assign(room, { way: [...(room.way || []).filter((x) => !samePlace(x, at)), placeOf(room)], ...at, used: false });
    else { t = { id: uid('t'), ...at, used: !!solo }; S.tabs.splice(cur ? S.tabs.indexOf(cur) + 1 : S.tabs.length, 0, t); }
  }
  if (how.used) t.used = true;
  if (S.tab !== t.id) S.tabLast = S.tab;
  S.tab = t.id;
  set({ deep: true, menu: null, palette: null, drawer: false, find: null, naming: false, peek: null, sheet: false, sub: undefined, ...to });
}
const go = (page, more = {}, how) => place({ page, ...more }, how);
const usedTab = () => { const t = S.tabs.find((x) => x.id === S.tab); if (t) t.used = true; };
function openTab(t) { if (S.tab !== t.id) S.tabLast = S.tab; S.tab = t.id; S.sought = (S.sought || 0) + 1; const { id, keep, used, way, ...to } = t; if (to.page === 'chat') return to.sub ? openAgent(to.sub) : openChat(to.chat, { focus: own.do.opened }); place(Object.fromEntries(Object.entries(to).filter(([, v]) => v !== undefined))); }
// ---------- back, in the tab that shows ----------
/** Where its reader was in that tab, the last place first: each once, and none that is open in another tab. One that stays gives its room to nothing. Without tabs above neither is so. */
const wayBack = () => { const t = S.tabs.find((x) => x.id === S.tab); return !t || (cfg.top.tabs && stays(t)) ? [] : [...(t.way || [])].reverse().filter((p) => (p.page !== 'chat' || chatOf(p.chat)) && (!cfg.top.tabs || !S.tabs.some((x) => samePlace(x, p)))); };
/** Has a tab show a place of its way again, and forget what came after that. */
const returns = (t, p) => Object.assign(t, { way: (t.way || []).slice(0, (t.way || []).findIndex((x) => samePlace(x, p))), ...p, used: false });
const goBackTo = (p) => openTab(returns(S.tabs.find((x) => x.id === S.tab), p)), goBackOne = () => { const p = wayBack()[0]; if (p) goBackTo(p); };
/** It says where it leads, and the other button of the mouse lists all that does. */
const BackWay = () => { if (S.w < 640) return null; const to = wayBack()[0], says = to ? `Back to ${tabView(to).name}` : 'Back'; return html`<button type="button" class=${cx('ib tt-back', !to && 'dim')} disabled=${!to} title=${`${says} (${keyOf('back')})`} onClick=${goBackOne} onContextMenu=${(e) => { e.preventDefault(); e.stopPropagation(); if (to) menu('tabs-back', e); }}><${Icon} n="arrow-left" /></button>`; };
MENUS['tabs-back'] = () => wayBack().map((p, i) => { const v = tabView(p); return html`<div class="tl" key=${i}><button type="button" class="item" role="menuitem" onClick=${() => { set({ menu: null }); goBackTo(p); }}>${v.mark}<span>${v.name}</span>${v.end}</button></div>`; });
/** The chat a page took the room of has it back as that closes. */
const isChat = (p) => (p.page === 'chat' && !p.sub) || p.page === 'start', behindOf = (t) => (isChat(t) || t.sub ? null : (t.way || []).findLast(isChat));

function closeTab(t) {
  const i = S.tabs.indexOf(t); if (i < 0) return; if (t.page === 'start') keepDraft(); S.tabs.splice(i, 1);
  if (S.tab !== t.id) return draw(); const chat = behindOf(t); if (chat && !S.tabs.some((x) => samePlace(x, chat))) S.tabs.splice(i, 0, returns(t, chat)); const next = (chat && S.tabs.find((x) => samePlace(x, chat))) || S.tabs[Math.min(i, S.tabs.length - 1)]; if (next) openTab(next); else { S.tab = ''; go('now'); }
}
const typing = () => S.w >= 640;
function openChat(id, how = {}) {
  const c = chatOf(id); if (!c) return; if (c.state === 'done') (c.state = ''), (c.why = 'Read'); c.back_ = ''; if (!c.away) c.unfolded = null; foldDone(c);
  if ((how.focus ?? own.do.opened) && typing()) S.focus = 'message';
  place({ page: 'chat', chat: id }, how);
}
const seeOld = (h, how) => openChat(oldChat(h).id, how);
/** A new chat. What is written in it stands in the list as a draft from the first word until it is sent or thrown away, open or not. */
function newStart(p, how) { keepDraft(); S.start = { ...fresh(), ...(p !== undefined ? { p } : {}) }; if (own.do.plus && typing()) S.focus = 'message'; place({ page: 'start' }, how); }
const written = (d) => !!d && (d.text.trim() !== '' || d.images.length > 0), here = (d) => S.page === 'start' && S.start === d;
const draftsNow = () => (written(S.start) && !S.drafts.includes(S.start) ? [S.start, ...S.drafts] : S.drafts);
const keepDraft = () => { S.drafts = draftsNow().filter(written); };
const openDraft = (d) => { keepDraft(); S.start = d; if (typing()) S.focus = 'message'; place({ page: 'start' }); };
function dropDraft(d) { const was = draftsNow(), open = here(d); S.drafts = was.filter((x) => x !== d); if (S.start === d) S.start = { ...fresh(), p: d.p }; tell('Draft discarded.', { name: 'Undo', run: () => { S.drafts = was; if (open && S.page === 'start') S.start = d; draw(); } }); }

function archive(id) {
  const c = chatOf(id), near = chats().filter((x) => x.id !== id && x.under !== id && !x.under), after = near.find((x) => x.p === c.p) || near[0], was = S.page === 'chat' && S.chat === id;
  const all = CHATS.filter((x) => x.id === id || x.under === id); for (const x of all) { x.in = 'history'; x.when = 'Today'; }
  S.tabs = S.tabs.filter((t) => t.chat !== id || (was && t.id === S.tab));
  if (was) { const cur = S.tabs.find((t) => t.id === S.tab); if (cur) cur.keep = cur.used = false; if (own.do.away === 'new') newStart(); else if (own.do.away === 'now') go('now'); else if (after) openChat(after.id, { focus: false }); else go('now'); }
  tell('Moved to History.', { name: 'Undo', run: () => { for (const x of all) x.in = 'chats'; was ? openChat(id) : draw(); } });
}
const bringBack = (c) => { c.in = 'chats'; for (const x of CHATS) if (x.under === c.id) x.in = 'chats'; S.list = 'chats'; tell('Back in Chats.'); };
function snooze(id) { const c = chatOf(id); c.asleep = true; archive(id); c.in = 'history'; tell('Put away until the app starts again.', { name: 'Undo', run: () => { c.asleep = false; c.in = 'chats'; openChat(id); } }); }
function fork(c) { const x = newChat({ ...clone({ ...c, run: null, ask: null }), id: uid('fork'), title: `${c.title} (copy)`, pin: false, under: '', in: 'chats', state: '', watch: '', back: [], queue: [], run: null }); x.log = c.log.filter((l) => l.k !== 'reply' || l.end); CHATS.splice(CHATS.indexOf(c) + 1, 0, x); openChat(x.id, { used: true }); tell('This is the copy. The other chat goes on by itself.'); }
function remove(c) { const go_ = () => { if (S.page === 'chat' && S.chat === c.id) { const next_ = chats().find((x) => x.id !== c.id && !x.under); next_ ? openChat(next_.id, { focus: false }) : go('now'); } for (const x of [...CHATS]) if (x.id === c.id || x.under === c.id) CHATS.splice(CHATS.indexOf(x), 1); S.tabs = S.tabs.filter((t) => t.chat !== c.id); GONE.add(c.id); draw(); }; const subs = CHATS.filter((x) => x.under === c.id).length; if (!own.do.ask) return go_(); sure({ title: 'Delete this chat?', text: `“${c.title}” goes from every device. This cannot be undone.`, list: [subs && `${many(subs, 'chat')} it started ${subs === 1 ? 'goes' : 'go'} with it.`, c.run && 'Its reply is stopped first.', c.worktree && 'Its worktree is removed. The branch stays.'].filter(Boolean), yes: 'Delete', danger: true, run: go_ }); }
const GONE = new Set();

// ---------- what stands at the right ----------
/** One place for all of it: the side panel, a page or a file in it, the settings of a step. What a reply made has a size
    of its own there. Each keeps the one it was given as long as the chat has room beside it. */
const leftWide = () => (S.w < 640 || own.side.kind === 'hidden' ? 0 : own.side.kind === 'rail' ? 52 : own.side.width), leastRight = () => (tabbed() ? 230 : 276), mostRight = () => Math.max(leastRight(), S.w - leftWide() - 360), hasMade = () => S.page === 'chat' && !!chatOf() && ['result', 'visual'].includes(panelOf().at?.kind), sizeIn = (o) => (hasMade() ? o.panel.made : o.panel), rightWide = () => Math.round(clamp(sizeIn(cfg).width, leastRight(), mostRight()));
const RightGrip = ({ shut }) => html`<${Grip} of=${hasMade() ? 'artifact' : 'side panel'} flip at=${rightWide} low=${leastRight()} high=${mostRight} first=${DEFAULT.panel.width} shut=${shut} put=${(v) => drift((o) => { sizeIn(o).width = v; })} />`;
/** Opens the side panel of the open chat on one of its tabs, or on something inside one. */
function showTab(tab, at = null) { if (S.page !== 'chat') openChat(S.chat); const p = panelOf(); Object.assign(p, { open: true, tab, at }); set({ sheet: true, menu: null }); }
const togglePanel = () => { const p = panelOf(); if (S.w < 900) return set({ sheet: !S.sheet }); p.open = !p.open; draw(); };

// ---------- what presses do ----------
Object.assign(PRESS, {
  archive: () => { const c = chatOf(); c.in === 'history' ? bringBack(c) : archive(c.id); }, snooze: () => snooze(S.chat), pin: () => { const c = chatOf(); c.pin = !c.pin; draw(); },
  flow: (e) => menu('makeflow', e, { end: true }), fork: () => fork(chatOf()), time: () => (S.page === 'chat' ? showTab('work', { kind: 'time' }) : go('usage', { usage: 'time' })), context: () => showTab('context'), instructions: () => showTab('details'),
  find: () => { S.focus = 'find'; set({ find: { q: '', i: 0 } }); }, more: (e) => menu('chat', e, { end: true, c: S.chat }), panel: togglePanel, pr: () => { const c = chatOf(); showTab('results', { kind: 'pr', id: c.prs[0] }); },
  plus: (e) => menu('plus', e), mode: () => { S.opts.plan = !S.opts.plan; draw(); }, fast: () => { const e = engineOf(); e.fast = !e.fast; draw(); }, attach: () => dialog('images'), templates: () => dialog('templates'), compare: () => startCompare(), branch: (e) => menu('branch', e),
  meters: () => go('usage', { usage: 'computer' }), gauge: () => go('usage', { usage: 'computer' }), usage: () => (S.page === 'usage' ? goBack() : go('usage')), accounts: () => go('settings', { setting: 'accounts' }), settings: () => { const list = !S.deep; if (S.page === 'settings') return leaveSettings(); go('settings'); if (list) set({ deep: false }); }, customize: () => customize(),
  power: () => { S.power = !S.power; tell(S.power ? 'Shuts down once every chat has finished.' : 'Stays on.'); },
});
const goBack = () => { const last = wayBack().find(isChat); if (last) return goBackTo(last); const t = S.tabs.find((x) => x.page === 'chat'); chatOf(S.chat)?.in !== undefined ? openChat(S.chat, { focus: false }) : t && openTab(t); };
const isOn = (p) => ({ panel: S.page === 'chat' && (S.w < 900 ? S.sheet : panelOf().open), pin: chatOf()?.pin, mode: !!S.opts.plan, fast: !!engineOf()?.fast, power: S.power, settings: S.page === 'settings', usage: S.page === 'usage', customize: isLook() })[p];
const engineOf = () => (S.page === 'start' ? S.start : chatOf());

// ---------- bars made of pieces ----------
const checksOf = (p) => { const n = p.checks.length, ok = p.checks.filter((k) => k[1] === 'ok').length, bad = p.checks.some((k) => k[1] === 'bad'); return { n, ok, bad, on: p.checks.some((k) => k[1] === 'run' || k[1] === 'wait') }; };
/** The icons everyone knows from GitHub: open, merged and closed, each in its own color. Its checks are told beside it. */
const PR_ICON = { open: ['git-pull-request', 'Open'], merged: ['git-merge', 'Merged'], closed: ['git-pull-request-closed', 'Closed'] };
const PrMark = ({ p, s = 15 }) => html`<span class=${cx('pr-icon', p.state)} title=${PR_ICON[p.state][1]}><${Icon} n=${PR_ICON[p.state][0]} s=${s} /></span>`;
const PrChecks = ({ p }) => { const k = checksOf(p); return p.state !== 'open' ? null : k.bad ? html`<span class="pr-ck bad" title="A check failed"><${Icon} n="x" s=${13} /></span>` : k.on ? html`<small class="pr-ck" title=${`${k.ok} of ${k.n} checks passed`}>${k.ok}/${k.n}</small>` : html`<span class="pr-ck ok" title="Every check passed"><${Icon} n="check" s=${13} /></span>`; };
Object.assign(SHOWS, {
  meters: () => { const load = [loadNow(0), loadNow(1), loadNow(2)], waits = CHATS.filter((c) => c.run?.b?.b === 'hold').length; return html`<button type="button" class="meters" title=${`This computer: CPU ${load[0]}%, memory ${load[1]}%, graphics ${load[2]}%`} aria-label="This computer" onClick=${PRESS.meters}>${load.map((v) => html`<i><b style=${`height:${v}%`} /></i>`)}${waits > 0 && html`<small>${waits} waits</small>`}</button>`; },
  gap: () => html`<span class="gap" />`,
  pr: () => { const p = PRS[chatOf()?.prs[0]]; return p && p.open !== false ? html`<button type="button" class="pr-chip" title=${p.title} onClick=${PRESS.pr}><${PrMark} p=${p} />#${p.id}<${PrChecks} p=${p} /></button>` : null; },
  archive: () => { const old = chatOf()?.in === 'history'; return html`<${IB} n=${old ? 'inbox' : 'archive'} t=${old ? 'Back to Chats' : `Move to history (${keyOf('away')})`} click=${PRESS.archive} />`; },
});
/** How busy the computer is: a calm wave, higher while something builds or tests. */
const loadNow = (i) => { const n = CHATS.filter((c) => c.run && /build|test|run/.test(c.run.b?.b)).length, t = S.clock; return Math.round(clamp([16, 58, 7][i] + n * [15, 4, 3][i] + Math.sin(t / 7 + i) * [6, 1.5, 3][i], 2, 97)); };
const Bar = ({ id, list }) => html`<div class="bar" data-bar=${id}>${list.map((p) => html`<${Piece} key=${p} p=${p} />`)}</div>`;
const Piece = ({ p }) => {
  const it = PIECES[p], keys = { panel: 'panel', find: 'find', mode: 'plan' }[p];
  return SHOWS[p] ? SHOWS[p]() : html`<${IB} n=${it.icon} t=${it.name + (keys ? ` (${keyOf(keys)})` : '')} on=${isOn(p)} click=${(e) => PRESS[p](e)} />`;
};
/** Follows the pointer from a press until it is let go. */
function follow(e, { start, move, end }) {
  const [x0, y0] = [e.clientX, e.clientY]; let moved = false;
  const onMove = (ev) => { if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return; if (!moved) { moved = true; start?.(ev); } const box = mount.firstElementChild, b = box.getBoundingClientRect(), k = b.width / box.offsetWidth || 1; move(ev, (ev.clientX - b.left) / k, (ev.clientY - b.top) / k); };
  const onUp = (ev) => { removeEventListener('pointermove', onMove); removeEventListener('pointerup', onUp); removeEventListener('pointercancel', onUp); end(moved, ev); };
  addEventListener('pointermove', onMove); addEventListener('pointerup', onUp); addEventListener('pointercancel', onUp);
}
/** Drags an entry among its neighbors: `list` changes place as the pointer passes them. */
function dragAmong(e, sel, key, list, done, side = 'x') {
  if (e.button || e.pointerType === 'touch') return; e.preventDefault(); const el = e.currentTarget.closest(sel), host = el.parentElement;
  follow(e, { start: () => { S.moving = key; draw(); }, move: (ev) => { const all = [...host.querySelectorAll(sel)], over = all.find((x) => { const r = x.getBoundingClientRect(), v = side === 'x' ? ev.clientX : ev.clientY; return v >= (side === 'x' ? r.left : r.top) && v <= (side === 'x' ? r.right : r.bottom); }), to = over?.dataset.key; if (!to || to === key) return; const l = list(), a = l.findIndex((x) => (x.id ?? x) === key), b = l.findIndex((x) => (x.id ?? x) === to); if (a < 0 || b < 0) return; const r = over.getBoundingClientRect(), mid = side === 'x' ? r.left + r.width / 2 : r.top + r.height / 2, v = side === 'x' ? ev.clientX : ev.clientY; if ((a < b && v < mid) || (a > b && v > mid)) return; l.splice(b, 0, l.splice(a, 1)[0]); done(l); draw(); }, end: (moved) => { S.moving = ''; if (moved) { S.dropped = performance.now(); } draw(); } });
}
/** The middle button opens or closes a tab here, and must not begin to scroll by itself. */
const calmMiddle = (e) => { if (e.button === 1) e.preventDefault(); };
const justDropped = () => performance.now() - (S.dropped || -999) < 60;

// ---------- the light of a chat ----------
const STATE = { needs: 'Needs you', work: 'Working', wait: 'Waiting', done: 'Finished' };
const Finished = ({ why }) => html`<i class="light done" title=${why}><${Icon} n="check" s=${9} /></i>`;
/** A dot, and around it the steps of its plan once it has one: green while it works, and grey and still while it waits. */
const Goes = ({ at, why, waits }) => html`<i class=${cx('light goes', waits && 'still', at && 'planned')} style=${at ? `--at:${(at[0] / at[1]) * 100}%` : undefined} title=${why}><b class="far" /><b class="heart" /></i>`;
/** The one light of a chat. Its shape says as much as its color. A letter takes its place until it is read. */
const Light = ({ c }) => {
  if (c.mailed && c.state !== 'needs') return html`<span class="letter" title="A message from another chat"><${Icon} n="mail" s=${14} /></span>`;
  if (c.state === 'needs') return html`<i class=${cx('light needs', c.bad && 'bad')} title=${c.why}>${c.bad ? '!' : '?'}</i>`;
  if (c.state === 'work') return html`<${Goes} at=${cfg.row.plan && c.run ? stepAt(c) : null} why=${c.why} />`;
  if (c.state === 'done') return html`<${Finished} why=${c.why} />`;
  // Of a limit alone it is known how much of the wait is left.
  return !c.state ? null : c.limited ? html`<i class="light wait" style=${`--left:${Math.round((c.left ?? 0) * 100)}%`} title=${c.why} />` : html`<${Goes} waits at=${cfg.row.plan ? stepAt(c) : null} why=${c.why} />`;
};

/** How a chat's row stands: what works by itself steps back, and what its reader has to look at has the color of its light. */
const standing = (c, chats) => (chats || c.state ? 'is-' + isOf(c) : '');

// ---------- the sidebar ----------
const WING = [['M32 0L44 24L32 44L20 24Z', 'M18 28L30 48L0 64ZM46 28L64 64L34 48Z'], ['M32 0L44.6314 25.1948L32 46.0892L19.3686 25.1948Z', 'M18.4872 26.984L30.8548 47.442L0 64ZM45.5128 26.984L64 64L33.1452 47.442Z']];
const Brand = ({ s = 18 }) => html`<svg class="brand" width=${s} height=${s} viewBox="0 0 64 64" aria-hidden="true"><path class="on" d=${WING[+(s >= 32)][0]} /><path d=${WING[+(s >= 32)][1]} /></svg>`;
const waitingFlows = () => FLOWS.filter((f) => f.runs[0]?.state === 'needs');
const Fleet = () => {
  const need = lit('needs').length + waitingFlows().length, parts = ['needs', 'work', 'wait', 'done'].map((k) => [k, lit(k).length]);
  return html`<button type="button" class=${cx('fleet', S.page === 'now' && 'on')} title=${parts.map(([k, n]) => `${n} ${STATE[k].toLowerCase()}`).join(', ')} onClick=${() => go('now')}><${Icon} n="inbox" /><span>Now</span><span class="lights">${parts.flatMap(([k]) => lit(k)).map((c) => html`<i key=${c.id} class=${cx('lamp', c.state, c.bad && 'bad')} />`)}</span>${need > 0 && html`<b class="need">${need}</b>`}</button>`;
};
let peeking;
const peekOn = (e, id) => { if (!cfg.do.peek || e.pointerType !== 'mouse' || S.menu) return; const el = e.currentTarget; clearTimeout(peeking); peeking = setTimeout(() => { if (el.isConnected && !S.menu && !S.moving) set({ peek: { id, ...boxOf(el) } }); }, S.peek ? 90 : 520); };
const peekOff = () => { clearTimeout(peeking); peeking = setTimeout(() => S.peek && set({ peek: null }), 60); };
const Row = ({ c, sub, among }) => {
  const on = S.page === 'chat' && S.chat === c.id && !S.sub, r = cfg.row, running = c.run && !c.run.still && c.state === 'work', d = running ? doing(c) : null, as = standsAs(c, sub), two = (r.lines === 2 && !sub) || as.says;
  return html`<div class=${cx('row', as.row, sub && 'sub', on && 'on', two && 'two', S.moving === c.id && 'moving')} style=${as.style} data-part="row" data-chat=${c.id} data-key=${c.id} onPointerEnter=${(e) => peekOn(e, c.id)} onPointerLeave=${peekOff} onContextMenu=${(e) => menuHere('chat', e, { c: c.id })}>
    <button type="button" onPointerDown=${(e) => { clearTimeout(peeking); among && dragAmong(e, '.row:not(.sub)', c.id, () => CHATS, () => {}, 'y'); }} onClick=${(e) => { if (!justDropped()) openChat(c.id, { tab: e.ctrlKey || e.metaKey }); }} onMouseDown=${calmMiddle} onPointerUp=${(e) => e.button === 1 && openChat(c.id, { tab: true })} onDblClick=${usedTab} aria-current=${on ? 'page' : undefined}>
    ${c.runs ? as.print(html`<${Icon} n="columns-3" s=${16} />`) : r.print && as.print(html`<${Mark} x=${c} a=${r.account ? c.a : undefined} s=${sub ? 15 : 17} />`)}<span class="name">${as.name}${two && html`<small>${as.says || (d ? `${d.verb} ${d.what}` : c.why || projectOf(c.p).name)}</small>`}</span>
    <span class="end">${r.time && running && html`<time>${time(c.since)}</time>`}${as.end}</span></button>
    ${as.marked && html`<${Shines} w=${as.w} />`}${!c.run && html`<${IB} n="archive" s=${14} t="Move to history" c="act" click=${() => archive(c.id)} />`}</div>`;
};
/** Below a chat stands only what is at work, and what shows: what has ended is kept on its Work tab. */
const Under = ({ c }) => {
  const subs = cfg.row.subs, helpers = subs === 'all' ? agentsOf(c).filter((x) => x.run || (S.page === 'chat' && S.sub === x.id)) : [], more = subs === 'off' ? [] : chats().filter((x) => x.under === c.id && (x.run || /needs|wait/.test(x.state) || (x.state === 'done' && x.mine) || (S.page === 'chat' && S.chat === x.id)));
  return html`${helpers.map((x) => html`<${AgentRow} key=${x.id} c=${x} />`)}${more.map((x) => html`<${Row} key=${x.id} c=${x} sub />`)}`;
};
const helperNow = (h) => (h.t >= h.secs ? h.found : h.steps[Math.min(h.steps.length - 1, Math.floor((h.t / h.secs) * h.steps.length))]);
const Group = ({ id, icon, name, note, list, plus, children, open = true, act, days, box }) => {
  const shut_ = S.folded[id] ?? !open;
  return html`<section class=${cx('group', days && 'by-day', box && 'backs', box && shut_ && 'tight')} data-group=${id}><header><button type="button" class="fold" aria-expanded=${!shut_} onClick=${() => { S.folded[id] = !shut_; draw(); }}>${icon && html`<${Icon} n=${icon} s=${15} />`}<span>${name}</span>${note && html`<small>${note}</small>`}<${Icon} n="chevron-right" s=${13} c=${cx('turn', !shut_ && 'down')} /></button>${act}${plus && html`<${IB} n="plus" s=${14} t=${`New chat in ${name}`} c="act" click=${plus} />`}</header>
    ${!shut_ && (children || list.map((c) => html`<${Row} key=${c.id} c=${c} among />${id !== 'pin' && html`<${Under} c=${c} />`}`))}</section>`;
};
const draftName = (d) => d.text.trim().split('\n')[0] || (d.images.length ? many(d.images.length, 'image') : 'New chat');
const Draft = ({ d }) => html`<div class=${cx('row draft', here(d) && 'on')} key=${d.id}><button type="button" aria-current=${here(d) ? 'page' : undefined} onClick=${() => !here(d) && openDraft(d)}><${Icon} n="pencil" s=${15} /><span class="name"><span>${draftName(d)}</span></span></button><${IB} n="x" s=${14} t="Discard draft" c="act" click=${() => dropDraft(d)} /></div>`;
/** Chats that come back by themselves: snoozed ones after a start, others once their limit has reset. */
const Backs = () => { const list = CHATS.filter((c) => c.back_ && c.in === 'history'); return list.length > 0 && html`<section class="group backs"><header><span class="fold"><${Icon} n="alarm-clock" s=${15} /><span>Back again</span></span></header>${list.map((c) => html`<div class="row yours two" key=${c.id}><button type="button" onClick=${() => { c.asleep = false; c.back_ = ''; c.in = 'chats'; openChat(c.id); }}><${Print} m=${c.m} a=${c.a} s=${17} /><span class="name"><span>${c.title}</span><small>${c.back_}</small></span></button><${IB} n="alarm-clock" s=${14} t="Snooze again" c="act two-act" click=${() => { c.back_ = ''; draw(); }} /><${IB} n="x" s=${14} t="Leave it in History" c="act" click=${() => { c.back_ = ''; c.asleep = false; draw(); }} /></div>`)}</section>`; };
function ChatList() {
  const all = chats().filter((c) => (!c.under || cfg.row.subs === 'off' || !chats().some((x) => x.id === c.under)) && (!c.flow || c.run) && !c.hidden), pinned = all.filter((c) => c.pin), rest = all.filter((c) => !c.pin), drafts = draftsNow();
  const groups = cfg.side.group === 'project'
    ? PROJECTS.map((p) => ({ id: 'p' + p.id, icon: p.icon, name: p.name, note: pcOf(p.id), list: rest.filter((c) => c.p === p.id), drafts: drafts.filter((d) => d.p === p.id), plus: () => newStart(p.id) }))
    : cfg.side.group === 'state'
      ? [...Object.keys(STATE), ''].map((k) => ({ id: 's' + k, icon: { needs: 'message-circle-question-mark', work: 'activity', wait: 'hourglass', done: 'circle-check' }[k] || 'message-circle', name: STATE[k] || 'Quiet', list: rest.filter((c) => c.state === k), drafts: k ? [] : drafts }))
      : [{ id: 'all', icon: 'message-circle', name: 'Chats', list: rest, drafts }];
  return html`<${Backs} />${pinned.length > 0 && html`<${Group} id="pin" icon="pin" name="Pinned" list=${pinned} />`}${groups.filter((g) => g.list.length || g.drafts.length).map((g) => html`<${Group} key=${g.id} ...${g}>${html`${g.drafts.map((d) => html`<${Draft} key=${d.id} d=${d} />`)}${g.list.map((c) => html`<${Row} key=${c.id} c=${c} among />${html`<${Under} c=${c} />`}`)}`}</${Group}>`)}${!all.length && !drafts.length && html`<div class="empty"><${Icon} n="message-square" s=${20} /><p>No chats</p></div>`}`;
}
const Entry = ({ on, icon, name, why, end, click, m, a, id, ctx, acts, sub, stands }) => html`<div class=${cx('row', stands, why && 'two', on && 'on', sub && 'sub')} onContextMenu=${ctx}><button type="button" onClick=${click}>${m ? html`<${Print} m=${m} a=${a} s=${17} />` : html`<${Icon} n=${icon} />`}<span class="name"><span>${name}</span>${why && html`<small>${why}</small>`}</span>${end && html`<span class="end">${end}</span>`}</button>${acts}</div>`;

// ---------- the other lists ----------
/** Every session of the app, newest first, with its chats under their folders, as in Chats. Or only one of the two. */
function HistoryList() {
  const today = CHATS.filter((c) => c.in === 'history' && !c.seed_ && c.when === 'Today' && !c.asleep && !c.under), away = CHATS.filter((c) => c.asleep);
  const past = cfg.side.past, gone_ = (x) => { const c = chatOf(x.id); return GONE.has(x.id) || (c && c.in !== 'history'); };
  const line = (x) => { const c = chatOf(x.id); if (gone_(x)) return null; return html`<${Entry} key=${x.id} m=${x.m} a=${x.a} name=${c?.title || x.title} why=${past === 'session' && projectOf(x.p).name} end=${past === 'folder' && x.day_ && html`<small>${x.day_}</small>`} on=${S.page === 'chat' && S.chat === x.id} click=${() => seeOld(x, { focus: false })} ctx=${(e) => { oldChat(x); menuHere('chat', e, { c: x.id }); }} acts=${html`<${IB} n="inbox" s=${14} t="Back to Chats" c="act" click=${() => { bringBack(oldChat(x)); }} />`} />`; };
  // The folders of some chats, in the order of the projects.
  const folders = (id, list, count) => PROJECTS.map((p) => [p, list.filter((x) => x.p === p.id && !gone_(x))]).filter(([, l]) => l.length).map(([p, l]) => html`<${Group} key=${id + p.id} id=${id + p.id} icon=${p.icon} name=${p.name} note=${count ? l.length : pcOf(p.id)}>${l.map(line)}</${Group}>`), inside = (id, list) => (past === 'both' ? folders(id, list) : list.map(line)), short = (day) => day.replace(/,? \d+:\d+.*/, '');
  return html`${away.length > 0 && html`<${Group} id="haway" icon="alarm-clock" name="Snoozed" note=${away.length} box>${away.map(line)}</${Group}>`}
    ${past === 'folder' ? folders('hf', [...today.map((c) => ({ id: c.id, p: c.p, m: c.m, a: c.a, title: c.title, day_: 'Today' })), ...SESSIONS.flatMap((d) => d.list.map((x) => ({ ...x, day_: short(d.day) })))], true) : html`${today.length > 0 && html`<${Group} id="hnow" name="This session" note=${today.length} days>${inside('hn', today)}</${Group}>`}
    ${SESSIONS.map((d, i) => d.list.length > 0 && html`<${Group} key=${d.id} id=${'h' + d.id} name=${d.day} note=${d.list.length} days open=${i < 2}>${inside('h' + d.id, d.list)}</${Group}>`)}`}
    <button type="button" class="older" onClick=${() => { moreSessions(3); draw(); }}>Show older<small>${(OLDER - SESSIONS.reduce((n, d) => n + d.list.length, 0)).toLocaleString('en-US')}</small></button>`;
}
const runLight = { needs: { state: 'needs', why: 'Waits for you' }, work: { state: 'work', why: 'Running' }, bad: { state: 'needs', bad: true, why: 'Failed' }, held: { state: 'wait', why: 'Paused' } };
const LISTED = {
  chats: ChatList, history: HistoryList,
  flows: () => html`<section class="group">${FLOWS.map((f) => { const r = f.runs[0], subs = CHATS.filter((c) => c.flow === f.id && c.run); return html`<${Entry} key=${f.id} icon=${f.dynamic ? 'target' : 'workflow'} name=${f.name} why=${{ needs: 'Waits for you', work: 'Running', held: 'Paused', bad: 'Failed' }[r?.state] || [r ? `Ran ${r.at.replace(/^Today /, '')}` : 'Never ran', ...startsOf(f).filter((n) => n.set.by === 'time' && !n.off).map((n) => nextTimes(n, 1)[0]).filter(Boolean).slice(0, 1).map((t) => `next ${/^T/.test(t) && !/^T(ue|hu)/.test(t) ? t.toLowerCase() : t}`)].join(', ')} on=${S.page === 'flow' && S.flow === f.id} click=${() => go('flow', { flow: f.id, run: '', node: '' })} ctx=${(e) => menuHere('flowrow', e, { f: f.id })} stands=${r && runLight[r.state] && standing(runLight[r.state])} end=${r && runLight[r.state] && html`<${Light} c=${runLight[r.state]} />`} />${subs.map((c) => html`<${Row} key=${c.id} c=${c} sub />`)}`; })}</section><button type="button" class="older" onClick=${() => dialog('newflow')}><${Icon} n="plus" s=${14} />New workflow</button>`,
  screens: () => { const groups = [...new Set([...SCREEN_LIST.map((s) => s.group), ...(S.opts.groups || [])])].sort((a, b) => (a ? 0 : 1) - (b ? 0 : 1)); return html`${groups.map((g) => { const list = SCREEN_LIST.filter((s) => s.group === g), rows = list.map((s) => html`<${Entry} key=${s.id} icon=${s.icon || 'layout-dashboard'} name=${s.name} on=${S.page === 'screen' && S.screen === s.id} click=${() => go('screen', { screen: s.id })} ctx=${(e) => menuHere('screenrow', e, { s: s.id })} end=${html`${!PLACES[s.on].here && html`<small>${PLACES[s.on].name}</small>`}${jobOf(s.id) && html`<i class="light work" />`}`} />`); return g ? html`<${Group} key=${'g' + g} id=${'g' + g} icon="folder" name=${g} act=${html`<${IB} n="ellipsis" s=${14} t="Group" c="act" click=${(e) => menu('screengroup', e, { g, end: true })} />`}>${rows.length ? rows : html`<p class="none in-group">Empty</p>`}</${Group}>` : html`<section class="group" key="none">${rows}</section>`; })}<button type="button" class="older" onClick=${() => dialog('name', { title: 'New group', value: '', yes: 'Create', run: (v) => { (S.opts.groups ||= []).push(v); draw(); } })}><${Icon} n="plus" s=${14} />New group</button>`; },
};
/** The wires between chats: a message runs from the one that writes to the one that reads. */
function Wires() {
  const el = useRef();
  useLayoutEffect(() => {
    const host = el.current?.parentElement; if (!host) return;
    const y = (id) => { const c = chatOf(id), row = host.querySelector(`[data-chat="${id}"]`) || host.querySelector(`[data-group="${c?.pin ? 'pin' : 'p' + c?.p}"] > header`); if (!row) return null; const a = row.getBoundingClientRect(), b = host.getBoundingClientRect(), k = b.width / host.offsetWidth || 1; return (a.top + Math.min(a.height, 34) / 2 - b.top) / k; };
    for (const node of el.current.children) { const w = S.wires.find((x) => x.id === node.dataset.id), a = w && y(w.from), b = w && y(w.to); if (a == null || b == null || Math.abs(a - b) < 4) { node.hidden = true; continue; } node.hidden = false; const h = Math.abs(a - b); node.style.cssText = `top:${Math.min(a, b)}px;height:${h}px;--h:${h}px;--t:${w.t.toFixed(2)}`; node.classList.toggle('up', b < a); }
    // The light over names at work comes to each by the place of its line in the list.
    host.querySelectorAll('.group > header, .row').forEach((line, place) => { if (line.matches('.is-work')) line.style.setProperty('--place', place); });
  });
  return html`<div class="wires" ref=${el} aria-hidden="true">${cfg.row.wire && S.wires.map((w) => html`<i class="wire" key=${w.id} data-id=${w.id}><b /></i>`)}</div>`;
}
/** The list of Settings, in the place of the chats while one is there: under Look and behavior the parts to customize. */
function SettingsList() {
  const q = (S.findSetting || '').trim().toLowerCase(), at = SETTINGS.find((s) => s.id === S.setting) || SETTINGS[0], { list, parts } = soughtSettings(q);
  const meant = () => { const sought = (S.findSetting || '').trim().toLowerCase(), named = namedSetting(sought); if (named) return customizeAt(named); const f = soughtSettings(sought), there = at.id === 'look' && f.parts ? f.parts.includes(D.part) : f.list.includes(at); if (f.list.length && !there) { S.setting = f.list[0].id; if (S.setting === 'look' && f.parts) return choosePart_(f.parts[0]); } draw(); };
  // As narrow as a phone its page would take the place of the list: it comes once one is through.
  const seeks = (e) => { S.findSetting = e.currentTarget.value; if (S.w < 640) return draw(); meant(); }, chooses = (e) => { if (e.key !== 'Enter' || !list.length) return; meant(); set({ deep: true }); };
  return html`<div class="set-side"><button type="button" class="set-back" title="Back" onClick=${leaveSettings}><${Icon} n="arrow-left" s=${15} /><span>Settings</span><kbd>Esc</kbd></button>
    <nav class="set-list scroll" aria-label="Settings"><input class="field" type="search" placeholder="Find a setting" aria-label="Find a setting" value=${S.findSetting || ''} onInput=${seeks} onKeyDown=${chooses} />
      ${list.map((s) => { const on = at.id === s.id, look = s.id === 'look'; return html`<button type="button" key=${s.id} class=${on ? (look ? 'is-open' : 'on') : ''} aria-expanded=${look ? on : undefined} onClick=${() => (look ? customize(D.part) : go('settings', { setting: s.id }))}><${Icon} n=${s.icon} /><span>${s.name}</span></button>${look && (parts || on) && html`<${PartEntries} list=${parts || NAMED_PARTS} />`}`; })}${!list.length && html`<p class="none">Nothing found.</p>`}</nav></div>`;
}
/** What stands at the side: Settings has its list there, whether one of chats is there otherwise or not. */
const sideKind = () => (S.page === 'settings' ? 'list' : cfg.side.kind);
function Side() {
  const rail = sideKind() === 'rail' && S.w >= 640, List = LISTED[S.list] || ChatList, foot = S.update === 'ready' && html`<button type="button" class="restart" onClick=${() => restart()}><${Icon} n="refresh-cw" s=${14} />Restart to update</button>`;
  if (rail) return html`<aside class="side rail" data-part="sidebar"><button type="button" class="logo" title="Now" onClick=${() => go('now')}><${Brand} /></button><${IB} n="search" t=${`Search or run (${keyOf('search')})`} click=${() => palette()} /><${IB} n="plus" t=${`New chat (${keyOf('new')})`} click=${() => newStart()} />
      <div class="scroll"><div class="rows"><${Wires} />${chats().filter((c) => !c.under && !c.flow && !c.hidden).map((c) => html`<button type="button" key=${c.id} data-chat=${c.id} class=${cx('peg', S.chat === c.id && S.page === 'chat' && 'on')} aria-label=${c.title} onPointerEnter=${(e) => peekOn(e, c.id)} onPointerLeave=${peekOff} onContextMenu=${(e) => menuHere('chat', e, { c: c.id })} onClick=${() => openChat(c.id)}><${Print} m=${c.m} a=${c.a} s=${22} /><${Light} c=${c} /></button>`)}</div></div>
      <${IB} n="rotate-ccw-clock" t="History" click=${(e) => menu('raillist', e, { list: 'history' })} /><${IB} n="settings" t="Settings" on=${S.page === 'settings'} click=${PRESS.settings} /></aside>`;
  return html`<aside class=${cx('side', sideKind() === 'hidden' && S.w >= 640 && 'drawer')} data-part="sidebar">
    <div class="side-top"><button type="button" class="logo" title="Now" aria-label="Now" onClick=${() => go('now')}><${Brand} /></button>
      ${cfg.side.find === 'field' ? html`<button type="button" class="find" onClick=${() => palette()}><${Icon} n="search" s=${15} /><span>Search or run</span><kbd>${keyOf('search')}</kbd></button>` : html`<span class="wordmark"><b>agent</b>studio</span><${IB} n="search" t=${`Search or run (${keyOf('search')})`} click=${() => palette()} />`}
      <${IB} n="plus" t=${`New chat (${keyOf('new')})`} on=${S.page === 'start' ? true : undefined} click=${() => newStart()} /></div>
    ${cfg.side.lights && html`<${Fleet} />`}
    ${S.page === 'settings' ? html`<${SettingsList} />` : html`<div class="lists" role="tablist" aria-label="Lists" data-part="lists">${cfg.lists.map((id) => html`<button type="button" role="tab" key=${id} data-key=${id} aria-selected=${S.list === id} title=${LISTS[id].name} onClick=${() => set({ list: id, peek: null })}><span>${LISTS[id].name}</span><${Icon} n=${LISTS[id].icon} s=${15} /></button>`)}</div>
    <div class="scroll" onScroll=${() => S.peek && set({ peek: null })}><div class="rows"><${Wires} /><${List} /></div></div>`}
    ${foot}<footer class="foot" data-part="footer"><${Bar} id="foot" list=${cfg.foot} /></footer></aside>`;
}
/** A short look at a chat without opening it: its whole name, what it does, and what it has left. */
function Peek() {
  const p = S.peek, c = chatOf(p.id), el = useRef();
  useLayoutEffect(() => { const box = el.current, all = box.offsetParent, right = p.x + p.w + 10; box.style.left = (right + box.offsetWidth < all.offsetWidth ? right : p.x - box.offsetWidth - 10) + 'px'; box.style.top = clamp(p.y - 6, 8, all.offsetHeight - box.offsetHeight - 8) + 'px'; });
  if (!c) return null; const d = doing(c), a = ACCOUNTS[c.a], l = tightest(a, c.m), line = lastLine(c);
  return html`<div class="peek" ref=${el} role="tooltip"><b>${c.title}</b><p class="peek-now"><${Light} c=${c} /><span>${c.run ? `${d.verb} ${d.what}` : c.why || 'Quiet'}</span>${c.run && html`<time>${time(c.since)}</time>`}</p>${line && html`<p class="peek-says"><${Rich} text=${line} /></p>`}<dl><div><dt>${projectOf(c.p).name}</dt><dd>${pcOf(c.p) || 'This computer'}</dd></div><div><dt><${Dot} a=${c.a} /> ${a.name}</dt><dd>${l && html`${l.name} ${Math.round(l.used)}%, <${ByPace} l=${l} />`}</dd></div><div><dt>${MODELS[c.m].name}, ${c.lvl}</dt><dd>${tokens(c.ctx)} of 400K</dd></div></dl></div>`;
}

// ---------- the tabs above ----------
const tabNames = { now: ['Now', 'inbox'], usage: ['Usage', 'chart-column'], settings: ['Settings', 'settings'], start: ['New chat', 'pencil'], compare: ['Comparison', 'columns-3'] };
function tabView(t) {
  if (t.page === 'chat') { const c = chatOf(t.sub || t.chat); return c ? { name: c.title, mark: c.runs ? html`<${Icon} n="columns-3" s=${15} />` : html`<${Mark} x=${c} a=${cfg.row.account ? c.a : undefined} s=${16} />`, end: html`<${Light} c=${c} />` } : { name: 'Gone', mark: html`<${Icon} n="message-circle" s=${15} />` }; }
  if (t.page === 'flow') { const f = FLOWS.find((x) => x.id === t.flow), r = f?.runs[0]; return { name: f?.name || 'Workflow', mark: html`<${Icon} n=${f?.dynamic ? 'target' : 'workflow'} s=${15} />`, end: r && runLight[r.state] && html`<${Light} c=${runLight[r.state]} />` }; }
  if (t.page === 'screen') { const s = SCREEN_LIST.find((x) => x.id === t.screen); return { name: s?.name || 'Screen', mark: html`<${Icon} n=${s?.icon || 'layout-dashboard'} s=${15} />`, end: s && jobOf(s.id) && html`<i class="light work" />` }; }
  if (t.page === 'result') return { name: RESULTS[t.result]?.name, mark: html`<${Icon} n="app-window" s=${15} />` };
  const [name, icon] = tabNames[t.page] || ['Page', 'app-window']; return { name: t.page === 'start' && written(S.start) ? draftName(S.start) : name, mark: html`<${Icon} n=${icon} s=${15} />` };
}
const WinKeys = () => S.w >= 640 && html`<span class="winkeys" aria-hidden="true"><i /><i /><i /></span>`;
/** What counts the tabs out of sight at an end of the strip, with the light of one that needs its reader or ended: a press lists them. */
const lampOf = (t) => (t.page === 'chat' ? chatOf(t.sub || t.chat) : t.page === 'flow' ? runLight[FLOWS.find((f) => f.id === t.flow)?.runs[0]?.state] : null);
function Out({ list, side, bare }) {
  if (!list.length) return null; const kind = 'tabs-' + side, lamps = list.map(lampOf).filter(Boolean), lamp = lamps.find((c) => c.state === 'needs') || lamps.find((c) => c.state === 'done'), last = side === 'after';
  return html`<div class=${cx('tt-end', last && 'last', bare && 'bare')}><button type="button" class="tt-more" aria-haspopup="menu" aria-expanded=${S.menu?.kind === kind} aria-label=${many(list.length, 'more tab')} title=${many(list.length, 'more tab')} onClick=${(e) => menu(kind, e, { ids: list.map((t) => t.id), end: last })}>${!last && html`<${Icon} n="chevron-left" s=${13} />`}${lamp && html`<${Light} c=${lamp} />`}${list.length}${last && html`<${Icon} n="chevron-right" s=${13} />`}</button></div>`;
}
/** The tabs, as wide as one another by the room and their number alone. Past the narrowest they scroll with the wheel, and the one that shows comes into sight, clear of what counts the others. */
function TopTabs() {
  const el = useRef(), way = useRef({ to: 0, now: 0, run: 0, of: '', seen: true }).current, [out, setOut] = useState([0, 0]), [wait, setWait] = useState(0), [wide, setWide] = useState(0), n = S.tabs.length;
  const lies = () => { const all = el.current, one = all.firstElementChild.firstElementChild, w = one ? boxOf(one).w : 0, view = all.clientWidth, spare = Math.max(0, (view - w) / 2); return { w, view, spare, x: all.scrollLeft, most: Math.max(0, all.scrollWidth - view), left: (i) => i * (w + 2) }; };
  const shows = (past) => { const { w, view, spare, most, left } = lies(), i = S.tabs.findIndex((t) => t.id === S.tab), beside = Math.min(w * 0.6, spare); return i < 0 ? past : clamp(Math.min(Math.max(past, left(i) + w + beside - view), left(i) - beside), 0, most); };
  const count = () => { const { w, view, spare, x, most, left } = lies(), over = Math.min(w * 0.5, spare), enough = Math.min(w, view - over * 2) / 2, past = way.run ? way.to : x; let a = 0, b = 0; if (x > 1.5) while (a < n && left(a) + w - x - over < enough) a++; if (x < most - 1.5) while (b < n - a && view - over - left(n - 1 - b) + x < enough) b++; way.seen = Math.abs(shows(past) - past) <= 1.5; setOut((o) => (o[0] === a && o[1] === b ? o : [a, b])); };
  const glide = (to) => { way.to = to; way.now = el.current.scrollLeft; cancelAnimationFrame(way.run); const move = () => { if (!el.current) return; const by = way.to - way.now, done = Math.abs(by) < 1 || QUIET || own.motion === 'off'; way.now = done ? way.to : way.now + by * 0.22 + Math.sign(by) * 0.6; el.current.scrollLeft = way.now; way.run = done ? 0 : requestAnimationFrame(move); }; move(); };
  useLayoutEffect(() => { const of = `${S.tab} ${S.page} ${S.chat} ${S.sought}`, past = way.run ? way.to : el.current.scrollLeft, to = shows(past); if (Math.abs(to - past) > 1.5 && (way.of !== of || way.seen)) glide(to); way.of = of; count(); }, [S.tab, S.page, S.chat, S.sought, n, wide, wait]);
  useEffect(() => { const sees = new ResizeObserver(() => el.current && setWide(el.current.clientWidth)); sees.observe(el.current); return () => sees.disconnect(); }, []);
  useEffect(() => { const all = el.current, strip = all.parentElement, turn = (e) => { const by = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY, most = all.scrollWidth - all.clientWidth, to = clamp((way.run ? way.to : all.scrollLeft) + by, 0, most); if (most < 1 || (!way.run && Math.abs(to - all.scrollLeft) < 1)) return; e.preventDefault(); glide(to); }; strip.addEventListener('wheel', turn, { passive: false }); return () => strip.removeEventListener('wheel', turn); }, []);
  const close = (t, e) => { if (e?.detail) { const { w, view, x } = lies(), last = S.tabs.at(-1) === t; closeTab(t); const gone = !S.tabs.includes(t), past = Math.max(0, x - (last && gone ? w + 2 : 0)); return setWait({ w, after: past > 1.5 ? Math.max(0, past + view - (S.tabs.length * (w + 2) - 2)) : 0 }); } closeTab(t); }, bare = el.current && lies().spare + 1.5 < lies().w * 0.6;
  return html`<div class="toptabs" data-part="tabs" onPointerLeave=${() => wait && setWait(0)}>${sideKind() === 'hidden' && html`<${ToList} />`}<${BackWay} /><div class="tt-strip"><div class="tt" role="tablist" aria-label="Open" ref=${el} onScroll=${count}><div class="tt-row" style=${`--count:${n}${wait ? `;--tab:${wait.w}px;--after:${wait.after}px` : ''}`}>${S.tabs.map((t) => { const v = tabView(t), on = t.id === S.tab; return html`<div class=${cx('tt-tab', on && 'on', !stays(t) && own.do.row !== 'same' && 'passing', S.moving === t.id && 'moving')} key=${t.id} data-key=${t.id} onContextMenu=${(e) => menuHere('tab', e, { t: t.id })}><button type="button" role="tab" aria-selected=${on} title=${v.name} onPointerDown=${(e) => dragAmong(e, '.tt-tab', t.id, () => S.tabs, () => {})} onClick=${() => !justDropped() && openTab(t)} onDblClick=${() => { t.used = true; if (t.page === 'chat') set({ naming: true }); else draw(); }} onMouseDown=${calmMiddle} onAuxClick=${(e) => e.button === 1 && close(t, e)}>${v.mark}<span>${v.name}</span>${stays(t) && own.do.row === 'same' && html`<${Icon} n="pin" s=${13} c="tt-pin" />`}${v.end}</button><${IB} n="x" s=${13} t="Close" c="tt-x" click=${(e) => close(t, e)} /></div>`; })}</div></div><${Out} list=${S.tabs.slice(0, out[0])} side="before" bare=${bare} /><${Out} list=${S.tabs.slice(n - out[1])} side="after" bare=${bare} /></div><${IB} n="plus" s=${15} t="New tab" c="tt-new" click=${() => { setWait(0); newStart(undefined, { tab: true }); }} /><span class="gap" /><${WinKeys} /></div>`;
}
MENUS['tabs-before'] = MENUS['tabs-after'] = ({ m }) => { const list = S.tabs.filter((t) => m.ids.includes(t.id)); if (!list.length) setTimeout(() => set({ menu: null })); return list.map((t) => { const v = tabView(t); return html`<div class="tl" key=${t.id} onMouseDown=${calmMiddle} onAuxClick=${(e) => e.button === 1 && closeTab(t)}><button type="button" class="item" role="menuitemradio" aria-checked=${t.id === S.tab} onClick=${() => { set({ menu: null }); openTab(t); }}>${v.mark}<span>${v.name}</span>${v.end}</button><${IB} n="x" s=${13} t="Close" c="tl-x" click=${() => closeTab(t)} /></div>`; }); };

// ---------- the head of a page ----------
function Naming({ c }) {
  const el = useRef(), was = useRef(c.title), [text, setText] = useState(c.title);
  useLayoutEffect(() => { el.current.focus({ preventScroll: true }); el.current.select(); }, []);
  return html`<span class="named renames"><span class="unseen">${text}</span><span class="types"><input style=${{ width: '100%', padding: '0 10px 0 0', border: 0, outline: 0, background: 'none', color: 'inherit', font: 'inherit' }} onInput=${(e) => setText(e.currentTarget.value)} defaultValue=${was.current} aria-label="Name of the chat" ref=${el} onKeyDown=${(e) => { if (e.key === 'Escape') e.currentTarget.value = was.current; if (e.key === 'Enter' || e.key === 'Escape') { e.stopPropagation(); e.currentTarget.blur(); } }} onBlur=${(e) => { if (e.currentTarget.value.trim()) c.title = e.currentTarget.value.trim(); set({ naming: false }); }} /></span></span>`;
}
/** The way to the list where no sidebar stands: back on a phone, over the page elsewhere. */
const ToList = () => (S.w < 640 ? html`<${IB} n="arrow-left" t="Back" click=${() => set({ deep: false })} />` : sideKind() === 'hidden' && html`<${IB} n="menu" t="Chats" on=${S.drawer || undefined} click=${() => set({ drawer: !S.drawer })} />`);
const ends = () => !tabbed() && html`<${WinKeys} />`;
function Head() {
  const c = chatOf(), p = projectOf(c.p), phone = S.w < 640, pc = pcOf(c.p), flow = c.flow && FLOWS.find((f) => f.id === c.flow);
  return html`<header class="head" data-part="header" onContextMenu=${(e) => menuHere('part', e, { part: 'header' })}>${!tabbed() && html`<${ToList} /><${BackWay} />`}
    <div class="title">${cfg.headProject && html`<button type="button" class="where" title=${p.path || 'No folder'} onClick=${(e) => menu('project', e, { c: c.id })}><${Icon} n=${p.icon} s=${15} /><span>${pc && !phone ? `${pc} / ` : ''}${p.name}</span></button><em>/</em>`}
      ${S.naming ? html`<${Naming} c=${c} />` : html`<button type="button" class="named" title=${`${c.title}. Press to rename`} onClick=${() => set({ naming: true })}>${c.title}</button>`}
      ${!phone && (c.branch !== 'main' || c.worktree) && c.p && html`<button type="button" class="branch-chip" title=${c.worktree ? `Worktree, on ${c.branch}` : `On ${c.branch}`} onClick=${(e) => menu('branch', e, { c: c.id })}><${Icon} n=${c.worktree ? 'folder-git-2' : 'git-branch'} s=${13} /><span>${c.branch}</span></button>`}
      ${flow && !phone && html`<button type="button" class="branch-chip" onClick=${() => go('flow', { flow: flow.id })}><${Icon} n="workflow" s=${13} /><span>${flow.name}</span></button>`}</div>
    <${Bar} id="head" list=${(phone ? ['more', 'panel'] : cfg.head).filter((x) => !c.runs || !['panel', 'pr'].includes(x))} />${ends()}</header>`;
}
const PageHead = ({ name, icon, children }) => html`<header class="head">${!tabbed() && html`<${ToList} /><${BackWay} />`}<div class="title">${icon && html`<${Icon} n=${icon} s=${15} />`}<b class="named">${name}</b></div>${children}${ends()}</header>`;

// ---------- menus of lists, rows, tabs and parts ----------
const Customize = ({ part }) => html`<hr /><${Item} icon="paintbrush" name="Customize this" click=${() => customize(part)} />`;
MENUS.chat = ({ m }) => {
  const c = chatOf(m.c), here = S.page === 'chat' && S.chat === c.id, open = (fn) => () => { if (!here) openChat(c.id, { focus: false }); fn(); }, old = c.in === 'history', tree = CHATS.some((x) => x.worktree && x.id === c.id);
  return html`${!here && tabbed() && html`<${Item} icon="app-window" name="Open in a tab" click=${() => openChat(c.id, { tab: true })} /><hr />`}<${Item} icon="pencil" name="Rename" keys="F2" click=${open(() => set({ naming: true }))} /><${Item} icon="pin" name=${c.pin ? 'Unpin' : 'Pin'} click=${() => { c.pin = !c.pin; draw(); }} /><${Item} icon="alarm-clock" name="Snooze" off=${!!c.run} click=${() => snooze(c.id)} /><${Item} icon=${old ? 'inbox' : 'archive'} name=${old ? 'Back to Chats' : 'Move to history'} off=${!!c.run} keys=${old ? undefined : keyOf('away')} click=${() => (old ? bringBack(c) : archive(c.id))} /><hr />
    <${Item} icon="git-fork" name="Fork" off=${!c.replies} click=${() => fork(c)} /><${Item} icon="workflow" name="Make a workflow" click=${() => dialog('newflow', { from: c.id })} /><${Item} icon="undo-2" name="Rewind" off=${!!c.run} click=${open(() => dialog('rewind', { c: c.id }))} /><hr />
    <${Item} icon="search" name="Find in chat" keys=${keyOf('find')} click=${open(PRESS.find)} /><${Item} icon="clock" name="Time and cost" click=${open(PRESS.time)} /><${Item} icon="book-open" name="What the model reads" click=${open(PRESS.context)} /><${Item} icon="sliders-horizontal" name="Instructions" click=${open(PRESS.instructions)} />${here && html`<${Item} icon="list-checks" name="Its work to read" on=${own.chat.work === 'read' || undefined} click=${() => change((x) => { x.chat.work = x.chat.work === 'read' ? 'steps' : 'read'; })} />`}<hr />
    ${tree && html`<${Item} icon="folder-git-2" name="Remove worktree" off=${!!c.run} click=${() => dialog('tree', { c: c.id })} />`}<${Item} icon="trash" name="Delete" danger click=${() => remove(c)} />${m.anchor ? null : html`<${Customize} part=${m.part || 'row'} />`}`;
};
MENUS.project = ({ m }) => { const c = chatOf(m.c), p = projectOf(c.p); return html`${p.path && html`<div class="menu-note"><code>${p.path}</code></div>`}<${Item} icon="plus" name=${p.id ? `New chat in ${p.name}` : 'New chat'} click=${() => newStart(p.id)} />${p.path && html`<${Item} icon="copy" name="Copy the path" click=${() => copyText(p.path)} /><${Item} icon="folder" name="Show in Explorer" click=${() => tell('Explorer opens at the folder.')} />`}`; };
MENUS.makeflow = () => html`<${Item} icon="workflow" name="Static" note="The same steps each time" click=${() => dialog('newflow', { from: S.chat })} /><${Item} icon="target" name="Dynamic" note="A goal, worked out as it goes" click=${() => dialog('newflow', { from: S.chat, dynamic: true })} />`;
MENUS.tab = ({ m }) => { const t = S.tabs.find((x) => x.id === m.t); return html`<${Item} icon="pin" name=${stays(t) ? 'Kept open' : 'Keep open'} on=${stays(t) || undefined} click=${() => { const on = !stays(t); t.keep = on; t.used &&= on; draw(); }} /><${Item} icon="x" name="Close" keys=${keyOf('close')} click=${() => closeTab(t)} /><${Item} icon="layers" name="Close the others" off=${S.tabs.length < 2} click=${() => { S.tabs = [t]; openTab(t); }} /><hr /><${Item} icon="eye" name="No tabs above" click=${() => change((c) => { c.top.tabs = false; })} />`; };
MENUS.part = ({ m }) => html`<${Item} icon="paintbrush" name="Customize this" click=${() => customize(m.part)} />`;
MENUS.raillist = () => html`<div class="menu-list wide">${SESSIONS.slice(0, 3).flatMap((d) => [html`<h5>${d.day}</h5>`, ...d.list.map((h) => html`<${Item} key=${h.id} name=${h.title} note=${projectOf(h.p).name} click=${() => seeOld(h)}><${Print} m=${h.m} a=${h.a} s=${16} /></${Item}>`)])}</div>`;
async function copyText(text) { try { await navigator.clipboard.writeText(text); tell('Copied.'); } catch { tell('This page may not use the clipboard.'); } }
