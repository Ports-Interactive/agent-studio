// A chat whose replies used skills and memories, for the line under each and what that leads to
// (docs/standards/native-window.md): one that used a skill, wrote and opened some, and one that only
// opened. The design's own page has none, so the window alone is pictured (window.mjs); how it looks
// was picked on 2026-12-27 from a page of ways drawn over real replies.
const FOLDER = 'C:\\Projects\\tidepool';
const KEPT = 'C:\\Users\\keeper\\.claude\\projects\\C--Projects-tidepool\\memory';
const kept = (name) => `${KEPT}\\${name}.md`;

/** What each memory is about, and what it says. */
const MEMORIES = {
  'chart-edges': ['The line between two shades of the chart is one pixel, whatever the zoom', 'The edge between two shades of the chart is **one pixel** of the display, whatever the zoom.\n\n**Why:** a softer one read as a third shade, which the reader took for shallow water.\n\n**How to apply:** draw it after both shades, in the darker of the two. The shades themselves are in [[colors-of-the-chart]], and how each picture is checked in [[pictures-beside-the-old-ones]].\n\n- At night the edge goes to the lighter one.\n- Never on the shore, which has a line of its own: see [[shore-line]].'],
  'colors-of-the-chart': ['Four blues and what each means, picked on 2026-12-11', 'Deep, middle, shallow and dry.'],
  'pictures-beside-the-old-ones': ['Each change of the chart is set beside the picture before it', 'At full size, at noon and at night.'],
  'harbours-without-wind': ['Porto Novo and Farol Velho have no station of their own; take the next one', 'They take the wind of the next station up the coast.'],
  'readings-come-late': ['A reading can be 40 minutes old; never call it wrong before an hour', 'The buoys send every 20 minutes and miss one now and then.'],
  'tides-turn-twice': ['Two highs and two lows a day, but one at the shortest days', 'Count from midnight there.'],
  'night-ground': ['The ground at night is #12172c, not black', 'Black swallowed the coast.'],
};
const HEAD = (about) => `---\nname: x\ndescription: "${about}"\nmetadata:\n  type: project\n---\n\n`;
const file = (path, about, body) => ({ path, about, text: (about ? HEAD(about) : '') + body, version: path, modified: 1 });

let at = 0;
const call = (id, more) => ({
  type: 'activity',
  text: '',
  tool: {
    ...{ id: `claude:${id}`, revision: 2, category: 'tool', status: 'complete', startMs: (at += 2600), elapsedMs: 300 },
    ...{ facts: [], sources: [], agents: [], ...more },
  },
});
const opened = (name, more = {}) => call(`read-${name}-${at}`, { name: 'Read', operation: 'read', path: kept(name), output: { lines: 12, bytes: 900 }, ...more });
const together = (...names) => call(`cat-${names[0]}`, { ...{ name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', output: { lines: 40, bytes: 2400 } }, command: `cd '${KEPT.replaceAll('\\', '/')}' && cat ${names.map((name) => `${name}.md`).join(' ')}` });
const skill = (name) => call(`skill-${name}`, { category: 'skill', name: `Skill: ${name}` });
const edited = (id, path) => call(id, { name: 'Edit', operation: 'edit', path });
const says = (text) => ({ type: 'markdown', text });
const hunk = (less, more, start = 1) => ({ oldStart: less.length ? start : start - 1, oldLines: less.length, newStart: start, newLines: more.length, lines: [...less.map((line) => `-${line}`), ...more.map((line) => `+${line}`)] });
const patch = (path, kind, ...hunks) => ({ path, kind, hunks });

const drew = [
  skill('svg-art'),
  together('colors-of-the-chart', 'pictures-beside-the-old-ones', 'night-ground'),
  edited('chart', `${FOLDER}\\src\\lib\\TideChart.svelte`),
  edited('edges', kept('chart-edges')),
  edited('colors', kept('colors-of-the-chart')),
  edited('list', kept('MEMORY')),
  says('The two shades of the chart now meet at a line of one pixel, at every zoom. I noted why it is not softer, so that it stays so.'),
];
const wrote = MEMORIES['chart-edges'][1].split('\n');
const changes = {
  revision: 1,
  edits: [
    { id: 'claude:chart', files: [patch(`${FOLDER}\\src\\lib\\TideChart.svelte`, 'modified', hunk(['  stroke-width: 3;'], ['  stroke-width: 1;', '  vector-effect: non-scaling-stroke;'], 41))] },
    { id: 'claude:edges', files: [patch(kept('chart-edges'), 'added', hunk([], [...HEAD(MEMORIES['chart-edges'][0]).trimEnd().split('\n'), '', ...wrote]))] },
    { id: 'claude:colors', files: [patch(kept('colors-of-the-chart'), 'modified', hunk(['Four blues.'], ['Four blues, whose edges are in [[chart-edges]]:', 'deep, middle, shallow and dry.'], 9))] },
    { id: 'claude:list', files: [patch(kept('MEMORY'), 'modified', hunk([], ['- [Chart edges](chart-edges.md) — one pixel, never softer'], 14))] },
  ],
};
const given = [
  { path: `${FOLDER}\\CLAUDE.md`, kind: 'Project', tokens: 3600 },
  { path: 'C:\\Users\\keeper\\.claude\\CLAUDE.md', kind: 'User', tokens: 600 },
  { path: kept('MEMORY'), kind: 'AutoMem', tokens: 410 },
  { path: `${FOLDER}\\.claude\\rules\\chart.md`, by: `${FOLDER}\\src\\lib\\TideChart.svelte`, at: 7800 },
];

/** The chat, made like the one `of` of the sample world. */
export function chat(of) {
  at = 0;
  const [asked, reply] = of.messages;
  const user = (id, text) => ({ ...asked, id, blocks: [{ type: 'markdown', text }] });
  const done = (id, blocks, more) => ({ ...reply, id, runId: `00000000-0000-4000-8000-0000000a000${id.at(-1)}`, status: 'complete', blocks, laterSentFiles: undefined, ...more });
  const only = [
    opened('harbours-without-wind'), opened('readings-come-late', { startMs: 20900 }), opened('tides-turn-twice', { startMs: 20950 }),
    says('Porto Novo and Farol Velho: neither has a station of its own.'),
  ];
  return {
    ...of,
    id: 'knew',
    title: 'Edges of the chart',
    messages: [
      user('knew asked 1', 'Which harbours have no wind at night?'),
      done('knew reply 1', only, { durationMs: 34_000 }),
      user('knew asked 2', 'The two blues of the chart run into each other. Can they meet at a clear edge?'),
      done('knew reply 2', drew, { durationMs: 192_000, fileChanges: changes, memory: { version: 1, revision: 3, runId: '00000000-0000-4000-8000-0000000a0002', given, wrote: [] } }),
    ],
  };
}

/** What its computer has of these files. */
export const answers = (world) => ({
  ...world.answers,
  // The record of its CLI is gone.
  manage_context_files: { $by: [[{ request: { op: 'history' } }, null]] },
  manage_memories: {
    $files: {
      ...Object.fromEntries(Object.entries(MEMORIES).map(([name, [about, body]]) => [kept(name), file(kept(name), about, body)])),
      'svg-art': file('C:\\Users\\keeper\\.claude\\skills\\svg-art\\SKILL.md', 'Draws icons and logos in code', '# Drawings in code\n\nBegin with the largest shape. Look at it at the size it is used at.'),
    },
  },
});
