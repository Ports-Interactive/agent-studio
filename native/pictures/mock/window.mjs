// The native window over the design's sample world, pictured as it stands at places of the design's page, for a look
// beside Edge's picture of the same place (dump.mjs):
//
//   node native/pictures/mock/window.mjs <out folder> [place,…] [look] [width x height]
//
// With `--list` for the folder it takes none, and writes these places into ../workspaces/places.json, where the tests of
// the owner's rules begin (native/src/rules). src/lib/native-rules.test.ts holds that to be up to date.
//
// It runs the `pictures` example as it was built last (cargo build --example pictures --features pictures).
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import process from 'node:process';
import * as context from './context.mjs';
import * as holds from './holds.mjs';
import * as knew from './knew.mjs';
import * as long from './long.mjs';
import * as prints from './prints.mjs';
import * as saw from './saw.mjs';
import * as stopped from './stopped.mjs';
import * as times from './times.mjs';
import * as trees from './trees.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const world = JSON.parse(readFileSync(join(here, '../workspaces/world.json'), 'utf8'));
const chat = (name) => world.names[name];
const account = (name, provider) => world.fleet.accounts.find((own) => own.name === name && own.provider === provider).id;
const computer = (name) => world.fleet.computers.find((own) => own.name === name).id;
/** A workflow or a run of one, opened as its row opens it once the store is read. */
const flow = (name) => `workflow:${world.names.flows[name]}`;
const screen = (title) => ['click', `screen:${world.screens.list.find((own) => own.title === title).id}`];
/** Three chats of the sample world as the runs of a comparison, the first of them picked. */
const compared = ['Round the heights to a tenth', 'Sort the stations from north to south', 'Larger hours on a phone'].map(
  (title) => world.conversations.findLast((one) => one.title === title),
);
const comparison = {
  id: 'compared', createdAt: compared[0].createdAt, at: compared[0].createdAt, isolation: 'worktree', location: compared[0].location, picked: compared[0].id,
  runs: compared.map((one, at) => ({ conversationId: one.id, branch: `compare/${at + 1}` })),
};
/** What the replies of the chat pictured most wrote and started. */
const replies = world.conversations.find((one) => one.id === chat('tide')).messages.filter((one) => one.role === 'assistant');
const wrote = replies.find((one) => one.artifacts?.length);
const helper = (name) => replies.flatMap((one) => one.blocks).flatMap((block) => block.tool?.agents ?? []).find((agent) => agent.name === name)?.id;
const waits = (id, text) => ({ id, conversationId: chat('tide'), text, from: '', at: world.now });
/** The pictures one sent, as the app keeps each by its hash. */
const pictured = (names) =>
  world.conversations.map((one) => {
    const at = one.messages.findIndex((message) => message.role === 'user');
    const name = at < 0 ? undefined : names.shift();
    if (!name) return one;
    const images = [{ id: name, name: `${name}.png`, mediaType: 'image/png', hash: createHash('sha256').update(name).digest('hex'), bytes: 4 }];
    return { ...one, messages: one.messages.map((message, place) => (place === at ? { ...message, images } : message)) };
  });
/** The chats of what replies show of each kind (kinds.mjs), and `own` made of one of them. */
const kinds = (own = []) => ({ conversations: [...world.conversations, ...world.kinds, ...own] });
const kind = (name) => world.kinds.find((one) => one.id === world.names.kinds[name]);
const picture = (tool, index = 0) => world.answers.read_tool_output_image.$by.find(([asked]) => asked.toolId === tool && asked.index === index)[1];
/** The chat `name` as one of its own, whose reply shows `groups`, or runs `calls` still. */
const shows = (id, name, groups, more = {}, calls) => {
  const [asked, reply] = kind(name).messages, own = { ...reply, id: `${id} reply`, ...more };
  const files = groups?.map((group, at) => ({ id: `${id} ${at}`, revision: 1, runId: reply.runId, toolId: `${id}-${at}`, ...group }));
  return { ...kind(name), id, messages: [{ ...asked, id: `${id} asked` }, { ...own, ...(files ? { laterSentFiles: files } : {}), ...(calls ? { status: 'running', blocks: calls, durationMs: undefined } : {}) }] };
};
const film = (name, bytes, mediaType = 'video/mp4') => ({ files: [{ index: 0, name, mediaType, bytes, width: 1280, height: 720 }] });
const five = kind('five').messages[1].laterSentFiles[0];
/** What the design has none of: a video here and one of another computer, a comparison, and what could not be read. */
const others = {
  film: shows('film', 'files', [film('harbour.mp4', 9437184)]),
  away: shows('away', 'files', [film('fog.mov', 31457280, 'video/quicktime')], { settings: { ...kind('files').messages[1].settings, connectionId: world.fleet.connections.find((own) => own.environmentId === world.fleet.environments.find((one) => one.platform === 'linux').id).id } }),
  sides: shows('sides', 'five', [{ compare: true, toolId: five.toolId, files: five.files.slice(2, 4), caption: 'The page before the change and after it' }]),
  gone: shows('gone', 'files', [
    { files: [five.files[0], five.files[1]].map((own) => ({ ...own })), caption: 'Two that are gone' },
    { files: [{ index: 0, name: 'stations.csv', mediaType: 'text/csv', bytes: 120 }] },
    { files: [{ index: 0, name: 'harbour.usd', mediaType: 'model/usd', bytes: 48211 }] },
  ]),
  drawn: shows('drawn', 'one', [], { createdAt: world.now }, [
    { type: 'activity', text: 'The lantern at night, then.', progress: { id: 'said', revision: 1 } },
    { type: 'activity', text: '', tool: { id: 'codex:t:ig_1', revision: 1, category: 'tool', name: 'Generate image', operation: 'generateImage', status: 'running', facts: [{ label: 'Prompt', value: 'A brass lantern at night with a soft glow, flat colors' }], sources: [], agents: [] } },
  ]),
};
/** What commands that only look read, in a reply that ended: with what each is for, together where none is said, and
    one that does more. */
