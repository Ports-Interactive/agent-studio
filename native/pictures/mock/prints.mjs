// A command that prints while it runs, in the chat whose reply is at work, on both sides of a picture
// (docs/standards/native-window.md): the page's own running command (dump.mjs), and the window's,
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

/** Puts it where the page's reply is at work, `open` or not. */
export const onPage = (open) => {
  const call = JSON.stringify({ t: 'run', ...command, out: LINES, part: PART });
  return `const c=chatOf("tide"),r=[...c.log].reverse().find((e)=>e.parts),k=r.parts.at(-1).calls.at(-1);Object.assign(k,${call});c.run.call=k;c.why=k.why;S.shown[k.id]=${open};reKey(c);touch(c);draw()`;
};

const CALL = 'claude:prints';

/** The same in the window's `world`, where the reply `id` is at work: its chats, and what its computer answers. */
export const inWindow = (world, id) => {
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
  const lines = LINES.slice(0, Math.ceil(PART * LINES.length))
    .map((line) => `${line}\n`)
    .join('');
  const place = { from: lines.length, seen: lines.length, known: true };
  const told = { line: '', ...place, over: false };
  // Whoever has all of that hears of nothing more.
  const answers = [
    [{ after: place }, { ...told, lines: '' }],
    [{ toolId: CALL }, { ...told, lines }],
  ];
  return { conversations, answers: { ...world.answers, read_live_output: { $by: answers } } };
};

/** The line of the window that opens it. */
export const lineOf = (id) => `${id}/work//tool:${CALL}`;
