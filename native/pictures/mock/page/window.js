// Puts the window on the page: its size, its keys and its clock.
const FIRST = clone({ ACCOUNTS, PRS, RESULTS, FLOWS, SCREEN_LIST, TEMPLATES, SKILLS, SERVERS, PLUGINS, PROJECTS, PLACES, SESSIONS, TICKETS, TREES });
/** The sample world as it was. The look and the behavior stay unless they are told to go too. */
function startOver(all) {
  const was = clone(FIRST), into = (list, from) => list.splice(0, list.length, ...from);
  for (const [o, from] of [[ACCOUNTS, was.ACCOUNTS], [PRS, was.PRS], [RESULTS, was.RESULTS], [PLACES, was.PLACES]]) { for (const k of Object.keys(o)) delete o[k]; Object.assign(o, from); }
  for (const [l, from] of [[FLOWS, was.FLOWS], [SCREEN_LIST, was.SCREEN_LIST], [TEMPLATES, was.TEMPLATES], [SKILLS, was.SKILLS], [SERVERS, was.SERVERS], [PLUGINS, was.PLUGINS], [PROJECTS, was.PROJECTS], [SESSIONS, was.SESSIONS], [TICKETS, was.TICKETS], [TREES, was.TREES]]) into(l, from);
  OUTSIDE.forEach((x) => delete x.in); GONE.clear(); JOBS.splice(1); drawn.clear(); const looks = S.opts.looks;
  SUBS.clear(); Object.assign(S, { page: 'chat', chat: 'tide', sub: undefined, list: 'chats', deep: true, menu: null, dialogs: [], palette: null, toast: null, peek: null, folded: {}, shown: {}, find: null, naming: false, opts: { looks }, power: false, update: '', run: '', node: '', scope: 'reply', scopeOf: undefined, off: false, tabs: [{ id: 't0', page: 'chat', chat: 'tide', used: true }, { id: 't1', page: 'chat', chat: 'map', used: true }], tab: 't0' });
  if (all) { own = clone(DEFAULT); past = []; ahead = []; looked(); } makeWorld(); draw();
}
/** What a key does. The names are those the reader chose. */
const RUNS = {
  search: () => palette(), new: () => newStart(), now: () => go('now'), back: goBackOne, panel: () => S.page === 'chat' && togglePanel(), find: () => S.page === 'chat' && PRESS.find(), plan: () => PRESS.mode(),
  next: () => stepChat(1), prev: () => stepChat(-1), needs: () => { const l = lit('needs'), i = l.findIndex((c) => c.id === S.chat && S.page === 'chat'); const c = l[(i + 1) % l.length]; c ? openChat(c.id) : tell('Nothing needs you.'); }, away: () => { const c = chatOf(); if (S.page === 'chat' && c && !c.run && c.in === 'chats') archive(c.id); }, close: () => { const t = S.tabs.find((x) => x.id === S.tab); if (t && tabbed()) closeTab(t); },
};
const stepChat = (d) => { const l = chats().filter((c) => !c.under && !c.hidden && !c.flow), rows = [...mount.querySelectorAll('.side .row[data-chat]')].map((r) => r.dataset.chat), list = rows.length ? rows : l.map((c) => c.id), i = list.indexOf(S.chat); openChat(list[(i + d + list.length) % list.length]); };
function pressed(e) {
  if (S.opts.keying) return takeKey(e);
  const inside = mount.contains(document.activeElement), el = document.activeElement, typing_ = (/^(INPUT|TEXTAREA)$/.test(el?.tagName) && !/checkbox|range|radio/.test(el.type || '')) || !!el?.isContentEditable, box = inside && typing_;
  if (e.key === 'Escape') {
    if (S.menu) set({ menu: null }); else if (S.palette) set({ palette: null }); else if (S.dialogs.length) { const d = S.dialogs.at(-1); if (d.kind === 'countdown') { S.power = false; } shut(); } else if (S.find) set({ find: null }); else if (S.sheet) set({ sheet: false }); else if (S.drawer) set({ drawer: false }); else if (S.page === 'settings' && el?.matches?.('.set-list .field') && S.findSetting) { S.findSetting = ''; draw(); } else if (S.page === 'settings' && (!typing_ || el.matches('.set-list .field'))) leaveSettings(); else return; e.preventDefault(); return;
  }
  if (!S.visible) return; const k = sayKey(e), id = Object.keys(KEYS).find((x) => keyOf(x) === k);
  if (id === 'search' && !S.dialogs.length) { e.preventDefault(); return S.palette ? set({ palette: null }) : palette(); }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z' && isLook() && !typing_) { e.preventDefault(); return e.shiftKey ? redo() : undo(); }
  if (S.dialogs.length || S.palette || S.menu) return; if (!inside && !S.fill && !S.wasIn) return;
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z' && S.page === 'flow' && !S.run && !typing_ && flowNow()?.before?.length) { e.preventDefault(); return unmarkFlow(flowNow()); }
  if (id && RUNS[id]) { e.preventDefault(); return RUNS[id](); }
  if (e.key === 'F2' && S.page === 'chat') { e.preventDefault(); return set({ naming: true }); }
  if (S.page === 'start' && e.altKey && /^[1-9]$/.test(e.key) && PROJECTS[+e.key - 1]) { e.preventDefault(); S.start.p = PROJECTS[+e.key - 1].id; return focusBox(); }
  if (typing_ || e.ctrlKey || e.metaKey || e.altKey) return;
  const c = S.page === 'chat' && chatOf();
  if (c?.ask?.k === 'ask' && own.do.digits && /^[1-9]$/.test(e.key)) { const b = mount.querySelectorAll('.chat [data-ask] [data-now] :is(.opts, .opts-pics) > button')[+e.key - 1]; if (b) { e.preventDefault(); return b.click(); } }
  // A letter typed anywhere in an open chat goes on in its message box.
  if (own.do.anywhere && (c || S.page === 'start') && e.key.length === 1 && /\S/.test(e.key)) { const field = mount.querySelector('.main .composer textarea'); if (field) { field.focus({ preventScroll: true }); field.setSelectionRange(field.value.length, field.value.length); } }
}
function openWindow(host) {
  mount = host;
  const fit = () => {
    const p = host.parentElement, w = p.clientWidth, z = w >= 1240 || w < 900 ? 1 : 0.9;
    const q = z * own.zoom; host.style.zoom = q; S.w = Math.round(w / q); S.h = Math.round(p.clientHeight / q); S.room = { w: S.w, h: S.h };
    if (S.w >= 640 && !S.wasWide) (S.deep = true), (S.wasWide = true); if (S.w < 640 && S.wasWide !== false) (S.wasWide = false), (S.deep = false);
    draw();
  };
  darkOut.addEventListener('change', () => draw()); document.addEventListener('look', () => { if (S.zoomed !== own.zoom) { S.zoomed = own.zoom; fit(); } });
  makeWorld(); new ResizeObserver(fit).observe(host.parentElement);
  new IntersectionObserver(([e]) => { S.visible = e.isIntersecting; }, { threshold: 0.05 }).observe(host);
  for (const k of ['click', 'input']) host.addEventListener(k, watchFlow, true);
  // The button at the side of a mouse, which the browser would go back by itself.
  for (const k of ['mousedown', 'mouseup']) host.addEventListener(k, (e) => { if (e.button !== 3) return; e.preventDefault(); if (k === 'mousedown' && !S.dialogs.length && !S.palette && !S.edit) goBackOne(); });
  addEventListener('keydown', pressed); addEventListener('pointerdown', (e) => { S.wasIn = host.contains(e.target); });
  fit();
}

