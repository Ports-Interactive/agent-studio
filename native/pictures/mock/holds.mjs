// A chat of fourteen replies for the tab Context of the side panel (docs/standards/native-window.md): what its context
// held along them, as its computer tells of the record its CLI keeps, and the skills, memories and instructions they
// used. The design's own page has none of it, so the window alone is pictured (window.mjs); how it looks was picked on
// 2026-12-28 from a page of ways drawn over real chats.
const FOLDER = 'C:\\Projects\\tidepool';
const HOME = 'C:\\Users\\keeper\\.claude';
const KEPT = `${HOME}\\projects\\C--Projects-tidepool\\memory`;
const kept = (name) => `${KEPT}\\${name}.md`;
const K = 1000;

/** What each memory is about, what it says, and about how many tokens that is. */
const MEMORIES = {
  'chart-edges': [
    'The line between two shades of the chart is one pixel, whatever the zoom',
    'The edge between two shades of the chart is **one pixel** of the display, whatever the zoom.\n\n**Why:** a softer one read as a third shade, which the reader took for shallow water.\n\n**How to apply:** draw it after both shades, in the darker of the two. The shades themselves are in [[colors-of-the-chart]], and how each picture is checked in [[pictures-beside-the-old-ones]].\n\n- At night the edge goes to the lighter one.\n- Never on the shore, which has a line of its own.',
    1640,
  ],
  'colors-of-the-chart': [
    'Four blues and what each means, picked on 2026-12-11',
    'Deep, middle, shallow and dry. Whoever changes one of them looks at the other three beside it, since a middle that comes near the deep takes the shelf off the map.\n\nThe deepest is not black: see [[night-ground]].',
    2380,
  ],
  'pictures-beside-the-old-ones': [
    'Each change of the chart is set beside the picture before it',
    'At full size, at noon and at night, and once with the words twice as large.\n\nWhat differs is said in the reply with the two pictures. The edges are measured, not looked at: [[chart-edges]].',
    1210,
  ],
  'harbours-without-wind': [
    'Porto Novo and Farol Velho have no station of their own; take the next one',
    'They take the wind of the next station up the coast, and say so under the number.\n\nReadings of the two older masts are kept in the archive and are never shown.',
    890,
  ],
  'readings-come-late': [
    'A reading can be 40 minutes old; never call it wrong before an hour',
    'The buoys send every 20 minutes and miss one now and then. After an hour the number turns grey, and after three it goes.',
    760,
  ],
  'tides-turn-twice': [
    'Two highs and two lows a day, but one at the shortest days',
    'Count from midnight there. The table of the harbour office has the days with three.',
    1470,
  ],
  'night-ground': [
    'The ground at night is #12172c, not black',
    'Black swallowed the coast. The blue is dark enough for the lantern to read against, and light enough for the shelf.',
    420,
  ],
  'lantern-in-three-shades': [
    'The lantern is three shades and its glow a fourth',
    'More of them turned to mud at the size of a pin.',
    980,
  ],
};
const HEAD = (about) =>
  `---\nname: x\ndescription: "${about}"\nmetadata:\n  type: project\n---\n\n`;
const names = Object.keys(MEMORIES);

