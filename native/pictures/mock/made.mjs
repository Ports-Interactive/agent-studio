// What the side panel shows of the design's sample chats: what each reply changed and made, what it used, its pull
// requests, the files of its project, and what its model reads.

/** What the page holds of that. Read in the page. */
export const made = () => {
  const land = Object.fromEntries(PROJECTS.map((own) => [own.id, landOf(own.id)]));
  return {
    LAND: land,
    TEXTS: Object.fromEntries(land.tidepool.map(([path, lines]) => [path, fileLines(path, lines)])),
    LINES: Object.fromEntries(CHATS.flatMap((chat) => chat.changes).map((own) => [own.path, { from: own.fresh ? 1 : lineOf(own.path), fill: fileLines(own.path, 240) }])),
    COMMITS: Object.fromEntries(Object.values(PRS).flatMap((own) => own.commits).map((name) => [name, ((seedOf(name) * 7919) >>> 0).toString(16).slice(0, 7)])),
    SOURCE, READS, SERVERS, PLUGINS,
  };
};

/** The pictures the chats have made, each as the page draws it. Read in the page. */
export const draws = async () => {
  const box = document.body.appendChild(document.createElement('div')), all = {};
  for (const [name, own] of Object.entries(RESULTS)) {
    if (own.kind !== 'picture' || own.chart) continue;
    render(html`<${Drawn} id=${name} />`, box);
    const svg = box.querySelector('svg'), [width, height] = own.size.split(' × ').map((side) => Math.round(+side * 0.8));
    svg.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    svg.setAttribute('width', width);
    svg.setAttribute('height', height);
    const image = new Image();
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg.outerHTML)}`;
    await image.decode();
    const canvas = Object.assign(document.createElement('canvas'), { width, height });
    canvas.getContext('2d').drawImage(image, 0, 0, width, height);
    all[name] = { width, height, data: canvas.toDataURL('image/png').split(',')[1] };
    render(null, box);
  }
  box.remove();
  return all;
};

const FAMILIES = { model: 'thinking', tools: 'commands', hold: 'held', rest: 'compaction' };
const MEDIA = { table: 'text/csv', document: 'text/markdown', model: 'model/gltf-binary', sound: 'audio/wav' };

/** Adds that to the workspace. `of` tells what the rest of the world knows: ids, times and models. */
export function madeOf(world, { id, iso, now, timeOf, MODEL }) {
  const images = [], files = [], tables = [], documents = [];
  const projects = new Map(world.PROJECTS.map((own) => [own.id, own]));
  /** A changed file with as many lines as the page says it has. */
  const patch = (own) => {
    const { from, fill } = world.LINES[own.path];
    const lines = [...(own.lines ?? [])];
    const count = (sign) => lines.filter((line) => line[0] === sign).length;
    for (let at = 40; count('+') < own.add; at++) lines.push(`+${fill[at % fill.length]}`);
    for (let at = 90; count('-') < own.del; at++) lines.unshift(`-${fill[at % fill.length]}`);
    const [added, removed] = [count('+'), count('-')], same = lines.length - added - removed;
    return { path: own.path, kind: own.fresh ? 'added' : 'modified', hunks: [{ oldStart: own.fresh ? 0 : from, oldLines: same + removed, newStart: from, newLines: same + added, lines }] };
  };
  /** What a reply sent: its pictures, and each other file on its own. */
  const sent = (names, runId) => {
    const groups = [], group = (name, own) => groups.push({ id: id(`group ${name}`), revision: 1, runId, toolId: `sent-${name}`, files: own });
    const pictures = names.filter((name) => world.DRAWN[name]);
    if (pictures.length) {
      group(pictures[0], pictures.map((name, index) => {
        const { width, height, data } = world.DRAWN[name], own = world.RESULTS[name], bytes = Math.round(data.length * 0.75);
        images.push([{ toolId: `sent-${pictures[0]}`, index }, { mediaType: 'image/png', data, bytes }]);
        return { index, name: `${own.name}.png`, label: own.name, mediaType: 'image/png', bytes, width, height };
      }));
    }
    const cell = (own) => (/[",]/.test(own) ? `"${own.replaceAll('"', '""')}"` : own);
    for (const name of names) {
      const own = world.RESULTS[name], mediaType = MEDIA[own?.kind];
      if (!mediaType) continue;
      const text = own.rows?.map((row) => row.map(cell).join(',')).join('\n') ?? own.text?.join('\n\n');
      const bytes = text ? Buffer.byteLength(text) : { model: 2202010, sound: 705644 }[own.kind];
      if (own.rows) {
        const lengths = own.rows[0].map((_, at) => Math.max(...own.rows.map((row) => row[at].length)));
        tables.push([{ toolId: `sent-${name}` }, { sheets: [{ name: 'Table', rows: own.rows.length, columns: lengths.length, firstRow: 1 }], lengths, rows: own.rows }]);
      }
      if (own.text) documents.push([{ toolId: `sent-${name}` }, { text, bytes, complete: true }]);
      if (text) files.push([{ toolId: `sent-${name}` }, { mediaType, data: Buffer.from(text).toString('base64'), bytes }]);
      group(name, [{ index: 0, name: own.name.replace('.xlsx', '.csv'), mediaType, bytes }]);
    }
    return groups;
  };
  /** A reply with what it changed, made and used beside what it said. */
  const reply = (message, entry, chat) => {
    const replies = chat.log.filter((own) => own.k === 'reply'), nth = replies.indexOf(entry);
    const { runId } = message;
    // What it changed, by the call that did.
    const calls = entry.parts.filter((part) => part.k === 'work').flatMap((part) => part.calls);
    const edits = chat.changes.filter((own) => own.reply === nth && !own.undone).map((own) => ({
      id: calls.findLast((call) => call.t === 'edit' && call.what === own.path)?.id ?? `edit ${own.path}`, files: [patch(own)],
    }));
    if (chat.changes.length) message.fileChanges = { revision: 1, edits };
    // What it made. What the chat has of no reply is of the last that ended.
    const namesOf = (own) => own.parts.filter((part) => part.k === 'made' && !(part.lines >= 0)).flatMap((part) => part.ids);
    const told = replies.flatMap(namesOf), ended = replies.findLast((own) => own.end);
    const names = [...namesOf(entry), ...(entry === ended ? chat.made.filter((name) => !told.includes(name)) : [])];
    const pages = names.filter((name) => world.RESULTS[name]?.kind === 'page');
    if (pages.length) message.artifacts = pages.map((name) => ({ id: name, revision: world.RESULTS[name].v, title: world.RESULTS[name].name, language: 'html', source: (world.SOURCE[name] ?? world.SOURCE.notes).join('\n') }));
    const groups = sent(names, runId);
    if (groups.length) message.laterSentFiles = groups;
    // Its sub-agents, with what each said and found.
    const crew = chat.crew.filter((own) => own.reply === entry.id);
    for (const block of message.blocks) {
      if (block.tool?.category !== 'agent' || !crew.length) continue;
      // Those of one provider are held by one call, the first that began first.
      block.tool.id = 'claude:agents';
      block.tool.agents = [...crew].reverse().map((own) => {
        const on = own.t < own.secs, steps = own.steps.slice(0, Math.floor((own.t / own.secs) * own.steps.length) + 1);
        return {
          id: own.id, name: own.name, status: on ? 'running' : 'complete', task: own.asked, startMs: block.tool.startMs, elapsedMs: Math.round(own.t * 1000), model: world.MODELS[own.m].name, reasoning: 'high',
          messages: steps.map((text, at) => ({ id: `${own.id}-${at}`, text, complete: !on || at < steps.length - 1 })), ...(on ? {} : { result: own.found }),
        };
      });
    }
    // Its time by who spent it, as the page shares that of the chat out, and what it used.
    const took = entry.end?.took ?? chat.since ?? 48, all = Object.values(chat.spent).reduce((sum, own) => sum + own, 0) || 1;
    if (message.timeSpent) for (const [family, own] of Object.entries(chat.spent)) if (own) message.timeSpent.spent[FAMILIES[family]] = Math.round((own / all) * took * 1000);
    const counted = replies.reduce((sum, own) => sum + (own.end?.cost ?? 0), 0);
    const cost = (entry.end?.cost ?? chat.run?.cost ?? 0) + (nth === 0 && entry.end ? Math.max(0, chat.cost - counted) : 0);
    const tokens = nth === replies.length - 1 ? chat.ctx * 1000 : 40e3;
    message.usage = {
      revision: 1, scope: 'reply', model: MODEL[entry.m ?? chat.m], input: Math.round(tokens * 9), cachedInput: Math.round(tokens * 8.2), output: Math.round(took * 60),
      contextInput: Math.round(tokens), contextWindow: 1e6, compactWindow: 400e3, compactAt: 368e3, costUsd: cost, costFrom: 0,
    };
    return message;
  };
  const pull = (own) => {
    const project = world.CHATS.find((chat) => chat.id === own.chat)?.p ?? 'tidepool';
    const standing = { ok: 'passed', run: 'runs', wait: 'waits', bad: 'failed' };
    const ended = own.state === 'open' ? undefined : timeOf(own.when, now - 17.5 * 3600e3);
    const began = (ended ?? now) - 600e3;
    return {
      url: `https://github.com/harborkeeper/${project}/pull/${own.id}`, number: own.id, title: own.title, body: own.body, state: own.state, draft: false, branch: own.branch, into: own.into,
      added: own.add, removed: own.del, files: 3, createdAt: iso(began), ...(ended ? { endedAt: iso(ended) } : {}), conflicts: false,
      checks: own.checks.map(([name, state, took]) => ({ name, standing: standing[state], ...(state === 'wait' ? {} : { began: iso(state === 'run' ? now - 12e3 : began) }), ...(state === 'ok' || state === 'bad' ? { ended: iso(began + took * 1000) } : {}) })),
      commits: own.commits.map((title) => ({ id: world.COMMITS[title], title })), notes: own.notes.map(([by, text]) => ({ by, text, at: iso(began + 300e3) })),
    };
  };
  /** Each of the project's files as its text stands now, with what the chats changed in it. */
  const texts = () => Object.entries(world.TEXTS).map(([path, lines]) => {
    const own = world.CHATS.flatMap((chat) => chat.changes).find((one) => one.path === path);
    if (!own) return [path, lines];
    const [hunk] = patch(own).hunks, stands = hunk.lines.filter((line) => line[0] !== '-').map((line) => line.slice(1));
    const all = lines.concat(Array(Math.max(0, hunk.newStart - 1 - lines.length)).fill(''));
    all.splice(hunk.newStart - 1, stands.length, ...stands);
    return [path, all];
  });
  const inventory = () => {
    const bytes = (text) => Math.round(parseFloat(text) * (text.includes('KB') ? 1024 : 1));
    const entry = (kind, name, scope, more = {}) => ({ name, path: `C:\\Users\\me\\.claude\\${kind}\\${name}`, kind, scope, status: 'reported', detail: '', ...more });
    const sized = (size) => ({ bytes: bytes(size), chars: bytes(size) });
    return [
      // A project's stand in it, or two of one name would be one file.
      ...world.READS.Instructions.map(([name, scope, size]) => entry('instructions', name, scope, { ...sized(size), ...(scope === 'Project' && { path: `C:\\Projects\\tidepool\\${name}` }) })),
      ...world.SKILLS.map(([name, scope, about, on]) => entry('skills', name, scope, { detail: about, status: on ? 'reported' : 'disabled' })),
      ...world.SERVERS.map(([name, scope, state]) => entry('mcps', name, scope, { status: state === 'Connected' ? 'connected' : 'needsAuth' })),
      ...world.READS.Memories.map(([name, about, size]) => entry('memories', name, 'Project', { detail: about, ...sized(size) })),
      ...world.READS.Hooks.map(([when, name, scope]) => entry('hooks', name, scope, { detail: when })),
    ];
  };
  /** What the app answers about it. */
  const answers = (conversations) => {
    const pulls = Object.values(world.PRS).filter((own) => world.CHATS.some((chat) => chat.prs.includes(own.id)));
    return {
      background_work: world.CHATS.filter((own) => own.back.length || own.watch).map((own) => {
        const last = own.log.findLast((entry) => entry.k === 'reply'), runId = id(`run ${last?.id}`);
        const runs = own.back.map((run) => ({ id: run.id, runId, kind: 'command', label: run.name, elapsedMs: Math.round(run.t * 1000) }));
        // One that listens for something goes on once that comes.
        if (own.watch) runs.push({ id: `watch ${own.id}`, runId, kind: 'monitor', label: own.watch, elapsedMs: 1800e3 });
        return { conversationId: id(own.id), monitored: !!own.watch, runs };
      }),
      manage_pulls: { $by: [
        ...world.CHATS.filter((own) => own.p).map((own) => [
          { request: { op: 'list', path: projects.get(own.p).path, since: conversations.find((one) => one.id === id(own.id)).createdAt } },
          { branch: own.branch, pulls: pulls.filter((one) => own.prs.includes(one.id)).map(pull) },
        ]),
        [{ request: { op: 'list' } }, { branch: 'main', pulls: [] }],
        ...pulls.map((own) => [{ request: { op: 'files', url: pull(own).url } }, (world.CHATS.find((chat) => chat.id === own.chat)?.changes ?? []).slice(0, 6).map((one) => ({ ...patch(one), added: one.add, removed: one.del }))]),
      ] },
      read_project: { $by: [
        ...texts().map(([file, lines]) => [{ request: { op: 'read', file } }, lines.join('\n')]),
        ...world.PROJECTS.map((own) => [{ request: { path: own.path } }, world.LAND[own.id]]),
      ] },
      manage_plugins: { plugins: world.PLUGINS.map(([name, version, enabled]) => ({ id: name, name, version, enabled, scope: '' })), details: [], message: '' },
      read_tool_output_image: { $by: images }, read_tool_output_file: { $by: files },
      read_tool_output_table: { $by: tables }, read_tool_output_document: { $by: documents },
      read_context: { provider: 'claude', model: 'opus', checkedAt: now - 60e3, execution: 'Windows', folder: '', profile: 'C:\\Users\\me\\.claude', entries: inventory() },
    };
  };
  return { reply, answers };
}
