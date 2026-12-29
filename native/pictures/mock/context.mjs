// What the tab Context of Usage shows over the sample world (docs/standards/native-window.md): the files its agents are
// told on each of its computers, some of them opened, what there is to tidy up and what an agent proposes of it. The
// design's own page has none of it, so the window alone is pictured (window.mjs); how it looks was picked on 2026-12-27
// from a page of ways drawn over the files of a real computer. `CONTEXT_LOOK` names what the app told of one's own
// (`CONTEXT_OUT` of the core's `this_computers_own`), to picture that instead: such a picture shows private names and
// stays on the computer it is of.
import { readFileSync } from 'node:fs';
import process from 'node:process';

const DAY = 86400;
const HOME = 'C:/Users/keeper';
const BASE = 'C:/Projects';
const PROJECTS = [
  {
    name: 'tidepool',
    chats: 84,
    start: [41200, 5400, 6900, 4100],
    codex: [20100, 700, 5200, 4300],
  },
  { name: 'lantern', chats: 31, start: [41900, 5400, 2300, 1200] },
  { name: 'logbook', chats: 52, start: [40600, 5400, 3100, 2600], codex: [20100, 700, 2400, 4300] },
];
const folder = (project) => `${BASE}/${project}`;
const kept = (project) => `${HOME}/.claude/projects/C--Projects-${project}/memory`;

/** Names with their size, the chats that used each, how many days ago the last did, and what is the matter. */
const MEMORIES = {
  tidepool: [
    ['colors-of-the-chart', 3100, 41, 0, 'Four blues and what each means, picked on 2026-12-11'],
    [
      'pictures-beside-the-old-ones',
      2400,
      38,
      0,
      'Each change of the chart is set beside the picture before it',
    ],
    [
      'readings-come-late',
      1900,
      27,
      1,
      'A reading can be 40 minutes old; never call it wrong before an hour',
    ],
    ['chart-edges', 640, 22, 1, 'The line between two shades is one pixel, whatever the zoom'],
    [
      'harbours-without-wind',
      880,
      14,
      3,
      'Porto Novo and Farol Velho have no station of their own',
      ['dead'],
    ],
    ['forecast-twice-a-day', 1200, 12, 6, 'When it is fetched, and what shows until then'],
    ['shore-line', 720, 9, 9, 'It has a color of its own, which no zoom widens'],
    ['tides-turn-twice', 410, 6, 17, 'Two highs and two lows a day, but one at the shortest days'],
    ['night-ground', 230, 5, 21, 'The ground at night is #12172c, not black'],
    ['release-steps', 1600, 3, 40, 'What is checked before a version goes out', ['dead']],
    ['first-map-library', 5200, 0, null, 'Why the first library was left', ['never']],
    [
      'old-buoy-format',
      2700,
      0,
      null,
      'The format the buoys sent until October',
      ['never', 'dead'],
    ],
    ['icons-of-the-legend', 380, 0, null, 'Which icon stands for which wind'],
  ],
  lantern: [
    ['one-light-at-a-time', 900, 11, 2, 'A second light turns the first one off'],
    ['battery-readings', 1300, 4, 12, 'The first reading after a start is too high'],
    ['paper-shades', 700, 0, null, 'Which papers were tried', ['never']],
  ],
  logbook: [
    ['export-of-a-week', 1500, 19, 0, 'A week goes from Monday, and the last line has no break'],
    [
      'how-entries-are-dated',
      800,
      16,
      4,
      'By the day they are about, not the day they were written',
    ],
    ['photos-are-kept-apart', 1100, 7, 8, 'Beside the entries, each by its own hash'],
    ['words-of-the-keeper', 640, 5, 15, 'How they write, which no edit smooths over'],
  ],
};
/** The memories that lead to others by their name, by which the web joins them. */
const LEADS = {
  'colors-of-the-chart': ['chart-edges', 'shore-line', 'night-ground', 'icons-of-the-legend'],
  'pictures-beside-the-old-ones': ['colors-of-the-chart', 'chart-edges', 'release-steps'],
  'readings-come-late': ['harbours-without-wind', 'forecast-twice-a-day', 'old-buoy-format'],
  'chart-edges': ['shore-line'],
  'forecast-twice-a-day': ['tides-turn-twice', 'readings-come-late'],
  'first-map-library': ['chart-edges'],
  'one-light-at-a-time': ['battery-readings'],
  'export-of-a-week': ['how-entries-are-dated', 'words-of-the-keeper'],
  'photos-are-kept-apart': ['how-entries-are-dated'],
};
const RULES = {
  tidepool: [
    ['chart', 6100, 33, 0, ['src/lib/chart/**', 'src/lib/TideChart.svelte']],
    ['stations', 4300, 21, 1, ['src/lib/stations/**']],
    ['forecast', 2800, 12, 6, ['src/lib/forecast.ts', 'src/routes/api/**']],
    ['release', 1500, 4, 12, ['scripts/release/**']],
    ['legend', 900, 2, 30, ['src/lib/Legend.svelte']],
    ['old-map', 2100, 0, null, ['src/lib/map/**'], ['nowhere']],
  ],
};
const SKILLS = [
  ['svg-art', 190, 3900, 34, 0, 'Draws icons and logos in code'],
  ['blender', 150, 5200, 18, 2, 'Builds models from the command line'],
  ['docx', 240, 8100, 6, 11, 'Reads and writes Word documents', 'synced'],
  ['xlsx', 250, 7400, 3, 19, 'Works on spreadsheets', 'synced'],
  ['deep-research', 151, 2900, 0, null, 'Coordinates research over many sources', 'synced'],
  ['morning', 92, 2200, 0, null, 'Shows the morning as a page', 'synced'],
  ['pptx', 246, 9000, 0, null, 'Any time a slide deck is involved', 'synced'],
  ['kite-photos', 130, 1800, 0, null, 'Sorts photographs taken from a kite'],
];