/** What each reply was asked, how often it asked its model, and the thousands of tokens of each kind it brought. */
const REPLIES = [
  [
    'The chart loses its colors at night. Can they stay?',
    46,
    { files: 50, commands: 80, talk: 45 },
    ['read:colors-of-the-chart', 'read:night-ground'],
  ],
  [
    'Now the edges run into each other, look at the bay.',
    88,
    { files: 115, commands: 205, talk: 89 },
    ['skill:svg-art', 'read:pictures-beside-the-old-ones', 'wrote:chart-edges'],
  ],
  [
    'And the lantern?',
    39,
    { files: 78, commands: 124, talk: 97 },
    ['read:lantern-in-three-shades', 'read:colors-of-the-chart'],
  ],
  [
    'Set both pictures side by side for me.',
    11,
    { files: 9, commands: 22, talk: 14 },
    ['read:pictures-beside-the-old-ones'],
    0.35,
  ],
  [
    'Good. Which harbours have no wind at night?',
    9,
    { files: 4, commands: 12, talk: 9 },
    ['read:harbours-without-wind', 'read:readings-come-late'],
  ],
  [
    'Take the next station for those two, then.',
    30,
    { files: 28, commands: 44, talk: 20 },
    ['read:harbours-without-wind'],
  ],
  [
    'The tide of the 21st has three turns. Is that right?',
    27,
    { files: 12, commands: 71, talk: 31 },
    ['read:tides-turn-twice', 'wrote:tides-turn-twice'],
  ],
  [
    'Yes, the office says so too. Write it down.',
    8,
    { files: 2, commands: 7, talk: 12 },
    ['wrote:tides-turn-twice'],
  ],
  [
    'Can the numbers turn grey when they are old?',
    52,
    { files: 88, commands: 164, talk: 66 },
    ['read:readings-come-late', 'skill:unit-tests'],
  ],
  [
    'Darker, I can still read them as new.',
    21,
    { files: 31, commands: 58, talk: 27 },
    ['read:colors-of-the-chart'],
    0.5,
  ],
  ['That is it.', 4, { files: 1, commands: 3, talk: 5 }, []],
  [
    'Now the same on the phone.',
    57,
    { files: 63, commands: 112, talk: 41 },
    ['read:pictures-beside-the-old-ones', 'skill:svg-art'],
  ],
  [
    'The two blues of the chart run into each other there. Can they meet at a clear edge?',
    33,
    { files: 24, commands: 49, talk: 22 },
    ['read:chart-edges', 'read:colors-of-the-chart'],
  ],
  [
    'Can you set the phone beside the desktop, at noon and at night?',
    41,
    { files: 52, commands: 87, talk: 35 },
    [
      'skill:svg-art',
      'read:pictures-beside-the-old-ones',
      'read:chart-edges',
      'read:night-ground',
      'wrote:colors-of-the-chart',
    ],
  ],
];
const MINUTES = [6, 14, 5, 2, 1, 5, 4, 1, 9, 3, 0.4, 8, 5, 7];
const began = (at) => Date.parse('2026-12-24T09:00:00.000Z') + at * 31 * 60_000;
const took = (at) => MINUTES[at] * 60_000;
/** When in its reply each thing was used, evenly along the first two thirds of it. */
const momentOf = (at, index) =>
  Math.round((took(at) * (index + 1) * 0.62) / (REPLIES[at][3].length + 1));

const START = [
  { kind: 0, name: 'System prompt and tools', size: 33.4 * K, count: 1 },
  { kind: 1, name: 'CLAUDE.md', path: `${FOLDER}\\CLAUDE.md`, size: 3.6 * K, count: 1 },
  { kind: 1, name: 'CLAUDE.md', path: `${HOME}\\CLAUDE.md`, size: 0.6 * K, count: 1 },
  { kind: 2, name: 'What each skill is for', size: 9.8 * K, count: 1 },
  { kind: 3, name: 'MEMORY.md', path: kept('MEMORY'), size: 1.4 * K, count: 1 },
];
const COMMANDS = [
  'npm run check',
  'node scripts/chart.mjs',
  'rg -n "stroke" src',
  'git diff --stat',
  'npx vitest run chart',
  'git log --oneline -8',
  'node scripts/pictures.mjs noon night',
];
const FILES = [
  'src/lib/TideChart.svelte',
  'src/lib/Wind.svelte',
  'src/lib/colors.ts',
  'src/lib/stations.ts',
  'src/routes/+page.svelte',
  'docs/CHART.md',
];

