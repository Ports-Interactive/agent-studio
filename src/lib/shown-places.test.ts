import { describe, expect, it } from 'vitest';
import { groupActivityEntries, replyParts } from './activity-groups';
import { applyRunEvent, type ToolActivity } from './activity';
import type { ContentBlock, Message } from './domain';
import { markersIn } from './markdown';
import type { SentFiles } from './sent-files';
import { keysInWork, workPlaces } from './shown-places';

const runId = '10000000-0000-4000-8000-000000000001';
const tool = (id: string, name: string, extra: Partial<ToolActivity> = {}): ContentBlock => ({
  type: 'activity',
  text: name,
  tool: {
    id,
    name,
    revision: 1,
    category: 'tool',
    status: 'complete',
    sources: [],
    agents: [],
    facts: [],
    ...extra,
  },
});
const send = (id: string, extra: Partial<ToolActivity> = {}) =>
  tool(`claude:toolu_${id}`, 'mcp__agent_studio__compare_files', extra);
const run = (id: string) => tool(`claude:toolu_${id}`, 'Run command', { operation: 'command' });
const hook = (id: string) => tool(id, 'PostToolUse hook', { category: 'hook' });
const draw = (id: string, extra: Partial<ToolActivity> = {}) =>
  tool(`claude:toolu_${id}`, 'mcp__agent_studio__visualize', extra);
const said = (id: string, text: string): ContentBlock => ({
  type: 'activity',
  text,
  progress: { id, revision: 1 },
});
const note = (text: string): ContentBlock => ({ type: 'activity', text });
const thought = (id: string): ContentBlock => ({
  type: 'reasoning',
  id,
  revision: 1,
  text: 'The crown is too dark.',
  truncated: false,
});
const answer = (text: string): ContentBlock => ({ type: 'markdown', text });
const group = (id: string, toolId = `toolu_${id}`): SentFiles => ({
  id,
  revision: 1,
  runId,
  toolId,
  files: [{ index: 0, name: `${id}.png`, mediaType: 'image/png', bytes: 1 }],
});
const visual = (id: string, revision = 1) => ({
  id,
  revision,
  title: id,
  source: `<p>${id}</p>`,
});
const reply = (blocks: ContentBlock[], extra: Partial<Message> = {}): Message => ({
  id: 'reply',
  role: 'assistant',
  status: 'running',
  createdAt: '2026-12-24T12:00:00.000Z',
  runId,
  blocks,
  ...extra,
});
const text = (message: Message) =>
  message.blocks.flatMap((block) => (block.type === 'markdown' ? [block.text] : [])).join('\n');
const placesOf = (message: Message, limited = false) =>
  workPlaces(message, text(message), { limited });
const below = (message: Message) =>
  placesOf(message).stands.map(({ after, keys }) => [after, ...keys]);
const mark = (id: string) => `<!-- files:${id} -->`;

