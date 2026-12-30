// What works for a chat: its sub-agents, each of which has a page as a chat has, and the chats its agent started. Both
// say whose they are in a line under their head, and by a small sign on the print of their model.

// ---------- a sub-agent as a chat ----------
const SUBS = new Map();
/** The sub-agent `id` as a chat of its own, made of what its chat knows of it: its task, its steps and what it found. */
function agentChat(id) {
  const up = id && CHATS.find((c) => c.crew.some((h) => h.id === id)); if (!up) return undefined;
  const h = up.crew.find((x) => x.id === id), on = !!up.run && h.t < h.secs && !h.cut, took = Math.min(h.t, h.secs), all = h.steps.length, seen = on ? Math.min(all, Math.floor((took / h.secs) * all) + 1) : all; let c = SUBS.get(id);
  if (!c) { c = newChat({ id, title: h.name, agent: true, h, under: up.id, p: up.p, m: h.m, a: up.a, lvl: 'High', in: 'aside', task: h.asked, told: [], passing: [] }); c.log.push({ k: 'reply', id: 'of-' + id, m: h.m, a: up.a, lvl: 'High', at: hm(S.clock - took), parts: [], v: 0, end: null, line: [], earlier: [] }); SUBS.set(id, c); }
  const r = c.log[0], stands = `${seen} ${on}`, says = (text) => ({ k: 'say', id: uid('s'), text, full: text, from: 0 });
  if (r.stands !== stands) {
    // What was written to it is read between two steps, or as it is about to end.
    const read = r.stands ? c.told.splice(0) : [];
    r.parts.push(...h.steps.slice(r.seen || 0, seen).map(says)); r.parts.splice(r.parts.length - (on ? 1 : 0), 0, ...read.map((x) => mine(x.text, { images: x.images })));
    if (!on && !h.cut) r.parts.push({ ...says(h.found), found: true });
    Object.assign(r, { stands, seen, v: r.v + 1, end: on ? null : { took, files: 0, add: 0, del: 0, cost: 0, how: h.cut ? 'stopped' : 'ok', n: 0, steps: null } });
  }
  r.line = [['model', 0, took]];
  return Object.assign(c, { since: took, state: on ? 'work' : '', why: on ? 'Thinking' : 'Finished', run: on ? { beats: [], b: null, t: took, add: 0, del: 0, files: new Set(), cost: 0 } : null });
}
const upOf = (c) => (c.under ? CHATS.find((x) => x.id === c.under) : null);
const openAgent = (id, how) => { const c = agentChat(id); if (!c) return; place({ page: 'chat', chat: c.under, sub: id }, how); };
/** Its sub-agents, those it started first first. */
const agentsOf = (c) => c.crew.map((h) => agentChat(h.id)).reverse(), subsOf = (c) => chats().filter((x) => x.under === c.id);
const goTo = (x) => (x.agent ? openAgent(x.id) : openChat(x.id, { focus: false }));
const backUp = () => openChat(S.sub ? S.chat : chatOf().under, { focus: false });
/** All that works under a chat, as its row lists it, with the one that shows. */
const worksFor = (c) => { const up = upOf(c); return [...agentsOf(up).filter((x) => up.helpers.includes(x.h) || x.id === c.id), ...subsOf(up)].filter((x) => x.run || x.id === c.id); };

// ---------- the sign on a print ----------
/** The print of a chat's model, with a robot on a sub-agent's and a speech bubble on that of a chat an agent started. */
const Mark = ({ x, s, a }) => { const kind = x.under && (x.agent ? 'agent' : 'chat'), print = html`<${Print} m=${x.m} a=${a} s=${s} />`; return kind ? html`<span class="signed" data-sign=${kind}>${print}<i><${Icon} n=${kind === 'agent' ? 'bot' : 'message-circle'} s=${10} /></i></span>` : print; };
/** The row of a sub-agent under its chat. */
const AgentRow = ({ c }) => { const on = S.page === 'chat' && S.sub === c.id; return html`<div class=${cx('row sub', on && 'on', c.run && 'at-work')} data-part="row" onContextMenu=${(e) => menuHere('agent', e, { a: c.id, part: 'row' })}><button type="button" aria-current=${on ? 'page' : undefined} onClick=${(e) => openAgent(c.id, { tab: e.ctrlKey || e.metaKey })} onMouseDown=${calmMiddle} onPointerUp=${(e) => e.button === 1 && openAgent(c.id, { tab: true })}><${Mark} x=${c} a=${cfg.row.account ? c.a : undefined} s=${15} /><span class="name"><span>${c.title}</span></span><span class="end">${c.run && html`${cfg.row.time && html`<time>${time(c.since)}</time>`}<${Goes} />`}</span></button></div>`; };