/** The chats that read and wrote, which the sample world has. */
const chat = (world, title) => {
  const own = world.conversations.find((one) => one.title === title);
  return { id: own.id, title };
};

function weeks(chats, days) {
  if (days === null) return [];
  const last = 13 - Math.min(13, Math.floor(days / 7)),
    all = Array(14).fill(0);
  for (let left = chats, at = last, n = 0; left > 0 && at >= 0; at--, n++) {
    const part = Math.max(1, Math.round(left * (n ? 0.32 : 0.4)));
    all[at] = Math.min(left, part);
    left -= all[at];
  }
  return all;
}

const version = (path) => Buffer.from(path).toString('hex').slice(-24).padStart(24, '0');

/** The files of the sample world's Windows, as the app answers for them. */
function look(world) {
  const now = Math.floor(Date.parse(world.now) / 1000);
  const used = (chats, days) => ({
    chats,
    times: Math.round(chats * 1.7),
    ...(days === null ? {} : { last: now - days * DAY - 3000 }),
    weeks: weeks(chats, days),
  });
  const items = [];
  const add = (item) =>
    items.push({
      agent: 'claude',
      of: 'yours',
      bytes: item.tokens * 3,
      lines: Math.ceil(item.tokens / 14),
      used: used(0, null),
      changed: now - 20 * DAY,
      version: version(item.path),
      flags: [],
      ...item,
    });
  const every = (chats) => used(chats, 0);
  add({
    path: `${HOME}/.claude/CLAUDE.md`,
    kind: 'instructions',
    name: 'CLAUDE.md',
    loads: 'start',
    tokens: 760,
    used: every(167),
    changed: now - 3 * DAY,
  });
  add({
    path: `${HOME}/.codex/AGENTS.md`,
    kind: 'instructions',
    agent: 'codex',
    name: 'AGENTS.md',
    loads: 'start',
    tokens: 300,
    used: every(24),
  });
  PROJECTS.forEach((project, at) => {
    const own = folder(project.name);
    add({
      path: `${own}/CLAUDE.md`,
      kind: 'instructions',
      project: at,
      name: 'CLAUDE.md',
      loads: 'start',
      tokens: [6140, 1540, 2340][at],
      used: every(project.chats),
      changed: now - (at + 1) * DAY,
      writer: chat(world, 'Show the wind under the tide'),
      flags: at ? [] : ['large'],
    });
    if (project.codex)
      add({
        path: `${own}/AGENTS.md`,
        kind: 'instructions',
        agent: 'codex',
        project: at,
        name: 'AGENTS.md',
        loads: 'start',
        tokens: [4900, 0, 2100][at],
        used: every(12),
        flags: at ? [] : ['cut'],
      });
    add({
      path: `${kept(project.name)}/MEMORY.md`,
      kind: 'list',
      project: at,
      name: 'MEMORY.md',
      loads: 'start',
      tokens: [4100, 1200, 2600][at],
      used: every(project.chats),
      changed: now - at * DAY,
      flags: at ? [] : ['near'],
    });
    for (const [name, tokens, chats, days, about, flags = []] of MEMORIES[project.name]) {
      add({
        path: `${kept(project.name)}/${name}.md`,
        kind: 'memory',
        project: at,
        name,
        loads: 'look',
        tokens,
        about,
        flags,
        used: used(chats, days),
        changed: now - (days ?? 60) * DAY - 9 * DAY * (name === 'icons-of-the-legend' ? -6 : 1),
        writer: chat(
          world,
          at === 1
            ? 'Plan the offline mode'
            : at
              ? 'The export cuts the last line of a week'
              : 'Show the wind under the tide',
        ),
      });
    }
    for (const [name, tokens, chats, days, paths, flags = []] of RULES[project.name] ?? []) {
      add({
        path: `${own}/.claude/rules/${name}.md`,
        kind: 'rule',
        project: at,
        name,
        loads: 'touch',
        tokens,
        paths,
        flags,
        used: used(chats, days),
        changed: now - 8 * DAY,
        writer: chat(world, 'Review the chart’s code'),
      });
    }
  });
  add({
    path: `${folder('tidepool')}/scripts/CLAUDE.md`,
    kind: 'instructions',
    project: 0,
    within: 'scripts',
    name: 'scripts/CLAUDE.md',
    loads: 'touch',
    tokens: 480,
    used: used(8, 5),
  });
  for (const [name, listed, tokens, chats, days, about, of] of SKILLS) {
    add({
      path: `${HOME}/.claude/skills/${name}/SKILL.md`,
      kind: 'skill',
      name,
      loads: 'use',
      listed,
      tokens,
      about,
      used: used(chats, days),
      flags: chats ? [] : ['unused'],
      of: of ?? 'yours',
    });
  }
  add({
    path: 'skill:loop',
    kind: 'skill',
    of: 'agent',
    name: 'loop',
    loads: 'use',
    listed: 210,
    tokens: 0,
    bytes: 0,
    lines: 0,
    about: null,
    used: used(9, 1),
    version: '',
  });
  for (const item of items) {
    const leads = (LEADS[item.kind === 'memory' ? item.name : ''] ?? []).map((name) =>
      items.findIndex((one) => one.kind === 'memory' && one.name === name),
    );
    if (leads.length) item.leads = leads;
  }
  const start = (own) =>
    own && { agent: own[0], skills: own[1], instructions: own[2], lists: own[3] };
  const undo = [
    { id: '00000000-0000-4000-8000-00000000c001', at: now - 2 * DAY, says: 'Forgot 4 memories' },
    { id: '00000000-0000-4000-8000-00000000c002', at: now - 5 * DAY, says: 'Turned off morning' },
  ];
  return {
    items,
    projects: PROJECTS.map((own) => ({
      name: own.name,
      path: folder(own.name),
      folders: [folder(own.name)],
      there: true,
      git: true,
      claude: used(own.chats, 0),
      codex: used(own.codex ? 12 : 0, own.codex ? 2 : null),
      claudeStart: start(own.start),
      codexStart: start(own.codex),
    })),
    nowhere: {
      name: '',
      path: '',
      folders: [],
      there: true,
      git: false,
      claude: used(8, 3),
      codex: used(0, null),
      claudeStart: start([40900, 5400, 760, 0]),
    },
    gone: [
      {
        path: `${HOME}/.claude/projects/C--Projects-tidepool-try/memory`,
        version: 'one',
        of: `${BASE}/tidepool-try`,
        files: 61,
        others: 2,
        tokens: 48200,
        same: 58,
        changed: now - 33 * DAY,
      },
      {
        path: `${HOME}/.claude/projects/C--Projects-kites/memory`,
        version: 'one',
        of: `${BASE}/kites`,
        files: 9,
        tokens: 7100,
        same: 0,
        changed: now - 71 * DAY,
      },
    ],
    since: now - 94 * DAY,
    at: now,
    counted: true,
    asks: ['claude', 'codex'],
    undo,
    proposals: [
      {
        id: PROPOSED,
        folder: `${HOME}/copies/${PROPOSED}`,
        at: now - 1500,
        about: 'the context of tidepool',
        chat: chat(world, 'Round the heights to a tenth').id,
      },
      {
        id: ASKED,
        folder: `${HOME}/copies/${ASKED}`,
        at: now - 240,
        about: '3 files of my context',
        chat: chat(world, 'Show the wind under the tide').id,
      },
    ],
  };
}
const PROPOSED = '00000000-0000-4000-8000-00000000d001',
  ASKED = '00000000-0000-4000-8000-00000000d002';

