// A reply whose words are longer than their lines, and which took hours: the steps of its plan, its commands and its
// files (docs/standards/native-window.md). What says how long something took keeps its room there. The design's page
// has short names alone, so the window is pictured by itself (window.mjs).
const MINUTE = 60_000;

/** The steps of its plan, with the minutes each took and what was done for it. */
const STEPS = [
  [
    'Study the readings: which stations tell the wind, and how each writes it',
    33.85,
    { edit: 2, run: 60, read: 8 },
  ],
  [
    'Chart: draw the wind under the tide, with its gaps and its gusts (every station, by the hour)',
    49.77,
    { edit: 10, run: 41, read: 9 },
  ],
  ['Mend the tests', 6.9, { read: 10, run: 33 }],
  [
    'Keep both charts in step as one moves over the one or the other, on a phone too, where a finger scrolls the page, and tell the hour in both',
    132,
    { edit: 4, run: 12 },
  ],
];
const FOLDER = 'C:\\Projects\\tidepool\\';
const COMMAND =
  'npx playwright test tests/charts.spec.ts --project=desktop --project=phone --grep "the wind under the tide" --update-snapshots --workers=4';
const PATH =
  'src\\lib\\charts\\readings\\by-the-hour\\with-gaps-and-gusts\\TheWindUnderTheTideOfEveryStation.svelte';

let made = 0;
const call = (startMs, more) => ({
  type: 'activity',
  text: '',
  tool: {
    ...{
      id: `claude:long-${++made}`,
      revision: 2,
      category: 'tool',
      status: 'complete',
      startMs: Math.round(startMs),
    },
    ...{ facts: [], sources: [], agents: [], ...more },
  },
});
const KINDS = {
  read: () => ({
    name: 'Read',
    operation: 'read',
    path: FOLDER + PATH.replace('Station', `Station${made}`),
    output: { lines: 40, bytes: 900 },
  }),
  run: () => ({
    name: 'Bash',
    operation: 'command',
    commandRun: true,
    shell: 'bash',
    command: COMMAND,
    output: { lines: 2, bytes: 44, exitCode: 0 },
  }),
  edit: () => ({
    name: 'Edit',
    operation: 'edit',
    path: FOLDER + PATH.replace('Station', `Station${made}`),
  }),
};

/** What was done for a step that began at `from` and took `minutes`, one after another. */
function worked(from, minutes, counts) {
  const all = Object.entries(counts).flatMap(([kind, count]) =>
    Array.from({ length: count }, () => kind),
  );
  const each = (minutes * MINUTE) / all.length;
  return all.map((kind, at) =>
    call(from + at * each, { ...KINDS[kind](), elapsedMs: Math.round(each * 0.9) }),
  );
}

const blocks = [],
  steps = [];
let at = 0;
for (const [title, minutes, counts] of STEPS) {
  steps.push({ at, title });
  blocks.push(...worked(at, minutes, counts));
  at += minutes * MINUTE;
}
const told = (steps, whole) => ({
  version: 1,
  revision: 1,
  runId: 'long',
  spent: { commands: whole },
  timeline: { kinds: ['commands'], runs: [0, whole] },
  steps,
});

/** The reply once it ended. */
export const ended = {
  status: 'complete',
  durationMs: at,
  timeSpent: told(steps, at),
  blocks: [
    ...blocks,
    { type: 'markdown', text: 'The wind stands under the tide at every station now.' },
  ],
};
/** The reply while it is at a command, for the last step of its plan. */
export const runs = (now) => {
  const own = [
    ...blocks,
    call(at, {
      name: 'Bash',
      operation: 'command',
      commandRun: true,
      shell: 'bash',
      command: COMMAND,
      status: 'running',
      elapsedMs: 4 * MINUTE,
    }),
  ];
  const last = {
    at,
    title:
      'Show both on one page, each as high as there is room for, with the hours between the two and the stations beside them',
  };
  const plan = [...steps, last].map(({ title }, place, all) => ({
    id: `step ${place}`,
    title,
    status: place === all.length - 1 ? 'running' : 'complete',
  }));
  return [
    own,
    {
      createdAt: new Date(Date.parse(now) - at - 4 * MINUTE).toISOString(),
      plan: { revision: 1, steps: plan },
      timeSpent: told([...steps, last], at + 4 * MINUTE),
    },
  ];
};