// ---------- the line under the head ----------
const Steps_ = ({ c }) => { const all = worksFor(c), at = all.indexOf(c), by = (n) => () => goTo(all[(at + n + all.length) % all.length]); return all.length > 1 && html`<span class="whose-steps"><${IB} n="chevron-left" s=${14} t="The one before" click=${by(-1)} /><button type="button" class="quiet" aria-haspopup="menu" title="All that works under its chat" onClick=${(e) => menu('crew', e, { a: c.id, end: true })}>${at + 1} of ${all.length}</button><${IB} n="chevron-right" s=${14} t="The next one" click=${by(1)} /></span>`; };
/** Whose it is: a sub-agent's in the accent with its robot, and in grey that of a chat, which is one like any other. */
const Whose = ({ c }) => html`<div class=${cx('whose', !c.agent && 'of-chat')}><button type="button" class="whose-back" title="Back to its chat" onClick=${backUp}><${Icon} n="arrow-left" s=${14} /><${Icon} n=${c.agent ? 'bot' : 'message-circle'} s=${15} /><b>${c.agent ? 'Sub-agent' : 'Sub-chat'}</b><span>of ${upOf(c).title}</span></button><span class="gap" /><${Steps_} c=${c} /></div>`;
const topOf = (c) => {
  const p = projectOf(c.p), pc = pcOf(c.p); if (!c.agent) return html`<${Head} />${upOf(c) && html`<${Whose} c=${c} />`}`;
  return html`<header class="head" data-part="header" onContextMenu=${(e) => menuHere('agent', e, { a: c.id, part: 'header' })}>${!tabbed() && html`<${ToList} />`}<div class="title">${cfg.headProject && html`<button type="button" class="where" title=${p.path || 'No folder'} onClick=${(e) => menu('project', e, { c: S.chat })}><${Icon} n=${p.icon} s=${15} /><span>${pc && S.w >= 640 ? `${pc} / ` : ''}${p.name}</span></button><em>/</em>`}<b class="named">${c.title}</b></div><div class="bar"><${IB} n="ellipsis" t="More" click=${(e) => menu('agent', e, { a: c.id, end: true })} /><${IB} n="panel-right" t=${`Side panel (${keyOf('panel')})`} on=${S.w < 900 ? S.sheet : panelOf().open && rightFits()} click=${togglePanel} /></div>${ends()}</header><${Whose} c=${c} />`;
};
MENUS.agent = ({ m }) => { const c = agentChat(m.a), here = S.page === 'chat' && S.sub === c.id; return html`${!here && tabbed() && html`<${Item} icon="app-window" name="Open in a tab" click=${() => openAgent(c.id, { tab: true })} />`}<${Item} icon="message-circle" name="Go to its chat" click=${() => openChat(c.under, { focus: false })} /><${Item} icon="copy" name="Copy its task" click=${() => copyText(c.task)} />${c.run && html`<hr /><${Item} icon="circle-stop" name="Stop" danger click=${() => stopAgent(c)} />`}${m.anchor ? null : html`<${Customize} part=${m.part || 'row'} />`}`; };
MENUS.crew = ({ m }) => { const c = chatOf(m.a), up = upOf(c), all = [...agentsOf(up), ...subsOf(up)], over = all.filter((x) => !x.run).sort((x, y) => (y.h || y).ended - (x.h || x).ended); return html`<div class="menu-list">${[['Sub-agents', all.filter((x) => x.run && x.agent)], ['Sub-chats', all.filter((x) => x.run && !x.agent)], ['Finished', over]].map(([name, list]) => list.length > 0 && html`<h5>${name}</h5>${list.map((x) => html`<${Item} key=${x.id} icon=${x.agent ? 'bot' : 'message-circle'} name=${x.title} on=${x.id === c.id} click=${() => goTo(x)} />`)}`)}</div>`; };
const stopAgent = (c) => { Object.assign(c.h, { cut: true, ended: S.clock }); draw(); };

// ---------- what its page shows ----------
/** A text from another agent, cut to its beginning until one asks for the rest. */
function Letter({ id, icon, says, text, end, c }) {
  const long = text.length > 420 || text.split('\n').length > 6, open = S.shown[id];
  return html`<div class="mail as-item letter-in"><${Icon} n=${icon} s=${15} /><span><small>${says}</small><span class=${cx('letter-text', long && !open && 'is-cut')}>${long && !open ? text.replace(/\s+/g, ' ') : text}</span>${long && html`<button type="button" class="quiet" aria-expanded=${!!open} onClick=${() => flipIn(c, id, !open)}>${open ? 'Show less' : 'Show all of it'}</button>`}</span>${end}</div>`;
}
const Task = ({ c }) => { const up = upOf(c); return html`<${Letter} id=${'task' + c.id} icon="bot" c=${c} text=${c.task} says=${html`Task from <button type="button" class="link" onClick=${backUp}>${up.title}</button>`} end=${html`<${Print} m=${up.m} a=${up.a} s=${17} />`} />`; };
/** Under what it came to: how long that took, and Copy. */
const Ended = ({ r }) => html`<div class="after">${r.end.how === 'stopped' && html`<span class="stopped">Stopped</span>`}<span class="took"><span>${time(r.end.took)}</span></span><span class="hovered"><${IB} n="copy" s=${14} t="Copy" click=${() => copyText(r.parts.findLast((p) => p.k === 'say')?.full || '')} /></span></div>`;