/** What a reply brought, piece by piece. */
function parts(at) {
  const [, , brings, used] = REPLIES[at],
    own = [];
  used.forEach((one, index) => {
    const [how, name] = one.split(':'),
      size = how === 'skill' ? 2.1 * K : MEMORIES[name][2];
    own.push({
      kind: how === 'skill' ? 2 : 3,
      name,
      path: how === 'skill' ? `${HOME}\\skills\\${name}\\SKILL.md` : kept(name),
      size,
      count: how === 'wrote' ? 2 : 1,
      at: momentOf(at, index),
    });
  });
  const share = (list, whole, kind) =>
    list.forEach((name, index) => {
      const size = Math.round(
        (whole * K * (index + 2 + ((at * 7 + index * 5) % 4))) / (list.length * (list.length + 3)),
      );
      own.push({
        kind,
        name,
        ...(kind === 4 ? { path: `${FOLDER}\\${name.replaceAll('/', '\\')}` } : {}),
        size,
        count: 1 + ((at + index) % 5),
        at: Math.round((took(at) * (index + 1)) / (list.length + 2)),
      });
    });
  share(FILES.slice(0, 3 + (at % 4)), brings.files, 4);
  share(COMMANDS.slice(0, 4 + (at % 4)), brings.commands, 5);
  own.push(
    { kind: 6, name: 'Answers', size: Math.round(brings.talk * K * 0.46), count: 9 + at, at: 900 },
    {
      kind: 6,
      name: 'Thinking',
      size: Math.round(brings.talk * K * 0.41),
      count: 12 + at,
      at: 400,
    },
    { kind: 6, name: 'What you wrote', size: Math.round(brings.talk * K * 0.13), count: 1, at: 0 },
  );
  own.push({ kind: 0, name: 'Added by Agent Studio', size: 420 + 60 * at, count: 1, at: 10 });
  if (at % 3 === 1)
    own.push({
      kind: 1,
      name: 'chart.md',
      path: `${FOLDER}\\.claude\\rules\\chart.md`,
      size: 2.2 * K,
      count: 1,
      at: 7800,
    });
  return own;
}
const sums = (list) =>
  list.reduce(
    (all, one) => {
      all[one.kind] += one.size;
      return all;
    },
    [0, 0, 0, 0, 0, 0, 0],
  );
const add = (one, other, share = 1) =>
  one.map((size, kind) => Math.round(size + other[kind] * share));
const whole = (kinds) => kinds.reduce((all, size) => all + size, 0);

/** What the context held along all replies, with the one at `lit` told in full. */
export function history(lit) {
  let now = sums(START),
    since = -1,
    summary = 0;
  const replies = REPLIES.map(([, requests, , , cut], at) => {
    const brings = sums(parts(at)),
      from = now,
      points = [],
      cuts = [],
      many = Math.min(requests, 48);
    let base = from,
      after = 0;
    for (let index = 0; index < many; index++) {
      const share = (index + 0.5) / many;
      if (cut && !cuts.length && share > cut) {
        const was = add(base, brings, cut);
        summary = 12.6 * K;
        base = add(sums(START), [0, 0, 0, 0, 0, 0, summary]);
        after = cut;
        since = at;
        cuts.push({ at: cut, from: whole(was), to: whole(base) });
      }
      // A few large pieces among many small ones, as a file or the output of a build.
      const along = (share - after) / (1 - after),
        steps = Math.min(1, along * 0.72 + 0.28 * (Math.floor(along * 5) / 5));
      points.push([
        Math.round(share * 1e4) / 1e4,
        Math.round(share * took(at)),
        add(base, brings, steps * (1 - after)),
      ]);
    }
    now = add(base, brings, 1 - after);
    points.at(-1)[2] = now;
    return { requests, points, cuts };
  });
  if (lit === undefined) return { window: 1_000_000, replies };
  // Since the last compaction before it ended.
  let from = -1,
    share = 1;
  REPLIES.slice(0, lit + 1).forEach(([, , , , cut], at) => {
    if (cut) {
      from = at;
      share = 1 - cut;
    }
  });
  const begins =
    from < 0 ? START : [...START, { kind: 6, name: 'Summary', size: 12.6 * K, count: 1 }];
  const own = (at) =>
    parts(at).map((one) => (at === from ? { ...one, size: Math.round(one.size * share) } : one));
  const before = [];
  for (let at = Math.max(from, 0); at < lit; at++) before.push([at, sums(own(at)).map(Math.round)]);
  return { window: 1_000_000, replies, one: { begins, before, parts: own(lit) } };
}