/** The files of the distribution, of one project. */
function linux(world) {
  const own = look(world),
    home = '/home/me';
  const move = (path) =>
    path
      .replace(`${BASE}/tidepool`, '/home/me/buoys')
      .replace(HOME, home)
      .replace('C--Projects-tidepool', '-home-me-buoys');
  const there = own.items.filter(
    (one) =>
      one.agent === 'claude' &&
      (one.project === 0 || (one.project === undefined && one.of !== 'synced')) &&
      !['nowhere', 'large', 'near'].some((flag) => one.flags.includes(flag)),
  );
  const items = there.map((one) => ({
    ...one,
    path: move(one.path),
    // Which were never used is known once every chat was read.
    flags: one.flags.filter((flag) => !['never', 'unused'].includes(flag)),
    ...(one.leads && {
      leads: one.leads.map((at) => there.indexOf(own.items[at])).filter((at) => at >= 0),
    }),
  }));
  const [project] = own.projects;
  return {
    ...own,
    items,
    gone: [],
    undo: [],
    proposals: [],
    nowhere: undefined,
    counted: false,
    reading: { done: 118, of: 240 },
    projects: [
      {
        ...project,
        name: 'buoys',
        path: '/home/me/buoys',
        folders: ['/home/me/buoys'],
        codexStart: undefined,
        codex: { chats: 0, times: 0, weeks: [] },
      },
    ],
  };
}

