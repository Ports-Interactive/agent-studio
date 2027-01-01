// A command that prints while it runs, or tests that come in, in the chat whose reply is at work, on both sides
// of a picture (docs/standards/native-window.md): the page's own running command (dump.mjs), and the window's,
// whose computer answers what came so far (window.mjs).

/** What it prints in all, of which so much is there. */
const LINES = [
  'Reading 12 stations',
  'barra-do-sul     168 hours',
  'ponta-alta       168 hours',
  'porto-novo       161 hours, 7 without wind',
  'farol-velho      168 hours',
  'ilha-das-gaivotas 168 hours',
  'praia-do-norte   ETIMEDOUT, once more in 5s',
  'praia-do-norte   168 hours',
  'enseada          168 hours',
  'costa-brava      168 hours',
];
const PART = 0.8;
const command = { what: 'npm run readings', why: 'Read a week of readings', took: 9 };
/** So many tests, of which so many are through and one has failed. */
const TESTS = { all: 48, through: 31, bad: 24 };
const suite = { what: 'npm test', why: 'Run the tests of the chart', took: 9 };

/** Puts a call where the page's reply is at work, `open` or not. */
const atWork = (own, open) => {
  const call = JSON.stringify(own);
  return `const c=chatOf("tide"),r=[...c.log].reverse().find((e)=>e.parts),k=r.parts.at(-1).calls.at(-1);Object.assign(k,${call});c.run.call=k;c.why=k.why;S.shown[k.id]=${open};reKey(c);touch(c);draw()`;
};
export const onPage = (open) => atWork({ t: 'run', ...command, out: LINES, part: PART }, open);
export const testsOnPage = () =>
  atWork({ t: 'test', ...suite, n: TESTS.all, part: TESTS.through / TESTS.all, bad: 1 }, false);

const CALL = 'claude:prints';

/** The call in the window's `world`, where the reply `id` is at work: its chats, and what its computer answers. */
const within = (world, id, command, printed) => {
  const tool = {
    ...{
      id: CALL,
      revision: 1,
      category: 'tool',
      name: 'Bash',
      operation: 'command',
      commandRun: true,
      shell: 'bash',
    },
    ...{
      status: 'running',
      command: command.what,
      detail: command.why,
      startMs: 50250,
      elapsedMs: command.took * 1000,
    },
    ...{ facts: [], sources: [], agents: [] },
  };
  const runs = (message) => ({
    ...message,
    blocks: [...message.blocks.slice(0, -1), { type: 'activity', text: '', tool }],
  });
  const conversations = world.conversations.map((chat) => ({
    ...chat,
    messages: chat.messages.map((message) => (message.id === id ? runs(message) : message)),
  }));
  const lines = printed.map((line) => `${line}\n`).join('');
  const place = { from: lines.length, seen: lines.length, known: true };
  const told = { line: '', ...place, over: false };
  // Whoever has all of that hears of nothing more.
  const answers = [
    [{ after: place }, { ...told, lines: '' }],
    [{ toolId: CALL }, { ...told, lines }],
  ];
  return { conversations, answers: { ...world.answers, read_live_output: { $by: answers } } };
};
export const inWindow = (world, id) =>
  within(world, id, command, LINES.slice(0, Math.ceil(PART * LINES.length)));
export const testsInWindow = (world, id) => {
  const test = (_, at) =>
    `  ${at === TESTS.bad ? ' x ' : 'ok '} ${at + 1} [edge] › tests/chart.spec.ts:${12 + at * 9}:1 › hour ${at} (0.3s)`;
  const through = Array.from({ length: TESTS.through }, test);
  return within(world, id, suite, [`Running ${TESTS.all} tests using 4 workers`, '', ...through]);
};

/** The line of the window that opens it. */
export const lineOf = (id) => `${id}/work//tool:${CALL}`;