let place = 0;
const call = (id, startMs, more) => ({
  type: 'activity',
  text: '',
  tool: {
    id: `claude:${id}`,
    revision: 2,
    category: 'tool',
    status: 'complete',
    startMs,
    elapsedMs: 300,
    facts: [],
    sources: [],
    agents: [],
    ...more,
  },
});
const hunk = (less, more, start) => ({
  oldStart: start,
  oldLines: less.length,
  newStart: start,
  newLines: more.length,
  lines: [...less.map((line) => `-${line}`), ...more.map((line) => `+${line}`)],
});

/** The chat, made like the one `of` of the sample world. */
export function chat(of) {
  const [asked, reply] = of.messages,
    messages = [];
  let now;
  REPLIES.forEach(([asks, , , used], at) => {
    now = history(at);
    const id = `holds reply ${at + 1}`,
      runId = `00000000-0000-4000-8000-0000000b00${String(at).padStart(2, '0')}`,
      edits = [],
      blocks = [];
    used.forEach((one, index) => {
      const [how, name] = one.split(':'),
        when = momentOf(at, index),
        key = `${at}-${index}-${place++}`;
      if (how === 'skill')
        return blocks.push(call(key, when, { category: 'skill', name: `Skill: ${name}` }));
      if (how === 'read')
        return blocks.push(
          call(key, when, {
            name: 'Read',
            operation: 'read',
            path: kept(name),
            output: { lines: 12, bytes: 900 },
          }),
        );
      blocks.push(call(key, when, { name: 'Edit', operation: 'edit', path: kept(name) }));
      const [about, body] = MEMORIES[name],
        lines = body.split('\n');
      const change =
        name === 'chart-edges'
          ? {
              kind: 'added',
              hunks: [
                {
                  oldStart: 0,
                  oldLines: 0,
                  newStart: 1,
                  newLines: 4,
                  lines: [...HEAD(about).trimEnd().split('\n').slice(0, 3), lines[0]].map(
                    (line) => `+${line}`,
                  ),
                },
              ],
            }
          : { kind: 'modified', hunks: [hunk([lines[0].slice(0, 30)], [lines[0]], 9)] };
      edits.push({ id: `claude:${key}`, files: [{ path: kept(name), ...change }] });
    });
    blocks.push({
      type: 'markdown',
      text:
        at === 13
          ? 'Both stand side by side now, at noon and at night, with the phone at the size it has in the hand. The two blues meet at one pixel on each.'
          : 'Done, and looked at beside the picture before it.',
    });
    const at_ = new Date(began(at)).toISOString();
    const given = at
      ? []
      : [
          { path: `${FOLDER}\\CLAUDE.md`, kind: 'Project', tokens: 3600 },
          { path: `${HOME}\\CLAUDE.md`, kind: 'User', tokens: 600 },
          { path: kept('MEMORY'), kind: 'AutoMem', tokens: 1400 },
        ];
    if (at % 3 === 1)
      given.push({
        path: `${FOLDER}\\.claude\\rules\\chart.md`,
        by: `${FOLDER}\\src\\lib\\TideChart.svelte`,
        at: 7800,
        tokens: 2200,
      });
    const cuts = now.replies[at].cuts.map((cut, index) => ({
      id: `cut ${at}`,
      revision: 2,
      status: 'complete',
      trigger: 'auto',
      preTokens: cut.from,
      usageRevision: 1,
      after: index,
    }));
    const tokens = whole(now.replies[at].points.at(-1)[2]);
    messages.push({
      ...asked,
      id: `holds asked ${at + 1}`,
      createdAt: at_,
      blocks: [{ type: 'markdown', text: asks }],
    });
    messages.push({
      ...reply,
      id,
      runId,
      status: 'complete',
      createdAt: at_,
      blocks,
      laterSentFiles: undefined,
      durationMs: took(at),
      usage: {
        ...reply.usage,
        revision: 3,
        contextInput: tokens,
        contextWindow: 1_000_000,
        compactWindow: 1_000_000,
        compactAt: 967_000,
      },
      ...(edits.length ? { fileChanges: { revision: 1, edits } } : { fileChanges: undefined }),
      ...(given.length
        ? { memory: { version: 1, revision: 1, runId, given, wrote: [] } }
        : { memory: undefined }),
      ...(cuts.length ? { compactions: cuts } : {}),
    });
  });
  return { ...of, id: 'holds', title: 'The chart on the phone', messages };
}