const TEXT = `---
name: chart-edges
description: "The line between two shades is one pixel, whatever the zoom"
metadata:
  type: project
---

The edge between two shades of the chart is **one pixel** of the display, whatever the zoom.

**Why:** a softer one read as a third shade, which the reader took for shallow water.

**How to apply:** draw it after both shades, in the darker of the two. The shades themselves are in [[colors-of-the-chart]], and how each picture is checked in [[pictures-beside-the-old-ones]].

- At night the edge goes to the lighter one.
- Never on the shore, which has a line of its own: see [[shore-line]].
- The legend draws its samples with the same edge, so that both read alike.

At a zoom below 40% the shades are drawn without it, since two edges would touch there and read as a line of their own. The pictures of that are kept beside the others, one at noon and one at night, and each is looked at in its full size.

The first way tried was a blur of three pixels, which looked right on the display it was made on and wrong on every other one.
`;

/** One file opened, by its path. */
function opened(world, path) {
  const now = Math.floor(Date.parse(world.now) / 1000);
  const lead = (name) => ({ path: `${kept('tidepool')}/${name}.md`, name });
  return {
    path,
    text: TEXT,
    version: version(path),
    why: 'a softer one read as a third shade, which the reader took for `shallow water`.',
    story: [
      {
        at: now - DAY,
        added: 3,
        removed: 1,
        chat: chat(world, 'Show the wind under the tide'),
        reply: 'r2',
        asked: 'At night the edge is too dark, make it the lighter one there',
      },
      { at: now - 6 * DAY, added: 1, removed: 0, commit: 'docs: the legend has the same edge' },
      {
        at: now - 13 * DAY,
        added: 14,
        removed: 0,
        fresh: true,
        chat: chat(world, 'Review the chart’s code'),
        reply: 'r1',
        asked: 'The two blues of the chart run into each other. Can they meet at a clear edge?',
      },
    ],
    readers: [
      'Show the wind under the tide',
      'Round the heights to a tenth',
      'Read the forecast twice a day',
    ].map((title, at) => ({ ...chat(world, title), last: now - at * DAY - 4000, times: 3 - at })),
    leads: [lead('colors-of-the-chart'), lead('pictures-beside-the-old-ones'), lead('shore-line')],
    dead: [],
  };
}