describe('where a reply shows what its agent sent on the way', () => {
  it('stands below the call that sent it while no text places it, and the work goes on under it', () => {
    const message = reply(
      [run('1'), send('crown'), note('Using mcp__agent_studio__compare_files'), run('2')],
      { sentFiles: [group('crown')] },
    );
    expect(below(message)).toEqual([['claude:toolu_crown', 'files:crown']]);
    expect(keysInWork(placesOf(message))).toEqual(new Set(['files:crown']));
    const tools = message.blocks.flatMap((b) => (b.type === 'activity' && b.tool ? [b.tool] : []));
    const { stands } = placesOf(message);
    const [part] = replyParts(message.blocks, tools, '', [], [], [], stands);
    expect(
      groupActivityEntries(part.entries).map((entry) =>
        entry.kind === 'tools' ? entry.tools.map(({ id }) => id) : entry.key,
      ),
    ).toEqual([
      ['claude:toolu_1', 'claude:toolu_crown'],
      'shown:claude:toolu_crown',
      ['claude:toolu_2'],
    ]);
  });

  it('keeps what one call after the other sent together, below the hooks of the last', () => {
    const message = reply(
      [send('a'), hook('h1'), send('b'), hook('h2'), run('1'), send('c'), thought('t'), send('d')],
      { sentFiles: ['a', 'b', 'c', 'd'].map((id) => group(id)) },
    );
    expect(below(message)).toEqual([
      ['h2', 'files:a', 'files:b'],
      ['claude:toolu_c', 'files:c'],
      ['claude:toolu_d', 'files:d'],
    ]);
    // Once a text places the first, the others keep the stand they had.
    const [stand] = placesOf(message).stands;
    message.blocks.push(said('p1', `Here is the first:\n\n${mark('a')}`));
    expect(placesOf(message).stands[0]).toEqual({ ...stand, keys: ['files:b'] });
  });

  it('shows at the markers of a comment, of which the last to place it has it', () => {
    const message = reply(
      [send('a'), said('p1', `First look:\n\n${mark('a')}\n\nMore soon.`), run('1')],
      { sentFiles: [group('a')] },
    );
    expect(placesOf(message)).toMatchObject({ comments: [['p1', ['files:a']]], stands: [] });
    message.blocks.push(said('p2', `Sent anew:\n\n${mark('a')}\n\n${mark('unknown')}`));
    expect(placesOf(message).comments).toEqual([['p2', ['files:a']]]);
    // A marker in a sentence, a quote or a code block places nothing.
    message.blocks.push(
      said('p3', `See ${mark('a')} here.\n\n> ${mark('a')}\n\n\`\`\`text\n${mark('a')}\n\`\`\``),
    );
    expect(placesOf(message).comments).toEqual([['p2', ['files:a']]]);
  });

  it('gives the answer what it places, and what was sent right before it', () => {
    const blocks = [
      send('early'),
      said('p1', 'The crowns still differ.'),
      send('late'),
      run('1'),
      said('p2', `Done.\n\n${mark('placed')}`),
      answer(`Done.\n\n${mark('placed')}`),
    ];
    const message = reply(blocks, {
      status: 'complete',
      sentFiles: [group('placed'), group('early'), group('late')],
    });
    // The answer is recorded among the comments too, and is none of them.
    expect(placesOf(message)).toEqual({
      comments: [],
      stands: [{ id: 'claude:toolu_early', after: 'claude:toolu_early', keys: ['files:early'] }],
      messages: [],
    });
    // While the reply runs, the comment may yet be one of many: both stand below their calls.
    message.status = 'running';
    message.blocks = blocks.slice(0, 5);
    expect(below(message)).toEqual([
      ['claude:toolu_early', 'files:early'],
      ['claude:toolu_late', 'files:late'],
    ]);
  });

  it('shows with the answer what no recorded call sent', () => {
    // As another device follows a reply whose earlier calls it does not have.
    const message = reply([answer('Done.')], { status: 'complete', sentFiles: [group('a')] });
    expect(placesOf(message)).toEqual({ comments: [], stands: [], messages: [] });
    expect(placesOf(reply([run('1')], { sentFiles: [group('a')] })).stands).toEqual([]);
    expect(placesOf(reply([send('a')]))).toEqual({ comments: [], stands: [], messages: [] });
  });

  it('keeps back what the answer does not place until the work arrives that tells where it stands', () => {
    const sentFiles = [group('a'), group('b'), group('generated-ig_1')];
    const light = reply([answer(`The two:\n\n${mark('a')}`)], { status: 'complete', sentFiles });
    const awaited = (message: Message) => workPlaces(message, text(message), { awaited: true });
    expect(awaited(light)).toEqual({
      comments: [],
      stands: [],
      messages: [],
      awaited: ['files:b'],
    });
    expect(keysInWork(awaited(light))).toEqual(new Set(['files:b']));
    // A reply that runs has it all in its work, as far as anything tells yet.
    expect(awaited(reply([], { sentFiles })).awaited).toEqual([
      'files:a',
      'files:b',
      'files:generated-ig_1',
    ]);
    expect(awaited(reply([])).awaited).toBeUndefined();
    const json = { settings: { outputSchema: '{}' } as unknown as Message['settings'] };
    expect(awaited({ ...light, ...json }).awaited).toBeUndefined();
  });

  it('keeps the last report in sight where the answer shows nothing', () => {
    const report = `The oak is committed:\n\n${mark('oak')}`;
    const blocks = [
      send('sketch'),
      said('p1', `A sketch:\n\n${mark('sketch')}`),
      send('oak'),
      said('p2', report),
      run('push'),
      said('p3', 'The oak is on GitHub now.'),
      answer('The oak is on GitHub now.'),
    ];
    const sentFiles = [group('sketch'), group('oak')];
    const message = reply(blocks, { status: 'complete', sentFiles });
    expect(placesOf(message)).toEqual({
      comments: [['p1', ['files:sketch']]],
      stands: [],
      messages: [],
      report: 'p2',
    });
    const tools = blocks.flatMap((b) => (b.type === 'activity' && b.tool ? [b.tool] : []));
    const parts = replyParts(blocks, tools, 'The oak is on GitHub now.', [], [], [{ id: 'p2' }]);
    expect(parts.map((part) => part.message?.text)).toEqual([report, undefined]);
    // One that is limited keeps its work in sight, one that runs shows it, and an answer that
    // shows something has the last word.
    expect(placesOf(message, true).report).toBeUndefined();
    expect(placesOf({ ...message, status: 'running' }).report).toBeUndefined();
    const placing = [...blocks.slice(0, -1), answer(`On GitHub.\n\n${mark('oak')}`)];
    expect(placesOf(reply(placing, { status: 'complete', sentFiles })).report).toBeUndefined();
    const last = [...blocks.slice(0, 5), send('last'), ...blocks.slice(5)];
    const sent = [...sentFiles, group('last')];
    expect(placesOf(reply(last, { status: 'complete', sentFiles: sent })).report).toBeUndefined();
  });

  it('leaves to a message to the user what it places, and what was sent right before it', () => {
    const message = reply(
      [send('a'), send('b'), said('m1', `Deployed.\n\n${mark('b')}`), run('1'), send('c')],
      {
        interim: [{ id: 'm1' }],
        sentFiles: ['a', 'b', 'c'].map((id) => group(id)),
      },
    );
    expect(placesOf(message)).toEqual({
      comments: [],
      stands: [{ id: 'claude:toolu_c', after: 'claude:toolu_c', keys: ['files:c'] }],
      messages: [['m1', ['files:a']]],
    });
    // A comment never takes what a message shows, nor stands as one beside it.
    message.blocks.push(said('p1', `Again:\n\n${mark('b')}\n\n${mark('c')}`), answer('All done.'));
    message.status = 'complete';
    expect(placesOf(message)).toMatchObject({ comments: [['p1', ['files:c']]] });
    expect(placesOf(message).report).toBeUndefined();
  });

  it('finds the calls of visuals, Gemini and older Codex files by their order', () => {
    const message = reply(
      [
        draw('1'),
        tool('gemini:x', 'send_files'),
        run('1'),
        draw('failed', { status: 'error' }),
        draw('2'),
        run('2'),
      ],
      {
        visualizations: [visual('first'), visual('second')],
        sentFiles: [group('red', 'send_files-2')],
      },
    );
    expect(below(message)).toEqual([
      ['gemini:x', 'visual:first', 'files:red'],
      ['claude:toolu_2', 'visual:second'],
    ]);
    // One drawn anew under its id stands below its last call; of several, none can be told.
    message.visualizations = [visual('first', 2)];
    message.sentFiles = [];
    expect(below(message)).toEqual([['claude:toolu_2', 'visual:first']]);
    message.blocks.push(draw('3'), run('3'), draw('4', { status: 'running' }));
    expect(below(message)).toEqual([['claude:toolu_3', 'visual:first']]);
    message.visualizations = [visual('first', 2), visual('second')];
    expect(below(message)).toEqual([]);
    // Another group's call is never taken for one whose own is not among the calls here.
    const missing = reply([send('replaced')], { sentFiles: [group('a')] });
    expect(below(missing)).toEqual([]);
  });

  it('finds the call of an image Codex drew, and of one its request names', () => {
    const message = reply(
      [
        tool('codex:thread:ig_1', 'Generate image', { operation: 'generateImage' }),
        run('1'),
        tool('codex:thread:exec-7', 'compare_files'),
        run('2'),
      ],
      { sentFiles: [group('generated-ig_1', 'codex:thread:ig_1'), group('pair', 'exec-7')] },
    );
    expect(below(message)).toEqual([
      ['codex:thread:ig_1', 'files:generated-ig_1'],
      ['codex:thread:exec-7', 'files:pair'],
    ]);
    // Its agent cannot place what it drew, which the answer has once the reply ended.
    message.blocks.push(said('p1', 'Saving it to the folder.'), run('3'), answer('Saved.'));
    message.status = 'complete';
    expect(below(message)).toEqual([['codex:thread:exec-7', 'files:pair']]);
    // That stands for no word of the answer's: the last report stays in sight all the same.
    message.blocks.splice(4, 1, said('p1', `The two:\n\n${mark('pair')}`));
    expect(placesOf(message)).toEqual({ comments: [], stands: [], messages: [], report: 'p1' });
  });

  it('leaves a structured reply its files after the JSON', () => {
    const message = reply([send('a'), said('p1', 'Checking.'), answer('{"ok":true}')], {
      status: 'complete',
      sentFiles: [group('a')],
      settings: { provider: 'claude', outputSchema: '{}' } as unknown as Message['settings'],
    });
    expect(placesOf(message)).toEqual({ comments: [], stands: [], messages: [] });
  });

  it('follows a reply as its events arrive', () => {
    const message = reply([]);
    const event = (value: object) => applyRunEvent(message, value as never);
    const call = (status: string, revision: number) => ({
      kind: 'tool',
      tool: {
        id: 'claude:toolu_a',
        revision,
        category: 'tool',
        name: 'mcp__agent_studio__send_files',
        status,
      },
    });
    event(call('running', 1));
    event({ kind: 'sentfiles', sentFiles: group('a') });
    event(call('complete', 2));
    expect(below(message)).toEqual([['claude:toolu_a', 'files:a']]);
    event({ kind: 'progress', id: 'p1', revision: 1, text: 'Here it is:\n\n<!-- files:' });
    expect(below(message)).toEqual([['claude:toolu_a', 'files:a']]);
    event({ kind: 'progress', id: 'p1', revision: 2, text: `Here it is:\n\n${mark('a')}` });
    expect(placesOf(message)).toMatchObject({ comments: [['p1', ['files:a']]], stands: [] });
    event({ kind: 'text', text: `Here it is:\n\n${mark('a')}` });
    expect(placesOf(message)).toEqual({ comments: [], stands: [], messages: [] });
  });
});

describe('markersIn', () => {
  it('names what standalone markers place, whatever the length of their ids', () => {
    const long = 'a'.repeat(120);
    expect(
      markersIn(`One.\n\n<!-- visualize:chart -->\n\n<!-- artifact:page -->\n\n${mark(long)}`),
    ).toEqual(['visual:chart', 'artifact:page', `files:${long}`]);
    expect(markersIn('Nothing here.')).toEqual([]);
    expect(markersIn('<!-- a comment -->')).toEqual([]);
  });
});