/** What its computer has of these files, and tells of its record. */
export const answers = (world) => {
  const file = (path, about, body, more) => ({
    path,
    lies: path,
    about,
    text: (about ? HEAD(about) : '') + body,
    begins: body.slice(0, 600),
    version: path,
    modified: 1,
    ...more,
  });
  const leads = (name) =>
    names.filter((own) => own !== name && MEMORIES[own][1].includes(`[[${name}]]`));
  return {
    ...world.answers,
    manage_memories: {
      $files: {
        ...Object.fromEntries(
          names.map((name) => [
            kept(name),
            file(kept(name), MEMORIES[name][0], MEMORIES[name][1], {
              tokens: MEMORIES[name][2],
              among: 23,
              named: leads(name),
            }),
          ]),
        ),
        [kept('MEMORY')]: file(
          kept('MEMORY'),
          null,
          names.map((name) => `- [${name}](${name}.md) — ${MEMORIES[name][0]}`).join('\n'),
          { tokens: 1400, among: 23 },
        ),
        [`${FOLDER}\\CLAUDE.md`]: file(
          `${FOLDER}\\CLAUDE.md`,
          null,
          '# Tidepool\n\nThe tides, the wind and the light of eleven harbours on one page. Work in small steps and look at each beside the picture before it.\n\n- The chart is drawn by hand, in four blues.\n- Never add a color without asking.\n- The night is as important as the day.',
          { tokens: 3600 },
        ),
        [`${HOME}\\CLAUDE.md`]: file(
          `${HOME}\\CLAUDE.md`,
          null,
          '# Everywhere\n\nAnswer in short sentences. Say what was not checked.',
          { tokens: 600 },
        ),
        [`${FOLDER}\\.claude\\rules\\chart.md`]: file(
          `${FOLDER}\\.claude\\rules\\chart.md`,
          null,
          '# The chart\n\nEach shade meets the next at a line of one pixel. The coast has a line of its own.',
          { tokens: 2200 },
        ),
        'svg-art': file(
          `${HOME}\\skills\\svg-art\\SKILL.md`,
          'Draws icons and logos in code',
          '# Drawings in code\n\nBegin with the largest shape. Look at it at the size it is used at.',
          { tokens: 2100 },
        ),
        'unit-tests': file(
          `${FOLDER}\\.claude\\skills\\unit-tests\\SKILL.md`,
          'Writes and runs the tests of a component',
          '# Tests\n\nOne for each thing a reader would notice.',
          { tokens: 1300 },
        ),
      },
    },
    manage_context_files: {
      $by: [
        ...REPLIES.map((_, at) => [{ request: { op: 'history', one: at } }, history(at)]),
        [{ request: { op: 'history' } }, history(13)],
      ],
    },
  };
};

/** What the window knows a memory of the chat by (`memories::key_of`), and a rule of its project. */
export const keyOf = (name) => `c--projects-tidepool/${name}.md`;
export const RULE = 'c:/projects/tidepool/.claude/rules/chart.md';