const hunk = (at, less, more) => ({
  oldStart: at,
  oldLines: less.length,
  newStart: at,
  newLines: more.length,
  lines: [...less.map((line) => `-${line}`), ...more.map((line) => `+${line}`)],
});
const file = (path, kind, was, tokens, hunks, more = {}) => ({
  path,
  name: path
    .split('/')
    .slice(path.includes('/memory/') ? -2 : -1)
    .join('/'),
  project: 'tidepool',
  kind,
  was,
  now: tokens,
  added: hunks.flatMap((own) => own.lines).filter((line) => line[0] === '+').length,
  removed: hunks.flatMap((own) => own.lines).filter((line) => line[0] === '-').length,
  hunks,
  ...more,
});
const proposal = (world) => ({
  id: PROPOSED,
  folder: `${HOME}/copies/${PROPOSED}`,
  at: Math.floor(Date.parse(world.now) / 1000) - 1500,
  about: 'the context of tidepool',
  chat: chat(world, 'Round the heights to a tenth').id,
  ready: true,
  summary:
    'Every chat of tidepool would start with 2.4K tokens less, and two notes that nobody read since October would go. Nothing that still holds is lost.',
  changes: [
    {
      id: 'a1',
      title: 'Say what the chart is made of once',
      why: 'CLAUDE.md told it again in its rule, which loads with the chart’s own files.',
      done: false,
      less: 1940,
      files: [
        file(`${folder('tidepool')}/CLAUDE.md`, 'updated', 6140, 4200, [
          hunk(
            41,
            [
              '- The chart is drawn in one path for each shade, from the deepest to the driest, and each shade has a',
              '  color of its own, which the legend reads too.',
            ],
            ['- How the chart is drawn is in `.claude/rules/chart.md`.'],
          ),
        ]),
      ],
    },
    {
      id: 'a2',
      title: 'Join the two notes about the edges of the chart',
      why: 'Both say that an edge is one pixel, and one of them why.',
      done: true,
      undo: '00000000-0000-4000-8000-00000000c003',
      files: [
        file(`${kept('tidepool')}/chart-edges.md`, 'updated', 640, 890, [
          hunk(9, [], ['- The shore has a line of its own, which no zoom widens.']),
        ]),
        file(`${kept('tidepool')}/shore-line.md`, 'deleted', 720, 0, [
          hunk(1, ['The shore has a line of its own.', 'No zoom widens it.'], []),
        ]),
      ],
    },
    {
      id: 'a3',
      title: 'Forget the format the buoys sent until October',
      why: 'No file of the project reads it any more: the last one went on November 2.',
      done: false,
      less: 40,
      trouble: 'tidepool/memory/old-buoy-format.md was changed since its agent read it.',
      files: [
        file(
          `${kept('tidepool')}/old-buoy-format.md`,
          'deleted',
          2700,
          0,
          [
            hunk(
              1,
              ['The buoys send a line for each reading, its fields parted by a semicolon.'],
              [],
            ),
          ],
          { changed: true },
        ),
        file(
          `${kept('tidepool')}/MEMORY.md`,
          'updated',
          4100,
          4060,
          [
            hunk(
              12,
              ['- [Old buoy format](old-buoy-format.md) — what they sent until October'],
              [],
            ),
          ],
          { itself: true },
        ),
      ],
    },
    {
      id: 'a4',
      title: 'List two skills by their names alone',
      why: 'No chat has used them since September.',
      done: false,
      less: 330,
      files: [],
      skills: [
        { name: 'pptx', to: 'name' },
        { name: 'morning', to: 'off' },
      ],
    },
    {
      id: 'a5',
      title: 'Delete the skill that sorts kite photographs',
      why: 'The project it was for is gone, and no chat ever used it.',
      done: false,
      less: 130,
      files: [
        {
          ...file(`${HOME}/.claude/skills/kite-photos/SKILL.md`, 'deleted', 1800, 0, [
            hunk(1, ['Sort the photographs by the wind of the day they were taken on.'], []),
          ]),
          name: 'skills/kite-photos/SKILL.md',
          project: 'every project',
          others: 4,
        },
      ],
    },
    {
      id: 'a6',
      title: 'Take the late readings into the note about stations',
      why: 'Both are about when a reading is to be trusted.',
      done: false,
      trouble: 'There is no copy tidepool/memory/stations.md.',
      files: [
        file(`${kept('tidepool')}/readings-come-late.md`, 'deleted', 1900, 0, [
          hunk(1, ['A reading can be 40 minutes old.'], []),
        ]),
      ],
    },
  ],
  less: 2400,
  strays: [],
  counted: true,
});