// ---------- what the page can make happen ----------
const spare = () => { const c = S.page === 'chat' && chatOf(); return c && c.in === 'chats' && !c.runs ? c : lit('')[0] || chats().find((x) => !x.run) || chats()[0]; };
/** Puts beats in front of whatever the open chat does, or starts a reply with them. */
function happen(beats) { const c = spare(); if (S.page !== 'chat' || S.chat !== c.id) openChat(c.id, { focus: false }); if (c.run?.still) { c.ask && (c.ask.done = 'again'); goOn(c, beats); } else if (c.run) { c.run.beats.unshift(...beats); next(c); } else begin(c, beats); c.away = false; draw(); }
const HAPPENS = [
  ['asks', 'It asks you something', () => happen([B.think('Two ways would do.', 2), B.ask([{ ask: 'Which way should it go?', options: [['The short way', 'Less code, one more file'], ['The thorough way', 'Every place at once'], ['Both, side by side', 'And you compare']] }, { ask: 'And the tests?', several: true, options: [['Mend the old ones'], ['Write new ones'], ['Pictures of the page']] }])])],
  ['plan', 'It shows a plan', () => happen([B.think('First a plan.', 2), B.approve('How I would do it', ['Read what is there today', 'Change it in one place', 'Test it on a phone'])])],
  ['show', 'It draws a visual', () => happen([B.think('Easier to see than to say.', 2), B.show(pickFrom(['neap', 'late', 'way', 'repo'], S.opts.shows = (S.opts.shows ?? -1) + 1)), B.say('Try it: everything in it can be moved.')])],
  ['page', 'It makes a page', () => happen([B.make('tides', 214), B.say('The page is beside the chat. Press a harbour to change it.')])],
  ['pr', 'It opens a pull request', () => { Object.assign(PRS[214], { state: 'open' }); PRS[214].checks.forEach((k, i) => { k[1] = i ? 'wait' : 'run'; k[3] = 0; }); happen([B.pr(214), B.say('The pull request is open, and its checks run.')]); }],
  ['writes', 'It writes to another chat', () => { const c = spare(), free = chats().filter((x) => x.id !== c.id && !x.under && !x.flow && !x.hidden && !x.runs && x.state !== 'needs'), to = free.find((x) => x.p === c.p) || free[0]; S.list = 'chats'; happen([B.mail(to.id, 'The height of the chart has changed. Does your part still fit?', [B.read(FILES[to.p][0], 3), B.say('Read the message. It still fits.')]), B.say('The other chat knows now.')]); }],
  ['written', 'Another chat writes to it', () => { const c = spare(), from = chats().find((x) => x.id !== c.id && !x.under && !x.flow && !x.hidden && x.p === c.p) || chats().find((x) => x.id !== c.id && !x.under && !x.hidden && !x.flow); S.list = 'chats'; if (S.page !== 'chat') openChat(c.id, { focus: false }); carry(from.id, c.id, 'The readings come every ten minutes now, not every hour.', [B.think('That changes how often I ask.', 3), B.edit(FILES[c.p][0], 3, 3), B.say('Taken in: it asks every ten minutes now.')]); draw(); }],
  ['starts', 'It starts another chat', () => happen([B.start({ id: uid('sub'), title: 'Look at it on a phone', m: 'sonnet', a: leastUsed(projectOf(spare().p).on, 'Claude')?.id || 'a1', lvl: 'High', asked: 'Open the page at 390 pixels and tell me what breaks.', beats: [B.run('npm run dev', 4, ['ready on :5173']), B.web('the page at 390 pixels', [['Harbours', 'localhost:5173']], 5), B.say('Nothing breaks. The names of the hours touch below 380 pixels.')] }), B.say('Another chat looks at it on a phone meanwhile.')])],
  ['limit', 'It reaches its limit', () => { const c = spare(); happen([B.limit({ of: c.m === 'fable' && ACCOUNTS[c.a].used.fable !== undefined ? 'fable' : ACCOUNTS[c.a].used.week !== undefined ? 'week' : 'month', then: [B.say('Going on where it stopped.'), B.edit(FILES[c.p][0], 8, 2), B.say('Done, with the other account.')] })]); }],
  ['build', 'A build has to wait', () => happen([B.hold('Waits for a build slot', 24, { what: 'npm run build', by: 'readings' }), B.build('npm run build', 9), B.say('Built.')])],
  ['compact', 'It compacts', () => { const c = spare(); c.ctx = Math.max(c.ctx, 366); happen([B.compact(c.ctx), B.say('Goes on with a short memory of what was before.')]); }],
  ['fails', 'It fails', () => happen([B.run('npm run deploy', 3, ['connect ETIMEDOUT 10.0.0.7:22'], true), B.fail('The server did not answer. Nothing was changed on it.')])],
  ['ends', 'It finishes', () => { const c = spare(); if (c.run) { for (const h of c.helpers) h.t = h.secs; if (c.run.still) { c.ask.done = 'again'; goOn(c, []); } c.run.beats = [B.say('Done. Everything passes.')]; next(c); } else begin(c, [B.say('Done. Everything passes.')]); draw(); }],
  ['update', 'An update is ready', () => { S.update = 'ready'; tell('Version 2.1.1 is ready.'); }],
  ['restart', 'The app starts again', () => restart()],
];
