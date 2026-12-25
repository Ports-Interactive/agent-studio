// The replies of the design's sample chats as the app keeps them: what was said and thought, every call with what it
// printed and changed, the plan with the time each step took, and the chats an agent started or wrote to.
/** What a page shows of a call beside what it holds: a file's lines, what a search found. Read in the page. */
export const extras = () => {
  const all = {};
  for (const chat of CHATS)
    for (const reply of chat.log.filter((own) => own.k === 'reply'))
      for (const call of reply.parts.filter((own) => own.k === 'work').flatMap((own) => own.calls)) {
        if (call.t === 'read') all[call.id] = snipOf(call.what);
        if (call.t === 'find') all[call.id] = foundOf(call, chat.p);
        if (call.t === 'test') all[call.id] = (FAILS[chat.p] || FAILS['']).slice(0, call.bad || 0);
      }
  return all;
};

/** The families of a reply's time, as the app counts it. */
const KINDS = { model: 'thinking', tools: 'commands', hold: 'held', rest: 'compaction' };

/**
 * Turns a reply of the page into a message. `of` tells what the rest of the world knows: ids, times, settings, folders.
 * `outputs` gathers what each call printed, by its id.
 */
export function replyOf(entry, chat, at, running, { id, iso, now, settings, root, world, outputs }) {
  const slash = root.includes('\\') ? '\\' : '/';
  const path = (own) => (root ? `${root}${slash}${own.replaceAll('/', slash)}` : own);
  const edits = [];
  const printed = (call, lines, more = {}) => {
    const text = lines.map((line) => `${line}\n`).join('');
    const stream = (own) => ({ text: own, bytes: own.length, complete: true });
    outputs[call.id] = { truncated: false, stdout: stream(text), stderr: stream(''), images: [], ...more };
    return { lines: lines.length, bytes: text.length, exitCode: call.state === 'bad' ? 1 : 0 };
  };
  const command = (call, lines) => ({ name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', command: call.what, detail: call.why, ...(call.state === 'run' ? {} : { output: printed(call, lines) }) });
  const found = (call) => world.EXTRAS[call.id] ?? [];
  const done = (call) => call.state !== 'run';
  const helpers = chat.helpers ?? [];
  const tool = (call) => {
    const base = { revision: 1, category: 'tool', status: call.state === 'run' ? 'running' : call.state === 'bad' && call.t !== 'test' ? 'error' : 'complete', facts: [], sources: [], agents: [], id: call.id, startMs: Math.round((call.from ?? 0) * 1000), elapsedMs: Math.round((call.took ?? 1) * 1000) };
    const made = {
      read: () => ({ name: 'Read', operation: 'read', path: path(call.what), ...(done(call) ? { output: printed(call, found(call), { startLine: 1 }) } : {}) }),
      find: () => ({ name: 'Grep', operation: 'grep', query: call.what, path: root, ...(done(call) ? { output: printed(call, found(call).map(([file, line, text]) => `${file}:${line}:${text}`)) } : {}) }),
      edit: () => {
        const lines = call.lines ?? [];
        const count = (mark) => lines.filter((line) => line[0] === mark).length;
        const from = call.fresh ? 1 : 12 + (call.what.length % 40);
        if (lines.length) edits.push({ id: call.id, files: [{ path: path(call.what), kind: call.fresh ? 'added' : 'modified', hunks: [{ oldStart: call.fresh ? 0 : from, oldLines: lines.length - count('+'), newStart: from, newLines: lines.length - count('-'), lines }] }] });
        return { name: call.fresh ? 'Write' : 'Edit', operation: call.fresh ? 'write' : 'edit', path: path(call.what) };
      },
      run: () => command(call, call.out ?? []),
      build: () => command(call, [`✓ ${call.n} modules transformed.`, `✓ built in ${Math.max(1, Math.round(call.took ?? 1))}s`]),
      test: () => command(call, [...found(call).flatMap(([name, why]) => [`✗ ${name}`, `  ${why}`]), `Tests  ${call.bad ? `${call.bad} failed | ` : ''}${call.n - (call.bad || 0)} passed (${call.n})`]),
      web: () => ({ category: 'search', name: 'Web search', query: call.what, sources: (call.pages ?? []).map(([title, url]) => ({ title, url: `https://${url}` })) }),
      agents: () => ({ category: 'agent', name: 'Agents', status: helpers.some((own) => own.t < own.secs) ? 'running' : 'complete', agents: helpers.map((own) => ({ id: own.id, name: own.name, status: own.t < own.secs ? 'running' : 'complete', task: own.asked, result: own.t < own.secs ? undefined : own.found, startMs: base.startMs, model: own.m && world.MODELS[own.m] ? world.MODELS[own.m].name : undefined, messages: [] })) }),
    }[call.t];
    return made ? { type: 'activity', text: '', tool: { ...base, ...made() } } : null;
  };

  const last = entry.parts.findLastIndex((part) => part.k === 'work');
  const blocks = [];
  const steering = [];
  const places = [];
  const chapters = [];
  const recorded = () => blocks.filter((own) => own.type !== 'markdown').length;
  entry.parts.forEach((part, index) => {
    if (part.k === 'say') {
      const text = part.full || part.text;
      if (!text) return;
      // What is said on the way is a comment on the work; what follows it is the answer.
      if (index < last || running) blocks.push({ type: 'activity', text: running && !entry.end ? part.text || text : text, progress: { id: part.id, revision: 1 } });
      else blocks.push({ type: 'markdown', text });
    }
    if (part.k === 'me') {
      steering.push({ id: part.id, text: part.text, runId: id(`run ${entry.id}`), sequence: steering.length + 1 });
      places.push({ id: part.id, after: recorded() });
    }
    if (part.k === 'chapter') {
      const from = Math.round((part.from ?? 0) * 1000);
      chapters.push({ at: from, title: part.title });
      if (part.to !== undefined && !entry.parts.slice(index).some((own) => own !== part && own.k === 'chapter')) chapters.push({ at: Math.round(part.to * 1000) });
    }
    // The calls that asked, started a chat or published a page, where their cards stand.
    const by = { ask: ['AskUserQuestion', part.done], approve: ['ExitPlanMode', part.done], chat: ['mcp__agent_studio__chat_start', true] }[part.k];
    if (by) blocks.push({ type: 'activity', text: by[0], tool: { id: `claude:${part.id}`, revision: 1, category: 'tool', name: by[0], status: by[1] ? 'complete' : 'running', facts: [], sources: [], agents: [] } });
    // What was made stands where the page has it, if something is said after it.
    const says = !running && index > last && entry.parts.slice(index + 1).some((own) => own.k === 'say');
    if (part.k === 'made' && !(part.lines >= 0) && says) {
      const drawn = entry.parts.filter((own) => own.k === 'made').flatMap((own) => own.ids).find((name) => world.DRAWN[name]);
      const groups = part.ids.filter((name) => (world.DRAWN[name] ? name === drawn : ['table', 'document', 'model', 'sound'].includes(world.RESULTS[name]?.kind)));
      for (const name of groups) blocks.push({ type: 'markdown', text: `<!-- files:${id(`group ${name}`)} -->` });
    }
    // What is still being made has a call alone.
    if (part.k === 'made' && part.lines >= 0) {
      const files = part.ids.map((name) => `C:\\shots\\${name}.png`);
      blocks.push({ type: 'activity', text: '', tool: { id: `claude:${part.id}`, revision: 1, category: 'tool', name: 'mcp__agent_studio__send_files', status: 'running', input: JSON.stringify({ files }), facts: [], sources: [], agents: [] } });
    }
    if (part.k !== 'work') return;
    for (const call of part.calls) {
      if (call.t === 'think') blocks.push({ type: 'reasoning', id: call.id, revision: 1, text: call.text ?? '' });
      else {
        const block = tool(call);
        if (block) blocks.push(block);
      }
    }
  });
  const plan = (part) => ({
    id: part.id, revision: 1, status: part.done ? 'answered' : 'pending',
    planApproval: { action: 'exit', text: [`# ${part.title}`, ...part.steps.map((step, at) => `${at + 1}. ${step}`)].join('\n') },
    questions: [{ id: 'approval', header: 'Plan mode', question: 'Approve this plan and allow implementation?', multiSelect: false, options: [{ label: 'Approve', description: '' }, { label: 'Decline', description: '' }] }],
    ...(part.done ? { response: { requestId: part.id, skipped: false, answers: [{ id: 'approval', values: [part.done === 'ok' ? 'Approve' : 'Decline'] }] } } : {}),
  });
  const questions = entry.parts.filter((part) => part.k === 'ask' || part.k === 'approve').map((part) => part.k === 'approve' ? plan(part) : ({
    id: part.id,
    revision: 1, status: part.done ? 'answered' : 'pending',
    questions: part.list.map((q) => ({ id: q.ask, header: q.ask.slice(0, 12), question: q.ask, multiSelect: !!q.several, options: q.options.map(([label, description]) => ({ label, description: description ?? '' })) })),
    ...(part.done ? { response: { requestId: part.id, skipped: false, answers: part.list.map((q, at) => ({ id: q.ask, values: [String(part.done[at] ?? '')] })) } } : {}),
  }));
  const compactions = entry.parts.filter((part) => part.k === 'compact').map((part) => ({ id: part.id, revision: 1, status: part.part >= 1 ? 'complete' : 'running', trigger: 'auto', preTokens: part.from * 1000, postTokens: part.to * 1000 }));
  // What stopped it: a failure, or a limit of its account that resets later.
  const failed = entry.parts.find((part) => part.k === 'fail' && !part.done);
  const limited = entry.parts.find((part) => part.k === 'limit' && !part.done);
  const stopped = failed || limited;
  const took = entry.end?.took ?? chat.since ?? 48;
  const line = entry.line ?? [];
  const kinds = [...new Set(line.map(([family]) => KINDS[family] ?? 'other'))];
  const runs = [];
  let until = 0;
  for (const [family, from, to] of line) {
    if (from > until) runs.push(kinds.indexOf(KINDS[family] ?? 'other'), Math.round((from - until) * 1000));
    runs.push(kinds.indexOf(KINDS[family] ?? 'other'), Math.round((to - Math.max(from, until)) * 1000));
    until = to;
  }
  /** When a limit resets, later on the day the page stands at, which is 11:58 of a Thursday. */
  const back = (text) => { const [, hour, minute] = /(\d+):(\d+)/.exec(text ?? '') ?? [0, 14, 0]; return now + (hour * 60 + +minute - 718) * 60e3; };
  const steps = entry.end?.steps ?? (running ? chat.steps : null);
  const STATE = { done: 'complete', now: 'running' };
  return {
    id: id(entry.id), role: 'assistant', blocks, status: stopped ? 'error' : running ? 'running' : 'complete', createdAt: iso(at), runId: id(`run ${entry.id}`),
    settings: settings({ ...chat, m: entry.m ?? chat.m, a: entry.a ?? chat.a }), modelName: world.MODELS[entry.m ?? chat.m].name, executionLabel: 'Desktop / Windows',
    ...(running && !stopped ? {} : { durationMs: Math.round(took * 1000) }),
    ...(entry.end?.cost ? { usage: { costUsd: entry.end.cost, scope: 'reply', input: 1200, output: 2400 } } : {}),
    ...(questions.length ? { questions } : {}), ...(steering.length ? { steering, steeringPlaces: places } : {}), ...(compactions.length ? { compactions } : {}),
    ...(edits.length ? { fileChanges: { revision: 1, edits } } : {}),
    ...(failed ? { error: failed.text } : {}), ...(limited ? { usageLimit: { revision: 1, text: `You've hit your ${limited.name} limit` }, autoContinue: { at: iso(back(limited.back)), changedAt: iso(at) } } : {}),
    ...(steps ? { plan: { revision: 1, steps: steps.map(([title, state], index) => ({ id: `step ${index}`, title, status: STATE[state] ?? 'pending' })) } } : {}),
    ...(line.length || chapters.length ? { timeSpent: { version: 1, revision: 1, runId: id(`run ${entry.id}`), spent: {}, ...(runs.length ? { timeline: { kinds, runs } } : {}), steps: chapters } } : {}),
  };
}