/** What each computer answers of its files. */
export function answers(world) {
  const [win, wsl, vps] = world.fleet.environments.map((own) => own.id);
  const done = (count) => ({ done: count, undo: '00000000-0000-4000-8000-00000000c009', left: [] });
  const op = (name, more = {}) => ({ request: { op: name, ...more } });
  const own = process.env.CONTEXT_LOOK;
  return {
    ...world.answers,
    manage_context_files: {
      $by: [
        [
          { environmentId: win, ...op('look') },
          own ? JSON.parse(readFileSync(own, 'utf8')) : look(world),
        ],
        [{ environmentId: wsl, ...op('look') }, linux(world)],
        [
          { environmentId: vps, ...op('look') },
          { items: [], projects: [], gone: [], since: 0, at: 0, counted: true, asks: ['claude'] },
        ],
        [
          op('open', { path: `${HOME}/.claude/skills/svg-art/SKILL.md` }),
          {
            ...opened(world, 'x'),
            text: '# Drawings in code\n\nBegin with the largest shape. Look at it at the size it is used at.',
            why: null,
            leads: [],
            story: [],
            others: 12,
            holds: 'all',
          },
        ],
        [
          op('open', { path: 'skill:loop' }),
          { path: 'skill:loop', story: [], readers: [], leads: [], dead: [] },
        ],
        [op('open'), opened(world, `${kept('tidepool')}/chart-edges.md`)],
        [op('proposal', { id: PROPOSED }), proposal(world)],
        [
          op('proposal'),
          {
            ...proposal(world),
            id: ASKED,
            about: '3 files of my context',
            chat: chat(world, 'Show the wind under the tide').id,
            ready: false,
            summary: '',
            changes: [],
          },
        ],
        [op('delete'), done(1)],
        [op('switch'), done(2)],
        [op('list'), done(1)],
        [op('mend'), done(2)],
        [op('drop'), done(61)],
        [op('undo'), done(1)],
        [op('move'), done(1)],
        [op('write'), { ...done(1), version: 'written' }],
        [op('accept'), done(1)],
        [op('dismiss'), {}],
      ],
    },
  };
}

const page = 'usage/context',
  away = ['away'],
  down = ['wheel', `context/start/${folder('tidepool')}`, 60];