const readings = (() => {
  const folder = kind('one').location.path, own = `cd '${folder.replaceAll('\\', '/')}' && `;
  let at = 0;
  const call = (command, detail, lines = 40) => ({ type: 'activity', text: '', tool: { id: `read-${++at}`, revision: 1, category: 'tool', name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', status: 'complete', command: own + command, ...(detail ? { detail } : {}), startMs: at * 9000, elapsedMs: 1400, output: { lines, bytes: 900 }, facts: [], sources: [], agents: [] } });
  const said = (text) => ({ type: 'activity', text, progress: { id: `says-${++at}`, revision: 1 } });
  const read = (path, lines) => ({ type: 'activity', text: '', tool: { ...call('').tool, name: 'Read', operation: 'read', command: undefined, commandRun: undefined, path: `${folder}/${path}`, output: { lines, bytes: 900 } } });
  return [
    said('I read how the chart is drawn before I change it.'),
    call("sed -n '95,134p' src/lib/chart/TideChart.svelte | cut -c1-200", 'Read how the chart is drawn'),
    call('sed -n 1,60p src/lib/chart/scale.ts; sed -n 88,120p src/lib/chart/scale.ts; cat src/lib/index.ts', 'See how the heights are scaled'),
    call('grep -rn "round(" src/lib/chart | head', 'Find what rounds them', 3),
    call('head -40 src/lib/tides.ts'),
    read('src/lib/chart/TideChart.svelte', 210),
    call('sed -n 40,90p src/lib/tides.ts && tail -20 docs/notes.md'),
    call('grep -rn "ebb" src docs', undefined, 3),
    call('ls -la src/lib/chart src/lib'),
    call('git log --oneline -5 -- src/lib/chart; git status --short'),
    call('npm test -- --run chart', 'Run the tests of the chart'),
  ];
})();
const found = ['src/lib/chart/scale.ts:12:  return round(height * 10) / 10;', 'src/lib/chart/scale.ts:44:  const top = round(most);', 'src/lib/chart/TideChart.svelte:98:  {round(hour)}'];
const lines = Array.from({ length: 40 }, (_, line) => (line % 6 === 5 ? '' : `  const y${line} = scale(points[${line}].height); // ${line}`));
const printed = (text) => ({ truncated: false, images: [], imagesOmitted: 0, stdout: { text, bytes: text.length, complete: true }, stderr: { text: '', bytes: 0, complete: true } });
others.reads = shows('reads', 'one', [], { status: 'complete', durationMs: 132_000, blocks: [...readings, { type: 'markdown', text: 'The heights are rounded twice.' }] });
/** What it and another chat wrote to each other while it worked, as its computer records that: the first that came as up
    to 2.0.3, without its time, and what Agent Studio told it is recorded the same way. */
others.mails = (() => {
  // By its whole id: those of the sample world all begin alike.
  const { id, title } = world.conversations.find((one) => one.id === chat('map'));
  const call = (id, own) => ({ type: 'activity', text: '', tool: { id, revision: 1, category: 'tool', status: 'complete', facts: [], sources: [], agents: [], ...own } });
  const ran = (id, command, detail, startMs) => call(id, { name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', command, detail, startMs, elapsedMs: 41_000 });
  const wrote = (id, detail, text, more) => call(id, { name: 'Message a chat', operation: 'sendMessage', detail, facts: [{ label: 'Message', value: text }], ...more });
  const came = (id, detail, text, more) => wrote(id, detail, text, { name: 'Message from another chat', operation: 'receivedMessage', ...more });
  return shows('mails', 'one', [], { status: 'complete', durationMs: 1_500_000, blocks: [
    ran('m1', 'npm test -- --run chart', 'Run the tests of the chart', 20_000),
    came('m2', `the chat "${title}" (id ${id})`, 'The map draws the wind of every station now. Does `windAt` still take hours?'),
    wrote('m3', id, 'It does, in local time. Nothing changes for the map.', { startMs: 300_000, elapsedMs: 900 }),
    ran('m4', 'npm run build', 'Build the page', 420_000),
    came('m5', 'Agent Studio', 'Your turn has come.', { startMs: 600_000 }),
    came('m6', `the chat "${title}" (id ${id})`, 'Thanks. The map is done, so `src/lib/wind` is yours again.', { startMs: 1_080_000 }),
    ran('m7', 'git push', 'Push the branch', 1_200_000),
    // With Claude Code's own SendMessage, whose record names the chat as the core does.
    wrote('m8', `the chat "${title}" (id ${id})`, 'From the chart: the branch is pushed.', { startMs: 1_290_000, elapsedMs: 1_200, facts: [{ label: 'Summary', value: 'The wind under the tide is pushed' }, { label: 'Message', value: 'From the chart: the branch is pushed.' }] }),
    { type: 'markdown', text: 'The chart is 260 pixels high now, with the wind below it.' },
  ] });
})();
/** An answer of several paragraphs in a reply that still runs and waits for its work in the background: what runs down
    the side of its work goes on beside all of them. */
others.waiting = shows('waiting', 'one', [], { createdAt: world.now, backgroundWait: 1 }, [
  { type: 'activity', text: 'The chart is wider now. I build the page and wait for its checks.', progress: { id: 'said', revision: 1 } },
  { type: 'activity', text: '', tool: { id: 'claude:awaits', revision: 1, category: 'tool', name: 'Wait for background tasks', status: 'complete', startMs: 20_000, elapsedMs: 400, facts: [{ label: 'Tasks', value: 'b1' }], sources: [], agents: [] } },
  { type: 'markdown', text: 'The wind stands under the tide at every station now, by the hour. Where a reading is missing its bar stays out, and the line above goes on without it.\n\nThe first version drew them side by side, which a phone had no room for:\n\n- the hours were cut at the right\n- two bars shared a line\n\nThe checks are running.' },
]);
/** What a command left running tells, in lines wider than their box: its bar comes with the pointer. */
others.wide = shows('wide', 'one', [], { status: 'complete', durationMs: 64_000, blocks: [
  { type: 'activity', text: '', tool: { id: 'wide-1', revision: 1, category: 'tool', name: 'Bash', operation: 'command', commandRun: true, shell: 'bash', status: 'complete', detail: 'Build the page for each station', command: 'npm run build -- --stations all', startMs: 4000, elapsedMs: 900, output: { lines: 2, bytes: 260 }, facts: [], sources: [], agents: [] } },
  { type: 'markdown', text: 'The build runs in the background.' },
] });
const told = 'Command running in background with ID: b7k2m. Output is being written to: C:\\Projects\\tidepool\\logs\\build-of-every-station.output\nThe session stays in C:\\Projects\\tidepool; what the command does to its folder is none of the next ones’, whichever they are.';
const wideBar = 'thumb/across/wide reply/work//came/wide-1/printed';
/** A reply of hours whose words are longer than their lines, and the same while it runs. */
others.long = shows('long', 'one', [], long.ended);
{
  const [calls, own] = long.runs(world.now);
  others.longruns = shows('longruns', 'one', [], own, calls);
}
/** What an agent looked at on its way, whose reply runs. */
const looked = shows('saw', 'one', [], { createdAt: world.now }, saw.calls);
const opened = (id, list) => ['click', saw.lineOf(looked.messages[1].id, id, list)];
const mine = () => {
  const own = kind('mine'), images = [0, 1].map((at) => ({ id: `own ${at}`, name: `${at}.png`, mediaType: 'image/png', data: picture(five.toolId, at + 2).data }));
  return { conversations: [...world.conversations, { ...own, messages: own.messages.map((one) => (one.role === 'user' ? { ...one, images } : one)) }] };
};
/** The sample world, whose chat at work has `more` on the record of its sub-agent `name`. */
const toldTo = (name, more) => ({
  conversations: world.conversations.map((one) => {
    const has = (tool) => ({ ...tool, agents: tool.agents.map((own) => (own.name === name ? { ...own, ...more } : own)) });
    const reached = (message) => ({ ...message, blocks: message.blocks.map((block) => (block.tool?.agents?.length ? { ...block, tool: has(block.tool) } : block)) });
    return one.id === chat('tide') ? { ...one, messages: one.messages.map(reached) } : one;
  }),
});
const about = (name) => ({ id: helper(name), name, agentId: `${helper(name)}-task` });
/** The chat whose reply runs, once that ended, with `more` in place of what the reply has. */
const ended = (more = {}) =>
  world.conversations.map((one) => {
    if (one.id !== chat('tide')) return one;
    const messages = one.messages.map((message, at, all) => (at === all.length - 1 ? { ...message, status: 'complete', ...more } : message));
    return { ...one, messages };
  });
/** What its computer answers to an Undo of it, once some of them are undone or not. */
const undoes = (undone) => {
  const files = world.conversations.find((one) => one.id === chat('tide')).messages.at(-1).fileChanges.edits.flatMap((edit) => edit.files.map((file) => file.path));
  const parts = files.map((name) => ({ name, paths: [name], undone: undone.includes(name), changed: false }));
  return { files, undone: false, parts, receipt: 'it' };
};
/** What the workspace of a place holds beside the sample world. */
const MORE = {
  ...Object.fromEntries(['document', 'sound', 'model', 'readings', 'lights'].map((name) => [name, kinds()])),
  compared: kinds([others.sides]),
  ...Object.fromEntries(['one', 'five', 'tables', 'files', 'making', 'several'].map((name) => [name, kinds()])),
  ...Object.fromEntries(Object.entries(others).map(([name, own]) => [name, kinds([own])])),
  mine: mine(),
  runs: { comparisons: [comparison] },
  queue: { queuedMessages: [waits('q1', 'Then do the same for the phone'), waits('q2', 'And tell me what it cost')] },
  agenttold: toldTo('Gaps in the wind', { told: [{ id: 'read', text: 'Only from May on.', after: 0, said: 2 }, { id: 'waits', text: 'Leave out the hours before sunrise.' }] }),
  agentwith: { queuedMessages: [{ ...waits('q1', 'Does that hold at spring tide?'), about: about('Heights against the table') }] },
  images: { conversations: pictured(['before', 'after', 'novo', 'farol', 'noon']) },
};
/** The reply that is at work on a command. */
const printing = replies.at(-1).id;
MORE.prints = MORE.printed = prints.inWindow(world, printing);
MORE.testing = MORE.testlook = prints.testsInWindow(world, printing);
MORE.update = { answers: { ...world.answers, app_update_status: { ...world.answers.app_update_status, phase: 'ready', version: '2.1.1', notes: '- The tide of the week on one sheet.' } } };
MORE.reads = { ...kinds([others.reads]), answers: { ...world.answers, read_tool_output: { $by: [[{ toolId: 'read-4' }, printed(found.join('\n'))], [{ toolId: 'read-9' }, printed(found.join('\n'))], [{}, printed(lines.join('\n'))]] } } };
MORE.read = MORE.readall = MORE.readtime = MORE.reads;
MORE.wide = { ...kinds([others.wide]), answers: { ...world.answers, read_tool_output: { $by: [[{}, printed(told)]] } } };
MORE.widebar = MORE.wideheld = MORE.wide;
MORE.saw = { ...kinds([looked]), answers: saw.answers(world, (index) => picture(five.toolId, index)) };
MORE.sawone = MORE.sawlist = MORE.sawlook = MORE.saw;
/** The chat whose replies used skills and memories. */
MORE.knew = { ...kinds([knew.chat(kind('one'))]), answers: knew.answers(world) };
for (const name of Object.keys(context.PLACES)) MORE[name] = { answers: context.answers(world) };
for (const name of Object.keys(times.PLACES)) MORE[name] = { conversations: times.few[name]?.(world) ?? times.conversations(world) };
for (const name of ['knewread', 'knewmemory', 'knewskill', 'knewedit']) MORE[name] = MORE.knew;
/** The chat whose context is told of along its replies, on the tab that shows it. */
const HOLDS = {
  holds: [], holdsold: [['click', 'context/reply/4']], holdskind: [['click', 'context/kind/memory']], holdsmap: [['click', 'context/picture']],
  holdsinto: [['click', 'context/picture'], ['click', 'context/kind/commands']], holdstracks: [['click', 'context/used']], holdsbefore: [['click', 'compact-now']],
  holdsmaptracks: [['click', 'context/picture'], ['click', 'context/used']],
};
MORE.holds = { ...kinds([holds.chat(kind('one'))]), answers: holds.answers(world) };
for (const name of [...Object.keys(HOLDS), 'holdspins', 'holdstip', 'holdsone', 'holdsrule', 'holdsedit', 'holdswrote', 'holdsover', 'holdsoverone']) MORE[name] = MORE.holds;
const heldOpen = (name, ...steps) => ['holds', ['click', 'tab/Context'], ['click', `context/page/${name}`], ...steps, ['away']];
/** To the end of the accounts, where the buttons for more of them stand. */
const toEnd = [['wheel', 'account/' + account('harbor.keeper.dev', 'claude'), 60]];
/** A new chat, begun as its button does. */
const start = [chat('tide'), ['click', 'new-chat']];
Object.assign(MORE, stopped.places(world), trees.places(world));
/** The dialog of the restart, opened from the card of the command that hangs. */
const restarts = (later) => [chat('tide'), ['click', `${printing}/powershell/restart`], ['tell', 'studio-computer', stopped.restart(world, later)], ['away']];
MORE.undo = { conversations: ended(), answers: { ...world.answers, undo_files: undoes([]) } };
MORE.undone = { ...MORE.undo, conversations: ended({ undoneEdits: { revision: 1, files: ['src/lib/Wind.svelte'] } }) };
/** The sample's accounts, with that of the chat `name` signed out. */
const signedOut = (name) => {
  const { connectionId } = world.conversations.find((one) => one.id === chat(name)).settings, { statuses } = world.accounts;
  return { accounts: { ...world.accounts, statuses: { ...statuses, [connectionId]: { ...statuses[connectionId], auth: 'login' } } } };
};
MORE.out = signedOut('forecast');
/** A chat the app compacted while it was at rest, an hour after its last reply. */
MORE.compacted = {
  conversations: world.conversations.map((one) => {
    if (one.id !== chat('forecast')) return one;
    const { settings, modelName, usage } = one.messages.at(-1), own = { idleCompact: true, status: 'complete', createdAt: world.now };
    const compactions = [{ id: 'k', revision: 2, status: 'complete', trigger: 'manual', preTokens: 312_400, usageRevision: 1 }];
    const asked = { id: 'compacts', role: 'user', blocks: [{ type: 'markdown', text: '/compact' }], ...own };
    const reply = { id: 'compacted', role: 'assistant', compact: true, runId: 'compacted run', settings, modelName, blocks: [], durationMs: 76_000, compactions, ...own };
    return { ...one, messages: [...one.messages, asked, { ...reply, usage: { ...usage, revision: 2, contextInput: 59_300, costUsd: 0.21 } }] };
  }),
};
MORE.compactedtime = MORE.compacted;
/** Chats put away, five of them of two projects and of none, snoozed since the app started last, the first of those
    last. */
const snoozed = ['forecast', 'radio', 'neap', 'photo', 'left'].map(chat), putAway = [...snoozed, chat('names')];
MORE.snoozed = {
  conversations: world.conversations.map((one) => (putAway.includes(one.id) ? { ...one, archived: true } : one)),
  snoozes: snoozed.map((id, at) => ({ conversationId: id, lastMessageId: world.conversations.find((one) => one.id === id).messages.at(-1).id, at: `2026-12-24T21:0${9 - at}:00.000Z` })),
};
/** The same once the app started again. */
MORE.back = { ...MORE.snoozed, snoozes: MORE.snoozed.snoozes.map((one) => ({ ...one, at: one.at.replace('T21', 'T14') })) };
/** A file of a chat of kinds, opened large from its card. */
const large = (name, of, tool, at = 0) => [world.names.kinds[of], ['click', `${name}/${kind(of).messages[1].runId}/${tool}/${kind(of).messages[1].laterSentFiles.find((own) => own.toolId === tool).files.length === 1 && name !== 'model-bar' ? 2 : 1}/${at}${{ 'model-bar': '/expand', sound: '/expand' }[name] ?? ''}`]];
/** More chats in tabs of their own than have room above the page. */
const tabs = ['week', 'map', 'forecast', 'icon', 'offline', 'last', 'export', 'readings', 'radio', 'photos'];
const many = [...tabs.map((name) => ['middle', `chat:${chat(name)}`]), ['click', `chat:${chat('forecast')}`], ['away']];
/** Customize on a part of the window: its templates, or a tab of its choices. */
const custom = (part, tab) => [chat('tide'), ['customize', part], ...(tab ? [['click', 'tab/Choices'], ...(tab === 'Look' ? [] : [['click', `tab/${tab}`]])] : []), ['away'], ['wait', 900]];
/** The part by itself rather than in its window. */
const alone = [['click', 'customize/view/Focused'], ['away'], ['wait', 900]];
/** The page of a sub-agent. */
const agent = (name) => `agent:${chat('tide')}/${helper(name)}`;
MORE.agentqueue = MORE.agentwith;
/** The chat whose reply runs, as its user wrote to a sub-agent through it and its agent passed that on. */
MORE.agentpassed = {
  conversations: world.conversations.map((one) => {
    if (one.id !== chat('tide')) return one;
    const own = one.messages.at(-1), of = about('Heights against the table');
    const steering = [{ id: 'asks', text: 'Does that hold at spring tide?', runId: own.runId, sequence: 1 }];
    const steeringPlaces = [{ id: 'asks', after: own.blocks.filter((block) => block.type !== 'markdown').length, at: world.now, about: of }];
    const passes = { type: 'activity', text: '', tool: { id: 'claude:passes', revision: 1, category: 'tool', name: 'Message agent', operation: 'sendMessage', status: 'complete', detail: 'Compare at spring tide too', facts: [{ label: 'Sub-agent', value: of.name }], sources: [], agents: [] } };
    return { ...one, messages: [...one.messages.slice(0, -1), { ...own, steering, steeringPlaces, blocks: [...own.blocks, passes] }] };
  }),
};
/** Where the window opens for a place of the page, and what is done there. */
const PLACES = {
  // A light on its way over the names of what works.
  passing: [chat('tide'), ['wait', 1100]],
  document: large('document', 'files', 'sent-plan'),
  sound: large('sound', 'files', 'sent-horn'),
  model: large('model-bar', 'files', 'sent-lantern'),
  readings: large('table', 'tables', 'sent-readings'),
  compared: ['sides', ['click', `compare-bar/comparison/${five.runId}/${five.toolId}/i2,i3/Chat/As large as the window`]],
  lights: [world.names.kinds.files, ['click', `model-bar/${kind('files').messages[1].runId}/sent-lantern/1/0/more`]],
  ...Object.fromEntries(Object.entries(world.names.kinds).map(([name, id]) => [name, [id]])),
  ...Object.fromEntries(Object.keys(others).map((name) => [name, [name]])),
  several: [world.names.kinds.several, ...[0, 1].map((at) => ['click', `question/${kind('several').messages.at(-1).questions[0].id}/option-${at}`]), ['away']],
  reads: ['reads', ['click', 'reads reply/work//history'], ['away']],
  read: ['reads', ['click', 'reads reply/work//history'], ['click', 'reads reply/work//tool:read-2'], ['away']],
  readall: ['reads', ['click', 'reads reply/work//history'], ['click', 'reads reply/work//looks:read-5'], ['away']],
  mails: ['mails', ['click', 'mails reply/work//history'], ['away']],
  long: ['long', ['click', 'long reply/work//history'], ['away']],
  readtime: ['reads', ['click', 'tile/time'], ['click', 'time/more/reply'], ['wheel', 'time/copy-reply', 8], ['away']],
  chat: [chat('tide')],
  // The card of a chat in the list, once the pointer rests on it.
  peek: [chat('tide'), ['hover', `chat:${chat('forecast')}`], ['wait', 900]],
  // The pointer on the window's own buttons, which the page has as drawings alone.
  onminimize: [chat('tide'), ['hover', 'minimize']],
  onclose: [chat('tide'), ['hover', 'close']],
  wide: ['wide', ['click', 'wide reply/work//history'], ['away']],
  widebar: ['wide', ['click', 'wide reply/work//history'], ['hover', wideBar]],
  wideheld: ['wide', ['click', 'wide reply/work//history'], ['press', wideBar]],
  saw: ['saw'],
  sawone: ['saw', opened('before'), ['away']],
  sawlist: ['saw', opened('after', true), opened('porto-novo'), ['away']],
  sawlook: ['saw', ['away']],
  knew: ['knew', ['click', 'tab/Context'], ['away']],
  knewread: ['knew', ['click', 'knew reply 1/after/read'], ['away']],
  ...Object.fromEntries(Object.entries(HOLDS).map(([name, steps]) => [name, ['holds', ['click', 'tab/Context'], ...steps, ['away']]])),
  // Where the panel lies over the chat, as in a window of 760 pixels: one that is opened stands in it.
  holdsover: ['holds', ['click', 'side-panel'], ['click', 'tab/Context'], ['away']],
  holdsoverone: ['holds', ['click', 'side-panel'], ['click', 'tab/Context'], ['click', `context/page/${holds.keyOf('colors-of-the-chart')}`], ['away']],
  holdstip: ['holds', ['click', 'tab/Context'], ['hover', 'context/plot']],
  holdspins: ['holds', ['click', 'tab/Context'], ['hover', `context/page/${holds.keyOf('chart-edges')}`]],
  holdsone: heldOpen(holds.keyOf('chart-edges')),
  holdswrote: heldOpen(holds.keyOf('colors-of-the-chart'), ['click', 'file/C:/Users/keeper/.claude/projects/C--Projects-tidepool/memory/colors-of-the-chart.md']),
  holdsedit: heldOpen(holds.keyOf('chart-edges'), ['click', 'memory/edit']),
  holdsrule: ['holds', ['click', 'tab/Context'], ['click', 'context/used'], ['click', `context/track/${holds.RULE}`], ['away']],
  knewmemory: ['knew', ['click', 'knew reply 2/after/wrote/chart-edges'], ['away']],
  knewskill: ['knew', ['click', 'knew reply 2/after/skill/svg-art'], ['away']],
  knewedit: ['knew', ['click', 'knew reply 2/after/wrote/chart-edges'], ['click', 'memory/edit'], ['away']],
  ...context.PLACES,
  ...trees.PLACES(world),
  prints: [chat('tide')],
  printed: [chat('tide'), ['wait', 3000], ['click', prints.lineOf(printing)], ['away']],
  testing: [chat('tide'), ['wait', 1500]],
  testlook: [chat('tide'), ['wait', 1500]],
  history: [chat('tide'), ['click', 'list/history']],
  snoozed: [chat('tide'), ['click', 'list/history']],
  back: [chat('tide')],
  flowlist: [chat('tide'), ['click', 'list/flows']],
  flows: [flow('ship'), ['away']],
  step: [flow('ship'), ['click', 'card/n2'], ['away']],
  flowrun: [flow('ship/r9'), ['away']],
  goal: [flow('issues'), ['away']],
  loop: [flow('morning'), ['click', 'card/n3'], ['away']],
  timed: [flow('morning'), ['click', 'card/n1'], ['away']],
  alarm: [flow('alarm'), ['click', 'card/n5'], ['away']],
  flowsteps: [flow('ship'), ['click', 'card/n3'], ['click', 'w-more'], ['away']],
  flowruns: [flow('ship'), ['click', 'tab/Runs'], ['away']],
  flowchat: [flow('issues'), ['click', 'tab/Chat'], ['away']],
  flownew: [chat('tide'), ['click', 'list/flows'], ['click', 'new-workflow'], ['away']],
  screens: [chat('tide'), ['click', 'list/screens'], screen('Road to 2.0'), ['away']],
  screenmenu: [chat('tide'), ['click', 'list/screens'], screen('Road to 2.0'), ['click', 'screen/more'], ['away']],
  screengroup: [chat('tide'), ['click', 'list/screens'], screen('Road to 2.0'), ['menu', `group:${world.screens.groups[0].id}`], ['away']],
  screenjobs: [chat('tide'), ['click', 'list/screens'], screen('Room on the server'), ['click', 'screen/jobs'], ['away']],
  question: [chat('map')],
  plan: [chat('offline')],
  limit: [chat('last')],
  failed: [chat('server')],
  start: [...start, ['away']],
  engine: [...start, ['click', 'engine']],
  // Accounts of Codex, one of which has a limit of 30 days alone, where the others have a week.
  enginecodex: [...start, ['click', 'engine'], ['click', 'tab/Codex']],
  folder: [...start, ['click', 'place/browse']],
  templates: [chat('tide'), ['click', 'templates']],
  slash: [chat('forecast'), ['click', 'message'], ['type', '/']],
  plus: [chat('forecast'), ['click', 'plus']],
  branch: [...start, ['click', 'start/branch']],
  compare: [...start, ['click', 'plus'], ['click', 'menu/Compare models']],
  who: [chat('forecast'), ['click', 'engine']],
  out: [chat('forecast'), ['click', 'engine']],
  other: [chat('tide'), ['click', 'tab/Details'], ['click', 'details/account']],
  busy: [chat('forecast'), ['click', 'tab/Details'], ['click', 'details/more'], ['click', 'fallback/0'], ['click', 'menu/Haiku 5.5']],
  runs: [compared[0].id],
  queue: [chat('tide'), ['click', 'message'], ['type', 'Take the wind of the station']],
  images: [...start, ['click', 'plus'], ['click', 'menu/Images']],
  undo: [chat('tide'), ['click', 'tab/Changes'], ['click', 'changes/undo'], ['away']],
  undone: [chat('tide'), ['click', 'tab/Changes'], ['away']],
  looks: [...custom('window')],
  colors: [...custom('window', 'Colors')],
  letters: [...custom('window', 'Letters')],
  shape: [...custom('window', 'Shape')],
  behavior: [chat('tide'), ['customize', 'do']],
  messages: [...custom('messages')],
  messagesof: [...custom('messages', 'Look')],
  tabs: [...custom('tabs')],
  many: [chat('tide'), ...many],
  manylist: [chat('tide'), ...many, ['click', 'tabs-before'], ['away']],
  kept: [chat('tide'), ['menu', 'tab-1'], ['click', 'menu/Keep open'], ['click', `chat:${chat('map')}`], ['away']],
  sidebar: [...custom('sidebar')],
  sidebarof: [...custom('sidebar', 'Look')],
  sidebaralone: [...custom('sidebar'), ...alone],
  rows: [...custom('row')],
  rowsalone: [...custom('row'), ...alone],
  working: [...custom('row', 'At work')],
  finished: [...custom('row', 'Finished')],
  read: [...custom('row', 'Read')],
  lights: [...custom('row', 'Light')],
  states: [...custom('row', 'Colors')],
  rowof: [...custom('row', 'Row')],
  box: [...custom('composer')],
  boxof: [...custom('composer', 'Look')],
  boxalone: [...custom('composer'), ...alone],
  arrange: [...custom('composer', 'Look'), ['click', 'chip/tools/attach'], ['away']],
  heads: [...custom('header')],
  headsalone: [...custom('header'), ...alone],
  foot: [...custom('footer')],
  footof: [...custom('footer', 'Look')],
  beside: [...custom('panel')],
  besideof: [...custom('panel', 'Look')],
  besidealone: [...custom('panel'), ...alone],
  atnow: [...custom('now')],
  atnowof: [...custom('now', 'Look')],
  atnowalone: [...custom('now'), ...alone],
  messagesalone: [...custom('messages'), ...alone],
  looksmore: [...custom('window'), ['wheel', 'customize/body', 9]],
  // The window of the sample from nearer, and from elsewhere.
  nearer: [...custom('row'), ['wheel', 'customize/window', -5], ['wait', 900]],
  further: [...custom('composer'), ['wheel', 'customize/window', 4], ['wait', 900]],
  own: [...custom('window', 'Colors'), ['click', 'theme/nord'], ['click', 'accent/Orange'], ['away'], ['wheel', 'customize/body', 40]],
  color: [...custom('window', 'Colors'), ['click', 'color/accent']],
  keys: [chat('tide'), ['customize', 'do'], ['wheel', 'customize/body', 60]],
  now: ['now'],
  // Where its reader was in the tab, listed by the other button of what goes back.
  wayback: [chat('tide'), ['click', 'now'], ['click', `chat:${chat('forecast')}`], ['menu', 'go-back'], ['away']],
  usage: ['usage'],
  costs: ['usage/costs'],
  hours: ['usage/costs', ['wheel', 'costs/over-time', 60], ['click', 'costs/by-hour'], ['key', 'left']],
  normal: ['usage/costs', ['click', 'costs/Weekly limits'], ['click', 'tab/Per $100'], ['wheel', 'costs/over-time', 60], ['click', 'costs/by-week'], ['key', 'down', 3]],
  ...Object.fromEntries(Object.entries(times.PLACES).map(([name, steps]) => [name, ['usage/time', ['click', 'tab/4 weeks'], ...steps, ...(name === 'timetip' ? [] : [['away']])]])),
  computer: ['usage/computer'],
  settings: ['settings/accounts'],
  agents: ['settings/agents'],
  look: ['settings/look'],
  sought: ['settings/accounts', ['click', 'find-setting'], ['type', 'mess'], ['away'], ['wait', 900]],
  alerts: ['settings/alerts'],
  machine: ['settings/computer'],
  data: ['settings/data'],
  about: ['settings/about'],
  update: ['settings/about', ['click', 'notes'], ['away']],
  account: ['settings/accounts', ['click', 'account/' + account('harbor.keeper.dev', 'claude')]],
  signed: ['settings/accounts', ['click', `cell/${account('harbor.keeper.dev', 'claude')}/${computer('Desktop')}`]],
  signin: ['settings/accounts', ['click', `cell/${account('Northwind', 'claude')}/${computer('Desktop')}`]],
  clis: ['settings/accounts', ['click', 'computer/' + computer('Desktop')]],
  addaccount: ['settings/accounts', ...toEnd, ['click', 'add-account']],
  addcomputer: ['settings/accounts', ...toEnd, ['click', 'add-computer']],
  pair: ['settings/data', ['click', 'leave'], ['click', 'sure/yes'], ['click', 'set-up-sync']],
  leave: ['settings/data', ['click', 'leave']],
  import: ['settings/data', ['click', 'import']],
  space: ['settings/data', ['click', 'administration/space 1/manage']],
  limits: ['usage/limits', ['click', 'limits/' + account('harbor.keeper.dev', 'claude')]],
  record: ['usage/computer', ['click', 'record/0']],
  palette: [chat('tide'), ['click', 'search']],
  menu: [chat('tide'), ['click', 'more']],
  ended: [chat('forecast')],
  ...Object.fromEntries(['cut', 'cuttwice', 'savedcut', 'wenton', 'hangs'].map((name) => [name, [chat('tide')]])),
  ...Object.fromEntries(['cutnow', 'hangsnow'].map((name) => [name, ['now']])),
  restarts: restarts(false),
  restartslater: restarts(true),
  compacted: [chat('forecast')],
  compactedtime: [chat('forecast'), ['click', 'strip/total'], ['away']],
  changes: [chat('tide'), ['click', 'tab/Changes']],
  results: [chat('tide'), ['click', 'tab/Results']],
  details: [chat('tide'), ['click', 'tab/Details']],
  pr: [chat('tide'), ['click', 'pull/209']],
  map: [chat('tide'), ['click', 'tab/Changes'], ['click', 'changes/map']],
  'tile-time': [chat('tide'), ['click', 'tile/time']],
  replies: [chat('tide'), ['click', 'tile/time'], ['click', 'time/replies']],
  'tile-context': [chat('tide'), ['click', 'tile/context']],
  'tile-limits': [chat('tide'), ['click', 'tile/limits']],
  agent: [agent('Gaps in the wind')],
  crewmenu: [agent('Gaps in the wind'), ['click', 'whose/list']],
  agenttold: [agent('Gaps in the wind')],
  agentover: [agent('Heights against the table')],
  agentwith: [agent('Heights against the table')],
  agentqueue: [chat('tide')],
  agenttabs: [agent('Gaps in the wind'), ['middle', `chat:${chat('forecast')}`], ['middle', `started:${chat('review')}`], ...tabs.slice(2, 7).map((name) => ['middle', `chat:${chat(name)}`]), ['away']],
  agentpassed: [chat('tide')],
  agenttyped: [agent('Heights against the table'), ['click', 'message'], ['type', 'Does that hold at spring tide?']],
  subchat: [chat('review')],
  agentmenu: [agent('Gaps in the wind'), ['click', 'more']],
  crew: [chat('tide'), ['wheel', 'tile/time', 20], ['click', 'crew/more'], ['wheel', 'crew/more', -20]],
  page: [chat('tide'), ['click', 'tab/Results'], ['click', `made/made/${wrote.id}/notes`]],
  source: [chat('tide'), ['click', 'tab/Results'], ['click', `made/made/${wrote.id}/notes`], ['click', 'tab/Source']],
  viewer: [chat('tide'), ['click', 'tab/Results'], ['click', `made/${replies[0].id}/${replies[0].laterSentFiles[0].id}/0`]],
  table: [chat('tide'), ['click', 'tab/Results'], ['click', `made/${wrote.id}/${wrote.laterSentFiles[1].id}/0`]],
  file: [chat('tide'), ['click', 'tab/Changes'], ['click', 'file/src/lib/TideChart.svelte/whole']],
  servers: [chat('tide'), ['click', 'tab/Context'], ['click', 'reads/Servers']],
  skills: [chat('tide'), ['click', 'tab/Context'], ['click', 'reads/Skills']],
};
const [out, places = 'chat', look, size = '1294x860'] = process.argv.slice(2);
/** Those of a window so narrow that its side panel lies over the page. */
const SLIM = ['holdsover', 'holdsoverone'];
/** The places, with what each has beside the sample world, once for all that have the same. What is the world's own is
    written as where that has it: `{ $world: 3 }` and `{ $kinds: 1 }` are chats, `$image:2` is the data of a picture, and an
    answer left out is the world's. */
function listed() {
  const same = (one, other) => JSON.stringify(one) === JSON.stringify(other);
  const own = (chat) => {
    for (const list of ['conversations', 'kinds']) {
      const at = world[list].findIndex((one) => one.id === chat.id && same(one, chat));
      if (at >= 0) return { [list === 'kinds' ? '$kinds' : '$world']: at };
    }
    return chat;
  };
  const short = ({ conversations, answers, ...more }) => ({
    ...more,
    ...(conversations ? { conversations: conversations.map(own) } : {}),
    ...(answers ? { answers: Object.fromEntries(Object.entries(answers).filter(([name, answer]) => !same(answer, world.answers[name]))) } : {}),
  });
  const images = new Map(world.answers.read_tool_output_image.$by.map(([, answer], at) => [answer.data, `$image:${at}`]));
  const worlds = [], known = new Map();
  const places = Object.entries(PLACES).map(([name, [place, ...steps]]) => {
    const more = JSON.stringify(short(MORE[name] ?? {}), (_, value) => images.get(value) ?? value);
    if (!known.has(more)) known.set(more, worlds.push(more) - 1);
    return JSON.stringify({ name, place, steps, world: known.get(more), look: wears[name] ? { ...wears[name] } : undefined, slim: SLIM.includes(name) || undefined });
  });
  return `{\n"worlds": [\n${worlds.join(',\n')}\n],\n"places": [\n${places.join(',\n')}\n]\n}\n`;
}
const looks = JSON.parse(readFileSync(join(here, 'looks.json'), 'utf8'));
const worn = look ? (looks[look] ?? JSON.parse(look)) : {};
/** The page stands with steps that come as they happen, which is when what a command prints shows unopened. */
const live = { ...worn, do: { ...worn.do, pace: 'live' } };
const summed = { ...worn, chat: { ...worn.chat, work: 'steps' } };
const wears = { prints: live, printed: live, sawlook: summed, testlook: summed };
/** The list alone, into its file or, for `-`, to whoever asked. */
if (out === '--list') {
  writeFileSync(places === '-' ? process.stdout.fd : join(here, '../workspaces/places.json'), listed());
  process.exit(0);
}
const [width, height] = size.split('x').map(Number);
const named = places === 'all' ? Object.keys(PLACES) : places.split(',');
const { names: _, now, ...workspace } = world;
const shots = named.map((name) => {
  const [place, ...steps] = PLACES[name];
  return { file: name, scene: 'window', size: [width, height], window: [width, height], scale: 1.5, theme: 'dark', look: null, own: wears[name] ?? worn, steps, workspace: { ...workspace, ...MORE[name] }, place, now };
});
mkdirSync(out, { recursive: true });
const list = resolve(out, 'shots.json');
writeFileSync(list, JSON.stringify(shots));
const target = process.env.CARGO_TARGET_DIR ?? resolve(here, '../../target');
/** The program as it was built last, wherever Cargo keeps it. */
function program() {
  const found = [];
  const look_ = (folder, deep) => {
    for (const name of readdirSync(folder, { withFileTypes: true })) {
      const path = join(folder, name.name);
      if (name.isDirectory() && deep > 0) look_(path, deep - 1);
      else if (/^pictures(-[0-9a-f]+)?(\.exe)?$/.test(name.name)) found.push([statSync(path).mtimeMs, path]);
    }
  };
  for (const profile of ['debug', 'pictures']) {
    try {
      look_(join(target, profile, 'examples'), 0);
    } catch {
      // That profile was never built.
    }
  }
  found.sort((a, b) => b[0] - a[0]);
  if (!found.length) throw new Error('Build it first: cargo build --example pictures --features pictures');
  return found[0][1];
}
const ran = spawnSync(program(), [list, resolve(out)], { cwd: resolve(here, '../..'), stdio: 'inherit' });
process.exit(ran.status ?? 1);
