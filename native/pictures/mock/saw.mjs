// The pictures an agent looked at on its way, in a chat of their own (docs/standards/native-window.md): one, several
// one after another, one among files, and more than show at once. The design's page has none, so the window alone is
// pictured (window.mjs).

/** The pictures of the sample world, by the place of each among those a reply shows (`novo`, `farol`, …). */
const DRAWN = { novo: 0, farol: 1, before: 2, after: 3, icon: 4 };
const FOLDER = 'C:\\Projects\\tidepool\\';

let at = 0;
const call = (id, more) => ({
  type: 'activity',
  text: '',
  tool: {
    ...{ id: `claude:${id}`, revision: 2, category: 'tool', status: 'complete', startMs: (at += 2000), elapsedMs: 300 },
    ...{ facts: [], sources: [], agents: [], ...more },
  },
});
const says = (id, text) => ({ type: 'activity', text, progress: { id, revision: 1 } });
const look = (drawn, id = drawn, path = `shots\\${id}.png`) =>
  call(`saw-${id}`, { name: 'View image', operation: 'viewImage', path: FOLDER + path, output: { lines: 0, bytes: 0, images: 1 }, drawn });
const file = (path) =>
  call('saw-code', { name: 'Read', operation: 'read', path: FOLDER + path, output: { lines: 40, bytes: 900 } });
const ran = call('saw-run', {
  ...{ name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', command: 'npm run shots' },
  ...{ detail: 'Picture the page again', elapsedMs: 8000, output: { lines: 2, bytes: 44, exitCode: 0 } },
});

const blocks = [
  says('first', 'The chart stands under the table now. I’ll look at the page as it is.'),
  look('before'),
  ran,
  says('then', 'Then after the change, at both harbours and with the icon:'),
  ...[look('after'), look('novo', 'porto-novo'), look('farol', 'farol-velho-at-night'), look('icon')],
  says('last', 'The night needs another ground.'),
  ...[file('src\\lib\\TideChart.svelte'), look('farol', 'night-2')],
  says('all', 'Every hour of a day, for the way the light goes:'),
  ...Array.from({ length: 12 }, (_, hour) => look(hour % 2 ? 'novo' : 'farol', `hour-${String(hour * 2).padStart(2, '0')}`)),
];

/** What the reply did, without what only this file knows of it. */
export const calls = blocks.map((block) => {
  if (!block.tool) return block;
  const { drawn: _, ...tool } = block.tool;
  return { ...block, tool };
});

/** What its computer answers, with the pictures `picture` finds of the sample world. */
export function answers(world, picture) {
  const stream = (text) => ({ text, bytes: text.length, complete: true });
  const kept = (text, images = []) => ({ truncated: false, stdout: stream(text), stderr: stream(''), images, imagesOmitted: 0 });
  const looks = blocks.filter((block) => block.tool?.drawn).map(({ tool }) => [tool.id, picture(DRAWN[tool.drawn])]);
  const shape = ({ data, mediaType, bytes }) => {
    // A PNG says how large it is right after its beginning.
    const head = Buffer.from(data.slice(0, 64), 'base64');
    return [{ index: 0, mediaType, bytes, width: head.readUInt32BE(16), height: head.readUInt32BE(20) }];
  };
  return {
    ...world.answers,
    read_tool_output: {
      ...world.answers.read_tool_output,
      ...Object.fromEntries(looks.map(([id, own]) => [id, kept('', shape(own))])),
      'claude:saw-run': kept('12 pages in 3 sizes\nshots/before.png, after.png\n'),
      'claude:saw-code': { ...kept('<script lang="ts">\n  import { turns } from \'./tide\';\n'), startLine: 1 },
    },
    read_tool_output_image: {
      $by: [...looks.map(([toolId, own]) => [{ toolId }, own]), ...world.answers.read_tool_output_image.$by],
    },
  };
}

/** The line of the window that opens a call, or a list of several by the first of them. */
export const lineOf = (reply, id, list) => `${reply}/work//${list ? 'looks' : 'tool'}:claude:saw-${id}`;