const first = [down, ['click', `context/${kept('tidepool')}/colors-of-the-chart.md`]],
  acts = [...first, ['wheel', 'context/text', 60]];
const tidy = ['click', 'context/tidy'];
export const PLACES = {
  context: [page, away],
  contextskills: [page, ['click', 'context/skills'], away],
  contextcodex: [page, ['click', 'tab/Codex'], away],
  contexttable: [page, ['click', 'tab/Files'], away],
  contextmemories: [
    page,
    ['click', 'tab/Files'],
    ['click', 'tab/Memories'],
    ['click', 'context/by Used'],
    away,
  ],
  contextmap: [page, ['click', 'tab/Map'], away],
  contextuse: [page, ['click', 'tab/Map'], ['click', 'tab/By use'], away],
  contextinto: [
    page,
    ['click', 'tab/Map'],
    ['click', `context/area/project ${folder('tidepool')}`],
    away,
  ],
  contextintouse: [
    page,
    ['click', 'tab/Map'],
    ['click', 'tab/By use'],
    ['click', `context/area/project ${folder('tidepool')}`],
    away,
  ],
  // The memories as a web, a dot of it under the pointer, and one taken along.
  contextweb: [page, ['click', 'tab/Web'], away],
  contextwebdot: [page, ['click', 'tab/Web'], ['hover', 'web/dot/colors-of-the-chart']],
  contextwebheld: [
    page,
    ['click', 'tab/Web'],
    ['press', 'web/dot/chart-edges'],
    ['hover', 'web/group/1'],
  ],
  contextwebgroup: [page, ['click', 'tab/Web'], ['click', 'web/group/0'], away],
  contextdown: [page, down, away],
  contextone: [page, ...first, away],
  contextwhole: [page, ...first, ['click', 'context/readers'], away],
  contextrule: [page, ['click', `context/${folder('tidepool')}/.claude/rules/chart.md`], away],
  contextskill: [
    page,
    ['click', 'tab/Files'],
    ['click', 'tab/Skills'],
    ['click', `context/row/${HOME}/.claude/skills/svg-art/SKILL.md`],
    away,
  ],
  contextown: [
    page,
    ['click', 'tab/Files'],
    ['click', 'tab/Skills'],
    ['click', 'context/row/skill:loop'],
    away,
  ],
  contextacts: [page, ...acts, away],
  contextedit: [page, ...acts, ['click', 'context/edit'], away],
  // What is written there is led to once it is closed.
  contextdraft: [
    page,
    ['click', 'tab/Files'],
    ['click', `context/row/${kept('tidepool')}/colors-of-the-chart.md`],
    ['wheel', 'context/text', 60],
    ['click', 'context/edit'],
    ['click', 'context/area'],
    ['type', 'And the shallows.'],
    ['click', 'context/close'],
    away,
  ],
  contextmove: [page, ...acts, ['click', 'context/move'], away],
  contexttidy: [page, tidy, away],
  contextunused: [page, tidy, ['click', 'context/tidy/unused'], away],
  contextgone: [page, tidy, ['click', 'context/tidy/gone'], away],
  contextask: [page, tidy, ['click', 'context/ask'], away],
  contextprop: [page, tidy, ['click', `context/begun/${PROPOSED}`], away],
  contextdelete: [
    page,
    ['click', 'tab/Files'],
    ['click', 'tab/Skills'],
    ['click', `context/row/${HOME}/.claude/skills/svg-art/SKILL.md`],
    ['click', 'context/delete'],
    away,
  ],
  contextpropend: [
    page,
    tidy,
    ['click', `context/begun/${PROPOSED}`],
    ['wheel', 'context/change/a3', 60],
    away,
  ],
  contextwsl: [page, ['click', 'tab/WSL · Ubuntu'], away],
  contextwsluse: [
    page,
    ['click', 'tab/WSL · Ubuntu'],
    ['click', 'tab/Map'],
    ['click', 'tab/By use'],
    away,
  ],
};