// ---------- writing to it ----------
/** What can go into its message: only what a sub-agent can read. */
const PLUS = MENUS.plus; MENUS.plus = (p) => (S.page === 'chat' && S.sub ? html`<${Item} icon="image" name="Images" keys="Ctrl V" click=${() => dialog('images')} /><${Item} icon="file-text" name="Templates" click=${() => dialog('templates')} />` : PLUS(p));
/** Under the conversation: the message box of a chat, or that of a sub-agent. */
const footOf = (c) => (c.agent ? html`<${AgentBox} c=${c} />` : html`<${Composer} c=${c} /><${Limits} e=${c} c=${c} />`);
/** Gives what is about a sub-agent to the agent of its chat, which passes it on. */
function tellChat(c, text) {
  const up = upOf(c), words = { id: uid('t'), text }, pass = { b: 'do', fn: () => { c.passing = c.passing.filter((x) => x !== words); put(up, { k: 'mail', id: uid('l'), way: 'out', with: c.id, text, at: hm() }); } };
  c.passing.push(words); const m = mine(text, { by: `About ${c.title}`, icon: 'bot' }), next_ = [B.think(`They ask ${c.title}.`, 3), pass, B.say('Passed on. No agent has read your message; this is how it would go.')];
  if (up.run) { put(up, m); up.run.beats.unshift(...next_); } else { up.log.push(m); begin(up, next_); }
}
/** The message box of a sub-agent. One at work has what is written straight, and any other through its chat. */
function AgentBox({ c }) {
  const el = useRef(), up = upOf(c), text = c.typed || '', hears = !!c.run && MODELS[c.m].agent === 'Claude', who = hears ? c : up, empty = !text.trim() && !c.images.length, stops = hears && empty;
  useLayoutEffect(() => { const box = el.current, chat = mount.querySelector('.main .chat'), top = chat?.scrollTop; box.style.height = 'auto'; box.style.height = Math.min(box.scrollHeight, 260) + 'px'; if (chat && chat.scrollTop !== top) chat.scrollTop = top; }, [text, c.id, S.w, cfg.chatText, cfg.composer]);
  useLayoutEffect(() => { if (S.focus === 'message' && !S.dialogs.length) { S.focus = ''; el.current.focus({ preventScroll: true }); } });
  const submit = () => { const said = (c.typed || '').trim(), images = c.images; if (!said && !images.length) { if (stops) stopAgent(c); return; } Object.assign(c, { typed: '', images: [], away: false }); if (hears) c.told.push({ id: uid('t'), text: said, images }); else tellChat(c, said); usedTab(); draw(); };
  const back = (x) => { c.told = c.told.filter((y) => y !== x); c.typed = [x.text, c.typed].filter(Boolean).join('\n\n'); S.focus = 'message'; draw(); };
  const waits = [...c.passing.map((x) => html`<li key=${x.id}><small>With its chat</small><span>${x.text}</span><${IB} n="arrow-right" s=${13} t="Go there" click=${backUp} /></li>`), ...c.told.map((x) => html`<li key=${x.id}><small>${c.run ? 'After this step' : 'Not read'}</small><span>${x.text}</span><${IB} n="x" s=${13} t="Back into the box" click=${() => back(x)} /></li>`)];
  return html`<form class=${`composer c-${cfg.composer}`} data-part="composer" onSubmit=${(e) => { e.preventDefault(); submit(); }} onContextMenu=${(e) => e.target.tagName !== 'TEXTAREA' && menuHere('part', e, { part: 'composer' })}>${waits.length > 0 && html`<ul class="queue">${waits}</ul>`}
    ${c.images.length > 0 && html`<div class="thumbs">${c.images.map((i, n) => html`<span key=${n}><${Pic1} i=${i} /><button type="button" aria-label="Take it out" onClick=${() => { c.images.splice(n, 1); draw(); }}>×</button></span>`)}</div>`}
    <textarea ref=${el} rows=${cfg.composer === 'tall' ? 3 : 1} value=${text} placeholder=${hears ? 'Message this sub-agent' : c.run ? 'Message it through its chat' : 'Wake it up through its chat'} aria-label="Message" onInput=${(e) => { c.typed = e.currentTarget.value; draw(); }} onKeyDown=${(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); if (!empty) submit(); } }} />
    <div class="tools"><${Bar} id="tools" list=${cfg.tools.filter((t) => ['plus', 'attach', 'templates'].includes(t))} />${!hears && html`<span class="whose-to"><${Icon} n="message-circle" s=${14} /><span>To ${up.title}</span></span>`}<span class="gap" /><span class="engine still"><${Print} m=${who.m} a=${who.a} s=${17} /><span>${MODELS[who.m].name}</span><${LevelMark} e=${who} /></span>
      <button type="submit" class=${cx('send', stops && 'stop')} disabled=${empty && !stops} title=${stops ? 'Stop' : 'Send'} aria-label=${stops ? 'Stop' : 'Send'}><${Icon} n=${stops ? 'circle-stop' : 'arrow-up'} /></button></div></form>`;
}
